//! 子对话 (2.0 P3; requirements「柚子（AI）· 子对话」): conversations for a special purpose, `sessions.kind = 'side'`.
//! - Each has a name (`title`, 40 chars), an icon (`i:<key>`, None = the default), its own prompt (`instructions`, the
//!   only thing it is told: no persona, memories or tools until P6) and 私密 (`private`: 年度总结 and 柚子's search
//!   leave it out). Versions switch as before (chat.rs).
//! - The list is in my order (`sort_order`, a new one first; drag to change). Opening the 柚子 page always lands on the
//!   main conversation (talk.rs).
//! - A new one starts blank or from a template (`side_templates`: name and prompt; the old 用途预设 became these).
//! - Unlisted (`unlisted!`): every kind but main and side stays out of ⌘K, 对话搜索 and the sticker book's count.
//! - Everything here is undoable (`with_youzi_undo`); none of it touches `updated_at` (= last activity).

use super::chat::NEW_TITLE;
use crate::modules::common::{err, Tx};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashSet;
use tauri::State;

const NAME_MAX: usize = 40;
const PROMPT_MAX: usize = 20_000;

/// Sessions kept out of the lists and searches (see the top), as SQL: `id NOT IN unlisted!()`.
macro_rules! unlisted {
    () => {
        "(SELECT id FROM sessions WHERE kind NOT IN ('main', 'side'))"
    };
}
pub(crate) use unlisted;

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
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub prompt: String,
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

fn icon_of(icon: Option<&str>) -> Option<String> {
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
            "SELECT id, title, icon, instructions, private, updated_at, EXISTS (SELECT 1 FROM messages m WHERE m.session_id = s.id)
               FROM sessions s WHERE kind = 'side' ORDER BY coalesce(sort_order, -1e9), updated_at DESC, id DESC",
        )
        .map_err(err)?;
    let rows = st
        .query_map([], |r| Ok(SideRow { id: r.get(0)?, title: r.get(1)?, icon: r.get(2)?, prompt: r.get(3)?, private: r.get(4)?, updated_at: r.get(5)?, used: r.get(6)? }))
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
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

/// 私密: 年度总结 and 柚子's search leave it out.
pub fn set_private(conn: &Connection, id: i64, private: bool) -> Result<(), String> {
    side(conn, id)?;
    conn.execute("UPDATE sessions SET private = ?1 WHERE id = ?2", params![private, id]).map(|_| ()).map_err(err)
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
    let mut st = conn.prepare("SELECT id, name, prompt FROM side_templates ORDER BY sort_order, id").map_err(err)?;
    let rows = st.query_map([], |r| Ok(Template { id: r.get(0)?, name: r.get(1)?, prompt: r.get(2)? })).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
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

/// A new 子对话 (blank, or a template's name and prompt filled in by the page).
#[tauri::command]
pub fn youzi_side_create(state: State<AppState>, name: String, prompt: String, icon: Option<String>) -> Result<i64, String> {
    let id = state.with_youzi_undo("新建子对话", |c| create(c, &name, &prompt, icon.as_deref()))?;
    state.youzi.changed();
    Ok(id)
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
pub fn youzi_side_private(state: State<AppState>, id: i64, private: bool) -> Result<(), String> {
    state.with_youzi_undo(if private { "设为私密" } else { "取消私密" }, |c| set_private(c, id, private))?;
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
