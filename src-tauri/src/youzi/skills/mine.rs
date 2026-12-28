//! My own skills (手册 → 技能 → 我的; youzi.db `my_skills`). Rules:
//! - A skill is a SKILL.md (front matter `name`, `description`, then the body: how to do it) and the tools it ticks.
//!   `name`: letters, digits, - and _ (any script), at most 40, unique among mine and the built-ins' names. Keys are
//!   `my:<id>` (the switches, a 子对话's ticks).
//! - In use in a reply (conversations and 定时任务, tools/mod.rs `offer`): the ones on, in a 子对话 the ones it ticked. Its
//!   description always goes along, the body only read with `pomelo_skill`. (The `auto` column is from before 2.2.2, when one
//!   could wait for 「/名字」: no longer read.) Its ticked tools are offered while it's in use, as far as the scene has them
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
/// Former built-in names remain reserved.
const OLD_NAMES: &[&str] = &["general-book-lookup", "general-film-lookup", "general-web-search", "general-file-reader", "general-knowledge-base", "general-pdf-toolkit", "general-word-toolkit", "general-text-toolkit", "general-excel-toolkit", "seeker-toolkit", "rater-qbank-resume", "rater-qbank-general", "rater-qbank-job"];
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
    Ok(Mine { id: r.get(0)?, name, description, body, skill, tools: now, enabled: r.get(4)? })
}

pub fn list(conn: &Connection) -> Result<Vec<Mine>, String> {
    let mut st = conn.prepare("SELECT id, name, skill, tools, enabled FROM my_skills ORDER BY sort_order, id").map_err(err)?;
    let rows = st.query_map([], row).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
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
    if super::SKILLS.iter().any(|s| s.name == name) || OLD_NAMES.contains(&name.as_str()) || conn.query_row("SELECT 1 FROM my_skills WHERE name = ?1 AND id IS NOT ?2", params![name, id], |_| Ok(())).optional().map_err(err)?.is_some() {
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
            // an id nothing still ticks: a pending 开子对话 card keeps a deleted skill's
            conn.execute(
                "INSERT INTO my_skills (id, name, skill, tools, sort_order) VALUES (
                   1 + (SELECT max(n) FROM (SELECT COALESCE(max(id), 0) AS n FROM my_skills UNION ALL
                     SELECT COALESCE(max(CAST(substr(j.value, 4) AS INTEGER)), 0) FROM card_items i, json_each(i.input, '$.setup.tools') j WHERE i.module = 'side' AND j.value LIKE 'my:%')),
                   ?1, ?2, ?3, (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM my_skills))",
                params![name, md, tools],
            )
            .map_err(err)?;
            Ok(conn.last_insert_rowid())
        }
    }
}

pub fn set(conn: &Connection, id: i64, enabled: bool) -> Result<(), String> {
    let n = conn.execute("UPDATE my_skills SET enabled = ?2 WHERE id = ?1", params![id, enabled]).map_err(err)?;
    if n == 0 {
        return Err("这个技能已经删掉了".into());
    }
    Ok(())
}

pub fn delete(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM my_skills WHERE id = ?1", [id]).map_err(err)?;
    // no 子对话 or template keeps its tick (a later skill may get the id)
    let key = format!("{PREFIX}{id}");
    for table in ["sessions", "side_templates"] {
        conn.execute(&format!("UPDATE {table} SET tool_groups = (SELECT json_group_array(value) FROM json_each({table}.tool_groups) WHERE value <> ?1) WHERE EXISTS (SELECT 1 FROM json_each({table}.tool_groups) WHERE value = ?1)"), [&key]).map_err(err)?;
    }
    Ok(())
}

/// Replaces them all (import): SKILL.md, tools, enabled, in order. One of the same name keeps its id (子对话 tick by it).
/// Tools no longer there are dropped.
pub fn replace(conn: &Connection, all: &[(String, Vec<String>, bool)]) -> Result<(), String> {
    let mut left = list(conn)?;
    let mut now = vec![];
    for (md, tools, enabled) in all {
        let name = parse(md)?.0;
        let same = left.iter().position(|m| m.name == name).map(|i| left.remove(i).id);
        let tools: Vec<String> = tools.iter().map(|t| super::super::tools::current(t).to_string()).filter(|t| tickable(t)).collect();
        let id = save(conn, same, md, &tools)?;
        set(conn, id, *enabled)?;
        now.push(id);
    }
    for m in left {
        delete(conn, m.id)?;
    }
    for (i, id) in now.iter().enumerate() {
        conn.execute("UPDATE my_skills SET sort_order = ?2 WHERE id = ?1", params![id, i as i64 + 1]).map_err(err)?;
    }
    Ok(())
}

/// The ones on (with a description to go by).
pub fn in_use(conn: &Connection) -> Vec<Mine> {
    list(conn).unwrap_or_default().into_iter().filter(|m| m.enabled && !m.description.is_empty()).collect()
}

/// Their part of the system message: each one's description.
pub fn instructions(used: &[Mine]) -> String {
    if used.is_empty() {
        return String::new();
    }
    let mut s = format!("【我的技能】Elen 自己写的做法，用得上时先用 {TOOL} 读一遍，再照着做");
    for m in used {
        s.push_str(&format!("\n- {}：{}", m.name, modern(&m.description)));
    }
    s
}

pub fn tool() -> Value {
    json!({ "type": "function", "function": { "name": TOOL, "description": "读「我的技能」里一个技能的做法，即 SKILL.md 正文\n要用它之前先读", "parameters": { "type": "object", "properties": { "name": { "type": "string", "description": "技能名" } }, "required": ["name"] } } })
}

/// `pomelo_skill`: a skill's body, among those this reply has. Err: there is none of that name.
pub fn read(used: &[Mine], arguments: &str) -> Result<String, String> {
    let name = serde_json::from_str::<Value>(arguments).ok().and_then(|v| v["name"].as_str().map(|n| n.trim().trim_start_matches('/').to_string())).unwrap_or_default();
    match used.iter().find(|m| m.name == name) {
        Some(m) if m.body.is_empty() => Ok(format!("「{}」没写做法，照说明做：{}", m.name, modern(&m.description))),
        Some(m) => Ok(format!("# {}\n{}\n\n{}", m.name, modern(&m.description), modern(&m.body))),
        None => Err(format!("没有「{name}」这个技能（能用的：{}）", used.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join("、"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(c: &Connection, id: i64) -> Mine {
        list(c).unwrap().into_iter().find(|m| m.id == id).unwrap()
    }

    /// A pending 开子对话 card keeps a deleted skill's tick: no later skill gets that id.
    #[test]
    fn an_id_on_a_pending_card_is_not_used_again() {
        let c = crate::youzi::store::tests::memory_db();
        let md = |n: &str| format!("---\nname: {n}\ndescription: d\n---");
        let a = save(&c, None, &md("a"), &[]).unwrap();
        c.execute_batch("INSERT INTO sessions (title, title_source, kind) VALUES ('x', 'user', 'side'); INSERT INTO runs (session_id, model, model_name, state) VALUES ((SELECT max(id) FROM sessions), 'local:x', 'X', 'completed'); INSERT INTO cards (run_id) VALUES ((SELECT max(id) FROM runs));").unwrap();
        c.execute("INSERT INTO card_items (run_id, position, tool, module, title, fields, input) VALUES ((SELECT max(id) FROM runs), 0, 'pomelo_side_open', 'side', 'x', '[]', ?1)", [json!({ "setup": { "tools": [format!("{PREFIX}{a}")] } }).to_string()]).unwrap();
        delete(&c, a).unwrap();
        assert!(save(&c, None, &md("b"), &[]).unwrap() > a);
    }

    #[test]
    fn built_in_names_and_their_old_names_are_reserved() {
        let c = crate::youzi::store::tests::memory_db();
        for name in super::super::SKILLS.iter().map(|s| s.name).chain(OLD_NAMES.iter().copied()) {
            let md = format!("---\nname: {name}\ndescription: d\n---\n做法");
            assert!(save(&c, None, &md, &[]).is_err(), "{name}");
        }
    }

    #[test]
    fn saves_parses_and_offers() {
        let c = crate::youzi::store::tests::memory_db();
        assert!(parse("name: x").is_err());
        assert_eq!(parse("---\nname: 雅思\n---\n").unwrap_err(), "缺 description");
        assert!(parse("---\nname: a b\ndescription: d\n---\n").is_err());
        let md = "---\nname: ielts-tutor\ndescription: 练雅思口语时用\n---\n\n一题一题问我，最后打分。";
        let id = save(&c, None, md, &["pomelo_web_search".into(), "pomelo_todo".into()]).unwrap();
        let m = one(&c, id);
        assert_eq!((m.name.as_str(), m.description.as_str(), m.body.as_str()), ("ielts-tutor", "练雅思口语时用", "一题一题问我，最后打分。"));
        assert_eq!(m.tools, vec!["web_tavily", "pomelo_todo"]); // the old search: the engine's
        // one saved before the rename reads as the engine's too
        c.execute("UPDATE my_skills SET tools = '[\"pomelo_web_search\"]' WHERE id = ?1", [id]).unwrap();
        assert_eq!(one(&c, id).tools, vec!["web_tavily"]);
        // names are unique, the built-ins' too; unknown tools are refused
        assert!(save(&c, None, md, &[]).unwrap_err().contains("已经有"));
        assert!(save(&c, None, "---\nname: general-web-search\ndescription: d\n---", &[]).unwrap_err().contains("已经有"));
        assert!(save(&c, Some(id), md, &["pomelo_nope".into()]).is_err());
        let used = in_use(&c);
        let text = instructions(&used);
        assert!(text.contains("- ielts-tutor：练雅思口语时用") && !text.contains("一题一题问我"), "{text}");
        assert!(read(&used, r#"{"name":"/ielts-tutor"}"#).unwrap().contains("一题一题问我"));
        assert!(read(&used, r#"{"name":"nope"}"#).unwrap_err().starts_with("没有"));
        // an import: the same name keeps its id, whatever the order
        let second = save(&c, None, "---\nname: other\ndescription: d\n---", &[]).unwrap();
        replace(&c, &[("---\nname: new\ndescription: d\n---".into(), vec![], true), ("---\nname: other\ndescription: e\n---".into(), vec![], true), (md.into(), vec![], false)]).unwrap();
        let now: Vec<(String, i64)> = list(&c).unwrap().into_iter().map(|m| (m.name, m.id)).collect();
        assert!(now.contains(&("ielts-tutor".into(), id)) && now.contains(&("other".into(), second)) && now.len() == 3, "{now:?}");
        assert!(in_use(&c).iter().all(|m| m.id != id));
        delete(&c, id).unwrap();
        assert_eq!(list(&c).unwrap().len(), 2);
    }
}
