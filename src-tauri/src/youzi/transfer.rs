//! 柚子's part of the Pomelo data file (「设置 → 导出 / 导入」, module `youzi`, from format version 11): templates,
//! memories and, from 12, 定时任务 (from 44 their model is a 模型预设), from 19 the Seeker workspace (seeker.rs; replaced
//! whole; older drafts: `seeker::from_before_english`), from 23 Rater's question bank (rater.rs; replaced whole), and from 45
//! (2.0 P3) the persona as I changed it and the 子对话 templates.
//! Files before 45 had 全局指令, 用途预设 and 项目 instead: the 全局指令 go to the end of the default persona (as migration
//! 48 did), each 用途预设 becomes a template, projects are dropped (memories keep their text).
//! Conversations (also the ones schedules wrote), files and indexes stay out (they live in youzi.db and its backups).
//! Import replaces the persona (a file from 45 without one: the default), the templates, the prompt templates and
//! memories. Schedules (when the file has them) replace too, matched by name; they count from the import on (nothing
//! runs for the past); a profile not set up here (or a model from before 44) → 柚子现在选的.
//! Export → import into an empty youzi.db → export gives the same record (see test).

use super::assistants::{rater, seeker};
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
pub struct MemoryRec {
    pub content: String,
    #[serde(default = "crate::modules::common::yes")]
    pub enabled: bool,
    #[serde(default)]
    pub local_only: bool,
    #[serde(default = "manual")]
    pub source: String,
    pub noted_on: String,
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
        schedule::ScheduleInput { name: self.name.clone(), prompt: self.prompt.clone(), every: self.every.clone(), day: self.day, month: self.month, at: self.at.clone(), model, keep_chat: self.keep_chat }
    }
}

fn manual() -> String {
    "manual".into()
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
    #[serde(default)]
    pub memories: Vec<MemoryRec>,
    /// None: a file from before schedules (format 11) — the ones here stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedules: Option<Vec<ScheduleRec>>,
}

impl YouziRecord {
    pub fn len(&self) -> usize {
        self.side_templates.len() + self.presets.len() + self.templates.len() + self.memories.len() + self.schedules.as_ref().map_or(0, Vec::len) + self.seeker.as_ref().map_or(0, seeker::Workspace::len) + self.rater.as_ref().map_or(0, rater::Bank::len)
    }
}

pub fn export(conn: &Connection) -> Result<YouziRecord, String> {
    let mut mems = memory::list(conn)?;
    mems.reverse(); // oldest first
    Ok(YouziRecord {
        seeker: Some(seeker::Workspace { choices: vec![], ..seeker::read(conn)?.without_warnings() }),
        rater: Some(rater::export(conn)?),
        persona: prompts::changed(conn, prompts::PERSONA_KEY)?,
        side_templates: library::templates(conn)?.into_iter().map(|t| PresetRec { name: t.name, content: t.prompt }).collect(),
        templates: templates::list(conn)?.into_iter().map(|t| TemplateRec { title: t.title, category: t.category, body: t.body, pinned: t.pinned }).collect(),
        memories: mems.into_iter().map(|m| MemoryRec { content: m.content, enabled: m.enabled, local_only: m.local_only, source: m.source, noted_on: m.noted_on }).collect(),
        schedules: Some(
            schedule::list(conn, "2000-01-01 00:00")?
                .into_iter()
                .map(|s| ScheduleRec { name: s.name, prompt: s.prompt, every: s.rule.every, day: s.rule.day, month: s.rule.month, at: s.rule.at, model: s.model, enabled: s.enabled, builtin: s.builtin, keep_chat: s.keep_chat })
                .collect(),
        ),
        ..Default::default()
    })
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
    for m in &r.memories {
        let n = m.content.trim().chars().count();
        if n == 0 || n > memory::MAX_CHARS {
            return Err(format!("柚子：记忆需要 1 至 {} 个字", memory::MAX_CHARS));
        }
    }
    Ok(())
}

/// What an import would replace or update.
pub fn count(conn: &Connection) -> Result<i64, String> {
    let base: i64 = conn.query_row("SELECT (SELECT count(*) FROM side_templates) + (SELECT count(*) FROM templates) + (SELECT count(*) FROM memories) + (SELECT count(*) FROM schedules)", [], |r| r.get(0)).map_err(err)?;
    Ok(base + seeker::read(conn)?.len() as i64 + rater::read(conn)?.len() as i64)
}

pub fn replace(conn: &Connection, r: &YouziRecord) -> Result<usize, String> {
    validate(r)?;
    let tx = Tx::begin(conn)?;
    prompts::set_persona(&tx, persona_of(r).as_deref())?;
    // 子对话 templates (a file before 45: its 用途预设), replaced
    tx.execute("DELETE FROM side_templates", []).map_err(err)?;
    for (i, p) in r.side_templates.iter().chain(&r.presets).enumerate() {
        let name = p.name.split_whitespace().collect::<Vec<_>>().join(" ");
        tx.execute("INSERT INTO side_templates (name, prompt, sort_order) VALUES (?1, ?2, ?3)", params![name, p.content.trim(), i as i64]).map_err(err)?;
    }
    // templates and memories: replaced (pinned ones keep their order)
    tx.execute("DELETE FROM templates", []).map_err(err)?;
    for (i, t) in r.templates.iter().enumerate() {
        let id = templates::create(&tx, &templates::TemplateInput { title: t.title.clone(), category: t.category.clone(), body: t.body.clone() })?;
        if t.pinned {
            tx.execute("UPDATE templates SET pinned_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?1) WHERE id = ?2", params![format!("+{:.3} seconds", i as f64 / 1000.0), id]).map_err(err)?;
        }
    }
    tx.execute("DELETE FROM memories", []).map_err(err)?;
    for m in &r.memories {
        let input = memory::MemoryInput { content: m.content.clone(), project_id: None, shared_project_ids: vec![], enabled: m.enabled, local_only: m.local_only };
        let source = if ["manual", "command", "import"].contains(&m.source.as_str()) { m.source.as_str() } else { "manual" };
        let id = memory::create(&tx, &input, source, None)?;
        tx.execute("UPDATE memories SET noted_on = ?1 WHERE id = ?2", params![m.noted_on, id]).map_err(err)?;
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
        a.execute("INSERT INTO side_templates (name, prompt) VALUES ('老师', '像老师')", []).unwrap();
        let t = templates::create(&a, &templates::TemplateInput { title: "润色".into(), category: "写作".into(), body: "{{原文}}".into() }).unwrap();
        templates::set_pinned(&a, t, true).unwrap();
        templates::create(&a, &templates::TemplateInput { title: "解释".into(), category: "".into(), body: "x".into() }).unwrap();
        memory::create(&a, &memory::MemoryInput { content: "住在新加坡".into(), enabled: true, local_only: true, ..Default::default() }, "manual", None).unwrap();
        memory::create(&a, &memory::MemoryInput { content: "用 APA".into(), enabled: false, ..Default::default() }, "command", Some(1)).unwrap();
        let mine = schedule::ScheduleInput { name: "早报".into(), prompt: "今天要做什么".into(), every: "day".into(), day: None, month: None, at: "08:30".into(), model: Some("profile:terra".into()), keep_chat: false };
        let early = schedule::create(&a, &mine).unwrap();
        schedule::set_enabled(&a, early, false).unwrap();
        let monthly = schedule::list(&a, "2026-10-14 10:00").unwrap()[1].id;
        schedule::delete(&a, monthly).unwrap();
        let rec = export(&a).unwrap();
        assert_eq!(rec.len(), 1 + 2 + 2 + 3);
        assert_eq!(rec.persona.as_deref(), Some("# 柚子\n\n说话短。"));
        assert_eq!(rec.schedules.as_ref().unwrap().iter().map(|s| (s.name.as_str(), s.enabled, s.month)).collect::<Vec<_>>(), [("每周回顾", true, None), ("年度总结", true, Some(12)), ("早报", false, None)]);

        let b = memory_db();
        replace(&b, &serde_json::from_value(serde_json::to_value(&rec).unwrap()).unwrap()).unwrap();
        assert_eq!(export(&b).unwrap(), rec);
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
        assert_eq!(rec.memories[0].content, "用 APA");
        // an export from 45 on writes none of the old keys
        let v = serde_json::to_value(export(&c).unwrap()).unwrap();
        assert!(v.get("globalInstructions").is_none() && v.get("presets").is_none() && v.get("projects").is_none());
    }
}
