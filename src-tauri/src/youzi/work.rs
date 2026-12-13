//! Work, inside conversations (the user's choice: no page of its own).
//! - 保存为 Word: any finished reply can be saved as a .docx (word.rs, engine-word off the main thread) — its Markdown as Word headings,
//!   lists and tables, and the sources it cites listed under 「出处」 at the end. Into a folder the user
//!   picks (remembered: preference `work.folder`, default ~/Documents), named after the reply's first
//!   heading (else the conversation) and the date; an existing file is never overwritten (「 (2)」…).
//! - 改文件 (improve-10: the plugin library's 文本工具箱, skills/toolbox.rs, used when 柚子 decides): a file (Markdown,
//!   plain text) read in place as numbered paragraphs; each change the model makes goes into the reply's card
//!   (`file_edits`, one file per reply, the file's sha256 when first changed), each paragraph before and after.
//!   (站主 2026-12-10, fileundo.rs) A file that isn't held (`fileundo::Gate`) is written by 柚子 at the
//!   reply's end (`direct`; drafts.rs `land`), with 撤销 on the card; a held one waits with its ticks for 写入文件, which
//!   writes the ticked ones — refused when the file changed since, or is open — and nothing else in the file moves.
//!   Markdown / text keep their line endings and encoding (UTF-8 with or without BOM, UTF-16).
//! - Excel 工具箱 and Word 工具箱 (the engine's write tools, drafts.rs): a card of steps (`file_edit_steps`) whose
//!   items are the engine's (`step` set, the item in `payload`), for a workbook (`excel`), a document (`word`) or a new
//!   one (`new-excel`, `new-word`); written the same way (drafts.rs). An older Excel or Word card (items without `step`:
//!   Pomelo's own Word 工具箱 before the engine's) still shows; writing or saving it is refused (`OLD`).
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

pub const EXTS: &[&str] = &["md", "markdown", "txt", "text", "docx"];
const MAX_TEXT: u64 = 5 * 1024 * 1024;
const MAX_WORD: u64 = 50 * 1024 * 1024;
/// A card from before the engine's (an Excel or Word one without steps).
const OLD: &str = "这张是旧的卡片，写不了了：让柚子重新改一次";
const MAX_ITEMS: usize = 5000;
const FOLDER: &str = "work.folder";

// ---------- the file to change ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub path: String,
    pub name: String,
}

/// A file a question may change: a regular file of a kind 改文件 handles.
pub fn target(path: &str) -> Result<Target, String> {
    let p = Path::new(path);
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !EXTS.contains(&ext.as_str()) {
        return Err("只能改 Markdown、纯文本和 Word（.docx）文件".into());
    }
    let meta = std::fs::metadata(p).map_err(|_| "找不到这个文件".to_string())?;
    if !meta.is_file() {
        return Err("请选择一个文件".into());
    }
    let max = if ext == "docx" { MAX_WORD } else { MAX_TEXT };
    if meta.len() > max {
        return Err("文件太大了".into());
    }
    Ok(Target { path: path.to_string(), name: p.file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().to_string()) })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Enc {
    Utf8 { bom: bool },
    Utf16 { le: bool },
}

/// The text with \n line ends, whether it had \r\n, how it was encoded, and its paragraphs (byte ranges of the
/// blocks between blank lines).
#[derive(Debug, Clone)]
struct Raw {
    body: String,
    crlf: bool,
    enc: Enc,
    blocks: Vec<(usize, usize)>,
}

/// A text file read for changing: its paragraphs and what it was.
#[derive(Debug, Clone)]
pub struct Doc {
    /// markdown | text
    pub kind: &'static str,
    pub items: Vec<String>,
    pub sha256: String,
    raw: Raw,
}

fn decode(bytes: &[u8]) -> Result<(String, Enc), String> {
    let bad = || "这个文件不是 UTF-8 或 UTF-16 文本，改不了".to_string();
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        return Ok((String::from_utf16(&units).map_err(|_| bad())?, Enc::Utf16 { le }));
    }
    let bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
    let text = std::str::from_utf8(if bom { &bytes[3..] } else { bytes }).map_err(|_| bad())?;
    if text.contains('\0') {
        return Err(bad());
    }
    Ok((text.to_string(), Enc::Utf8 { bom }))
}

fn encode(body: &str, crlf: bool, enc: Enc) -> Vec<u8> {
    let text = if crlf { body.replace('\n', "\r\n") } else { body.to_string() };
    match enc {
        Enc::Utf8 { bom } => {
            let mut out = if bom { vec![0xEF, 0xBB, 0xBF] } else { vec![] };
            out.extend_from_slice(text.as_bytes());
            out
        }
        Enc::Utf16 { le } => {
            let mut out = if le { vec![0xFF, 0xFE] } else { vec![0xFE, 0xFF] };
            for u in text.encode_utf16() {
                out.extend_from_slice(&if le { u.to_le_bytes() } else { u.to_be_bytes() });
            }
            out
        }
    }
}

/// Paragraphs of a text: blocks of lines between blank lines (a fenced code block is one block).
fn blocks(body: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let (mut start, mut end): (Option<usize>, usize) = (None, 0);
    let mut fence: Option<&str> = None;
    let mut pos = 0;
    for line in body.split_inclusive('\n') {
        let content = line.trim_end_matches('\n');
        let t = content.trim();
        let at = pos;
        pos += line.len();
        if fence.is_none() && t.is_empty() {
            if let Some(s) = start.take() {
                out.push((s, end));
            }
            continue;
        }
        for f in ["```", "~~~"] {
            if t.starts_with(f) {
                fence = if fence == Some(f) { None } else if fence.is_none() { Some(f) } else { fence };
            }
        }
        start.get_or_insert(at);
        end = at + content.len();
    }
    if let Some(s) = start {
        out.push((s, end));
    }
    out
}

pub fn read(path: &Path) -> Result<Doc, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|_| "读不了这个文件，可能已经移走或删除了".to_string())?;
    let sha256 = super::pdf::sha256_hex(&bytes);
    if ext == "docx" {
        return Err("Word 用 Word 工具箱改".into());
    }
    let (text, enc) = decode(&bytes)?;
    let crlf = text.contains("\r\n");
    let body = text.replace("\r\n", "\n");
    let blocks = blocks(&body);
    let items = blocks.iter().map(|(a, b)| body[*a..*b].to_string()).collect();
    let doc = Doc { kind: if ext.starts_with("md") || ext == "markdown" { "markdown" } else { "text" }, items, sha256, raw: Raw { body, crlf, enc, blocks } };
    if doc.items.is_empty() {
        return Err("文件里没有文字".into());
    }
    if doc.items.len() > MAX_ITEMS {
        return Err(format!("文件太长了（超过 {MAX_ITEMS} 段）"));
    }
    Ok(doc)
}

/// The file's bytes with `changes` ((paragraph index, new text)) made.
pub fn apply(doc: &Doc, changes: &[(usize, String)]) -> Result<Vec<u8>, String> {
    let Raw { body, crlf, enc, blocks } = &doc.raw;
    let mut sorted: Vec<&(usize, String)> = changes.iter().collect();
    sorted.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = body.clone();
    for (i, new) in sorted {
        let (a, b) = *blocks.get(*i).ok_or("没有这一段")?;
        let new = new.trim_end_matches('\n');
        if new.trim().is_empty() {
            // a removed paragraph takes the blank lines after it (before it, when last)
            let (a, b) = match (blocks.get(i + 1), i.checked_sub(1).map(|p| blocks[p])) {
                (Some(next), _) => (a, next.0),
                (None, Some(prev)) => (prev.1, b),
                (None, None) => (a, b),
            };
            out.replace_range(a..b, "");
        } else {
            out.replace_range(a..b, new);
        }
    }
    Ok(encode(&out, *crlf, *enc))
}

/// Whether paragraph `i` is there.
pub fn check(doc: &Doc, i: usize) -> Result<(), String> {
    doc.items.get(i).map(|_| ()).ok_or_else(|| "没有这一段".into())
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
    /// markdown | text | word | excel | new-word | new-excel (word / new-word before 2.1.0: Pomelo's own)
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

/// A card's kind for changes to a document and a new one, to a workbook and a new one.
pub const WORD: &str = "word";
pub const NEW_WORD: &str = "new-word";
pub const EXCEL: &str = "excel";
pub const NEW_EXCEL: &str = "new-excel";

pub fn is_new(kind: &str) -> bool {
    kind == NEW_WORD || kind == NEW_EXCEL
}

/// The reply's card for changes to `t`, made when first proposed with the file's state (and whether 柚子 writes it
/// itself: `gate`); a reply changes one file.
fn card_for(conn: &Connection, run_id: i64, t: &Target, kind: &str, sha256: &str, total: i64, gate: Gate) -> Result<(), String> {
    match edit_of(conn, run_id)? {
        Some(e) if is_new(&e.kind) => return Err(format!("这条回答已经提议新建一个 {} 了：一条回答只做一件", if e.kind == NEW_WORD { "Word" } else { "Excel" })),
        Some(e) if e.path != t.path => return Err(format!("一条回答只改一个文件（已经在改《{}》）", e.name)),
        Some(_) => {
            let sha: String = conn.query_row("SELECT sha256 FROM file_edits WHERE run_id = ?1", [run_id], |r| r.get(0)).map_err(err)?;
            if sha != sha256 {
                return Err(format!("《{}》在这之间被改过了：重新读一遍再改", t.name));
            }
        }
        None => {
            let (direct, held) = gate_columns(gate);
            conn.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total, direct, held) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)", params![run_id, t.path, t.name, kind, sha256, total, direct, held]).map_err(err)?;
        }
    }
    Ok(())
}

/// file_edits.direct and .held for a gate.
pub fn gate_columns(gate: Gate) -> (bool, Option<&'static str>) {
    match gate {
        Gate::Direct => (true, None),
        Gate::Held(why) => (false, Some(why)),
    }
}

/// One change to `t` (paragraph `i`, 0-based) into the reply's card: the card gets the file's state (and `gate`) when
/// first changed; a reply changes one file; the same paragraph again replaces its change.
pub fn propose_change(conn: &Connection, run_id: i64, t: &Target, doc: &Doc, i: usize, before: &str, after: &str, gate: Gate) -> Result<(), String> {
    card_for(conn, run_id, t, doc.kind, &doc.sha256, doc.items.len() as i64, gate)?;
    let n = i as i64 + 1;
    if conn.execute("UPDATE file_edit_items SET before = ?3, after = ?4 WHERE run_id = ?1 AND paragraph = ?2", params![run_id, n, before, after]).map_err(err)? == 0 {
        conn.execute(
            "INSERT INTO file_edit_items (run_id, position, paragraph, before, after) VALUES (?1, (SELECT coalesce(max(position) + 1, 0) FROM file_edit_items WHERE run_id = ?1), ?2, ?3, ?4)",
            params![run_id, n, before, after],
        )
        .map_err(err)?;
    }
    Ok(())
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
        "undone" => (if new { "用户点了撤销，已移进废纸篓" } else { "用户点了撤销，文件已还原" }).to_string(),
        "cancelled" => "用户点了取消，没写".to_string(),
        _ => match (&e.error, e.held.as_deref()) {
            (Some(x), _) => format!("没写成：{}", x.trim().chars().take(80).collect::<String>()),
            (None, Some(super::fileundo::OPEN)) => "等用户确认（文件开着）".to_string(),
            (None, Some(super::fileundo::PROTECTED)) => "等用户确认（受保护的地方）".to_string(),
            (None, Some(super::fileundo::DEV)) => "等用户确认（开发版）".to_string(),
            (None, Some(super::fileundo::BIG)) => "等用户确认（文件太大）".to_string(),
            _ => "等用户确认".to_string(),
        },
    };
    format!("\n\n〔{}「{}」：{how}〕", if new { "新建" } else { "改" }, e.name)
}

pub fn edit_of(conn: &Connection, run_id: i64) -> Result<Option<FileEdit>, String> {
    let Some(mut e) = conn
        .query_row(
            &format!("SELECT path, name, kind, total, state, error, direct, held, state = 'written' AND after_sha256 IS NOT NULL AND (snapshot IS NOT NULL OR kind IN ('{NEW_WORD}', '{NEW_EXCEL}')) AND decided_at >= {} FROM file_edits WHERE run_id = ?1", super::fileundo::since()),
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
    let new = is_new(&e.kind);
    e.items = rows.into_iter().map(|(mut i, payload)| {
        if let (Some(step), Some(v)) = (i.step, payload.and_then(|p| serde_json::from_str::<serde_json::Value>(&p).ok())) {
            let s = |k: &str| v[k].as_str().map(String::from);
            i.op = s("op");
            i.index = v["index"].as_i64();
            i.follow = v["follow"].as_bool().unwrap_or(false);
            i.shared = v["shared"].as_array().into_iter().flatten().filter_map(|u| Some((u["op"].as_str()?.to_string(), u["index"].as_i64()?))).collect();
            i.kind = s("kind");
            i.sheet = s("sheet");
            i.at = s("at");
            i.status = s("status");
            i.notes = match &v["notes"] {
                serde_json::Value::Array(a) => a.iter().filter_map(|n| n.as_str().map(String::from)).collect(),
                serde_json::Value::String(n) if !n.is_empty() => vec![n.clone()],
                _ => vec![],
            };
            i.locked = step < last || (new && step == 1);
            i.preview = s("preview");
            i.note = s("note").filter(|n| !n.is_empty());
        }
        i
    }).collect();
    super::drafts::link_units(&mut e.items);
    Ok(Some(e))
}

/// Writes the ticked changes into the file (atomically: a new file in the same folder, then renamed over it, with the
/// old one's permissions; the file as it was copied first for 撤销). Refused when the file changed since it was read.
pub fn write(conn: &Connection, run_id: i64, positions: &[i64], place: &Place) -> Result<FileEdit, String> {
    let e = edit_of(conn, run_id)?.filter(|e| !is_new(&e.kind)).ok_or("找不到这些改动")?;
    if e.state != "pending" {
        return Err("这些改动已经处理过了".into());
    }
    if positions.is_empty() {
        return Err("至少勾上一段".into());
    }
    let path = PathBuf::from(&e.path);
    let sha: String = conn.query_row("SELECT sha256 FROM file_edits WHERE run_id = ?1", [run_id], |r| r.get(0)).map_err(err)?;
    if e.kind == EXCEL || e.kind == WORD {
        // the engine's are written by drafts.rs; this is one from before
        return Err(OLD.into());
    }
    if let Some(app) = place.open(&path) {
        return Err(format!("先关 {app}"));
    }
    let bytes = text_bytes(&path, &e, &sha, positions)?;
    let (after, snap) = place.replace(run_id, &path, &e.name, &sha, &bytes, None)?;
    written(conn, run_id, positions, Some((&after, Some(&snap))))
}

/// A text card's file with the changes at `positions` made, from the file as it is (refused unless it is `sha`).
pub fn text_bytes(path: &Path, e: &FileEdit, sha: &str, positions: &[i64]) -> Result<Vec<u8>, String> {
    let doc = read(path)?;
    if doc.sha256 != sha {
        return Err(super::fileundo::changed(&e.name));
    }
    let picked: Vec<(usize, String)> = e.items.iter().filter(|i| positions.contains(&i.position)).map(|i| (i.paragraph as usize - 1, i.after.clone())).collect();
    apply(&doc, &picked)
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

/// A new file in `folder` (「 (2)」… rather than over a file), without the database. The path written.
pub fn create_new(folder: &str, name: &str, ext: &str, bytes: &[u8]) -> Result<String, String> {
    let dir = Path::new(folder);
    if !dir.is_dir() {
        return Err("找不到这个文件夹".into());
    }
    let base = clean_name(name);
    let mut k = 1;
    loop {
        let file = if k == 1 { format!("{base}.{ext}") } else { format!("{base} ({k}).{ext}") };
        let path = dir.join(&file);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(bytes).map_err(|e| format!("没能保存：{e}"))?;
                return Ok(path.display().to_string());
            }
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
    let made = tauri::async_runtime::spawn_blocking(move || drafts::replay(&super::skills::enginekit::known(), &j, who, &|| false)).await.unwrap_or_else(|e| Err(e.to_string()));
    let bytes = match made {
        Ok(b) => b,
        Err(e) => return Some(st.youzi.with_db(|c| drafts::failed(c, &job, &e)).and(Err(e))),
    };
    if let Err(e) = st.youzi.with_db(|c| drafts::commit(c, &writing)) {
        return Some(Err(e));
    }
    let (j, p, save_as) = (job.clone(), place.clone(), save_as.map(str::to_string));
    let put = tauri::async_runtime::spawn_blocking(move || drafts::put(&p, &j, &bytes, save_as.as_deref())).await.unwrap_or_else(|e| Err(e.to_string()));
    let done = put.and_then(|p| st.youzi.with_db(|c| drafts::done(c, &job, p)));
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
    app.state::<AppState>().youzi.with_db(|c| write(c, run_id, &positions, &place))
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
        assert_eq!(h(card("markdown", "undone", None, None)), "\n\n〔改「笔记.md」：用户点了撤销，文件已还原〕");
        assert_eq!(h(card("markdown", "cancelled", None, None)), "\n\n〔改「笔记.md」：用户点了取消，没写〕");
        assert_eq!(h(card("word", "pending", None, Some("open"))), "\n\n〔改「笔记.md」：等用户确认（文件开着）〕");
        assert_eq!(h(card("word", "pending", None, None)), "\n\n〔改「笔记.md」：等用户确认〕");
        assert_eq!(h(card("markdown", "pending", Some("《笔记.md》在这之间被改过了"), None)), "\n\n〔改「笔记.md」：没写成：《笔记.md》在这之间被改过了〕");
        assert_eq!(h(card("new-word", "written", None, None)), "\n\n〔新建「笔记.md」：已存好〕");
        assert_eq!(h(card("new-excel", "undone", None, None)), "\n\n〔新建「笔记.md」：用户点了撤销，已移进废纸篓〕");
    }

    #[test]
    fn text_files_keep_their_line_ends_and_encoding() {
        let dir = crate::db::tests::temp_dir("work-text");
        let p = dir.join("notes.md");
        std::fs::write(&p, "# 标题\r\n\r\n第一段，\r\n还是第一段。\r\n\r\n```\r\ncode\r\n\r\nmore\r\n```\r\n\r\n最后一段。\r\n").unwrap();
        let doc = read(&p).unwrap();
        assert_eq!(doc.kind, "markdown");
        assert_eq!(doc.items.iter().map(String::as_str).collect::<Vec<_>>(), ["# 标题", "第一段，\n还是第一段。", "```\ncode\n\nmore\n```", "最后一段。"]);
        let out = apply(&doc, &[(1, "改好的第一段。".into()), (3, String::new())]).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "# 标题\r\n\r\n改好的第一段。\r\n\r\n```\r\ncode\r\n\r\nmore\r\n```\r\n");
        // UTF-16 stays UTF-16
        let q = dir.join("u16.txt");
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend("甲\n\n乙".encode_utf16().flat_map(|u| u.to_le_bytes()));
        std::fs::write(&q, &bytes).unwrap();
        let doc = read(&q).unwrap();
        let out = apply(&doc, &[(1, "丙".into())]).unwrap();
        assert_eq!(decode(&out).unwrap(), ("甲\n\n丙".to_string(), Enc::Utf16 { le: true }));
        assert!(target(dir.join("x.pdf").to_str().unwrap()).is_err());
        assert_eq!(target(p.to_str().unwrap()).unwrap().name, "notes.md");
    }

    #[test]
    fn a_question_keeps_its_file_for_new_versions() {
        use crate::youzi::chat;
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("work-target");
        let p = dir.join("简历.md");
        std::fs::write(&p, "# 简历\n\n三年经验。").unwrap();
        let t = target(p.to_str().unwrap()).unwrap();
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
