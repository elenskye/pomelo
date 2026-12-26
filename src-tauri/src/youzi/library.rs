//! 子对话 (requirements「柚子（AI）· 子对话」): conversations for a special purpose, `sessions.kind = 'side'`.
//! - Each has a name (`title`, 40 chars), an icon (`i:<key>`, None = the default), its own prompt (`instructions`) and
//!   私密 (`private`: 年度总结 and 柚子's search leave it out, its attachments stay out of the Inbox). Versions switch as
//!   before (chat.rs).
//! - Its setup (`Setup`): 柚子的人格 (the persona before its prompt), 读记忆 (the pinned memos, and archive ones
//!   for each question), 写记忆 (the memory tools), the 技能 it ticked (tools::SIDE_GROUPS, my own; 查知识库 needs none),
//!   its 知识库 (libraries chosen: each question searches them, `sessions.knowledge` on while there are some; the Inbox
//!   always) and its 模型预设 (None = 柚子现在选的; the page header picks it while it is open). A new one has none of it.
//! - The list is in my order (`sort_order`, a new one first; drag to change). Opening the 柚子 page always lands on the
//!   main conversation (talk.rs). A 定时任务 may write into one (schedule.rs): unseen until it is opened.
//! - A new one starts blank or from a template (`side_templates`: name, prompt, icon and setup; the 手册's 子对话模板,
//!   mine to make, change, reorder and delete; the old 用途预设 became these), or from the main conversation's card
//!   (act/side.rs).
//! - Unlisted (`unlisted!`): every kind but main and side stays out of ⌘K and the sticker book's count.
//! - Everything here is undoable (`with_youzi_undo`); none of it touches `updated_at` (= last activity).

use super::chat::NEW_TITLE;
use super::knowledge;
use super::skills::mine;
use super::tools::{self, Group, Ticked, SIDE_GROUPS};
use crate::modules::common::{err, Tx};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tauri::{AppHandle, Manager, State};

const NAME_MAX: usize = 40;
const PROMPT_MAX: usize = 20_000;

/// Sessions kept out of the lists and searches (see the top), as SQL: `id NOT IN unlisted!()`.
macro_rules! unlisted {
    () => {
        "(SELECT id FROM sessions WHERE kind NOT IN ('main', 'side'))"
    };
}
pub(crate) use unlisted;

/// What a 子对话 (or a template) is set up with besides its name, icon and prompt (see the head).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Setup {
    pub persona: bool,
    pub memo_read: bool,
    pub memo_write: bool,
    /// 技能 ticked: `Group::key` in SIDE_GROUPS order, then my own (`my:<id>`).
    pub tools: Vec<String>,
    /// 知识库 chosen (kb_libraries ids; the Inbox is searched anyway).
    pub libraries: Vec<i64>,
    /// 模型预设 (profile:<id>); None = 柚子现在选的.
    pub profile: Option<String>,
}

impl Setup {
    /// What it ticked.
    pub fn ticked(&self) -> Ticked {
        Ticked { groups: self.tools.iter().filter_map(|k| Group::of_key(k)).collect(), mine: self.tools.iter().filter_map(|k| mine::id_of(k)).collect() }
    }

    /// Only what can be ticked, once each, in order; libraries once each; a profile that looks like one.
    pub(crate) fn cleaned(&self) -> Setup {
        let tools = tools::ticks(&self.tools);
        let mut libraries = vec![];
        for l in &self.libraries {
            if !libraries.contains(l) {
                libraries.push(*l);
            }
        }
        let profile = self.profile.as_deref().map(str::trim).filter(|p| p.starts_with("profile:") && p.len() <= 80).map(str::to_string);
        Setup { tools, libraries, profile, ..self.clone() }
    }

    /// A 小窗 saved as a 子对话 keeps doing what it did: the persona, the pinned memos, every 技能.
    pub fn of_temp(conn: &Connection) -> Setup {
        let tools = SIDE_GROUPS.iter().map(|g| g.key().to_string()).chain(mine::in_use(conn).iter().map(mine::Mine::key)).collect();
        Setup { persona: true, memo_read: true, tools, ..Default::default() }
    }
}

/// What `tool_groups` holds, as today's 技能.
fn ticks_of(json: &str) -> Vec<String> {
    tools::ticks(&serde_json::from_str::<Vec<String>>(json).unwrap_or_default())
}

fn groups_json(tools: &[String]) -> String {
    serde_json::to_string(tools).unwrap_or_else(|_| "[]".into())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SideRow {
    pub id: i64,
    pub title: String,
    pub icon: Option<String>,
    pub prompt: String,
    pub private: bool,
    pub updated_at: String,
    /// Has it been talked in.
    pub used: bool,
    pub setup: Setup,
    /// Messages a 定时任务 wrote here that I haven't seen.
    pub unseen: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub prompt: String,
    pub icon: Option<String>,
    pub setup: Setup,
}

/// A template as the 手册 saves it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TemplateInput {
    pub name: String,
    pub prompt: String,
    pub icon: Option<String>,
    pub setup: Setup,
}

fn name_of(name: &str) -> String {
    let t = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        NEW_TITLE.into()
    } else {
        t.chars().take(NAME_MAX).collect()
    }
}

fn prompt_of(prompt: &str) -> Result<String, String> {
    let p = prompt.trim();
    if p.chars().count() > PROMPT_MAX {
        return Err(format!("提示词最多 {PROMPT_MAX} 字"));
    }
    Ok(p.to_string())
}

pub(crate) fn icon_of(icon: Option<&str>) -> Option<String> {
    icon.map(str::trim).filter(|i| i.starts_with("i:") && i.len() <= 64).map(str::to_string)
}

/// A side conversation that is there.
fn side(conn: &Connection, id: i64) -> Result<(), String> {
    match conn.query_row("SELECT kind FROM sessions WHERE id = ?1", [id], |r| r.get::<_, String>(0)).optional().map_err(err)? {
        Some(k) if k == super::talk::SIDE => Ok(()),
        Some(_) => Err("这不是子对话".into()),
        None => Err("找不到这个对话，可能已经被删除了".into()),
    }
}

pub fn list(conn: &Connection) -> Result<Vec<SideRow>, String> {
    let mut st = conn
        .prepare(
            "SELECT id, title, icon, instructions, private, updated_at, EXISTS (SELECT 1 FROM messages m WHERE m.session_id = s.id),
                    persona, memo_read, memo_write, tool_groups, profile, (SELECT count(*) FROM messages m WHERE m.session_id = s.id AND m.unseen)
               FROM sessions s WHERE kind = 'side' ORDER BY coalesce(sort_order, -1e9), updated_at DESC, id DESC",
        )
        .map_err(err)?;
    let rows = st
        .query_map([], |r| {
            let setup = Setup { persona: r.get(7)?, memo_read: r.get(8)?, memo_write: r.get(9)?, tools: ticks_of(&r.get::<_, String>(10)?), libraries: vec![], profile: r.get(11)? };
            Ok(SideRow { id: r.get(0)?, title: r.get(1)?, icon: r.get(2)?, prompt: r.get(3)?, private: r.get(4)?, updated_at: r.get(5)?, used: r.get(6)?, setup, unseen: r.get(12)? })
        })
        .map_err(err)?;
    let mut out: Vec<SideRow> = rows.collect::<Result<_, _>>().map_err(err)?;
    for row in &mut out {
        row.setup.libraries = knowledge::chosen(conn, row.id)?;
    }
    Ok(out)
}

/// A session's setup (any kind: the main conversation's is all default and never read).
pub fn setup(conn: &Connection, session: i64) -> Result<Setup, String> {
    let mut s = conn
        .query_row("SELECT persona, memo_read, memo_write, tool_groups, profile FROM sessions WHERE id = ?1", [session], |r| {
            Ok(Setup { persona: r.get(0)?, memo_read: r.get(1)?, memo_write: r.get(2)?, tools: ticks_of(&r.get::<_, String>(3)?), libraries: vec![], profile: r.get(4)? })
        })
        .optional()
        .map_err(err)?
        .ok_or("找不到这个对话，可能已经被删除了")?;
    s.libraries = knowledge::chosen(conn, session)?;
    Ok(s)
}

/// A 子对话's setup (only what changed is written; its 知识库 switch is on while it has libraries).
pub fn set_setup(conn: &Connection, id: i64, setup: &Setup) -> Result<(), String> {
    side(conn, id)?;
    let s = setup.cleaned();
    let tx = Tx::begin(conn)?;
    tx.execute(
        "UPDATE sessions SET persona = ?1, memo_read = ?2, memo_write = ?3, tool_groups = ?4, profile = ?5
          WHERE id = ?6 AND NOT (persona = ?1 AND memo_read = ?2 AND memo_write = ?3 AND tool_groups = ?4 AND profile IS ?5)",
        params![s.persona, s.memo_read, s.memo_write, groups_json(&s.tools), s.profile, id],
    )
    .map_err(err)?;
    let known: HashSet<i64> = knowledge::libraries(&tx)?.into_iter().map(|l| l.id).collect();
    let libraries: Vec<i64> = s.libraries.into_iter().filter(|l| known.contains(l)).collect();
    knowledge::set_chosen(&tx, id, &libraries)?;
    knowledge::set_knowledge(&tx, id, !libraries.is_empty())?;
    tx.commit()
}

/// Just its 模型预设 (the page header).
pub fn set_profile(conn: &Connection, id: i64, profile: Option<&str>) -> Result<(), String> {
    let mut s = setup(conn, id)?;
    s.profile = profile.map(str::to_string);
    set_setup(conn, id, &s)
}

/// A new 子对话, first in the list. Its id.
pub fn create(conn: &Connection, name: &str, prompt: &str, icon: Option<&str>) -> Result<i64, String> {
    conn.execute(
        "INSERT INTO sessions (title, title_source, kind, instructions, icon, sort_order) VALUES (?1, 'user', 'side', ?2, ?3, (SELECT coalesce(min(sort_order), 0) - 1 FROM sessions WHERE kind = 'side'))",
        params![name_of(name), prompt_of(prompt)?, icon_of(icon)],
    )
    .map_err(err)?;
    Ok(conn.last_insert_rowid())
}

/// A new 子对话 with its setup. Its id.
pub fn create_with(conn: &Connection, name: &str, prompt: &str, icon: Option<&str>, setup: &Setup) -> Result<i64, String> {
    let tx = Tx::begin(conn)?;
    let id = create(&tx, name, prompt, icon)?;
    set_setup(&tx, id, setup)?;
    tx.commit()?;
    Ok(id)
}

/// Opened: what a 定时任务 wrote here counts as seen.
pub fn seen(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("UPDATE messages SET unseen = 0 WHERE unseen AND session_id = ?1", [id]).map(|_| ()).map_err(err)
}

pub fn rename(conn: &Connection, id: i64, name: &str) -> Result<(), String> {
    side(conn, id)?;
    conn.execute("UPDATE sessions SET title = ?1, title_source = 'user' WHERE id = ?2", params![name_of(name), id]).map(|_| ()).map_err(err)
}

pub fn set_prompt(conn: &Connection, id: i64, prompt: &str) -> Result<(), String> {
    side(conn, id)?;
    conn.execute("UPDATE sessions SET instructions = ?1 WHERE id = ?2", params![prompt_of(prompt)?, id]).map(|_| ()).map_err(err)
}

pub fn set_icon(conn: &Connection, id: i64, icon: Option<&str>) -> Result<(), String> {
    side(conn, id)?;
    conn.execute("UPDATE sessions SET icon = ?1 WHERE id = ?2", params![icon_of(icon), id]).map(|_| ()).map_err(err)
}

/// 私密: 年度总结 and 柚子's search leave it out; made 私密, the Inbox copies only it brought go too (one step).
pub fn set_private(conn: &Connection, id: i64, private: bool) -> Result<(), String> {
    side(conn, id)?;
    let tx = Tx::begin(conn)?;
    tx.execute("UPDATE sessions SET private = ?1 WHERE id = ?2", params![private, id]).map_err(err)?;
    if private {
        knowledge::drop_private_copies(&tx, id)?;
    }
    tx.commit()
}

pub fn private_ids(conn: &Connection) -> Result<HashSet<i64>, String> {
    let mut st = conn.prepare("SELECT id FROM sessions WHERE private").map_err(err)?;
    let rows = st.query_map([], |r| r.get(0)).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// The list in this order (ones left out keep their place after).
pub fn reorder(conn: &Connection, ids: &[i64]) -> Result<(), String> {
    let tx = Tx::begin(conn)?;
    for (i, id) in ids.iter().enumerate() {
        side(&tx, *id)?;
        tx.execute("UPDATE sessions SET sort_order = ?1 WHERE id = ?2 AND sort_order IS NOT ?1", params![i as i64, id]).map_err(err)?;
    }
    tx.commit()
}

/// Deletes sessions (the main conversation never).
pub fn delete(conn: &Connection, ids: &[i64]) -> Result<(), String> {
    let tx = Tx::begin(conn)?;
    for id in ids {
        if tx.query_row("SELECT kind FROM sessions WHERE id = ?1", [id], |r| r.get::<_, String>(0)).optional().map_err(err)?.as_deref() == Some(super::talk::MAIN) {
            return Err("主对话不能删".into());
        }
        tx.execute("DELETE FROM sessions WHERE id = ?1", [id]).map_err(err)?;
    }
    tx.commit()
}

pub fn templates(conn: &Connection) -> Result<Vec<Template>, String> {
    let known: HashSet<i64> = knowledge::libraries(conn)?.into_iter().map(|l| l.id).collect();
    let mut st = conn.prepare("SELECT id, name, prompt, icon, persona, memo_read, memo_write, tool_groups, libraries, profile FROM side_templates ORDER BY sort_order, id").map_err(err)?;
    let rows = st
        .query_map([], |r| {
            let libraries: Vec<i64> = serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default();
            let setup = Setup {
                persona: r.get(4)?,
                memo_read: r.get(5)?,
                memo_write: r.get(6)?,
                tools: ticks_of(&r.get::<_, String>(7)?),
                libraries: libraries.into_iter().filter(|l| known.contains(l)).collect(),
                profile: r.get(9)?,
            };
            Ok(Template { id: r.get(0)?, name: r.get(1)?, prompt: r.get(2)?, icon: r.get(3)?, setup })
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

fn template_name(name: &str) -> Result<String, String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() {
        return Err("模板要有名字".into());
    }
    Ok(n.chars().take(NAME_MAX).collect())
}

/// A new template (last) or a changed one (only when something changed). Its id.
pub fn save_template(conn: &Connection, id: Option<i64>, t: &TemplateInput) -> Result<i64, String> {
    let name = template_name(&t.name)?;
    let prompt = prompt_of(&t.prompt)?;
    let s = t.setup.cleaned();
    let (tools, libraries) = (groups_json(&s.tools), serde_json::to_string(&s.libraries).map_err(err)?);
    let icon = icon_of(t.icon.as_deref());
    match id {
        None => {
            conn.execute(
                "INSERT INTO side_templates (name, prompt, icon, persona, memo_read, memo_write, tool_groups, libraries, profile, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, (SELECT coalesce(max(sort_order), -1) + 1 FROM side_templates))",
                params![name, prompt, icon, s.persona, s.memo_read, s.memo_write, tools, libraries, s.profile],
            )
            .map_err(err)?;
            Ok(conn.last_insert_rowid())
        }
        Some(id) => {
            let there: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM side_templates WHERE id = ?1)", [id], |r| r.get(0)).map_err(err)?;
            if !there {
                return Err("找不到这个模板，可能已经被删除了".into());
            }
            conn.execute(
                "UPDATE side_templates SET name = ?1, prompt = ?2, icon = ?3, persona = ?4, memo_read = ?5, memo_write = ?6, tool_groups = ?7, libraries = ?8, profile = ?9
                  WHERE id = ?10 AND NOT (name = ?1 AND prompt = ?2 AND icon IS ?3 AND persona = ?4 AND memo_read = ?5 AND memo_write = ?6 AND tool_groups = ?7 AND libraries = ?8 AND profile IS ?9)",
                params![name, prompt, icon, s.persona, s.memo_read, s.memo_write, tools, libraries, s.profile, id],
            )
            .map_err(err)?;
            Ok(id)
        }
    }
}

pub fn delete_template(conn: &Connection, id: i64) -> Result<(), String> {
    if conn.execute("DELETE FROM side_templates WHERE id = ?1", [id]).map_err(err)? == 0 {
        return Err("找不到这个模板，可能已经被删除了".into());
    }
    Ok(())
}

/// Templates in this order.
pub fn reorder_templates(conn: &Connection, ids: &[i64]) -> Result<(), String> {
    let tx = Tx::begin(conn)?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute("UPDATE side_templates SET sort_order = ?1 WHERE id = ?2 AND sort_order <> ?1", params![i as i64, id]).map_err(err)?;
    }
    tx.commit()
}

/// The template called `name` (exactly, else ignoring spaces and case).
pub fn template_named(conn: &Connection, name: &str) -> Result<Option<Template>, String> {
    let all = templates(conn)?;
    let norm = |s: &str| crate::modules::common::norm(s);
    Ok(all.iter().find(|t| t.name == name.trim()).or_else(|| all.iter().find(|t| norm(&t.name) == norm(name))).cloned())
}

// ---------- commands ----------

#[tauri::command]
pub fn youzi_sides(state: State<AppState>) -> Result<Vec<SideRow>, String> {
    state.youzi.with_db(|c| list(c))
}

#[tauri::command]
pub fn youzi_side_templates(state: State<AppState>) -> Result<Vec<Template>, String> {
    state.youzi.with_db(|c| templates(c))
}

/// A new 子对话 (blank, or a template's name, prompt, icon and setup filled in by the page).
#[tauri::command]
pub fn youzi_side_create(state: State<AppState>, name: String, prompt: String, icon: Option<String>, setup: Option<Setup>) -> Result<i64, String> {
    let id = state.with_youzi_undo("新建子对话", |c| create_with(c, &name, &prompt, icon.as_deref(), &setup.unwrap_or_default()))?;
    state.youzi.changed();
    Ok(id)
}

#[tauri::command]
pub fn youzi_side_setup(state: State<AppState>, id: i64, setup: Setup) -> Result<(), String> {
    state.with_youzi_undo("改子对话的配置", |c| set_setup(c, id, &setup))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_side_profile(state: State<AppState>, id: i64, profile: Option<String>) -> Result<(), String> {
    state.with_youzi_undo("换预设", |c| set_profile(c, id, profile.as_deref()))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_side_seen(state: State<AppState>, id: i64) -> Result<(), String> {
    state.youzi.with_db(|c| seen(c, id))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_side_template_save(state: State<AppState>, id: Option<i64>, template: TemplateInput) -> Result<i64, String> {
    let id = state.with_youzi_undo(if id.is_some() { "改子对话模板" } else { "新建子对话模板" }, |c| save_template(c, id, &template))?;
    state.youzi.changed();
    Ok(id)
}

#[tauri::command]
pub fn youzi_side_template_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_youzi_undo("删除子对话模板", |c| delete_template(c, id))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_side_templates_reorder(state: State<AppState>, ids: Vec<i64>) -> Result<(), String> {
    state.with_youzi_undo("调整模板顺序", |c| reorder_templates(c, &ids))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_side_rename(state: State<AppState>, id: i64, name: String) -> Result<(), String> {
    state.with_youzi_undo("重命名", |c| rename(c, id, &name))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_side_prompt(state: State<AppState>, id: i64, prompt: String) -> Result<(), String> {
    state.with_youzi_undo("改提示词", |c| set_prompt(c, id, &prompt))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_side_icon(state: State<AppState>, id: i64, icon: Option<String>) -> Result<(), String> {
    state.with_youzi_undo("换图标", |c| set_icon(c, id, icon.as_deref()))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_side_private(app: AppHandle, id: i64, private: bool) -> Result<(), String> {
    let state = app.state::<AppState>();
    state.with_youzi_undo(if private { "设为私密" } else { "取消私密" }, |c| set_private(c, id, private))?;
    knowledge::tidy(&app);
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_side_reorder(state: State<AppState>, ids: Vec<i64>) -> Result<(), String> {
    state.with_youzi_undo("调整顺序", |c| reorder(c, &ids))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_side_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    if state.youzi.runs.busy_in(id) {
        return Err("还在回复，等它写完或先停止。".into());
    }
    state.with_youzi_undo("删除子对话", |c| {
        side(c, id)?;
        delete(c, &[id])
    })?;
    state.youzi.changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;
    use crate::youzi::talk;

    /// a new one has nothing; what it is told and gets follows its setup.
    #[test]
    fn a_side_gets_what_it_is_set_up_with() {
        use crate::youzi::{context, memory};
        let c = memory_db();
        let g = memory::groups(&c).unwrap()[0].id;
        memory::add(&c, g, "我在准备雅思", "pinned", memory::By::me()).unwrap();
        let id = create_with(&c, "考官", "你是雅思考官", None, &Setup::default()).unwrap();
        let req = |c: &Connection| context::request(c, id, &[], "你好").unwrap();
        assert_eq!(talk::system(&c, id).unwrap(), "你是雅思考官");
        assert!(req(&c).memory.is_empty());
        assert_eq!(crate::youzi::chat::session_tools(&c, id).unwrap(), (Some(Ticked::default()), None));
        // 柚子的人格, 读记忆, 写记忆, two old ticks (today's 技能; one that can't be ticked is dropped)
        let on = Setup { persona: true, memo_read: true, memo_write: true, tools: vec!["web".into(), "side".into(), "data".into()], libraries: vec![], profile: Some("profile:flash-max".into()) };
        set_setup(&c, id, &on).unwrap();
        let got = setup(&c, id).unwrap();
        assert_eq!((got.tools.clone(), got.profile.as_deref()), (["records", "ask", "works", "career", "online"].map(String::from).to_vec(), Some("profile:flash-max")));
        let sys = talk::system(&c, id).unwrap();
        let persona = crate::youzi::prompts::persona(&c).unwrap();
        assert!(sys.starts_with(crate::youzi::prompts::FLOOR) && sys.contains(&persona) && sys.contains(memory::RULES) && sys.ends_with("你是雅思考官"), "{sys}");
        assert!(req(&c).memory.contains("我在准备雅思"));
        let (ticked, memo) = crate::youzi::chat::session_tools(&c, id).unwrap();
        assert_eq!((ticked, memo.is_some()), (Some(vec![Group::Data, Group::Ask, Group::Works, Group::Career, Group::Web].into()), true));
        // its 知识库: chosen libraries turn the switch on
        let lib = knowledge::create_library(&c, "雅思").unwrap();
        set_setup(&c, id, &Setup { libraries: vec![lib, lib, 999], ..on.clone() }).unwrap();
        assert_eq!(setup(&c, id).unwrap().libraries, [lib]);
        assert!(knowledge::scope(&c, Some(id), None, false).unwrap().is_some_and(|s| s.libraries == ["雅思"]));
        set_setup(&c, id, &Setup { memo_read: false, ..Setup::default() }).unwrap();
        assert!(req(&c).memory.is_empty() && knowledge::scope(&c, Some(id), None, false).unwrap().is_none());
        // the main conversation can't be set up
        assert!(set_setup(&c, talk::main_id(&c).unwrap(), &on).is_err());
        // templates carry the same
        let t = save_template(&c, None, &TemplateInput { name: "陪练".into(), prompt: "p".into(), icon: Some("i:mic".into()), setup: Setup { libraries: vec![lib], ..on.clone() } }).unwrap();
        knowledge::delete_library(&c, lib).unwrap();
        let back = &templates(&c).unwrap()[0];
        assert_eq!((back.id, back.icon.as_deref(), back.setup.persona, back.setup.libraries.len()), (t, Some("i:mic"), true, 0)); // a library gone is skipped
        assert_eq!(template_named(&c, " 陪练").unwrap().map(|t| t.id), Some(t));
    }

    /// attachments go into the Inbox (not a 私密 one's), and every conversation's 查知识库 can search it.
    #[test]
    fn attachments_go_into_the_inbox_unless_private() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("inbox");
        let file = |name: &str| crate::youzi::files::tests::add(&c, &dir, name, b"# x\ny");
        let (open, private) = (create(&c, "甲", "", None).unwrap(), create(&c, "乙", "", None).unwrap());
        set_private(&c, private, true).unwrap();
        let (a, b) = (file("a.md"), file("b.md"));
        assert_eq!(knowledge::inbox_attach(&c, open, &[a]).unwrap().len(), 1);
        assert!(knowledge::inbox_attach(&c, private, &[b]).unwrap().is_empty());
        assert_eq!(knowledge::inbox_attach(&c, open, &[a]).unwrap().len(), 1); // once
        let inbox = knowledge::inbox(&c).unwrap();
        let there = knowledge::sources(&c, Some(inbox)).unwrap();
        assert_eq!(there.iter().map(|s| (s.kind.as_str(), s.name.as_str())).collect::<Vec<_>>(), [("file", "a.md")]);
        // a third 子对话 with nothing chosen: 查知识库 searches the Inbox; its switch stays off
        let other = create(&c, "丙", "", None).unwrap();
        assert_eq!(knowledge::tool_scope(&c, other, false).unwrap().map(|s| s.libraries), Some(vec!["Inbox".to_string()]));
        assert!(knowledge::scope(&c, Some(other), None, false).unwrap().is_none());
        // the Inbox is never renamed or deleted; a copy can be renamed; taking it out leaves the file
        assert!(knowledge::rename_library(&c, inbox, "收件箱").is_err() && knowledge::delete_library(&c, inbox).is_err());
        knowledge::rename_source(&c, there[0].id, "笔记").unwrap();
        assert_eq!(knowledge::source(&c, there[0].id).unwrap().name, "笔记");
        knowledge::remove_source(&c, there[0].id).unwrap();
        assert!(crate::youzi::files::usable(&c, a).is_ok());
    }

    /// A 子对话 made 私密 afterwards: the Inbox copies only it brought go, in the same undo step; a file also attached in
    /// another conversation, or put in the Inbox by hand before, stays.
    #[test]
    fn a_side_made_private_takes_its_inbox_copies_back() {
        let dir = crate::db::tests::temp_dir("private-inbox");
        let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
        let names = |st: &crate::AppState| -> Vec<String> { st.youzi.with_db(|c| knowledge::sources(c, Some(knowledge::inbox(c)?))).unwrap().into_iter().map(|s| s.name).collect() };
        let side = st
            .youzi
            .with_db(|c| {
                let file = |name: &str| crate::youzi::files::tests::add(c, &dir, name, name.as_bytes());
                let (own, shared, by_hand) = (file("own.md"), file("shared.md"), file("hand.md"));
                // by hand into the Inbox first; then sent with a question in the 子对话 (and one also in the main conversation)
                let hand = knowledge::add_file(c, by_hand, false)?;
                c.execute("UPDATE kb_sources SET created_at = '2026-01-01T00:00:00.000Z' WHERE id = ?1", [hand]).map_err(err)?;
                let side = create(c, "日记", "", None)?;
                let main = talk::main_id(c)?;
                for (session, artifacts) in [(side, vec![own, shared, by_hand]), (main, vec![shared])] {
                    c.execute("INSERT INTO messages (session_id, role, content, state) VALUES (?1, 'user', 'q', 'complete')", [session]).map_err(err)?;
                    let m = c.last_insert_rowid();
                    for (i, a) in artifacts.iter().enumerate() {
                        c.execute("INSERT INTO message_attachments (message_id, artifact_id, position) VALUES (?1, ?2, ?3)", params![m, a, i as i64]).map_err(err)?;
                    }
                    knowledge::inbox_attach(c, session, &artifacts)?;
                }
                Ok(side)
            })
            .unwrap();
        let mut all = names(&st);
        all.sort();
        assert_eq!(all, ["hand.md", "own.md", "shared.md"]);
        st.with_youzi_undo("设为私密", |c| set_private(c, side, true)).unwrap();
        let mut left = names(&st);
        left.sort();
        assert_eq!(left, ["hand.md", "shared.md"]);
        assert_eq!(crate::undo::step_back(&st, false).unwrap().label.as_deref(), Some("设为私密"));
        assert_eq!(names(&st).len(), 3);
        assert!(!st.youzi.with_db(|c| private_ids(c)).unwrap().contains(&side));
    }

    /// Two 子对话 that sent the same file, made 私密 one after the other: it stays for the one still open, then goes; one put
    /// there by hand stays.
    #[test]
    fn a_file_two_sides_sent_goes_when_both_are_private() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("private-both");
        let file = |name: &str| crate::youzi::files::tests::add(&c, &dir, name, name.as_bytes());
        let (shared, by_hand) = (file("a.md"), file("b.md"));
        let names = || -> Vec<String> { knowledge::sources(&c, None).unwrap().into_iter().map(|s| s.name).collect() };
        let send = |session: i64, artifacts: &[i64], at: &str| {
            c.execute("INSERT INTO messages (session_id, role, content, state, created_at) VALUES (?1, 'user', 'q', 'complete', ?2)", params![session, at]).unwrap();
            let m = c.last_insert_rowid();
            for (i, a) in artifacts.iter().enumerate() {
                c.execute("INSERT INTO message_attachments (message_id, artifact_id, position) VALUES (?1, ?2, ?3)", params![m, a, i as i64]).unwrap();
            }
            for s in knowledge::inbox_attach(&c, session, artifacts).unwrap() {
                c.execute("UPDATE kb_sources SET created_at = ?1 WHERE id = ?2 AND created_at > '2026-06'", params![at, s]).unwrap();
            }
        };
        let (one, two, later) = (create(&c, "甲", "", None).unwrap(), create(&c, "乙", "", None).unwrap(), create(&c, "丙", "", None).unwrap());
        // sent while 私密 (not brought in); then added by hand
        set_private(&c, one, true).unwrap();
        send(one, &[by_hand], "2026-01-01T00:00:00.000Z");
        let hand = knowledge::add_file(&c, by_hand, false).unwrap();
        c.execute("UPDATE kb_sources SET created_at = '2026-01-02T00:00:00.000Z' WHERE id = ?1", [hand]).unwrap();
        set_private(&c, one, false).unwrap();
        send(one, &[shared], "2026-01-03T00:00:00.000Z");
        send(two, &[shared, by_hand], "2026-01-04T00:00:00.000Z");
        send(later, &[shared], "2026-01-05T00:00:00.000Z");
        assert_eq!(names(), ["b.md", "a.md"]);
        for (side, left) in [(one, vec!["b.md", "a.md"]), (two, vec!["b.md", "a.md"]), (later, vec!["b.md"])] {
            set_private(&c, side, true).unwrap();
            assert_eq!(names(), left);
        }
    }

    #[test]
    fn sides_are_made_ordered_and_deleted_but_never_the_main_one() {
        let c = memory_db();
        let a = create(&c, "  雅思 考官 ", "你是雅思考官", Some("i:mic")).unwrap();
        let b = create(&c, "", "", Some("bad")).unwrap();
        let rows = list(&c).unwrap();
        assert_eq!(rows.iter().map(|r| (r.id, r.title.as_str(), r.icon.as_deref())).collect::<Vec<_>>(), [(b, NEW_TITLE, None), (a, "雅思 考官", Some("i:mic"))]);
        reorder(&c, &[a, b]).unwrap();
        assert_eq!(list(&c).unwrap().iter().map(|r| r.id).collect::<Vec<_>>(), [a, b]);
        rename(&c, a, "考官").unwrap();
        set_private(&c, a, true).unwrap();
        assert!(private_ids(&c).unwrap().contains(&a));
        let main = talk::main_id(&c).unwrap();
        assert!(rename(&c, main, "x").is_err());
        assert_eq!(delete(&c, &[main]).unwrap_err(), "主对话不能删");
        delete(&c, &[b]).unwrap();
        assert_eq!(list(&c).unwrap().len(), 1);
        // what a 子对话 is told: its own prompt only
        assert_eq!(talk::system(&c, a).unwrap(), "你是雅思考官");
        assert!(talk::system(&c, main).unwrap().contains("你是柚子"));
    }
}
