//! My own skills (手册 → 技能 → 我的; youzi.db `my_skills`). Rules:
//! - A skill is a SKILL.md (front matter `name`, `description`, then the body: how to do it) and the tools it ticks.
//!   `name` is what 「/名字」 calls: letters, digits, - and _ (any script), at most 40, unique among mine and the
//!   built-ins' names. Keys are `my:<id>` (what a question asks for, the switches).
//! - In use in a reply (conversations and 定时任务, tools/mod.rs `offer`): on, and automatic or asked for (a 定时任务 has no one
//!   to ask: only automatic ones). Its description always goes along; the body only when asked for (in the system
//!   message) or read with `pomelo_skill`. Its ticked tools are offered while it's in use, as far as the scene has them
//!   (a 子对话 needn't tick their groups); a tool of a built-in skill comes as that skill does (on, its keys).
//! - Saving, switching and deleting are one ⌘Z step each; in the data file from format 48.
//! - A tool ticked before it was renamed or merged (tools/mod.rs `LEGACY`: pomelo_web_search → the engine's web_tavily,
//!   memory_add → pomelo_memory…) is read, saved and imported under its new name; old names in what I wrote are shown
//!   to the model as today's (`tools::modern`), what I wrote stays as it is.

use crate::modules::common::err;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use super::super::tools::modern;

pub const PREFIX: &str = "my:";
/// Reads a skill's body.
pub const TOOL: &str = "pomelo_skill";
const NAME_MAX: usize = 40;
const SKILL_MAX: usize = 20_000;
const TOOLS_MAX: usize = 30;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mine {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub body: String,
    /// The whole SKILL.md.
    pub skill: String,
    pub tools: Vec<String>,
    pub enabled: bool,
    pub auto: bool,
}

impl Mine {
    pub fn key(&self) -> String {
        format!("{PREFIX}{}", self.id)
    }
}

pub fn id_of(key: &str) -> Option<i64> {
    key.strip_prefix(PREFIX)?.parse().ok()
}

/// A SKILL.md's name, description and body (an error says what is missing).
pub fn parse(md: &str) -> Result<(String, String, String), String> {
    let md = md.trim().replace("\r\n", "\n");
    let rest = md.strip_prefix("---\n").ok_or("SKILL.md 开头要有 --- 包着的 name 和 description")?;
    let (head, body) = rest.split_once("\n---").ok_or("SKILL.md 开头要有 --- 包着的 name 和 description")?;
    let field = |k: &str| head.lines().find_map(|l| l.strip_prefix(k).and_then(|v| v.trim_start().strip_prefix(':')).map(|v| v.trim().trim_matches(['"', '\'']).to_string())).unwrap_or_default();
    let name = field("name");
    let description = field("description");
    if name.is_empty() {
        return Err("缺 name".into());
    }
    if name.chars().count() > NAME_MAX || !name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("name 只能用字母、数字、- 和 _，最多 {NAME_MAX} 个字"));
    }
    if description.is_empty() {
        return Err("缺 description".into());
    }
    Ok((name, description, body.trim_start_matches('-').trim().to_string()))
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Mine> {
    let skill: String = r.get(2)?;
    let (name, description, body) = parse(&skill).unwrap_or_else(|_| (r.get::<_, String>(1).unwrap_or_default(), String::new(), String::new()));
    let tools: String = r.get(3)?;
    let tools: Vec<String> = serde_json::from_str(&tools).unwrap_or_default();
    let mut now: Vec<String> = vec![];
    for t in tools.iter().map(|t| super::super::tools::current(t).to_string()) {
        if !now.contains(&t) {
            now.push(t);
        }
    }
    Ok(Mine { id: r.get(0)?, name, description, body, skill, tools: now, enabled: r.get(4)?, auto: r.get(5)? })
}

pub fn list(conn: &Connection) -> Result<Vec<Mine>, String> {
    let mut st = conn.prepare("SELECT id, name, skill, tools, enabled, auto FROM my_skills ORDER BY sort_order, id").map_err(err)?;
    let rows = st.query_map([], row).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<Mine>, String> {
    conn.query_row("SELECT id, name, skill, tools, enabled, auto FROM my_skills WHERE id = ?1", [id], row).optional().map_err(err)
}

/// The tools a skill may tick: a conversation's (the 手册 lists them), not 问我 and not its own reader.
pub fn tickable(name: &str) -> bool {
    super::super::tools::spec_of(name).is_some_and(|s| s.scenes.contains(&super::super::tools::Scene::Chat) && s.name != TOOL && s.name != super::super::ask::TOOL) || super::enginekit::is_tool(name)
}

/// Saves one (None: a new one); the id.
pub fn save(conn: &Connection, id: Option<i64>, md: &str, tools: &[String]) -> Result<i64, String> {
    let md = md.trim();
    if md.chars().count() > SKILL_MAX {
        return Err(format!("SKILL.md 最多 {SKILL_MAX} 字"));
    }
    let (name, _, _) = parse(md)?;
    if super::SKILLS.iter().any(|s| s.name == name) || conn.query_row("SELECT 1 FROM my_skills WHERE name = ?1 AND id IS NOT ?2", params![name, id], |_| Ok(())).optional().map_err(err)?.is_some() {
        return Err(format!("已经有叫「{name}」的技能了"));
    }
    let mut picked: Vec<String> = vec![];
    for t in tools.iter().map(|t| super::super::tools::current(t).to_string()) {
        let t = &t;
        if !tickable(t) {
            return Err(format!("没有「{t}」这个工具"));
        }
        if !picked.contains(t) {
            picked.push(t.clone());
        }
    }
    if picked.len() > TOOLS_MAX {
        return Err(format!("最多勾 {TOOLS_MAX} 个工具"));
    }
    let tools = serde_json::to_string(&picked).map_err(err)?;
    match id {
        Some(id) => {
            let n = conn.execute("UPDATE my_skills SET name = ?2, skill = ?3, tools = ?4, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1", params![id, name, md, tools]).map_err(err)?;
            if n == 0 {
                return Err("这个技能已经删掉了".into());
            }
            Ok(id)
        }
        None => {
            conn.execute("INSERT INTO my_skills (name, skill, tools, sort_order) VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM my_skills))", params![name, md, tools]).map_err(err)?;
            Ok(conn.last_insert_rowid())
        }
    }
}

pub fn set(conn: &Connection, id: i64, enabled: Option<bool>, auto: Option<bool>) -> Result<(), String> {
    let n = conn.execute("UPDATE my_skills SET enabled = COALESCE(?2, enabled), auto = COALESCE(?3, auto) WHERE id = ?1", params![id, enabled, auto]).map_err(err)?;
    if n == 0 {
        return Err("这个技能已经删掉了".into());
    }
    Ok(())
}

pub fn delete(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM my_skills WHERE id = ?1", [id]).map(|_| ()).map_err(err)
}

/// Replaces them all (import): name, SKILL.md, tools, enabled, auto, in order. Tools no longer there are dropped.
pub fn replace(conn: &Connection, all: &[(String, Vec<String>, bool, bool)]) -> Result<(), String> {
    conn.execute("DELETE FROM my_skills", []).map_err(err)?;
    for (md, tools, enabled, auto) in all {
        let tools: Vec<String> = tools.iter().map(|t| super::super::tools::current(t).to_string()).filter(|t| tickable(t)).collect();
        let id = save(conn, None, md, &tools)?;
        set(conn, id, Some(*enabled), Some(*auto))?;
    }
    Ok(())
}

/// The ones in use this reply: on, and automatic or asked for (`asked`: keys); `scheduled`: automatic ones only.
pub fn in_use(conn: &Connection, asked: &[String], scheduled: bool) -> Vec<Mine> {
    list(conn).unwrap_or_default().into_iter().filter(|m| m.enabled && !m.description.is_empty() && (m.auto || (!scheduled && asked.iter().any(|a| *a == m.key())))).collect()
}

/// Their part of the system message: each one's description (asked for: its body too).
pub fn instructions(used: &[Mine], asked: &[String]) -> String {
    if used.is_empty() {
        return String::new();
    }
    let mut s = format!("【我的技能】Elen 自己写的做法。用得上时照着做；只有说明的，先用 {TOOL} 读它的做法。");
    for m in used {
        s.push_str(&format!("\n- /{}：{}", m.name, modern(&m.description)));
    }
    for m in used.iter().filter(|m| asked.iter().any(|a| *a == m.key())) {
        s.push_str(&format!("\n\n这一条 Elen 要求用「/{}」，照下面做：\n{}", m.name, if m.body.is_empty() { "（没写做法，照说明做）".into() } else { modern(&m.body) }));
    }
    s
}

pub fn tool() -> Value {
    json!({ "type": "function", "function": { "name": TOOL, "description": "读我的技能的做法（SKILL.md 的正文）。要用某个我的技能、只看到它的说明时先读。", "parameters": { "type": "object", "properties": { "name": { "type": "string", "description": "技能名（/ 后面的部分）" } }, "required": ["name"] } } })
}

/// `pomelo_skill`: a skill's body, among those in use.
pub fn read(used: &[Mine], arguments: &str) -> String {
    let name = serde_json::from_str::<Value>(arguments).ok().and_then(|v| v["name"].as_str().map(|n| n.trim().trim_start_matches('/').to_string())).unwrap_or_default();
    match used.iter().find(|m| m.name == name) {
        Some(m) if m.body.is_empty() => format!("「/{}」没写做法，照说明做：{}", m.name, modern(&m.description)),
        Some(m) => format!("# /{}\n{}\n\n{}", m.name, modern(&m.description), modern(&m.body)),
        None => format!("没有「{name}」这个技能（能用的：{}）", used.iter().map(|m| format!("/{}", m.name)).collect::<Vec<_>>().join("、")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_parses_and_offers() {
        let c = crate::youzi::store::tests::memory_db();
        assert!(parse("name: x").is_err());
        assert_eq!(parse("---\nname: 雅思\n---\n").unwrap_err(), "缺 description");
        assert!(parse("---\nname: a b\ndescription: d\n---\n").is_err());
        let md = "---\nname: ielts-tutor\ndescription: 练雅思口语时用\n---\n\n一题一题问我，最后打分。";
        let id = save(&c, None, md, &["pomelo_web_search".into(), "pomelo_todo".into()]).unwrap();
        let m = get(&c, id).unwrap().unwrap();
        assert_eq!((m.name.as_str(), m.description.as_str(), m.body.as_str()), ("ielts-tutor", "练雅思口语时用", "一题一题问我，最后打分。"));
        assert_eq!(m.tools, vec!["web_tavily", "pomelo_todo"]); // the old search: the engine's
        // one saved before the rename reads as the engine's too
        c.execute("UPDATE my_skills SET tools = '[\"pomelo_web_search\"]' WHERE id = ?1", [id]).unwrap();
        assert_eq!(get(&c, id).unwrap().unwrap().tools, vec!["web_tavily"]);
        // names are unique, the built-ins' too; unknown tools are refused
        assert!(save(&c, None, md, &[]).unwrap_err().contains("已经有"));
        assert!(save(&c, None, "---\nname: general-web-search\ndescription: d\n---", &[]).unwrap_err().contains("已经有"));
        assert!(save(&c, Some(id), md, &["pomelo_nope".into()]).is_err());
        // not automatic: only when asked for (never in a 定时任务)
        assert!(in_use(&c, &[], false).is_empty());
        let asked = vec![m.key()];
        assert_eq!(in_use(&c, &asked, false).len(), 1);
        assert!(in_use(&c, &asked, true).is_empty());
        let used = in_use(&c, &asked, false);
        let text = instructions(&used, &asked);
        assert!(text.contains("/ielts-tutor：练雅思口语时用") && text.contains("一题一题问我"), "{text}");
        set(&c, id, None, Some(true)).unwrap();
        let used = in_use(&c, &[], true);
        assert!(!instructions(&used, &[]).contains("一题一题问我"));
        assert!(read(&used, r#"{"name":"/ielts-tutor"}"#).contains("一题一题问我"));
        assert!(read(&used, r#"{"name":"nope"}"#).starts_with("没有"));
        set(&c, id, Some(false), None).unwrap();
        assert!(in_use(&c, &asked, false).is_empty());
        delete(&c, id).unwrap();
        assert!(list(&c).unwrap().is_empty());
    }
}
