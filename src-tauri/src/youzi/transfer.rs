//! 柚子's part of the Pomelo data file (「设置 → 导出 / 导入」, module `youzi`, from format version 11): templates,
//! memories and, from 12, 定时任务 (from 44 their model is a 模型预设), from 19 the Seeker workspace (seeker.rs; replaced
//! whole; older drafts: `seeker::from_before_english`), from 23 Rater's question bank (rater.rs; replaced whole), and from 45
//! the persona as I changed it and the 子对话 templates, and from 46 the 记忆本 (groups in order, their
//! memos with layer and dates; history and uses stay out). Memories in a file before 46 are ignored (the old memories were
//! cleared by 48) and the 记忆本 stays. From 47 a 子对话 template also has its icon and setup (its 知识库 by name:
//! ones not here are skipped; a profile not set up here → 柚子现在选的); an older template gets nothing ticked. Which
//! 子对话 a 定时任务 writes into stays out (子对话 do): a schedule matched by name keeps its own.
//! Files before 45 had 全局指令, 用途预设 and 项目 instead: the 全局指令 go to the end of the default persona (as migration
//! 48 did), each 用途预设 becomes a template, projects are dropped (memories keep their text).
//! From 48 the prompt parts I changed (besides the persona; with the built-in text each replaced, so a newer one
//! shows its dot) and my own skills: both replaced whole when the file has them. A part whose prompt is gone or can't be
//! changed, or that lacks a slot this version needs, is skipped (the built-in one stays); a skill's tools that aren't here are dropped.
//! From 49 a 子对话 template's tools are the 技能 (tools/mod.rs `ticks` reads the older words) and my own skills, by name;
//! a skill of mine has no `auto` (an older file's is ignored: one that was on is in use).
//! Conversations (also the ones schedules wrote), files and indexes stay out (they live in youzi.db and its backups).
//! Import replaces the persona (a file from 45 without one: the default), the templates, the prompt templates and
//! the 记忆本 (from 46). Schedules (when the file has them) replace too, matched by name; they count from the import on (nothing
//! runs for the past); a profile not set up here (or a model from before 44) → 柚子现在选的.
//! Export → import into an empty youzi.db → export gives the same record (see test).

use super::assistants::{rater, seeker};
use super::skills::mine::{id_of, Mine, PREFIX};
use super::store::NOW;
use super::{library, memory, prompts, schedule, templates};
use crate::modules::common::{err, Tx};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

pub const KEY: &str = "youzi";
/// What data files before v38 call it.
pub const OLD_KEY: &str = "picky";
pub const LABEL: &str = "柚子";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// A 子对话 template (from 45), or a 用途预设 (before).
pub struct PresetRec {
    pub name: String,
    #[serde(default)]
    pub content: String,
    /// From 47.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// From 47 (None: nothing ticked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<SetupRec>,
}

/// A template's setup (library.rs `Setup`) with its 知识库 by name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SetupRec {
    pub persona: bool,
    pub memo_read: bool,
    pub memo_write: bool,
    pub tools: Vec<String>,
    pub libraries: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateRec {
    pub title: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoGroupRec {
    pub name: String,
    #[serde(default)]
    pub memos: Vec<MemoRec>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoRec {
    pub content: String,
    /// pinned | archive
    #[serde(default = "pinned")]
    pub layer: String,
    pub created_at: String,
    pub updated_at: String,
}

fn pinned() -> String {
    "pinned".into()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRec {
    pub name: String,
    pub prompt: String,
    pub every: String,
    #[serde(default)]
    pub day: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<i64>,
    pub at: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default = "crate::modules::common::yes")]
    pub enabled: bool,
    #[serde(default)]
    pub builtin: Option<String>,
    /// 年度总结's 留对话, from format 43 (before: off).
    #[serde(default)]
    pub keep_chat: bool,
}

impl ScheduleRec {
    fn input(&self) -> schedule::ScheduleInput {
        // a model from before profiles (format < 44) → 柚子现在选的
        let model = self.model.clone().filter(|m| super::profiles::id_of(m).is_some());
        schedule::ScheduleInput { name: self.name.clone(), prompt: self.prompt.clone(), every: self.every.clone(), day: self.day, month: self.month, at: self.at.clone(), model, keep_chat: self.keep_chat, target: None }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouziRecord {
    /// From format 19; an older file leaves Seeker as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seeker: Option<seeker::Workspace>,
    /// From format 23 (its practice rounds from 24); an older file leaves Rater as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rater: Option<rater::Bank>,
    /// From 45: the persona as I changed it (None: the default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<String>,
    /// From 45.
    #[serde(default)]
    pub side_templates: Vec<PresetRec>,
    /// Before 45 (read only).
    #[serde(default, skip_serializing)]
    pub global_instructions: String,
    #[serde(default, skip_serializing)]
    pub presets: Vec<PresetRec>,
    #[serde(default)]
    pub templates: Vec<TemplateRec>,
    /// Before 46 (ignored).
    #[serde(default, skip_serializing)]
    pub memories: Vec<serde_json::Value>,
    /// From 46: the 记忆本's groups in order (None: an older file — the 记忆本 stays).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memo_book: Option<Vec<MemoGroupRec>>,
    /// None: a file from before schedules (format 11) — the ones here stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedules: Option<Vec<ScheduleRec>>,
    /// From 48: the parts I changed, besides the persona (None: an older file — they stay).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompts: Option<Vec<PromptRec>>,
    /// From 48 (None: an older file — they stay).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub my_skills: Option<Vec<MySkillRec>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRec {
    pub key: String,
    pub content: String,
    /// The built-in text it replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MySkillRec {
    /// The whole SKILL.md.
    pub skill: String,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default = "crate::modules::common::yes")]
    pub enabled: bool,
}

impl YouziRecord {
    pub fn len(&self) -> usize {
        self.side_templates.len() + self.presets.len() + self.templates.len() + self.memo_book.iter().flatten().map(|g| 1 + g.memos.len()).sum::<usize>() + self.schedules.as_ref().map_or(0, Vec::len) + self.seeker.as_ref().map_or(0, seeker::Workspace::len) + self.rater.as_ref().map_or(0, rater::Bank::len) + self.prompts.as_ref().map_or(0, Vec::len) + self.my_skills.as_ref().map_or(0, Vec::len)
    }
}

pub fn export(conn: &Connection) -> Result<YouziRecord, String> {
    let memos = memory::list(conn)?;
    let book = memory::groups(conn)?
        .into_iter()
        .map(|g| MemoGroupRec { memos: memos.iter().filter(|m| m.group_id == g.id).map(|m| MemoRec { content: m.content.clone(), layer: m.layer.clone(), created_at: m.created_at.clone(), updated_at: m.updated_at.clone() }).collect(), name: g.name })
        .collect();
    Ok(YouziRecord {
        seeker: Some(seeker::Workspace { choices: vec![], ..seeker::read(conn)?.without_warnings() }),
        rater: Some(rater::export(conn)?),
        persona: prompts::changed(conn, prompts::PERSONA_KEY)?,
        side_templates: {
            let libraries = super::knowledge::libraries(conn)?;
            let mine = super::skills::mine::list(conn)?;
            library::templates(conn)?
                .into_iter()
                .map(|t| {
                    let s = t.setup;
                    let names = s.libraries.iter().filter_map(|id| libraries.iter().find(|l| l.id == *id)).map(|l| l.name.clone()).collect();
                    PresetRec { name: t.name, content: t.prompt, icon: t.icon, setup: Some(SetupRec { persona: s.persona, memo_read: s.memo_read, memo_write: s.memo_write, tools: named(&s.tools, &mine), libraries: names, profile: s.profile }) }
                })
                .collect()
        },
        templates: templates::list(conn)?.into_iter().map(|t| TemplateRec { title: t.title, category: t.category, body: t.body, pinned: t.pinned }).collect(),
        memo_book: Some(book),
        schedules: Some(
            schedule::list(conn, "2000-01-01 00:00")?
                .into_iter()
                .map(|s| ScheduleRec { name: s.name, prompt: s.prompt, every: s.rule.every, day: s.rule.day, month: s.rule.month, at: s.rule.at, model: s.model, enabled: s.enabled, builtin: s.builtin, keep_chat: s.keep_chat })
                .collect(),
        ),
        prompts: Some({
            let bases = prompts::bases(conn)?;
            let mut list: Vec<PromptRec> = prompts::mine(conn)?.into_iter().filter(|(k, _)| k != prompts::PERSONA_KEY).map(|(key, content)| PromptRec { base: bases.get(&key).cloned(), key, content }).collect();
            list.sort_by(|a, b| a.key.cmp(&b.key));
            list
        }),
        my_skills: Some(super::skills::mine::list(conn)?.into_iter().map(|m| MySkillRec { skill: m.skill, tools: m.tools, enabled: m.enabled }).collect()),
        ..Default::default()
    })
}

/// A setup's ticks with my skills by name (`my:<name>`; the ids are this database's).
fn named(tools: &[String], mine: &[Mine]) -> Vec<String> {
    tools.iter().filter_map(|k| id_of(k).map_or(Some(k.clone()), |id| mine.iter().find(|m| m.id == id).map(|m| format!("{PREFIX}{}", m.name)))).collect()
}

/// `named` back (ones not here are skipped).
fn by_id(tools: &[String], mine: &[Mine]) -> Vec<String> {
    tools.iter().filter_map(|k| k.strip_prefix(PREFIX).map_or(Some(k.clone()), |name| mine.iter().find(|m| m.name == name).map(Mine::key))).collect()
}

/// The persona a file gives: its own (from 45), or the default with a file's 全局指令 after it (before 45).
fn persona_of(r: &YouziRecord) -> Option<String> {
    match (&r.persona, r.global_instructions.trim()) {
        (Some(p), _) => Some(p.clone()),
        (None, "") => None,
        (None, old) => Some(format!("{}\n\n## 以前的全局指令\n\n{old}", prompts::PERSONA)),
    }
}

/// Checked before anything is written.
pub fn validate(r: &YouziRecord) -> Result<(), String> {
    for draft in r.seeker.iter().flat_map(|s| [&s.cn.draft, &s.en.draft]).flatten() {
        seeker::validate(draft)?;
    }
    if r.side_templates.iter().chain(&r.presets).any(|p| p.name.trim().is_empty()) {
        return Err("柚子：有子对话模板没有名称".into());
    }
    if persona_of(r).is_some_and(|p| p.trim().is_empty()) {
        return Err("柚子：人格是空的".into());
    }
    let mut seen = std::collections::HashSet::new();
    for s in r.schedules.iter().flatten() {
        schedule::check_input(&s.input()).map_err(|e| format!("柚子：定时任务「{}」：{e}", s.name.trim()))?;
        if !seen.insert(s.name.trim()) {
            return Err(format!("柚子：有两个定时任务都叫「{}」", s.name.trim()));
        }
    }
    let mut skills = std::collections::HashSet::new();
    for m in r.my_skills.iter().flatten() {
        let (name, _, _) = super::skills::mine::parse(&m.skill).map_err(|e| format!("柚子：我的技能：{e}"))?;
        if !skills.insert(name.clone()) {
            return Err(format!("柚子：有两个技能都叫「{name}」"));
        }
    }
    if r.memo_book.as_ref().is_some_and(Vec::is_empty) {
        return Err("柚子：记忆本至少要有一个组".into());
    }
    let mut names = std::collections::HashSet::new();
    for g in r.memo_book.iter().flatten() {
        if g.name.trim().is_empty() || !names.insert(g.name.trim()) {
            return Err("柚子：记忆本的组名是空的或重复".into());
        }
        for m in &g.memos {
            let n = m.content.trim().chars().count();
            if n == 0 || n > memory::MAX_CHARS || !matches!(m.layer.as_str(), "pinned" | "archive") {
                return Err(format!("柚子：记忆需要 1 至 {} 个字", memory::MAX_CHARS));
            }
        }
    }
    Ok(())
}

/// What an import would replace or update.
pub fn count(conn: &Connection) -> Result<i64, String> {
    let base: i64 = conn.query_row("SELECT (SELECT count(*) FROM side_templates) + (SELECT count(*) FROM templates) + (SELECT count(*) FROM memos) + (SELECT count(*) FROM schedules) + (SELECT count(*) FROM my_skills)", [], |r| r.get(0)).map_err(err)?;
    let edited = prompts::mine(conn)?.keys().filter(|k| *k != prompts::PERSONA_KEY).count() as i64;
    Ok(base + edited + seeker::read(conn)?.len() as i64 + rater::read(conn)?.len() as i64)
}

pub fn replace(conn: &Connection, r: &YouziRecord) -> Result<usize, String> {
    validate(r)?;
    let tx = Tx::begin(conn)?;
    prompts::set_persona(&tx, persona_of(r).as_deref())?;
    if let Some(list) = &r.my_skills {
        super::skills::mine::replace(&tx, &list.iter().map(|m| (m.skill.clone(), m.tools.clone(), m.enabled)).collect::<Vec<_>>())?;
    }
    let mine = super::skills::mine::list(&tx)?;
    // 子对话 templates (a file before 45: its 用途预设), replaced; after my skills, which they tick
    tx.execute("DELETE FROM side_templates", []).map_err(err)?;
    let libraries = super::knowledge::libraries(&tx)?;
    for (i, p) in r.side_templates.iter().chain(&r.presets).enumerate() {
        let name = p.name.split_whitespace().collect::<Vec<_>>().join(" ");
        let rec = p.setup.clone().unwrap_or_default();
        let profile = match rec.profile.as_deref().and_then(super::profiles::id_of) {
            Some(id) if super::profiles::get(&tx, id)?.is_some() => rec.profile.clone(),
            _ => None,
        };
        let ids = rec.libraries.iter().filter_map(|n| libraries.iter().find(|l| &l.name == n && !l.inbox)).map(|l| l.id).collect();
        let s = library::Setup { persona: rec.persona, memo_read: rec.memo_read, memo_write: rec.memo_write, tools: by_id(&rec.tools, &mine), libraries: ids, profile }.cleaned();
        tx.execute(
            "INSERT INTO side_templates (name, prompt, sort_order, icon, persona, memo_read, memo_write, tool_groups, libraries, profile) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![name, p.content.trim(), i as i64, library::icon_of(p.icon.as_deref()), s.persona, s.memo_read, s.memo_write, serde_json::to_string(&s.tools).map_err(err)?, serde_json::to_string(&s.libraries).map_err(err)?, s.profile],
        )
        .map_err(err)?;
    }
    // templates and memories: replaced (pinned ones keep their order)
    tx.execute("DELETE FROM templates", []).map_err(err)?;
    for (i, t) in r.templates.iter().enumerate() {
        let id = templates::create(&tx, &templates::TemplateInput { title: t.title.clone(), category: t.category.clone(), body: t.body.clone() })?;
        if t.pinned {
            tx.execute("UPDATE templates SET pinned_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?1) WHERE id = ?2", params![format!("+{:.3} seconds", i as f64 / 1000.0), id]).map_err(err)?;
        }
    }
    if let Some(book) = &r.memo_book {
        memory::replace_book(&tx, &book.iter().map(|g| (g.name.trim().to_string(), g.memos.iter().map(|m| (m.content.trim().to_string(), m.layer.clone(), m.created_at.clone(), m.updated_at.clone())).collect())).collect::<Vec<_>>())?;
    }
    if let Some(list) = &r.schedules {
        import_schedules(&tx, list)?;
    }
    if let Some(workspace) = &r.seeker {
        seeker::replace(&tx, workspace)?;
    }
    if let Some(bank) = &r.rater {
        rater::replace(&tx, bank)?;
    }
    if let Some(list) = &r.prompts {
        tx.execute("DELETE FROM prompt_overrides WHERE key != ?1", [prompts::PERSONA_KEY]).map_err(err)?;
        for p in list.iter().filter(|p| p.key != prompts::PERSONA_KEY) {
            // gone, locked or missing a slot now: the built-in part stays
            if prompts::save(&tx, &p.key, Some(&p.content)).is_ok() {
                if let Some(base) = &p.base {
                    tx.execute("UPDATE prompt_overrides SET base = ?2 WHERE key = ?1", [&p.key, base]).map_err(err)?;
                }
            }
        }
    }
    tx.commit()?;
    Ok(r.len())
}

/// By name: kept ones updated (their conversations stay linked), the rest deleted, new ones added.
fn import_schedules(conn: &Connection, list: &[ScheduleRec]) -> Result<(), String> {
    let names: Vec<String> = list.iter().map(|s| s.name.trim().to_string()).collect();
    let mut st = conn.prepare("SELECT id, name FROM schedules").map_err(err)?;
    let have: Vec<(i64, String)> = st.query_map([], |x| Ok((x.get(0)?, x.get(1)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    for (id, name) in &have {
        if !names.contains(name) {
            schedule::delete(conn, *id)?;
        }
    }
    for (i, s) in list.iter().enumerate() {
        let mut input = s.input();
        let known = match input.model.as_deref().map(super::profiles::id_of) {
            Some(Some(id)) => super::profiles::get(conn, id)?.is_some(),
            _ => false,
        };
        if !known {
            input.model = None;
        }
        let id = match have.iter().find(|h| h.1 == s.name.trim()) {
            Some((id, _)) => {
                // where it writes stays (子对话 aren't in the file)
                input.target = conn.query_row("SELECT target FROM schedules WHERE id = ?1", [id], |x| x.get(0)).map_err(err)?;
                schedule::update(conn, *id, &input)?;
                *id
            }
            None => schedule::create(conn, &input)?,
        };
        conn.execute(
            &format!("UPDATE schedules SET enabled = ?1, builtin = ?2, sort_order = ?3, since = {NOW} WHERE id = ?4"),
            params![s.enabled, s.builtin, i as i64, id],
        )
        .map_err(err)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;

    #[test]
    fn export_import_roundtrip() {
        let a = memory_db();
        prompts::set_persona(&a, Some("# 柚子\n\n说话短。")).unwrap();
        a.execute("INSERT INTO side_templates (name, prompt, icon, persona, memo_read, tool_groups) VALUES ('老师', '像老师', 'i:mic', 1, 1, '[\"data\",\"web\"]')", []).unwrap();
        let t = templates::create(&a, &templates::TemplateInput { title: "润色".into(), category: "写作".into(), body: "{{原文}}".into() }).unwrap();
        templates::set_pinned(&a, t, true).unwrap();
        templates::create(&a, &templates::TemplateInput { title: "解释".into(), category: "".into(), body: "x".into() }).unwrap();
        let gs = memory::groups(&a).unwrap();
        memory::add(&a, gs[0].id, "住在新加坡", "pinned", memory::By::me()).unwrap();
        let apa = memory::add(&a, gs[2].id, "论文引用用 APA 格式", "pinned", memory::By::me()).unwrap();
        memory::set_layer(&a, apa, "archive", memory::By::me()).unwrap();
        let extra = memory::group_add(&a, "雅思").unwrap();
        memory::group_order(&a, &std::iter::once(extra).chain(gs.iter().map(|g| g.id)).collect::<Vec<_>>()).unwrap();
        let mine = schedule::ScheduleInput { name: "早报".into(), prompt: "今天要做什么".into(), every: "day".into(), day: None, month: None, at: "08:30".into(), model: Some("profile:terra".into()), keep_chat: false, target: None };
        let early = schedule::create(&a, &mine).unwrap();
        schedule::set_enabled(&a, early, false).unwrap();
        let monthly = schedule::list(&a, "2026-10-14 10:00").unwrap()[1].id;
        schedule::delete(&a, monthly).unwrap();
        prompts::save(&a, super::super::brief::PROMPT, Some("只说三件事。")).unwrap();
        let skill = super::super::skills::mine::save(&a, None, "---\nname: ielts\ndescription: 练口语时用\n---\n\n一题一题问。", &["pomelo_web_search".into()]).unwrap();
        a.execute("UPDATE side_templates SET tool_groups = ?1", [format!("[\"data\",\"web\",\"my:{skill}\",\"my:99\"]")]).unwrap();
        let rec = export(&a).unwrap();
        assert_eq!(rec.len(), 1 + 2 + (7 + 2) + 3 + 1 + 1);
        assert_eq!(rec.prompts.as_ref().unwrap()[0].content, "只说三件事。");
        assert_eq!(rec.my_skills.as_ref().unwrap()[0].tools, ["web_tavily"]); // ticked as the old search
        assert_eq!(rec.memo_book.as_ref().unwrap()[0].name, "雅思");
        assert_eq!(rec.persona.as_deref(), Some("# 柚子\n\n说话短。"));
        let t = &rec.side_templates[0];
        assert_eq!((t.icon.as_deref(), t.setup.as_ref().map(|s| (s.persona, s.memo_read, s.tools.clone()))), (Some("i:mic"), Some((true, true, ["records", "ask", "works", "career", "online", "my:ielts"].map(String::from).to_vec()))));
        assert_eq!(rec.schedules.as_ref().unwrap().iter().map(|s| (s.name.as_str(), s.enabled, s.month)).collect::<Vec<_>>(), [("每周回顾", true, None), ("年度总结", true, Some(12)), ("早报", false, None)]);

        let b = memory_db();
        replace(&b, &serde_json::from_value(serde_json::to_value(&rec).unwrap()).unwrap()).unwrap();
        assert_eq!(export(&b).unwrap(), rec);
        // a part for a prompt that's gone (or locked) is skipped; two skills of one name are refused
        let mut odd = rec.clone();
        odd.prompts.as_mut().unwrap().push(PromptRec { key: "gone.prompt".into(), content: "x".into(), base: None });
        replace(&b, &odd).unwrap();
        assert_eq!(export(&b).unwrap(), rec);
        let mut twin = rec.clone();
        let first = twin.my_skills.as_ref().unwrap()[0].clone();
        twin.my_skills.as_mut().unwrap().push(first);
        assert!(validate(&twin).is_err());
        // a file from before schedules leaves them; a model from before profiles (or one not set up here) → 柚子现在选的
        let old = YouziRecord { schedules: None, ..rec.clone() };
        replace(&b, &old).unwrap();
        assert_eq!(export(&b).unwrap(), rec);
        let mut cloud = rec.clone();
        cloud.schedules.as_mut().unwrap()[1].model = Some("cloud:gone".into());
        replace(&b, &cloud).unwrap();
        assert_eq!(export(&b).unwrap().schedules.unwrap()[1].model, None);
        let mut twice = rec.clone();
        twice.schedules.as_mut().unwrap()[1].name = "每周回顾".into();
        assert!(validate(&twice).is_err());
    }

    /// A skill I changed before 2.2.6 (a whole SKILL.md): exported as its body, and the same again after an import; an old
    /// file's, with its head, reads the same.
    #[test]
    fn a_skill_changed_with_its_head_goes_round() {
        let (a, b, old) = (memory_db(), memory_db(), memory_db());
        let md = |body: &str| format!("---\nname: general-web-search\ndescription: 上网时用\n---\n\n{body}");
        a.execute("INSERT INTO prompt_overrides (key, content, base) VALUES ('skill.web', ?1, ?2)", [md("- 只搜英文网站"), md("- 旧的做法")]).unwrap();
        let rec = export(&a).unwrap();
        let p = &rec.prompts.as_ref().unwrap()[0];
        assert_eq!((p.key.as_str(), p.content.as_str(), p.base.as_deref()), ("skill.web", "- 只搜英文网站", Some("- 旧的做法")));
        replace(&b, &rec).unwrap();
        assert_eq!(serde_json::to_value(export(&b).unwrap()).unwrap(), serde_json::to_value(&rec).unwrap());
        let mut file = export(&a).unwrap();
        file.prompts = Some(vec![PromptRec { key: "skill.web".into(), content: md("- 只搜英文网站"), base: Some(md("- 旧的做法")) }]);
        replace(&old, &file).unwrap();
        assert_eq!(serde_json::to_value(export(&old).unwrap()).unwrap(), serde_json::to_value(&rec).unwrap());
    }

    #[test]
    fn a_file_from_before_45_gives_the_persona_and_templates() {
        let c = memory_db();
        let old: YouziRecord = serde_json::from_value(serde_json::json!({
            "globalInstructions": "用中文",
            "projects": [{"name": "论文", "instructions": "x"}],
            "presets": [{"name": "老师", "content": "像老师"}, {"name": "考官", "content": "像考官"}],
            "memories": [{"content": "用 APA", "project": "论文", "sharedProjects": [], "notedOn": "2026-10-01"}]
        }))
        .unwrap();
        replace(&c, &old).unwrap();
        let rec = export(&c).unwrap();
        assert_eq!(rec.persona.unwrap(), format!("{}\n\n## 以前的全局指令\n\n用中文", prompts::PERSONA));
        assert_eq!(rec.side_templates.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["老师", "考官"]);
        assert_eq!(rec.side_templates[0].setup.as_ref().map(|s| s.persona), Some(false)); // nothing ticked
        // its memories are ignored, the 记忆本 stays
        assert!(rec.memo_book.unwrap().iter().all(|g| g.memos.is_empty()));
        // an export from 45 on writes none of the old keys
        let v = serde_json::to_value(export(&c).unwrap()).unwrap();
        assert!(v.get("globalInstructions").is_none() && v.get("presets").is_none() && v.get("projects").is_none());
    }
}
