//! 手册 → 技能: the chapter's list (rules: skills/mod.rs).

use super::*;
use crate::youzi::tools::GROUPS;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub account: &'static str,
    pub label: &'static str,
    pub required: bool,
    pub saved: bool,
}

/// A SKILL.md of a 技能 (the 手册 prompt `skill.<key>`) and its flow.
#[derive(Debug, Clone, Serialize)]
pub struct Part {
    pub key: &'static str,
    pub name: &'static str,
    pub flow: &'static [Flow],
}

/// One 技能 (tools/mod.rs `Group`), or one of mine.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    /// `Group::key`, or `my:<id>`.
    pub key: String,
    /// `Group::label` (the 手册's tools name theirs so), or my skill's name.
    pub name: String,
    /// 插件 (mine are too), else 内置.
    pub plugin: bool,
    /// A 子对话 can tick it.
    pub side: bool,
    pub enabled: bool,
    pub ready: bool,
    pub parts: Vec<Part>,
    pub keys: Vec<KeyInfo>,
    /// 书影检索 sends the contact to Wikidata / Open Library.
    pub uses_contact: bool,
    pub contact: Option<String>,
    /// Why the engine gives it nothing to read with (missing, too old, stuck), or that it only reads, in a few words.
    pub problem: Option<String>,
    /// One of mine.
    pub mine: Option<MineInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MineInfo {
    pub id: i64,
    pub skill: String,
    pub tools: Vec<String>,
}

pub(super) fn infos(conn: &Connection, p: Env) -> Vec<SkillInfo> {
    GROUPS
        .into_iter()
        .map(|g| SkillInfo {
            key: g.key().into(),
            name: g.label().into(),
            plugin: g.plugin(),
            side: crate::youzi::tools::SIDE_GROUPS.contains(&g),
            enabled: on(conn, g),
            ready: group_ready(p, g),
            parts: of_group(g).map(|s| Part { key: s.key, name: s.name, flow: s.flow }).collect(),
            keys: of_group(g).flat_map(|s| s.keys).map(|k| KeyInfo { account: k.account, label: k.label, required: k.required, saved: p.keys.has(k.account) }).collect(),
            uses_contact: g == Group::Works,
            contact: contact(conn),
            problem: match g {
                Group::Pdf => enginekit::pdf_problem(),
                Group::Office => enginekit::write_problem("word").or_else(|| enginekit::write_problem("excel")),
                _ => None,
            },
            mine: None,
        })
        .chain(mine::list(conn).unwrap_or_default().into_iter().map(|m| SkillInfo {
            key: m.key(),
            plugin: true,
            side: true,
            enabled: m.enabled,
            ready: true,
            parts: vec![],
            keys: vec![],
            uses_contact: false,
            contact: None,
            problem: None,
            mine: Some(MineInfo { id: m.id, skill: m.skill, tools: m.tools }),
            name: m.name,
        }))
        .collect()
}

pub(super) fn key_spec(account: &str) -> Result<&'static KeySpec, String> {
    SKILLS.iter().flat_map(|s| s.keys.iter()).find(|k| k.account == account).ok_or_else(|| "没有这个 Key".to_string())
}

/// Also where the engine's list is read (again, when the last try failed) for the page: off the main thread, since
/// it starts `engine`.
#[tauri::command]
pub async fn youzi_skills(app: AppHandle) -> Result<Vec<SkillInfo>, String> {
    let _ = tauri::async_runtime::spawn_blocking(enginekit::catalog).await;
    let state = app.state::<AppState>();
    state.youzi.with_db(|c| Ok(infos(c, state.youzi.env())))
}

#[tauri::command]
pub fn youzi_skill_set(state: State<AppState>, key: String, enabled: bool) -> Result<Vec<SkillInfo>, String> {
    match mine::id_of(&key) {
        // mine: one ⌘Z step (the built-ins' switches are settings)
        Some(id) => state.with_youzi_undo("切换技能", |c| mine::set(c, id, enabled))?,
        None => state.youzi.with_db(|c| set_on(c, &key, enabled))?,
    }
    state.youzi.with_db(|c| Ok(infos(c, state.youzi.env())))
}

/// Saves a skill of mine (None: a new one); its key.
#[tauri::command]
pub fn youzi_my_skill_save(state: State<AppState>, id: Option<i64>, skill: String, tools: Vec<String>) -> Result<String, String> {
    let label = if id.is_some() { "改技能" } else { "新建技能" };
    state.with_youzi_undo(label, |c| mine::save(c, id, &skill, &tools)).map(|id| format!("{}{id}", mine::PREFIX))
}

#[tauri::command]
pub fn youzi_my_skill_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_youzi_undo("删除技能", |c| mine::delete(c, id))
}

#[tauri::command]
pub fn youzi_skill_key_save(state: State<AppState>, account: String, key: String) -> Result<Vec<SkillInfo>, String> {
    let spec = key_spec(&account)?;
    state.youzi.keys.save(spec.account, &key)?;
    state.youzi.with_db(|c| Ok(infos(c, state.youzi.env())))
}

#[tauri::command]
pub fn youzi_skill_contact_set(state: State<AppState>, contact: String) -> Result<Vec<SkillInfo>, String> {
    state.youzi.with_db(|c| {
        set_contact(c, &contact)?;
        Ok(infos(c, state.youzi.env()))
    })
}

#[tauri::command]
pub fn youzi_skill_key_remove(state: State<AppState>, account: String) -> Result<Vec<SkillInfo>, String> {
    let spec = key_spec(&account)?;
    state.youzi.keys.remove(spec.account)?;
    state.youzi.with_db(|c| Ok(infos(c, state.youzi.env())))
}
