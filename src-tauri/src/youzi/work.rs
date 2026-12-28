//! Work, inside conversations (the user's choice: no page of its own).
//! - 保存为 Word: any finished reply can be saved as a .docx (word.rs, engine-word off the main thread) — its Markdown as Word headings,
//!   lists and tables, and the sources it cites listed under 「出处」 at the end. Into a folder the user
//!   picks (remembered: preference `work.folder`, default ~/Documents), named after the reply's first
//!   heading (else the conversation) and the date; an existing file is never overwritten (「 (2)」…).
//! - 改文件 (the engine's write tools, drafts.rs): a card (`file_edits`, one file per reply, the file's sha256 when first
//!   changed) of steps (`file_edit_steps`) whose items have `step` set (the item in `payload`), for a workbook
//!   (`excel`), a document (`word`), a PDF (`pdf`), a text file (`text`) or a new one (`new-…`, a picture or a
//!   recording too). (站主 2026-12-10,
//!   fileundo.rs) A file that isn't held (`fileundo::Gate`) is written by 柚子 at the reply's end (`direct`; drafts.rs
//!   `land`), with 撤销 on the card; a held one waits with its ticks for 写入文件 (drafts.rs).
//! - A card from before (items without `step`): Pomelo's own 文本工具箱 (`pomelo_text`, kinds `markdown` / `text`, a
//!   row per paragraph) and Word 工具箱, both gone. It still shows, and 撤销 of a written one works as before; one still
//!   waiting can't be written any more (`OLD`: its items say what it was, the model can do it again).
//! - Older questions picked their file (message_edit_files); a new version of one still has it.
//! - Writing a file isn't in ⌘Z (it is outside Pomelo's data): 撤销 on the card puts it back (fileundo.rs); writing,
//!   cancelling and 撤销 aren't in ⌘Z either (like sending).

use super::store::{pref_get, pref_set, NOW};
use super::fileundo::{Gate, Place};
use super::{cite, word};
use crate::modules::common::err;
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};

/// A card from before the engine's (one without steps).
const OLD: &str = "这张是旧的卡片，写不了了：让柚子重新改一次";
const FOLDER: &str = "work.folder";

// ---------- the file to change ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub path: String,
    pub name: String,
}

// ---------- youzi.db ----------

pub fn record_target(conn: &Connection, message_id: i64, t: &Target) -> Result<(), String> {
    conn.execute("INSERT OR REPLACE INTO message_edit_files (message_id, path, name) VALUES (?1, ?2, ?3)", params![message_id, t.path, t.name]).map(|_| ()).map_err(err)
}

pub fn target_of(conn: &Connection, message_id: i64) -> Result<Option<Target>, String> {
    conn.query_row("SELECT path, name FROM message_edit_files WHERE message_id = ?1", [message_id], |r| Ok(Target { path: r.get(0)?, name: r.get(1)? })).optional().map_err(err)
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditItem {
    pub position: i64,
    /// 1-based (an engine card: its step; an older Excel card: a key for its place).
    pub paragraph: i64,
    /// Where it is when not a paragraph (an engine card: the engine's `text`, e.g. 表「预算」B2：3000 → 3200).
    pub label: Option<String>,
    pub before: String,
    pub after: String,
    pub checked: bool,
    /// An engine card's (drafts.rs): the step it came from (1-based), the request's entry it belongs to (`op` +
    /// `index`: the unit ticked together), whether it only follows that entry (can't be ticked alone), what and where
    /// (`kind`: cell, rows, sheet…; `sheet`; `at`, before the change), `ok` | `warning`, the engine's notes, and whether
    /// it can't be unticked (an earlier step's, a new workbook's excel_create).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<i64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub follow: bool,
    /// The entries this item can't be told apart from (the engine's `shared`: `op`, `index`), its own included.
    #[serde(skip)]
    pub shared: Vec<(String, i64)>,
    /// Set when entries share items: the tick they all go under (`drafts::link_units`), in place of `op` + `index`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// A new workbook's sheet (excel_create): its first rows as a Markdown table (drafts.rs `sheet_preview`); a new
    /// document (word_create): its Markdown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// Word's word on a paragraph (「样式 正文 → 标题 2」「格式变了，字一样」): not a warning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A reply's proposed changes to a file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEdit {
    pub run_id: i64,
    pub path: String,
    pub name: String,
    /// word | ppt | excel | pdf | text | new-ppt | new-word | new-excel | new-pdf | new-image | new-audio (markdown, and text / word /
    /// new-word without steps: Pomelo's own toolboxes from before)
    pub kind: String,
    pub total: i64,
    /// pending | written | cancelled | undone
    pub state: String,
    pub error: Option<String>,
    pub items: Vec<EditItem>,
    /// 柚子 writes it without a click: at the reply's end; false: a card that waits for 写入文件.
    pub direct: bool,
    /// Why it waits (fileundo.rs): open | protected | dev | big.
    pub held: Option<String>,
    /// Written by Pomelo within `fileundo::KEEP_DAYS`, its copy kept: 撤销 shows.
    pub undoable: bool,
}

/// A card's kind: changes to a document, a workbook, a PDF, a text file (a new one: `new-` and the kind).
pub const PPT: &str = "ppt";
pub const NEW_PPT: &str = "new-ppt";
pub const WORD: &str = "word";
pub const NEW_WORD: &str = "new-word";
pub const EXCEL: &str = "excel";
pub const NEW_EXCEL: &str = "new-excel";
pub const PDF: &str = "pdf";
pub const TEXT: &str = "text";
/// Only ever new.
pub const IMAGE: &str = "image";
pub const AUDIO: &str = "audio";

pub fn is_new(kind: &str) -> bool {
    kind.starts_with("new-")
}

/// file_edits.direct and .held for a gate.
pub fn gate_columns(gate: Gate) -> (bool, Option<&'static str>) {
    match gate {
        Gate::Direct => (true, None),
        Gate::Held(why) => (false, Some(why)),
    }
}

/// Saving a new file whose card isn't the engine's (drafts.rs writes those): one from before, refused.
pub fn create_old(conn: &Connection, run_id: i64) -> Result<FileEdit, String> {
    let e = edit_of(conn, run_id)?.filter(|e| is_new(&e.kind)).ok_or("找不到这份文档")?;
    if e.state != "pending" {
        return Err("这份文档已经处理过了".into());
    }
    Err(OLD.into())
}

/// A new file saved for the card (`kept`: its items written; `after`: its sha256, for 撤销).
fn saved_at(conn: &Connection, run_id: i64, path: &str, kept: &[i64], after: &str) -> Result<FileEdit, String> {
    let file = Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().to_string());
    conn.execute(&format!("UPDATE file_edits SET path = ?2, name = ?3, state = 'written', error = NULL, held = NULL, decided_at = {NOW}, after_sha256 = ?4 WHERE run_id = ?1"), params![run_id, path, file, after]).map_err(err)?;
    if !kept.is_empty() {
        mark(conn, run_id, kept)?;
    }
    edit_of(conn, run_id)?.ok_or_else(|| "找不到这份文档".into())
}

/// A new workbook / document saved by `create_new` (`path`; `after`: its sha256): the card says where.
pub fn saved_new(conn: &Connection, run_id: i64, path: &str, kept: &[i64], after: &str) -> Result<FileEdit, String> {
    saved_at(conn, run_id, path, kept, after)
}

fn mark(conn: &Connection, run_id: i64, kept: &[i64]) -> Result<(), String> {
    conn.execute("UPDATE file_edit_items SET checked = 0 WHERE run_id = ?1", [run_id]).map_err(err)?;
    for p in kept {
        conn.execute("UPDATE file_edit_items SET checked = 1 WHERE run_id = ?1 AND position = ?2", [run_id, *p]).map_err(err)?;
    }
    Ok(())
}

/// The file card of reply `message_id`, if it has one.
pub fn of_message(conn: &Connection, message_id: i64) -> Result<Option<FileEdit>, String> {
    let run: Option<i64> = conn.query_row("SELECT run_id FROM messages WHERE id = ?1", [message_id], |r| r.get(0)).optional().map_err(err)?.flatten();
    match run {
        Some(run) => edit_of(conn, run),
        None => Ok(None),
    }
}

/// What a reply's file card came to, for the model's later turns (the clicks 撤销 / 取消 and a write that waited or failed
/// aren't in the reply's text; only a reply with a card gets a line).
pub fn in_history(edit: Option<&FileEdit>) -> String {
    let Some(e) = edit else { return String::new() };
    let new = is_new(&e.kind);
    let how = match e.state.as_str() {
        "written" => (if new { "已存好" } else { "已写入" }).to_string(),
        "undone" => (if new { "Elen 点了撤销，已移进废纸篓" } else { "Elen 点了撤销，文件已还原" }).to_string(),
        "cancelled" => "Elen 点了取消，没写".to_string(),
        _ => match (&e.error, e.held.as_deref()) {
            (Some(x), _) => format!("没写成：{}", x.trim().chars().take(80).collect::<String>()),
            (None, Some(super::fileundo::OPEN)) => "等 Elen 确认（文件开着）".to_string(),
            (None, Some(super::fileundo::PROTECTED)) => "等 Elen 确认（受保护的地方）".to_string(),
            (None, Some(super::fileundo::DEV)) => "等 Elen 确认（开发版）".to_string(),
            (None, Some(super::fileundo::BIG)) => "等 Elen 确认（文件太大）".to_string(),
            (None, Some(super::fileundo::CONFIRM)) => "等 Elen 确认（这种改动每次都先问）".to_string(),
            _ => "等 Elen 确认".to_string(),
        },
    };
    format!("\n\n〔{}「{}」：{how}〕", if new { "新建" } else { "改" }, e.name)
}

pub fn edit_of(conn: &Connection, run_id: i64) -> Result<Option<FileEdit>, String> {
    let Some(mut e) = conn
        .query_row(
            &format!("SELECT path, name, kind, total, state, error, direct, held, state = 'written' AND after_sha256 IS NOT NULL AND (snapshot IS NOT NULL OR kind LIKE 'new-%') AND decided_at >= {} FROM file_edits WHERE run_id = ?1", super::fileundo::since()),
            [run_id],
            |r| Ok(FileEdit { run_id, path: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, total: r.get(3)?, state: r.get(4)?, error: r.get(5)?, items: vec![], direct: r.get(6)?, held: r.get(7)?, undoable: r.get::<_, Option<bool>>(8)?.unwrap_or(false) }),
        )
        .optional()
        .map_err(err)?
    else {
        return Ok(None);
    };
    let mut st = conn.prepare("SELECT position, paragraph, label, before, after, checked, step, payload FROM file_edit_items WHERE run_id = ?1 ORDER BY paragraph, position").map_err(err)?;
    let rows = st
        .query_map([run_id], |r| {
            let item = EditItem { position: r.get(0)?, paragraph: r.get(1)?, label: r.get(2)?, before: r.get(3)?, after: r.get(4)?, checked: r.get(5)?, step: r.get(6)?, ..Default::default() };
            Ok((item, r.get::<_, Option<String>>(7)?))
        })
        .map_err(err)?;
    let rows: Vec<(EditItem, Option<String>)> = rows.collect::<Result<_, _>>().map_err(err)?;
    let last = rows.iter().filter_map(|(i, _)| i.step).max().unwrap_or(0);
    // each step's request: whether an item's entry can be taken out of it (drafts.rs `removable`)
    let mut st = conn.prepare("SELECT step, tool, args FROM file_edit_steps WHERE run_id = ?1").map_err(err)?;
    let steps: Vec<(i64, String, serde_json::Value)> = st.query_map([run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))).map_err(err)?.filter_map(Result::ok).map(|(k, t, a)| (k, t, serde_json::from_str(&a).unwrap_or_default())).collect();
    let new = is_new(&e.kind);
    e.items = rows.into_iter().map(|(mut i, payload)| {
        if let (Some(step), Some(v)) = (i.step, payload.and_then(|p| serde_json::from_str::<serde_json::Value>(&p).ok())) {
            let s = |k: &str| v[k].as_str().map(String::from);
            i.op = s("op");
            i.index = v["index"].as_i64();
            i.follow = v["follow"].as_bool().unwrap_or(false);
            // Word's: an object; Excel 图表's: [action, index]
            i.shared = v["shared"].as_array().into_iter().flatten().filter_map(|u| Some((u["op"].as_str().or(u[0].as_str())?.to_string(), u["index"].as_i64().or(u[1].as_i64())?))).collect();
            i.kind = s("kind");
            i.sheet = s("sheet");
            i.at = s("at");
            i.status = s("status");
            i.notes = match &v["notes"] {
                serde_json::Value::Array(a) => a.iter().filter_map(|n| n.as_str().map(String::from)).collect(),
                serde_json::Value::String(n) if !n.is_empty() => vec![n.clone()],
                _ => vec![],
            };
            let removable = steps.iter().find(|s| s.0 == step).is_some_and(|(_, tool, args)| i.op.as_deref().is_some_and(|op| super::drafts::removable(tool, args, op, i.index.unwrap_or(0))));
            i.locked = step < last || (new && step == 1) || !removable;
            i.preview = s("preview");
            i.note = s("note").filter(|n| !n.is_empty());
        }
        i
    }).collect();
    super::drafts::link_units(&mut e.items);
    super::drafts::as_written(&mut e);
    Ok(Some(e))
}

/// 写入文件 of a card that isn't the engine's (drafts.rs writes those): one from before, refused (its items stay on it).
pub fn write(conn: &Connection, run_id: i64) -> Result<FileEdit, String> {
    let e = edit_of(conn, run_id)?.filter(|e| !is_new(&e.kind)).ok_or("找不到这些改动")?;
    if e.state != "pending" {
        return Err("这些改动已经处理过了".into());
    }
    Err(OLD.into())
}

/// The file's new bytes, atomically: a new file in the same folder, then renamed over it, with the old one's
/// permissions. `name`: as the card says it.
pub fn replace_file(path: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    // the card names a 知识库 file 「文件夹/路径」: the temporary file goes by the real name
    let file = path.file_name().map_or_else(|| "file".into(), |n| n.to_string_lossy().to_string());
    let tmp = path.with_file_name(format!(".{file}.pomelo-{}", std::process::id()));
    let done = (|| -> std::io::Result<()> {
        std::fs::write(&tmp, bytes)?;
        if let Ok(m) = std::fs::metadata(path) {
            std::fs::set_permissions(&tmp, m.permissions())?;
        }
        std::fs::rename(&tmp, path)
    })();
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("没能写进「{name}」：{e}"));
    }
    Ok(())
}

/// The card written, `positions` ticked; `undo`: the file's sha256 after and the copy from before (for 撤销).
pub fn written(conn: &Connection, run_id: i64, positions: &[i64], undo: Option<(&str, Option<&str>)>) -> Result<FileEdit, String> {
    let (after, snap) = undo.map_or((None, None), |(a, s)| (Some(a), s));
    conn.execute(&format!("UPDATE file_edits SET state = 'written', error = NULL, held = NULL, decided_at = {NOW}, after_sha256 = ?2, snapshot = ?3 WHERE run_id = ?1"), params![run_id, after, snap]).map_err(err)?;
    mark(conn, run_id, positions)?;
    edit_of(conn, run_id)?.ok_or_else(|| "找不到这些改动".into())
}

pub fn cancel(conn: &Connection, run_id: i64) -> Result<FileEdit, String> {
    if conn.execute(&format!("UPDATE file_edits SET state = 'cancelled', decided_at = {NOW} WHERE run_id = ?1 AND state = 'pending'"), [run_id]).map_err(err)? == 0 {
        return Err("这些改动已经处理过了".into());
    }
    edit_of(conn, run_id)?.ok_or_else(|| "找不到这些改动".into())
}

// ---------- 保存为 Word ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordDefaults {
    pub folder: String,
    pub name: String,
}

pub fn default_folder(conn: &Connection) -> String {
    pref_get::<String>(conn, FOLDER).ok().flatten().filter(|f| Path::new(f).is_dir()).unwrap_or_else(|| std::env::var("HOME").map(|h| format!("{h}/Documents")).unwrap_or_default())
}

/// A name a file can have: no slashes, colons or control characters; at most 80 characters.
pub fn clean_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let n = n.split_whitespace().collect::<Vec<_>>().join(" ");
    let n = n.trim_matches('.').trim();
    let n: String = n.chars().take(80).collect();
    if n.is_empty() { "柚子的报告".into() } else { n }
}

/// A finished reply: (its run, content, its conversation's title).
fn reply(conn: &Connection, message_id: i64) -> Result<(i64, String, String), String> {
    conn.query_row(
        "SELECT m.run_id, m.content, s.title FROM messages m JOIN sessions s ON s.id = m.session_id WHERE m.id = ?1 AND m.role = 'assistant'",
        [message_id],
        |r| Ok((r.get::<_, Option<i64>>(0)?.unwrap_or(0), r.get(1)?, r.get(2)?)),
    )
    .optional()
    .map_err(err)?
    .ok_or_else(|| "找不到这条回答".into())
}

pub fn word_defaults(conn: &Connection, message_id: i64, today: &str) -> Result<WordDefaults, String> {
    let (_, content, title) = reply(conn, message_id)?;
    let heading = content.lines().map(str::trim).find(|l| l.starts_with('#')).map(|l| l.trim_start_matches('#').trim().to_string()).filter(|h| !h.is_empty());
    Ok(WordDefaults { folder: default_folder(conn), name: clean_name(&format!("{} {today}", heading.unwrap_or(title))) })
}

/// What 保存为 Word writes for a reply: its Markdown, and the sources of its run it cites (the lines under 「出处」).
fn word_source(conn: &Connection, message_id: i64) -> Result<(String, Vec<String>), String> {
    let (run, content, _) = reply(conn, message_id)?;
    if content.trim().is_empty() {
        return Err("这条回答是空的".into());
    }
    let sources = cite::of_run(conn, run)?;
    let mut cited = cite::cited(&content, &sources);
    cited.sort();
    let lines: Vec<String> = cited
        .iter()
        .filter_map(|n| sources.iter().find(|s| s.n == *n))
        .map(|s| {
            let what = [s.detail.clone().unwrap_or_default(), s.title.replace('\n', " ")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("：");
            match &s.url {
                Some(u) => format!("[{}] {what}（{u}）", s.n),
                None => format!("[{}] {what}", s.n),
            }
        })
        .collect();
    Ok((content, lines))
}

/// A new file in `folder` (「 (2)」… rather than over a file); the folder is remembered. The path written.
fn write_new(conn: &Connection, folder: &str, name: &str, ext: &str, bytes: &[u8]) -> Result<String, String> {
    let path = create_new(folder, name, ext, bytes)?;
    pref_set(conn, FOLDER, &folder.to_string())?;
    Ok(path)
}

/// A new file in `folder` (「 (2)」… rather than over a file), without the database; `from`: what is in it. The path
/// written.
pub fn create_new(folder: &str, name: &str, ext: &str, mut from: impl std::io::Read) -> Result<String, String> {
    let (mut f, path) = new_file(folder, name, ext, |_| Ok(()))?;
    if let Err(e) = std::io::copy(&mut from, &mut f) {
        // half a file isn't left behind (the disk full)
        let _ = std::fs::remove_file(&path);
        return Err(format!("没能保存：{e}"));
    }
    Ok(path.display().to_string())
}

/// The file `staged` (in `folder`) named as a new file there, at once. `before`: told the path first.
pub fn name_new(folder: &str, name: &str, ext: &str, staged: &Path, before: impl FnMut(&Path) -> Result<(), String>) -> Result<(), String> {
    let (_, path) = new_file(folder, name, ext, before)?;
    std::fs::rename(staged, &path).map_err(|e| {
        let _ = std::fs::remove_file(&path);
        format!("没能保存：{e}")
    })
}

/// An empty new file, its name numbered rather than over a file. `before`: told each path before it is made.
fn new_file(folder: &str, name: &str, ext: &str, mut before: impl FnMut(&Path) -> Result<(), String>) -> Result<(std::fs::File, PathBuf), String> {
    let dir = Path::new(folder);
    if !dir.is_dir() {
        return Err("找不到这个文件夹".into());
    }
    let base = clean_name(name);
    let mut k = 1;
    loop {
        let file = if k == 1 { format!("{base}.{ext}") } else { format!("{base} ({k}).{ext}") };
        let path = dir.join(&file);
        if path.symlink_metadata().is_ok() && k < 100 {
            k += 1;
            continue;
        }
        before(&path)?;
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => return Ok((f, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && k < 100 => k += 1,
            Err(e) => return Err(format!("没能保存：{e}")),
        }
    }
}

// ---------- commands ----------

/// An engine card (drafts.rs) replayed off the lock and the main thread, then written or saved; None: not one.
async fn replayed(app: &AppHandle, place: &Place, run_id: i64, positions: &[i64], save_as: Option<&str>) -> Option<Result<FileEdit, String>> {
    use super::drafts;
    let st = app.state::<AppState>();
    let writing = match drafts::Writing::begin(run_id) {
        Ok(w) => w,
        Err(e) => return Some(Err(e)),
    };
    // its file is written already, only the card doesn't say so
    match st.youzi.with_db(|c| drafts::catch_up(c, run_id)) {
        Ok(Some(card)) => return Some(Ok(card)),
        Ok(None) => {}
        Err(e) => return Some(Err(e)),
    }
    let job = match st.youzi.with_db(|c| drafts::job(c, run_id, positions)) {
        Ok(Some(job)) => job,
        Ok(None) => return None,
        Err(e) => return Some(Err(e)),
    };
    // still open in Word / Excel: not written (closed, then 写入文件 again)
    if let Some(app) = job.original.as_deref().and_then(|p| place.open(p)) {
        return Some(Err(format!("先关 {app}")));
    }
    let who = super::skills::enginekit::app_and_ledger(st.youzi.mode);
    let j = job.clone();
    let made = tauri::async_runtime::spawn_blocking(move || drafts::replay_clicked(&j, who)).await.unwrap_or_else(|e| Err(e.to_string()));
    let made = match made {
        Ok(m) => m,
        Err(e) => return Some(st.youzi.with_db(|c| drafts::failed(c, &job, &e)).and(Err(e))),
    };
    if let Err(e) = st.youzi.with_db(|c| drafts::commit(c, &writing)) {
        return Some(Err(e));
    }
    let (j, p, save_as) = (job.clone(), place.clone(), save_as.map(str::to_string));
    let put = tauri::async_runtime::spawn_blocking(move || drafts::put(&p, &j, &made, save_as.as_deref())).await.unwrap_or_else(|e| Err(e.to_string()));
    let done = put.and_then(|p| st.youzi.with_db(|c| drafts::done(c, &job, &p)));
    drop(writing);
    Some(done)
}

#[tauri::command]
pub async fn youzi_file_edit_confirm(app: AppHandle, run_id: i64, positions: Vec<i64>) -> Result<FileEdit, String> {
    if app.state::<AppState>().youzi.runs.holds(run_id) {
        return Err("回答还没写完".into());
    }
    let place = Place::of(&app);
    if let Some(done) = replayed(&app, &place, run_id, &positions, None).await {
        return done;
    }
    app.state::<AppState>().youzi.with_db(|c| write(c, run_id))
}

/// Saves the new workbook / document a reply made whose saving failed (into its folder, else the Desktop; `positions`
/// the ticked items, none = all).
#[tauri::command]
pub async fn youzi_file_create_confirm(app: AppHandle, run_id: i64, positions: Option<Vec<i64>>) -> Result<FileEdit, String> {
    let st = app.state::<AppState>();
    if st.youzi.runs.holds(run_id) {
        return Err("回答还没写完".into());
    }
    let place = Place::of(&app);
    let (positions, folder) = st.youzi.with_db(|c| {
        let e = edit_of(c, run_id)?;
        Ok((positions.unwrap_or_else(|| e.as_ref().map(|e| e.items.iter().map(|i| i.position).collect()).unwrap_or_default()), e.map(|e| e.path).filter(|f| Path::new(f).is_dir() && place.protected(Path::new(f)).is_none())))
    })?;
    let folder = folder.unwrap_or_else(|| place.desktop.display().to_string());
    if let Some(done) = replayed(&app, &place, run_id, &positions, Some(&folder)).await {
        return done;
    }
    st.youzi.with_db(|c| create_old(c, run_id))
}

#[tauri::command]
pub fn youzi_file_edit_cancel(state: State<AppState>, run_id: i64) -> Result<FileEdit, String> {
    state.youzi.with_db(|c| super::drafts::cancel(c, run_id))
}

/// What 撤销 came to: the card, and whether the file changed since Pomelo wrote it (nothing done: ask, then `force`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Undo {
    pub edit: FileEdit,
    pub changed: bool,
}

/// 撤销 a card 柚子 (or 写入文件) wrote: the file as it was before the reply (a new one: into the Trash). Not in ⌘Z.
#[tauri::command]
pub async fn youzi_file_undo(app: AppHandle, run_id: i64, force: bool) -> Result<Undo, String> {
    let st = app.state::<AppState>();
    if st.youzi.runs.holds(run_id) {
        return Err("回答还没写完".into());
    }
    let place = Place::of(&app);
    let writing = super::drafts::Writing::begin(run_id)?;
    let u = st.youzi.with_db(|c| super::fileundo::undoable(c, run_id))?;
    let p = place.clone();
    let done = tauri::async_runtime::spawn_blocking(move || p.undo(&u, force)).await.map_err(|e| e.to_string())??;
    let changed = done == super::fileundo::Undone::Changed;
    let edit = st.youzi.with_db(|c| {
        if !changed {
            super::fileundo::undone(c, run_id)?;
        }
        edit_of(c, run_id)?.ok_or_else(|| "找不到这些改动".to_string())
    })?;
    drop(writing);
    Ok(Undo { edit, changed })
}

#[tauri::command]
pub fn youzi_word_defaults(app: AppHandle, message_id: i64) -> Result<WordDefaults, String> {
    let st = app.state::<AppState>();
    let today = st.with_db(|c| crate::modules::todo::today(c)).unwrap_or_default();
    st.youzi.with_db(|c| word_defaults(c, message_id, &today))
}

#[tauri::command]
pub async fn youzi_save_word(state: State<'_, AppState>, message_id: i64, folder: String, name: String) -> Result<String, String> {
    let (content, sources) = state.youzi.with_db(|c| word_source(c, message_id))?;
    if !Path::new(&folder).is_dir() {
        return Err("找不到这个文件夹".into());
    }
    let bytes = tauri::async_runtime::spawn_blocking(move || word::markdown_to_docx(&content, &sources)).await.map_err(|e| e.to_string())??;
    state.youzi.with_db(|c| write_new(c, &folder, name.trim().trim_end_matches(".docx"), "docx", &bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::chat::{begin_run, finish, Outcome};
    use crate::youzi::store::tests::memory_db;

    /// youzi_save_word without the async runtime.
    fn save_word(conn: &Connection, message_id: i64, folder: &str, name: &str) -> Result<String, String> {
        let (content, sources) = word_source(conn, message_id)?;
        let bytes = word::markdown_to_docx(&content, &sources)?;
        write_new(conn, folder, name.trim().trim_end_matches(".docx"), "docx", &bytes)
    }

    /// What the model reads under a reply for each state of its file card (`in_history`).
    #[test]
    fn a_file_card_goes_back_to_the_model_with_what_became_of_it() {
        let card = |kind: &str, state: &str, error: Option<&str>, held: Option<&str>| FileEdit { run_id: 1, path: "/x/笔记.md".into(), name: "笔记.md".into(), kind: kind.into(), total: 1, state: state.into(), error: error.map(String::from), items: vec![], direct: true, held: held.map(String::from), undoable: false };
        let h = |e: FileEdit| in_history(Some(&e));
        assert_eq!(in_history(None), "");
        assert_eq!(h(card("markdown", "written", None, None)), "\n\n〔改「笔记.md」：已写入〕");
        assert_eq!(h(card("markdown", "undone", None, None)), "\n\n〔改「笔记.md」：Elen 点了撤销，文件已还原〕");
        assert_eq!(h(card("markdown", "cancelled", None, None)), "\n\n〔改「笔记.md」：Elen 点了取消，没写〕");
        assert_eq!(h(card("word", "pending", None, Some("open"))), "\n\n〔改「笔记.md」：等 Elen 确认（文件开着）〕");
        assert_eq!(h(card("word", "pending", None, None)), "\n\n〔改「笔记.md」：等 Elen 确认〕");
        assert_eq!(h(card("markdown", "pending", Some("《笔记.md》在这之间被改过了"), None)), "\n\n〔改「笔记.md」：没写成：《笔记.md》在这之间被改过了〕");
        assert_eq!(h(card("new-word", "written", None, None)), "\n\n〔新建「笔记.md」：已存好〕");
        assert_eq!(h(card("new-excel", "undone", None, None)), "\n\n〔新建「笔记.md」：Elen 点了撤销，已移进废纸篓〕");
    }

    #[test]
    fn a_question_keeps_its_file_for_new_versions() {
        use crate::youzi::chat;
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("work-target");
        let p = dir.join("简历.md");
        std::fs::write(&p, "# 简历\n\n三年经验。").unwrap();
        let t = Target { path: p.display().to_string(), name: "简历.md".into() };
        // an older question that picked its file
        let b = chat::begin_run(&c, None, "改正式一点", "local:x", "X").unwrap();
        record_target(&c, b.user_id, &t).unwrap();
        finish(&c, b.run_id, b.reply_id, &Outcome { content: "改了 1 段".into(), state: "completed", ..Default::default() }).unwrap();
        assert_eq!(chat::path(&c, b.session_id).unwrap()[0].edit_file.as_ref(), Some(&t));
        let again = chat::begin_version(&c, b.reply_id, None, "local:x", "X", &[]).unwrap();
        assert_eq!(again.request.edit.as_ref(), Some(&t));
        finish(&c, again.run_id, again.reply_id, &Outcome { content: "x".into(), state: "completed", ..Default::default() }).unwrap();
        let edited = chat::begin_version(&c, b.user_id, Some("只改错别字"), "local:x", "X", &[]).unwrap();
        assert_eq!(edited.request.edit.as_ref(), Some(&t));
        assert_eq!(target_of(&c, edited.user_id).unwrap().as_ref(), Some(&t));
    }

    #[test]
    fn a_reply_saves_as_word_with_its_sources() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("work-word");
        let b = begin_run(&c, None, "写报告", "local:x", "X").unwrap();
        finish(&c, b.run_id, b.reply_id, &Outcome { content: "# 租房报告\n\n押金要退 [1]。".into(), state: "completed", ..Default::default() }).unwrap();
        let src = cite::Source { n: 1, kind: "passage".into(), module: None, record_kind: None, id: None, parent: None, day: None, artifact_id: None, segment: Some(0), title: "合同.md · 押金".into(), detail: Some("知识库 · 生活".into()), content: "押金".into(), url: None, kb_source: Some(1), kb_path: Some("合同.md".into()), pdf_page: None, pdf_label: None, pdf_rects: None };
        cite::save(&c, b.run_id, &src).unwrap();
        let d = word_defaults(&c, b.reply_id, "2026-10-18").unwrap();
        assert_eq!(d.name, "租房报告 2026-10-18");
        let folder = dir.display().to_string();
        let first = save_word(&c, b.reply_id, &folder, &d.name).unwrap();
        let second = save_word(&c, b.reply_id, &folder, &d.name).unwrap();
        assert!(first.ends_with("租房报告 2026-10-18.docx") && second.ends_with("租房报告 2026-10-18 (2).docx"));
        let text = word::tests::textutil_text(&dir, &std::fs::read(&first).unwrap());
        assert!(text.contains("押金要退 [1]。") && text.contains("出处") && text.contains("[1] 知识库 · 生活：合同.md · 押金"), "{text}");
        assert_eq!(default_folder(&c), folder);
        assert_eq!(clean_name(" a/b: c? "), "a b c");
    }
}
