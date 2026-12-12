//! 插件库: the library page (rules: skills/mod.rs).

use super::*;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub account: &'static str,
    pub label: &'static str,
    pub required: bool,
    pub saved: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub key: String,
    pub name: String,
    pub command: String,
    pub flow: &'static [Flow],
    pub features: &'static [&'static str],
    pub enabled: bool,
    pub auto: bool,
    pub ready: bool,
    pub keys: Vec<KeyInfo>,
    /// Books / films send the contact to Wikidata / Open Library (one setting for both).
    pub uses_contact: bool,
    pub contact: Option<String>,
    /// PDF 工具箱: why it has nothing to read with (`engine` missing, too old, stuck), in a few words; Excel 工具箱 and
    /// Word 工具箱: that too, or that they only read (an `engine` before 1.2.0).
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
    SKILLS
        .iter()
        .map(|s| {
            let sw = switch(conn, s.key);
            SkillInfo {
                key: s.key.into(),
                name: s.name.into(),
                command: format!("/{}", s.name),
                flow: s.flow,
                features: s.features,
                enabled: sw.enabled,
                auto: sw.auto,
                ready: ready(p, s),
                keys: s.keys.iter().map(|k| KeyInfo { account: k.account, label: k.label, required: k.required, saved: p.keys.has(k.account) }).collect(),
                uses_contact: s.key == BOOKS || s.key == FILMS,
                contact: contact(conn),
                problem: match s.key {
                    PDF => enginekit::pdf_problem(),
                    EXCEL => enginekit::write_problem("excel"),
                    WORD => enginekit::write_problem("word"),
                    _ => None,
                },
                mine: None,
            }
        })
        .chain(mine::list(conn).unwrap_or_default().into_iter().map(|m| SkillInfo {
            key: m.key(),
            command: format!("/{}", m.name),
            flow: &[],
            features: &[],
            enabled: m.enabled,
            auto: m.auto,
            ready: true,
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
pub fn youzi_skill_set(state: State<AppState>, key: String, enabled: Option<bool>, auto: Option<bool>) -> Result<Vec<SkillInfo>, String> {
    match mine::id_of(&key) {
        // mine: one ⌘Z step (the built-ins' switches are settings)
        Some(id) => state.with_youzi_undo("切换技能", |c| mine::set(c, id, enabled, auto))?,
        None => state.youzi.with_db(|c| set_switch(c, &key, enabled, auto))?,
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
