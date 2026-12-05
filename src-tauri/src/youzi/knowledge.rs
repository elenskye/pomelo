//! 知识库 (v0.4.5 阶段 7): libraries of folders and saved web pages that a conversation searches
//! while its 知识库 switch is on (the composer's button, kept per conversation like 思考).
//! - The Inbox (2.0 P6): a fixed library (`kb_libraries.fixed = 'inbox'`, never renamed or deleted) of stored copies:
//!   every attachment sent in the main conversation, a temp one or a 子对话 that isn't 私密 goes in (`inbox_attach`, as
//!   sending; a web page as kind 'web', any other file as 'file'), and I add files and pages on its page, rename them
//!   (`kb_sources.name`) and take them out (the attachment stays with its message). Built like a saved web page. 查知识库
//!   always has it in a conversation (`scope_with`): the main one and temp ones search their libraries (none chosen: all)
//!   and the Inbox, a 子对话 only its own libraries and the Inbox.
//! - youzi.db (undoable, `with_youzi_undo`): libraries (name, order); their sources — a folder (its
//!   absolute path: files are read in place, never copied) or a saved web page (its article, a copy
//!   like 添加网页) — each with 「发给云端」 (default on); the libraries a conversation chose; the conversation's
//!   switch.
//! - What a question searches (`scope`; the page asks `youzi_retrieval_plan`, then `youzi_retrieve`): the
//!   conversation's own libraries, else all (a 子对话: only its own). With a cloud model, sources not allowed there are left out (`Scope::skipped`, shown in the menu).
//! - search.db (derived, never undone): every readable file of each folder (`kb_docs`: path, size and
//!   mtime last seen, what its passages were made from) and its passages with int8 vectors
//!   (`kb_chunks`). `scan` (opening 柚子, every 10 minutes, after adding) compares size and mtime:
//!   new and changed files become pending, gone ones go. Building a pending file reads it again
//!   (`read_file`: files::read, the formats attachments take, whole tables; a PDF with what 本机识别 has
//!   done so far, scans.rs), cuts it into passages (index::pieces) and embeds what changed —
//!   passages whose text is the same keep their vectors; the same bytes only mark it current. Images
//!   are listed but never built (no text: `PENDING` leaves them out); a PDF whose pages all wait for
//!   本机识别, or where nothing was recognized, is listed by name the same way (`is_scan`); a cloud model
//!   looks at one with `view=look` (`look`: shrunk like an attached image, sent in a user message after
//!   the tool results — chat.rs).
//! - When (the user's choice): pending files are built while 8081 runs anyway (after a scan), or
//!   when a question searches them (`prepare`, which starts 8081); adding a source and 重新建立 start
//!   it too. One build at a time: a running one takes new requests (`Inner::want`), and a question
//!   meanwhile uses what is ready.
//! - Folders: hidden files and folders, Office lock files (~$), symlinks, packages (.app…) and
//!   node_modules are skipped; at most 2000 files, 200 MB each. A folder that can't be found keeps
//!   its passages (shown as missing); a web page whose copy was deleted loses them.
//! - Retrieval (index.rs's numbers): a pool of 20 passages ≥ 0.30 by similarity, reordered
//!   by the rerank model, at most 6 (without it: ≥ 0.35, the best 6). Each passage carries its
//!   source (`KbRef`) for its citation, which opens the file (or the page) it came from.
//! - 查知识库 (`kb_tool`) also lists the files of the libraries searched (`files_view`: as last
//!   scanned, by a word of their path) and reads one whole, fresh from its folder (`browse`: outline /
//!   read / find, shared with 读文件), what it reads numbered as 知识库 passages.

use super::catalog::ServiceModel;
use super::embed::{self, EmbedError, Input};
use super::files::{self, Segment};
use super::index::{self, Passage, Piece};
use super::runtime::{Runtime, ServiceState, Svc};
use super::scans::{self, Scans};
use crate::modules::common::{err, Tx};
use crate::search::vectors;
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

const NAME_CHARS: usize = 30;
pub const MAX_FILES: usize = 2000;
const READABLE: &[&str] = &["txt", "text", "md", "markdown", "pdf", "docx", "doc", "pptx", "xlsx", "xlsm", "xls", "ods", "csv"];
/// Listed (and looked at by a cloud model), never built.
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "heic", "heif"];

/// A scanned PDF: no passages of its own (waiting for 本机识别, or nothing recognized).
pub fn is_scan(error: Option<&str>) -> bool {
    scans::is_scan(error)
}

/// A folder's image (by its extension).
pub fn is_image(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, x)| IMAGES.contains(&x.to_lowercase().as_str()))
}
const PACKAGES: &[&str] = &["app", "bundle", "framework", "photoslibrary", "musiclibrary", "tvlibrary", "pkg", "xcodeproj", "xcworkspace"];
/// The monitor scans the folders this often (seconds).
pub const SCAN_EVERY: u64 = 600;

/// Where a passage came from (citations open its file or page).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbRef {
    pub source: i64,
    /// The file, relative to the folder; "" for a web page.
    pub path: String,
    /// The library's name when it was found.
    pub library: String,
}

// ---------- youzi.db: libraries and sources ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub id: i64,
    pub name: String,
    /// The Inbox.
    pub inbox: bool,
}

/// Kinds whose source is a stored copy (artifact_id) rather than a folder.
pub fn is_copy(kind: &str) -> bool {
    kind == "web" || kind == "file"
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: i64,
    pub library_id: i64,
    /// folder | web | file (a stored copy in the Inbox)
    pub kind: String,
    /// A folder's last part, the page's title, or the file's name (one I gave it first).
    pub name: String,
    pub path: Option<String>,
    /// A web page: its address and its copy (deleted by storage management: no passages).
    pub url: Option<String>,
    pub artifact_id: Option<i64>,
    pub deleted: bool,
    pub cloud: bool,
}

fn folder_name(p: &str) -> String {
    Path::new(p).file_name().map_or_else(|| p.to_string(), |n| n.to_string_lossy().to_string())
}

const SOURCE_COLS: &str = "s.id, s.library_id, s.kind, s.path, s.artifact_id, s.cloud, a.display_name, a.source_url, a.deleted_at IS NOT NULL, s.name";

fn source_row(r: &rusqlite::Row) -> rusqlite::Result<Source> {
    let path: Option<String> = r.get(3)?;
    let title: Option<String> = r.get::<_, Option<String>>(9)?.or(r.get(6)?);
    let name = match &path {
        Some(p) => folder_name(p),
        None => title.unwrap_or_else(|| "网页".into()),
    };
    Ok(Source { id: r.get(0)?, library_id: r.get(1)?, kind: r.get(2)?, name, path, url: r.get(7)?, artifact_id: r.get(4)?, deleted: r.get::<_, Option<bool>>(8)?.unwrap_or(false), cloud: r.get(5)? })
}

pub fn libraries(conn: &Connection) -> Result<Vec<Library>, String> {
    let mut st = conn.prepare("SELECT id, name, fixed IS 'inbox' FROM kb_libraries ORDER BY sort_order, id").map_err(err)?;
    let rows = st.query_map([], |r| Ok(Library { id: r.get(0)?, name: r.get(1)?, inbox: r.get(2)? })).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// The Inbox's id (made again, first, if it is somehow missing).
pub fn inbox(conn: &Connection) -> Result<i64, String> {
    if let Some(id) = conn.query_row("SELECT id FROM kb_libraries WHERE fixed = 'inbox'", [], |r| r.get(0)).optional().map_err(err)? {
        return Ok(id);
    }
    let name = if conn.query_row("SELECT EXISTS (SELECT 1 FROM kb_libraries WHERE name = 'Inbox')", [], |r| r.get::<_, bool>(0)).map_err(err)? { "Inbox · 附件" } else { "Inbox" };
    conn.execute("INSERT INTO kb_libraries (name, sort_order, fixed) VALUES (?1, (SELECT coalesce(min(sort_order), 0) - 1 FROM kb_libraries), 'inbox')", [name]).map_err(err)?;
    Ok(conn.last_insert_rowid())
}

fn fixed(conn: &Connection, id: i64) -> Result<bool, String> {
    conn.query_row("SELECT fixed IS 'inbox' FROM kb_libraries WHERE id = ?1", [id], |r| r.get(0)).optional().map_err(err).map(|f| f.unwrap_or(false))
}

/// Every source (or one library's), in list order.
pub fn sources(conn: &Connection, library: Option<i64>) -> Result<Vec<Source>, String> {
    let mut st = conn
        .prepare(&format!(
            "SELECT {SOURCE_COLS} FROM kb_sources s JOIN kb_libraries l ON l.id = s.library_id LEFT JOIN artifacts a ON a.id = s.artifact_id
             WHERE ?1 IS NULL OR s.library_id = ?1 ORDER BY l.sort_order, l.id, s.sort_order, s.id"
        ))
        .map_err(err)?;
    let rows = st.query_map([library], source_row).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

pub fn source(conn: &Connection, id: i64) -> Result<Source, String> {
    conn.query_row(&format!("SELECT {SOURCE_COLS} FROM kb_sources s LEFT JOIN artifacts a ON a.id = s.artifact_id WHERE s.id = ?1"), [id], source_row)
        .optional()
        .map_err(err)?
        .ok_or_else(|| "这个文件夹或网页已经不在知识库里了".into())
}

fn library_name(conn: &Connection, name: &str, except: Option<i64>) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("请填写库的名称".into());
    }
    if n.chars().count() > NAME_CHARS {
        return Err(format!("库的名称最多 {NAME_CHARS} 个字"));
    }
    let taken: Option<i64> = conn.query_row("SELECT id FROM kb_libraries WHERE name = ?1 AND id IS NOT ?2", params![n, except], |r| r.get(0)).optional().map_err(err)?;
    if taken.is_some() {
        return Err(format!("已经有叫「{n}」的库了"));
    }
    Ok(n.to_string())
}

fn library_exists(conn: &Connection, id: i64) -> Result<(), String> {
    conn.query_row("SELECT id FROM kb_libraries WHERE id = ?1", [id], |r| r.get::<_, i64>(0)).optional().map_err(err)?.map(|_| ()).ok_or_else(|| "这个库已经被删除了".into())
}

/// New libraries go last.
pub fn create_library(conn: &Connection, name: &str) -> Result<i64, String> {
    let name = library_name(conn, name, None)?;
    conn.execute("INSERT INTO kb_libraries (name, sort_order) VALUES (?1, (SELECT coalesce(max(sort_order), -1) + 1 FROM kb_libraries))", [name]).map_err(err)?;
    Ok(conn.last_insert_rowid())
}

pub fn rename_library(conn: &Connection, id: i64, name: &str) -> Result<(), String> {
    library_exists(conn, id)?;
    if fixed(conn, id)? {
        return Err("Inbox 不能改名".into());
    }
    let name = library_name(conn, name, Some(id))?;
    conn.execute("UPDATE kb_libraries SET name = ?1 WHERE id = ?2 AND name <> ?1", params![name, id]).map(|_| ()).map_err(err)
}

/// Its sources and the choices of it go too; the folders themselves are never touched.
pub fn delete_library(conn: &Connection, id: i64) -> Result<(), String> {
    if fixed(conn, id)? {
        return Err("Inbox 不能删".into());
    }
    let tx = Tx::begin(conn)?;
    if tx.execute("DELETE FROM kb_libraries WHERE id = ?1", [id]).map_err(err)? == 0 {
        return Err("这个库已经被删除了".into());
    }
    tx.commit()
}

/// `ids`: every library, in their new order.
/// The libraries in this order; the Inbox stays first.
pub fn reorder_libraries(conn: &Connection, ids: &[i64]) -> Result<(), String> {
    let tx = Tx::begin(conn)?;
    let all = libraries(&tx)?;
    let inbox: Vec<i64> = all.iter().filter(|l| l.inbox).map(|l| l.id).collect();
    let have: HashSet<i64> = all.iter().filter(|l| !l.inbox).map(|l| l.id).collect();
    let ids: Vec<i64> = inbox.iter().copied().chain(ids.iter().copied().filter(|i| !inbox.contains(i))).collect();
    if have != ids.iter().copied().filter(|i| !inbox.contains(i)).collect::<HashSet<_>>() || have.len() + inbox.len() != ids.len() {
        return Err("库变了，请重新打开再拖".into());
    }
    for (i, id) in ids.iter().enumerate() {
        tx.execute("UPDATE kb_libraries SET sort_order = ?1 WHERE id = ?2 AND sort_order <> ?1", params![i as i64, id]).map_err(err)?;
    }
    tx.commit()
}

/// `data`: Pomelo's own data folder (never in a library). Folders of one library don't overlap.
pub fn add_folder(conn: &Connection, library: i64, path: &Path, data: &Path) -> Result<i64, String> {
    if fixed(conn, library)? {
        return Err("Inbox 里只放文件和网页".into());
    }
    let real = std::fs::canonicalize(path).map_err(|_| "找不到这个文件夹".to_string())?;
    if !real.is_dir() {
        return Err("请选择一个文件夹".into());
    }
    if real.parent().is_none() {
        return Err("不能把整个磁盘放进知识库".into());
    }
    let data = std::fs::canonicalize(data).unwrap_or_else(|_| data.to_path_buf());
    if real.starts_with(&data) || data.starts_with(&real) {
        return Err("这个文件夹里有 Pomelo 自己的数据，不能放进知识库".into());
    }
    let tx = Tx::begin(conn)?;
    library_exists(&tx, library)?;
    for s in sources(&tx, Some(library))? {
        let Some(p) = &s.path else { continue };
        let other = Path::new(p);
        if other == real {
            return Err("这个库里已经有这个文件夹了".into());
        }
        if real.starts_with(other) || other.starts_with(&real) {
            return Err(format!("和库里的「{}」重叠了：一个在另一个里面", s.name));
        }
    }
    tx.execute(
        "INSERT INTO kb_sources (library_id, kind, path, sort_order) VALUES (?1, 'folder', ?2, (SELECT coalesce(max(sort_order), -1) + 1 FROM kb_sources WHERE library_id = ?1))",
        params![library, real.to_string_lossy().to_string()],
    )
    .map_err(err)?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}

/// A saved web page (youzi_import_web stored it).
pub fn add_web(conn: &Connection, library: i64, artifact: i64) -> Result<i64, String> {
    let f = files::usable(conn, artifact)?;
    if f.url.is_none() {
        return Err("只能添加网页".into());
    }
    let tx = Tx::begin(conn)?;
    library_exists(&tx, library)?;
    let dup: Option<i64> = tx.query_row("SELECT id FROM kb_sources WHERE library_id = ?1 AND artifact_id = ?2", [library, artifact], |r| r.get(0)).optional().map_err(err)?;
    if dup.is_some() {
        return Err("这个库里已经有这个网页了".into());
    }
    tx.execute(
        "INSERT INTO kb_sources (library_id, kind, artifact_id, sort_order) VALUES (?1, 'web', ?2, (SELECT coalesce(max(sort_order), -1) + 1 FROM kb_sources WHERE library_id = ?1))",
        [library, artifact],
    )
    .map_err(err)?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}

/// A stored file (or a page) into the Inbox (`quiet`: one already there is fine — sending; else it says so). Its source.
pub fn add_file(conn: &Connection, artifact: i64, quiet: bool) -> Result<i64, String> {
    let f = files::usable(conn, artifact)?;
    let tx = Tx::begin(conn)?;
    let library = inbox(&tx)?;
    let dup: Option<i64> = tx.query_row("SELECT id FROM kb_sources WHERE library_id = ?1 AND artifact_id = ?2", [library, artifact], |r| r.get(0)).optional().map_err(err)?;
    if let Some(d) = dup {
        return if quiet { Ok(d) } else { Err("Inbox 里已经有它了".into()) };
    }
    let kind = if f.url.is_some() { "web" } else { "file" };
    tx.execute(
        "INSERT INTO kb_sources (library_id, kind, artifact_id, sort_order) VALUES (?1, ?2, ?3, (SELECT coalesce(max(sort_order), -1) + 1 FROM kb_sources WHERE library_id = ?1))",
        params![library, kind, artifact],
    )
    .map_err(err)?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}

/// A question's attachments go into the Inbox — unless they were sent in a 私密 子对话, or somewhere not a
/// conversation of mine (an assistant's, a 定时任务's). The sources added.
pub fn inbox_attach(conn: &Connection, session: i64, artifacts: &[i64]) -> Result<Vec<i64>, String> {
    let (kind, private): (String, bool) = conn.query_row("SELECT kind, private FROM sessions WHERE id = ?1", [session], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    let takes = kind == super::talk::MAIN || kind == super::talk::TEMP || (kind == super::talk::SIDE && !private);
    if !takes {
        return Ok(vec![]);
    }
    let mut out = vec![];
    for a in artifacts {
        if files::usable(conn, *a).is_ok() {
            out.push(add_file(conn, *a, true)?);
        }
    }
    Ok(out)
}

/// A 子对话 made 私密 afterwards: the Inbox copies that came only from it go (library.rs `set_private`, in its step). Only
/// from it = attached in its messages and in no other conversation's, and the copy made when it was attached there
/// (not before: the same file added to the Inbox by hand earlier stays — artifacts are shared by their bytes). The
/// sources taken out.
pub fn drop_private_copies(conn: &Connection, session: i64) -> Result<Vec<i64>, String> {
    let mut st = conn
        .prepare(
            "SELECT k.id FROM kb_sources k
              WHERE k.library_id = (SELECT id FROM kb_libraries WHERE fixed = 'inbox') AND k.kind IN ('file', 'web') AND k.artifact_id IS NOT NULL
                AND EXISTS (SELECT 1 FROM message_attachments a JOIN messages m ON m.id = a.message_id WHERE a.artifact_id = k.artifact_id AND m.session_id = ?1 AND m.created_at <= k.created_at)
                AND NOT EXISTS (SELECT 1 FROM message_attachments a JOIN messages m ON m.id = a.message_id WHERE a.artifact_id = k.artifact_id AND m.session_id <> ?1)",
        )
        .map_err(err)?;
    let ids: Vec<i64> = st.query_map([session], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    for id in &ids {
        remove_source(conn, *id)?;
    }
    Ok(ids)
}

/// A name for a stored copy (empty: its file's again).
pub fn rename_source(conn: &Connection, id: i64, name: &str) -> Result<(), String> {
    let src = source(conn, id)?;
    if !is_copy(&src.kind) {
        return Err("文件夹不能改名".into());
    }
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.chars().count() > 80 {
        return Err("名字最多 80 个字".into());
    }
    let n = (!n.is_empty()).then_some(n);
    conn.execute("UPDATE kb_sources SET name = ?1 WHERE id = ?2 AND name IS NOT ?1", params![n, id]).map(|_| ()).map_err(err)
}

pub fn remove_source(conn: &Connection, id: i64) -> Result<(), String> {
    if conn.execute("DELETE FROM kb_sources WHERE id = ?1", [id]).map_err(err)? == 0 {
        return Err("这个文件夹或网页已经不在知识库里了".into());
    }
    Ok(())
}

pub fn set_cloud(conn: &Connection, id: i64, on: bool) -> Result<(), String> {
    source(conn, id)?;
    conn.execute("UPDATE kb_sources SET cloud = ?1 WHERE id = ?2 AND cloud <> ?1", params![on, id]).map(|_| ()).map_err(err)
}

// ---------- youzi.db: choices ----------

/// The libraries a conversation chose, in library order.
pub fn chosen(conn: &Connection, session: i64) -> Result<Vec<i64>, String> {
    let mut st = conn.prepare("SELECT c.library_id FROM session_libraries c JOIN kb_libraries l ON l.id = c.library_id WHERE c.session_id = ?1 ORDER BY l.sort_order, l.id").map_err(err)?;
    let rows = st.query_map([session], |r| r.get(0)).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// Only the difference is written (so an unchanged choice records nothing).
pub fn set_chosen(conn: &Connection, session: i64, ids: &[i64]) -> Result<(), String> {
    let tx = Tx::begin(conn)?;
    let have: HashSet<i64> = chosen(&tx, session)?.into_iter().collect();
    let want: HashSet<i64> = ids.iter().copied().collect();
    for l in want.difference(&have) {
        library_exists(&tx, *l)?;
        tx.execute("INSERT INTO session_libraries (session_id, library_id) VALUES (?1, ?2)", [session, *l]).map_err(err)?;
    }
    for l in have.difference(&want) {
        tx.execute("DELETE FROM session_libraries WHERE session_id = ?1 AND library_id = ?2", [session, *l]).map_err(err)?;
    }
    tx.commit()
}

/// The composer's 知识库 switch of a conversation.
pub fn set_knowledge(conn: &Connection, session: i64, on: bool) -> Result<(), String> {
    conn.query_row("SELECT id FROM sessions WHERE id = ?1", [session], |r| r.get::<_, i64>(0)).optional().map_err(err)?.ok_or("找不到这个对话，可能已经被删除了")?;
    conn.execute("UPDATE sessions SET knowledge = ?1 WHERE id = ?2 AND knowledge <> ?1", params![on, session]).map(|_| ()).map_err(err)
}

/// A new conversation's switch and libraries (kept on the page until its first question).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub on: bool,
    pub libraries: Vec<i64>,
}

// ---------- what a question searches ----------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scope {
    /// The libraries searched.
    pub libraries: Vec<String>,
    /// Their sources a question may use, each with its library's name.
    pub sources: Vec<(Source, String)>,
    /// Sources left out: not sent to a cloud model.
    pub skipped: Vec<String>,
}

impl Scope {
    pub fn ids(&self) -> HashSet<i64> {
        self.sources.iter().map(|s| s.0.id).collect()
    }
}

/// None when the switch is off or there is no library. `session` None: a draft (`draft`).
pub fn scope(conn: &Connection, session: Option<i64>, draft: Option<&Draft>, cloud: bool) -> Result<Option<Scope>, String> {
    scope_with(conn, session, draft, cloud, false)
}

/// 查知识库: the conversation's 知识库 (skills/ offers it; chat.rs runs it with `kb_tool` / `look`).
pub const TOOL: &str = "pomelo_kb";

const DESCRIPTION: &str = "查用户的知识库（自己的文件夹和保存的网页）。view=search（默认）：按意思找和问题有关的段落，重排后最多 6 段；问到用户自己的资料、文档里的内容时先用它，可以换个说法再查。view=files：列出库里有哪些文件（keyword 按路径里的字筛）。view=outline：看某个文件的目录（每段的编号和开头）；view=read：按段号读这个文件的全文（from、to）；view=find：在这个文件里按字找（keyword）。要知道有哪些文件、要读完整的一份文档时用 files 再 outline / read。图片没有文字，按意思找不到：files 里标着「图片」，view=look 看一张（file 写它的路径；一次一张，要看几张就调用几次）。Word、PowerPoint、PDF 里嵌的图片：view=images 列出，view=look 看（image 写图号，PDF 用 page 看那一页）。";

pub fn tool() -> serde_json::Value {
    use serde_json::json;
    let sd = |d: &str| json!({ "type": "string", "description": d });
    json!({ "type": "function", "function": { "name": TOOL, "description": DESCRIPTION, "parameters": { "type": "object", "properties": {
        "view": { "type": "string", "enum": ["search", "files", "outline", "read", "find", "images", "look"] },
        "query": sd("search：要找什么，一句话说清"),
        "keyword": sd("files：路径里的字；find：要找的字（空格隔开的几个字都要有）"),
        "file": sd("outline / read / find / images / look：文件的路径（files 列出的）"),
        "image": { "type": "integer", "description": "look：图号（images 列出的）" },
        "page": { "type": "integer", "description": "look：PDF 的第几页" },
        "from": { "type": "integer", "description": "read：从第几段（1 开始）" },
        "to": { "type": "integer", "description": "read：到第几段（默认同 from）" }
    }, "required": ["view"] } } })
}

/// What 查知识库 (the skill) may search for a conversation: its libraries whether its switch is on or not.
pub fn tool_scope(conn: &Connection, session: i64, cloud: bool) -> Result<Option<Scope>, String> {
    Ok(scope_with(conn, Some(session), None, cloud, true)?.filter(|s| !s.sources.is_empty()))
}

fn scope_with(conn: &Connection, session: Option<i64>, draft: Option<&Draft>, cloud: bool, always: bool) -> Result<Option<Scope>, String> {
    let (on, own, kind) = match session {
        Some(s) => {
            let (on, kind): (bool, String) =
                conn.query_row("SELECT knowledge, kind FROM sessions WHERE id = ?1", [s], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(err)?.ok_or("找不到这个对话，可能已经被删除了")?;
            (on, chosen(conn, s)?, kind)
        }
        None => (draft.is_some_and(|d| d.on), draft.map(|d| d.libraries.clone()).unwrap_or_default(), String::new()),
    };
    if !on && !always {
        return Ok(None);
    }
    let all = libraries(conn)?;
    let mut ids: Vec<i64> = own.into_iter().filter(|id| all.iter().any(|l| l.id == *id)).collect();
    // 查知识库 in a conversation always has the Inbox (2.0 P6); a 子对话 nothing it didn't choose besides
    let side = kind == super::talk::SIDE;
    let talks = [super::talk::MAIN, super::talk::TEMP, super::talk::SIDE].contains(&kind.as_str());
    if always && talks && !ids.is_empty() {
        ids.extend(all.iter().filter(|l| l.inbox).map(|l| l.id));
    }
    if side && ids.is_empty() {
        if !always {
            return Ok(None);
        }
        ids.extend(all.iter().filter(|l| l.inbox).map(|l| l.id));
    }
    let picked: Vec<&Library> = all.iter().filter(|l| ids.is_empty() || ids.contains(&l.id)).collect();
    if picked.is_empty() {
        return Ok(None);
    }
    let mut out = Scope { libraries: picked.iter().map(|l| l.name.clone()).collect(), ..Default::default() };
    for s in sources(conn, None)? {
        let Some(l) = picked.iter().find(|l| l.id == s.library_id) else { continue };
        if cloud && !s.cloud {
            out.skipped.push(s.name.clone());
        } else if !s.deleted {
            out.sources.push((s, l.name.clone()));
        }
    }
    Ok(Some(out))
}

// ---------- search.db: what the folders hold ----------

#[derive(Debug, Clone, PartialEq)]
pub struct Doc {
    pub id: i64,
    pub source_id: i64,
    /// Relative to the folder; "" for a web page.
    pub path: String,
    pub size: i64,
    pub mtime: i64,
    /// What its passages were made from.
    pub sha256: Option<String>,
    pub model: Option<String>,
    /// Its passages match the size and mtime last seen.
    pub fresh: bool,
    /// The file as last seen couldn't be read.
    pub error: Option<String>,
}

const DOC_COLS: &str = "id, source_id, path, size, mtime, sha256, model, fresh, error";

fn doc_row(r: &rusqlite::Row) -> rusqlite::Result<Doc> {
    Ok(Doc { id: r.get(0)?, source_id: r.get(1)?, path: r.get(2)?, size: r.get(3)?, mtime: r.get(4)?, sha256: r.get(5)?, model: r.get(6)?, fresh: r.get(7)?, error: r.get(8)? })
}

/// Needs (re)building for `?1` (the embedding model): changed since, or never made with it.
/// What still needs building (images never do).
const PENDING: &str = "(NOT (lower(path) GLOB '*.png' OR lower(path) GLOB '*.jpg' OR lower(path) GLOB '*.jpeg' OR lower(path) GLOB '*.gif' OR lower(path) GLOB '*.webp' OR lower(path) GLOB '*.heic' OR lower(path) GLOB '*.heif') AND (fresh = 0 OR (error IS NULL AND (model IS NULL OR model <> ?1))))";

fn id_list(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

pub fn docs(search: &Connection, source: i64) -> Result<Vec<Doc>, String> {
    let mut st = search.prepare(&format!("SELECT {DOC_COLS} FROM kb_docs WHERE source_id = ?1 ORDER BY path")).map_err(err)?;
    let rows = st.query_map([source], doc_row).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

pub fn next_pending(search: &Connection, sources: &[i64], model: &str) -> Result<Option<Doc>, String> {
    if sources.is_empty() {
        return Ok(None);
    }
    search
        .query_row(&format!("SELECT {DOC_COLS} FROM kb_docs WHERE source_id IN ({}) AND {PENDING} ORDER BY source_id, path LIMIT 1", id_list(sources)), [model], doc_row)
        .optional()
        .map_err(err)
}

/// A readable file seen in a folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub path: String,
    pub size: i64,
    pub mtime: i64,
}

fn skipped_dir(name: &str) -> bool {
    name == "node_modules" || name.rsplit_once('.').is_some_and(|(_, ext)| PACKAGES.contains(&ext.to_lowercase().as_str()))
}

/// The folder's readable files (subfolders too, by level), and whether there were more than MAX_FILES.
pub fn walk(folder: &Path) -> Result<(Vec<Seen>, bool), String> {
    if !std::fs::metadata(folder).is_ok_and(|m| m.is_dir()) {
        return Err("找不到这个文件夹".into());
    }
    let mut out = vec![];
    let mut queue: VecDeque<PathBuf> = VecDeque::from([PathBuf::new()]);
    while let Some(rel) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(folder.join(&rel)) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let Some(name) = e.file_name().to_str().map(String::from) else { continue };
            if name.starts_with('.') || name.starts_with("~$") {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue }; // a symlink is neither a file nor a folder here
            let r = rel.join(&name);
            if ft.is_dir() {
                if !skipped_dir(&name) {
                    queue.push_back(r);
                }
                continue;
            }
            let ext = name.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
            if !ft.is_file() || !(READABLE.contains(&ext.as_str()) || IMAGES.contains(&ext.as_str())) {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if meta.len() == 0 || meta.len() > files::MAX_BYTES {
                continue;
            }
            let mtime = mtime_of(&meta);
            out.push(Seen { path: r.to_string_lossy().to_string(), size: meta.len() as i64, mtime });
            if out.len() >= MAX_FILES {
                return Ok((out, true));
            }
        }
    }
    Ok((out, false))
}

/// What a scan found in one source: new files are added, changed ones become pending, gone ones go.
/// Returns whether anything changed.
pub fn apply_scan(search: &Connection, source: i64, seen: &[Seen]) -> Result<bool, String> {
    let tx = Tx::begin(search)?;
    let have: HashMap<String, (i64, i64, i64)> = docs(&tx, source)?.into_iter().map(|d| (d.path, (d.id, d.size, d.mtime))).collect();
    let mut changed = false;
    for s in seen {
        match have.get(&s.path) {
            None => {
                tx.execute("INSERT INTO kb_docs (source_id, path, size, mtime) VALUES (?1, ?2, ?3, ?4)", params![source, s.path, s.size, s.mtime]).map_err(err)?;
                changed = true;
            }
            Some((id, size, mtime)) if (*size, *mtime) != (s.size, s.mtime) => {
                tx.execute("UPDATE kb_docs SET size = ?1, mtime = ?2, fresh = 0 WHERE id = ?3", params![s.size, s.mtime, id]).map_err(err)?;
                changed = true;
            }
            Some(_) => {}
        }
    }
    let now: HashSet<&str> = seen.iter().map(|s| s.path.as_str()).collect();
    for (path, (id, _, _)) in &have {
        if !now.contains(path.as_str()) {
            tx.execute("DELETE FROM kb_docs WHERE id = ?1", [id]).map_err(err)?;
            changed = true;
        }
    }
    tx.commit()?;
    Ok(changed)
}

/// A web page is one doc; its size stands for its copy.
pub fn ensure_web(search: &Connection, source: i64, size: i64) -> Result<(), String> {
    apply_scan(search, source, &[Seen { path: String::new(), size, mtime: 0 }]).map(|_| ())
}

/// Drops what gone sources (and deleted web pages) left behind.
pub fn keep_sources(search: &Connection, keep: &HashSet<i64>) -> Result<(), String> {
    let have: Vec<i64> = {
        let mut st = search.prepare("SELECT DISTINCT source_id FROM kb_docs").map_err(err)?;
        let rows = st.query_map([], |r| r.get(0)).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)?
    };
    for s in have.into_iter().filter(|s| !keep.contains(s)) {
        search.execute("DELETE FROM kb_docs WHERE source_id = ?1", [s]).map_err(err)?;
    }
    Ok(())
}

/// 重新建立: every file is read and embedded again.
pub fn force(search: &Connection, source: i64) -> Result<(), String> {
    let tx = Tx::begin(search)?;
    tx.execute("DELETE FROM kb_chunks WHERE doc_id IN (SELECT id FROM kb_docs WHERE source_id = ?1)", [source]).map_err(err)?;
    tx.execute("UPDATE kb_docs SET fresh = 0, sha256 = NULL, model = NULL, error = NULL WHERE source_id = ?1", [source]).map_err(err)?;
    tx.commit()
}

/// A passage made for a doc.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub segment: i64,
    pub label: String,
    pub content: String,
    /// int8 (vectors::to_blob).
    pub vector: Vec<u8>,
}

/// Passage vectors a doc has for `model`, by (label, text).
pub fn old_vectors(search: &Connection, doc: i64) -> Result<HashMap<(String, String), Vec<u8>>, String> {
    let mut st = search.prepare("SELECT label, content, vector FROM kb_chunks WHERE doc_id = ?1").map_err(err)?;
    let rows = st.query_map([doc], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?))).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// Its new passages; current only if the file is still as it was when read (a scan may have seen it
/// change meanwhile).
pub fn save(search: &Connection, doc: &Doc, sha: &str, model: &str, made: &[Made]) -> Result<(), String> {
    let tx = Tx::begin(search)?;
    tx.execute("DELETE FROM kb_chunks WHERE doc_id = ?1", [doc.id]).map_err(err)?;
    {
        let mut st = tx.prepare("INSERT INTO kb_chunks (doc_id, ordinal, segment, label, content, vector) VALUES (?1, ?2, ?3, ?4, ?5, ?6)").map_err(err)?;
        for (i, m) in made.iter().enumerate() {
            st.execute(params![doc.id, i as i64, m.segment, m.label, m.content, m.vector]).map_err(err)?;
        }
    }
    tx.execute("UPDATE kb_docs SET sha256 = ?1, model = ?2, error = NULL, fresh = (size = ?3 AND mtime = ?4) WHERE id = ?5", params![sha, model, doc.size, doc.mtime, doc.id]).map_err(err)?;
    tx.commit()
}

/// The file couldn't be read: no passages until it changes.
pub fn fail(search: &Connection, doc: &Doc, error: &str) -> Result<(), String> {
    let tx = Tx::begin(search)?;
    tx.execute("DELETE FROM kb_chunks WHERE doc_id = ?1", [doc.id]).map_err(err)?;
    tx.execute("UPDATE kb_docs SET sha256 = NULL, model = NULL, error = ?1, fresh = (size = ?2 AND mtime = ?3) WHERE id = ?4", params![error, doc.size, doc.mtime, doc.id]).map_err(err)?;
    tx.commit()
}

/// Touched but the same bytes: its passages stay.
pub fn unchanged(search: &Connection, doc: &Doc) -> Result<(), String> {
    search.execute("UPDATE kb_docs SET fresh = (size = ?1 AND mtime = ?2) WHERE id = ?3", params![doc.size, doc.mtime, doc.id]).map(|_| ()).map_err(err)
}

// ---------- building ----------

/// What a doc reads as: its name, sha256 and text.
pub type Read = (String, String, Vec<Segment>);

/// A folder's file (or a web page's copy) as text, and how many of a PDF's pages still wait for 本机识别.
/// Err: it can't be read (kept as its error).
pub fn read_doc(youzi: &Connection, scans: &Scans, src: &Source, doc: &Doc) -> Result<(Read, usize), String> {
    if is_copy(&src.kind) {
        let id = src.artifact_id.ok_or("副本不见了")?;
        files::usable(youzi, id)?;
        let sha: String = youzi.query_row("SELECT sha256 FROM artifacts WHERE id = ?1", [id], |r| r.get(0)).map_err(err)?;
        return Ok(((src.name.clone(), sha, files::segments(youzi, id)?), 0));
    }
    read_file(scans, src, &doc.path)
}

/// A folder's file as the knowledge base reads it (slow: off the main thread): a PDF with the pages 本机识别
/// has done so far (its `sha` is what the passages are made from, scans.rs), and how many still wait.
pub fn read_file(scans: &Scans, src: &Source, rel: &str) -> Result<(Read, usize), String> {
    let full = file_path(src, rel)?;
    if !scans::is_pdf(rel) {
        let p = files::read(&full, true)?;
        return Ok(((p.name, p.sha256, p.segments), 0));
    }
    let data = files::checked_bytes(&full)?;
    let name = full.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let t = scans.read(&data)?;
    Ok(((name, t.made_from, t.segments), t.waiting))
}

/// Before embedding a library PDF: its waiting pages go into the queue (or it leaves it); the error to keep
/// when there is nothing to embed yet.
pub fn before_embed(scans: &Scans, src: &Source, doc: &Doc, read: &Read, waiting: usize) -> Result<Option<&'static str>, String> {
    if src.kind != "folder" || !scans::is_pdf(&doc.path) {
        return Ok(None);
    }
    let sha = read.1.split('+').next().unwrap_or(&read.1);
    if waiting > 0 {
        scans.queue(src.id, &doc.path, Some(sha))?;
    } else {
        scans.unqueue(src.id, &doc.path)?;
    }
    Ok(read.2.is_empty().then_some(if waiting > 0 { scans::WAITING } else { scans::NOTHING }))
}

/// After saving a PDF that was read while pages waited (`queued`: still is): if 本机识别 finished it
/// meanwhile, build it again.
pub fn after_save(search: &Connection, doc: &Doc, waiting: usize, queued: bool) -> Result<(), String> {
    if waiting > 0 && !queued {
        search.execute("UPDATE kb_docs SET fresh = 0 WHERE id = ?1", [doc.id]).map_err(err)?;
    }
    Ok(())
}

/// A file of a folder source, refusing anything that would leave the folder.
pub fn file_path(src: &Source, rel: &str) -> Result<PathBuf, String> {
    let root = src.path.as_deref().ok_or("这不是文件夹")?;
    let r = Path::new(rel);
    if rel.is_empty() || r.is_absolute() || r.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err("文件路径无效".into());
    }
    Ok(Path::new(root).join(r))
}

/// The passages of a doc's text, reusing `old` vectors (by label and text); Ok(Err) = the doc can't be
/// indexed (too long, a passage the service won't take); Err = the service failed.
pub async fn embed_doc(rt: &Runtime, model: &ServiceModel, name: &str, segs: &[Segment], old: &HashMap<(String, String), Vec<u8>>) -> Result<Result<Vec<Made>, String>, String> {
    let labels: HashMap<i64, String> = segs.iter().map(|s| (s.ordinal, s.label())).collect();
    let label = |p: &Piece| labels.get(&p.segment).cloned().unwrap_or_default();
    let mut list = index::pieces(segs);
    let too_long = || format!("太长了（超过 {} 段），没有建立索引", index::MAX_CHUNKS);
    if list.is_empty() {
        return Ok(Err("没有可以建立索引的文字".into()));
    }
    if list.len() > index::MAX_CHUNKS {
        return Ok(Err(too_long()));
    }
    let mut made: Vec<Made> = vec![];
    let mut start = 0;
    while start < list.len() {
        let reuse = |p: &Piece| old.get(&(label(p), p.content.clone())).cloned();
        if let Some(v) = reuse(&list[start]) {
            let p = &list[start];
            made.push(Made { segment: p.segment, label: label(p), content: p.content.clone(), vector: v });
            start += 1;
            continue;
        }
        let mut end = start;
        while end < list.len() && end - start < 16 && reuse(&list[end]).is_none() {
            end += 1;
        }
        let texts: Vec<String> = list[start..end].iter().map(|p| format!("{name} · {}\n{}", label(p), p.content)).collect();
        match embed::embed(rt, model, &texts, Input::Document).await {
            Ok(vs) => {
                for (p, v) in list[start..end].iter().zip(vs) {
                    made.push(Made { segment: p.segment, label: label(p), content: p.content.clone(), vector: vectors::to_blob(&vectors::quantize(&v)) });
                }
                start = end;
            }
            Err(EmbedError::TooLong) => {
                let halves: Vec<Piece> = list[start..end].iter().flat_map(|p| index::halve(&p.content).into_iter().map(move |c| Piece { segment: p.segment, content: c })).collect();
                if halves.len() <= end - start {
                    return Ok(Err("有一段文字没法建立索引".into()));
                }
                list.splice(start..end, halves);
                if list.len() > index::MAX_CHUNKS {
                    return Ok(Err(too_long()));
                }
            }
            Err(EmbedError::Failed(m)) => return Err(m),
        }
    }
    Ok(Ok(made))
}

/// Builds one pending doc. Err: the embedding service failed (the build stops).
async fn build_doc(app: &AppHandle, model: &ServiceModel, doc: &Doc, src: &Source) -> Result<(), String> {
    let st = app.state::<AppState>();
    let scans = &st.youzi.scans;
    let read = if is_copy(&src.kind) {
        st.youzi.with_db(|c| Ok(read_doc(c, scans, src, doc)))?
    } else {
        let (sc, s, d) = (scans.clone(), src.clone(), doc.clone());
        tauri::async_runtime::spawn_blocking(move || read_file(&sc, &s, &d.path)).await.map_err(|e| e.to_string())?
    };
    let (read, waiting) = match read {
        Ok(r) => r,
        Err(e) => return st.search.with_db(|c| fail(c, doc, &e)),
    };
    let scan = before_embed(scans, src, doc, &read, waiting)?;
    if waiting > 0 {
        scans::wake(app);
    }
    let (name, sha, segs) = read;
    let r = if let Some(e) = scan {
        st.search.with_db(|c| fail(c, doc, e))
    } else if doc.error.is_none() && doc.sha256.as_deref() == Some(sha.as_str()) && doc.model.as_deref() == Some(model.key.as_str()) {
        st.search.with_db(|c| unchanged(c, doc))
    } else {
        let old = if doc.model.as_deref() == Some(model.key.as_str()) { st.search.with_db(|c| old_vectors(c, doc.id))? } else { HashMap::new() };
        match embed_doc(&st.youzi.runtime, model, &name, &segs, &old).await? {
            Ok(made) => st.search.with_db(|c| save(c, doc, &sha, &model.key, &made)),
            Err(e) => st.search.with_db(|c| fail(c, doc, &e)),
        }
    };
    r?;
    let queued = waiting > 0 && scans.is_queued(doc.source_id, &doc.path)?;
    st.search.with_db(|c| after_save(c, doc, waiting, queued))
}

/// Builds the pending docs of `sources` until none is left. `start`: may start 8081; otherwise only
/// while it runs anyway. Err: the embedding service failed.
async fn drain(app: &AppHandle, sources: &HashSet<i64>, start: bool) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut model: Option<ServiceModel> = None;
    loop {
        let srcs: Vec<Source> = st.youzi.with_db(|c| sources_of(c, sources))?;
        let ids: Vec<i64> = srcs.iter().map(|s| s.id).collect();
        let key = embed::model(&st.youzi);
        if key.is_empty() {
            return Err("模型清单里没有向量模型".into());
        }
        let Some(doc) = st.search.with_db(|c| next_pending(c, &ids, &key))? else { return Ok(()) };
        let m = match &model {
            Some(m) if m.key == key => m.clone(),
            _ if start => embed::prepare(app).await?,
            _ if st.youzi.runtime.service_status(Svc::Embedding).state == ServiceState::Running => st.youzi.runtime.service_model(Svc::Embedding).ok_or("模型清单里没有向量模型")?,
            _ => return Ok(()), // waits until a question needs it
        };
        model = Some(m.clone());
        let Some(src) = srcs.iter().find(|s| s.id == doc.source_id) else { return Ok(()) };
        st.youzi.kb.lock().current = Some(src.id);
        build_doc(app, &m, &doc, src).await?;
    }
}

fn sources_of(youzi: &Connection, ids: &HashSet<i64>) -> Result<Vec<Source>, String> {
    Ok(sources(youzi, None)?.into_iter().filter(|s| ids.contains(&s.id) && !s.deleted).collect())
}

// ---------- jobs ----------

#[derive(Default)]
struct Inner {
    /// Sources a build should go through, and whether it may start 8081.
    want: HashSet<i64>,
    start: bool,
    /// The source being built now.
    current: Option<i64>,
    /// From the last scan: folders that can't be found, and those with more than MAX_FILES files.
    missing: HashSet<i64>,
    truncated: HashSet<i64>,
    /// The last build stopped on this (the embedding service).
    error: Option<String>,
}

#[derive(Default)]
pub struct Jobs {
    inner: Mutex<Inner>,
    build: tokio::sync::Mutex<()>,
    scanning: AtomicBool,
}

impl Jobs {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn finished(&self, done: &HashSet<i64>, r: &Result<(), String>) {
        let mut g = self.lock();
        g.current = None;
        g.want.retain(|s| !done.contains(s));
        if g.want.is_empty() {
            g.start = false;
        }
        g.error = r.clone().err();
    }
}

/// Asks for `sources` to be built in the background.
pub fn request(app: &AppHandle, sources: &[i64], start: bool) {
    {
        let st = app.state::<AppState>();
        let mut g = st.youzi.kb.lock();
        g.want.extend(sources);
        g.start |= start;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move { run(&app).await });
}

async fn run(app: &AppHandle) {
    let jobs = &app.state::<AppState>().youzi.kb;
    loop {
        let Ok(guard) = jobs.build.try_lock() else { return }; // the running build takes the new wants
        let (want, start) = {
            let g = jobs.lock();
            (g.want.clone(), g.start)
        };
        if want.is_empty() {
            return;
        }
        let r = drain(app, &want, start).await;
        jobs.finished(&want, &r);
        drop(guard);
        if jobs.lock().want.is_empty() {
            return;
        }
    }
}

/// Before a question: builds what the scope still needs (starting 8081). While another build runs,
/// the question uses what is ready (and the build takes these sources too).
pub async fn prepare(app: &AppHandle, scope: &Scope) -> Result<(), String> {
    let ids = scope.ids();
    let jobs = &app.state::<AppState>().youzi.kb;
    let Ok(guard) = jobs.build.try_lock() else {
        request(app, &ids.into_iter().collect::<Vec<_>>(), true);
        return Ok(());
    };
    let r = drain(app, &ids, true).await;
    jobs.finished(&ids, &r);
    drop(guard);
    if !jobs.lock().want.is_empty() {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { run(&app).await });
    }
    r
}

/// Compares every folder with what search.db saw, then builds the changes if 8081 runs anyway.
pub async fn scan(app: &AppHandle) {
    let st = app.state::<AppState>();
    if st.youzi.kb.scanning.swap(true, Ordering::SeqCst) {
        return;
    }
    let app2 = app.clone();
    let ids = tauri::async_runtime::spawn_blocking(move || scan_now(&app2)).await.ok().and_then(Result::ok);
    st.youzi.kb.scanning.store(false, Ordering::SeqCst);
    if let Some(ids) = ids {
        if st.youzi.runtime.service_status(Svc::Embedding).state == ServiceState::Running {
            request(app, &ids, false);
        }
    }
}

fn scan_now(app: &AppHandle) -> Result<Vec<i64>, String> {
    let st = app.state::<AppState>();
    let srcs = st.youzi.with_db(|c| sources(c, None))?;
    let keep: HashSet<i64> = srcs.iter().filter(|s| !s.deleted).map(|s| s.id).collect();
    st.search.with_db(|c| keep_sources(c, &keep))?;
    st.youzi.scans.keep_sources(&keep)?;
    let (mut missing, mut truncated) = (HashSet::new(), HashSet::new());
    for s in srcs.iter().filter(|s| !s.deleted) {
        match (&s.path, s.artifact_id) {
            (Some(p), _) => match walk(Path::new(p)) {
                Ok((seen, cut)) => {
                    st.search.with_db(|c| apply_scan(c, s.id, &seen))?;
                    if cut {
                        truncated.insert(s.id);
                    }
                }
                Err(_) => {
                    missing.insert(s.id);
                }
            },
            (None, Some(a)) => {
                let size: i64 = st.youzi.with_db(|c| c.query_row("SELECT byte_count FROM artifacts WHERE id = ?1", [a], |r| r.get(0)).map_err(err))?;
                st.search.with_db(|c| ensure_web(c, s.id, size))?;
            }
            _ => {}
        }
    }
    let mut g = st.youzi.kb.lock();
    (g.missing, g.truncated) = (missing, truncated);
    Ok(keep.into_iter().collect())
}

/// Scans, then builds one source (it was just added or asked to be rebuilt), starting 8081.
pub(crate) fn scan_and_build(app: &AppHandle, source: i64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        scan(&app).await;
        request(&app, &[source], true);
    });
}

// ---------- retrieval ----------

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub source: i64,
    pub path: String,
    pub segment: i64,
    pub label: String,
    pub content: String,
    pub score: f32,
}

/// The `keep` passages of `sources` (made with `model`) most like `question`, scoring ≥ `min`.
#[cfg(test)]
pub fn similar(search: &Connection, sources: &[i64], model: &str, question: &[f32], keep: usize, min: f32) -> Result<Vec<Hit>, String> {
    similar_under(search, sources, model, question, keep, min, "")
}

/// `similar` among the files whose path (relative to their folder) starts with `prefix` ("": all).
pub fn similar_under(search: &Connection, sources: &[i64], model: &str, question: &[f32], keep: usize, min: f32, prefix: &str) -> Result<Vec<Hit>, String> {
    if sources.is_empty() || keep == 0 {
        return Ok(vec![]);
    }
    let q = vectors::quantize(question);
    let mut st = search
        .prepare(&format!("SELECT d.source_id, d.path, k.segment, k.label, k.content, k.vector FROM kb_chunks k JOIN kb_docs d ON d.id = k.doc_id WHERE d.model = ?1 AND substr(d.path, 1, length(?2)) = ?2 AND d.source_id IN ({}) ORDER BY d.id, k.ordinal", id_list(sources)))
        .map_err(err)?;
    let mut rows = st.query([model, prefix]).map_err(err)?;
    let mut hits: Vec<Hit> = vec![];
    while let Some(r) = rows.next().map_err(err)? {
        let blob: Vec<u8> = r.get(5).map_err(err)?;
        let Some(v) = vectors::from_blob(&blob).filter(|v| v.values.len() == q.values.len()) else { continue };
        let score = vectors::dot(&q.values, &v.values) as f32 * q.scale * v.scale;
        if score < min {
            continue;
        }
        hits.push(Hit { source: r.get(0).map_err(err)?, path: r.get(1).map_err(err)?, segment: r.get(2).map_err(err)?, label: r.get(3).map_err(err)?, content: r.get(4).map_err(err)?, score });
    }
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(keep);
    Ok(hits)
}

/// A hit as a passage of the question (labelled 「文件名 · 第 3 页」).
fn passage(h: &Hit, scope: &Scope) -> Passage {
    let (src, library) = scope.sources.iter().find(|s| s.0.id == h.source).map_or((None, String::new()), |(s, l)| (Some(s), l.clone()));
    let name = if h.path.is_empty() { src.map_or_else(|| "网页".into(), |s| s.name.clone()) } else { folder_name(&h.path) };
    let label = if h.label.is_empty() { name } else { format!("{name} · {}", h.label) };
    Passage {
        artifact_id: src.and_then(|s| s.artifact_id).unwrap_or(0),
        segment_ordinal: h.segment,
        label,
        content: h.content.clone(),
        kb: Some(KbRef { source: h.source, path: h.path.clone(), library }),
    }
}

/// Passages for a question; an error means 8081 couldn't be used.
pub async fn retrieve(app: &AppHandle, question: &str, scope: &Scope) -> Result<Vec<Passage>, String> {
    retrieve_under(app, question, scope, "").await
}

/// `retrieve` among the files under `prefix` (a sub-folder like "seek-lenovo/"; Seeker's 公司资料).
pub async fn retrieve_under(app: &AppHandle, question: &str, scope: &Scope, prefix: &str) -> Result<Vec<Passage>, String> {
    if scope.sources.is_empty() {
        return Ok(vec![]);
    }
    prepare(app, scope).await?;
    let st = app.state::<AppState>();
    let model = embed::prepare(app).await?;
    let q = embed::embed(&st.youzi.runtime, &model, &[question.to_string()], Input::PassageQuery).await.map_err(String::from)?.pop().ok_or("向量服务没有返回问题的向量。")?;
    let ids: Vec<i64> = scope.ids().into_iter().collect();
    let pool: Vec<Passage> = st.search.with_db(|c| similar_under(c, &ids, &model.key, &q, index::POOL, index::POOL_MIN, prefix))?.iter().map(|h| passage(h, scope)).collect();
    // v0.4: the rerank model picks from a wider pool; without it, similarity alone
    match super::rerank::pick(app, question, &pool, |p| format!("{}\n{}", p.label, p.content), index::LIMIT).await {
        Some(picked) => Ok(picked),
        None => Ok(st.search.with_db(|c| similar_under(c, &ids, &model.key, &q, index::LIMIT, index::MIN_SCORE, prefix))?.iter().map(|h| passage(h, scope)).collect()),
    }
}

/// 查知识库 (pomelo_kb): passages for the model's own query, numbered as sources.
pub async fn search_tool(app: &AppHandle, scope: &Scope, sources: &mut super::cite::Sources, arguments: &str, budget: i64) -> super::data::Answer {
    let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();
    let q = args["query"].as_str().unwrap_or("").trim().to_string();
    let answer = |label: String, state: &'static str, text: String| super::data::Answer { module: None, label, state, text, records: vec![] };
    if q.is_empty() {
        return answer("查知识库 · 没有要找的".into(), "failed", "没查：query 不能为空。".into());
    }
    let short: String = q.chars().take(20).collect();
    let found = match retrieve(app, &q, scope).await {
        Ok(p) => p,
        Err(e) => return answer(format!("查知识库「{short}」· 没查成"), "failed", format!("没查成：{e}")),
    };
    let mut lines = vec![if found.is_empty() { format!("知识库（{}）里没找到和「{q}」有关的。", scope.libraries.join("、")) } else { format!("知识库（{}）里和「{q}」有关的：", scope.libraries.join("、")) }];
    let mut used = super::context::estimate(&lines[0]);
    for p in &found {
        let n = sources.knowledge(p);
        let line = format!("【[{n}] {}】\n{}", p.label, p.content);
        let cost = super::context::estimate(&line);
        if used + cost > budget {
            break;
        }
        used += cost;
        lines.push(line);
    }
    answer(format!("查知识库「{short}」· {} 段", lines.len() - 1), "ok", lines.join("\n\n"))
}

/// 查知识库 (`pomelo_kb`) by its `view`: search (default), files, or one file read whole (outline /
/// read / find).
pub async fn kb_tool(app: &AppHandle, scope: &Scope, sources: &mut super::cite::Sources, arguments: &str, budget: i64) -> super::data::Answer {
    let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();
    match args["view"].as_str().unwrap_or("search") {
        "files" => app.state::<AppState>().search.with_db(|c| files_view(c, scope, &args, budget)).unwrap_or_else(|e| browse_failed("文件", &e)),
        "outline" | "read" | "find" => browse(app, scope, sources, &args, budget).await,
        "images" => images(app, scope, &args).await,
        "look" => browse_failed("看图", "只有云端模型能看图片（现在用的是本地模型，告诉用户换云端模型再问）"),
        _ => search_tool(app, scope, sources, arguments, budget).await,
    }
}

fn browse_failed(what: &str, why: &str) -> super::data::Answer {
    super::data::Answer { module: None, label: format!("知识库 · {what} · 没查成"), state: "failed", text: format!("没查成：{why}"), records: vec![] }
}

/// A file of the scope as 查知识库 lists it: 「文件夹名/相对路径」, a web page by its title.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub source: Source,
    pub library: String,
    pub path: String,
    pub shown: String,
    pub size: i64,
    /// Last modified (local date).
    pub date: String,
    pub error: Option<String>,
}

/// Every file the scope's sources hold (as last scanned), in order.
pub fn listed(search: &Connection, scope: &Scope) -> Result<Vec<Listed>, String> {
    let mut out = vec![];
    let mut st = search.prepare("SELECT path, size, date(mtime / 1000000000, 'unixepoch', 'localtime'), error FROM kb_docs WHERE source_id = ?1 ORDER BY path").map_err(err)?;
    for (src, library) in &scope.sources {
        let rows = st.query_map([src.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?))).map_err(err)?;
        for row in rows {
            let (path, size, date, error) = row.map_err(err)?;
            let shown = if is_copy(&src.kind) { src.name.clone() } else { format!("{}/{path}", src.name) };
            out.push(Listed { source: src.clone(), library: library.clone(), path, shown, size, date: date.unwrap_or_default(), error });
        }
    }
    Ok(out)
}

fn size_text(b: i64) -> String {
    if b >= 1 << 20 { format!("{:.1} MB", b as f64 / 1048576.0) } else { format!("{} KB", (b + 1023) / 1024) }
}

/// `view=files`: what the libraries hold, those with every word of `keyword` in their path.
pub fn files_view(search: &Connection, scope: &Scope, args: &serde_json::Value, budget: i64) -> Result<super::data::Answer, String> {
    let words: Vec<String> = args["keyword"].as_str().unwrap_or("").split_whitespace().map(str::to_lowercase).collect();
    let all = listed(search, scope)?;
    let hits: Vec<&Listed> = all.iter().filter(|l| words.iter().all(|w| l.shown.to_lowercase().contains(w.as_str()))).collect();
    let libs = scope.libraries.join("、");
    let head = if words.is_empty() { format!("知识库（{libs}）里一共 {} 个文件（路径用在 view=outline / read / find 的 file 里）：", all.len()) } else { format!("知识库（{libs}）里路径含「{}」的文件 {} 个：", words.join(" "), hits.len()) };
    let mut lines = vec![head];
    let mut used = super::context::estimate(&lines[0]);
    for (i, l) in hits.iter().enumerate() {
        let kind = if l.source.kind == "web" {
            "网页".to_string()
        } else if l.source.kind == "file" {
            Path::new(&l.source.name).extension().map_or("文件".into(), |e| e.to_string_lossy().to_uppercase())
        } else if is_image(&l.path) {
            "图片，用 look 看".to_string()
        } else if is_scan(l.error.as_deref()) {
            // (the pdf_* tools named only when the engine's list has them)
            let cat = super::skills::enginekit::known();
            match (l.error.as_deref() == Some(scans::WAITING), cat.has("pdf_read"), cat.has("pdf_render")) {
                (true, true, _) => "扫描件，还在本机识别，可以用 pdf_read 读".to_string(),
                (true, false, _) => "扫描件，还在本机识别".to_string(),
                (false, _, true) => "扫描件，没认出字，用 pdf_render 按页看".to_string(),
                (false, _, false) => "扫描件，没认出字，用 look 按页看".to_string(),
            }
        } else {
            Path::new(&l.path).extension().map_or("文件".into(), |e| e.to_string_lossy().to_uppercase())
        };
        let broken = l.error.as_deref().filter(|e| !is_scan(Some(e))).map(|e| format!(" · 读不了：{e}")).unwrap_or_default();
        let line = format!("- {}（{kind} · {} · {}{broken}）", l.shown, size_text(l.size), l.date);
        if used + super::context::estimate(&line) > budget {
            lines.push(format!("……还有 {} 个没列出，可以用 keyword 缩小", hits.len() - i));
            break;
        }
        used += super::context::estimate(&line);
        lines.push(line);
    }
    let label = if words.is_empty() { format!("知识库 · 文件（{} 个）", all.len()) } else { format!("知识库 · 找文件「{}」· {} 个", words.join(" "), hits.len()) };
    Ok(super::data::Answer { module: None, label, state: "ok", text: lines.join("\n"), records: vec![] })
}

/// The listed file `file` names: its listed path, its path in the folder, or its file name.
pub fn pick<'a>(all: &'a [Listed], file: &str) -> Result<&'a Listed, String> {
    let want = file.trim().trim_start_matches('/');
    if want.is_empty() {
        return Err("file 写文件的路径（view=files 列出的）".into());
    }
    if let Some(l) = all.iter().find(|l| l.shown == want || l.path == want) {
        return Ok(l);
    }
    let name = |l: &Listed| l.shown.rsplit('/').next().unwrap_or(&l.shown).to_string();
    let found: Vec<&Listed> = all.iter().filter(|l| name(l) == want).collect();
    let found = if found.is_empty() { all.iter().filter(|l| l.shown.contains(want)).collect() } else { found };
    match found.as_slice() {
        [one] => Ok(one),
        [] => Err(format!("知识库里没有「{want}」（用 view=files 看有哪些）")),
        many => Err(format!("有 {} 个文件对得上，file 写完整的路径：{}", many.len(), many.iter().take(8).map(|l| l.shown.as_str()).collect::<Vec<_>>().join("、"))),
    }
}

/// The file's text, fresh: a folder's file from disk (whole tables), a web page from its copy.
pub fn whole(youzi: &Connection, scans: &Scans, l: &Listed) -> Result<Read, String> {
    if let Some(e) = &l.error {
        return Err(format!("这个文件读不了：{e}"));
    }
    if is_copy(&l.source.kind) {
        let id = l.source.artifact_id.ok_or("副本不见了")?;
        files::usable(youzi, id)?;
        return Ok((l.source.name.clone(), String::new(), files::segments(youzi, id)?));
    }
    Ok(read_file(scans, &l.source, &l.path)?.0)
}

/// `view=outline` / `read` / `find` over a file read whole; what is read is numbered as 知识库 passages
/// (its citation opens the file).
pub fn whole_view(l: &Listed, read: Read, sources: &mut super::cite::Sources, args: &serde_json::Value, budget: i64) -> super::data::Answer {
    let (name, _, segs) = read;
    if segs.is_empty() {
        return browse_failed(&format!("《{name}》"), "没有可以读的文字");
    }
    let budget = budget.min(super::data::MAX_RESULT * 2);
    let kb = KbRef { source: l.source.id, path: l.path.clone(), library: l.library.clone() };
    let artifact = if is_copy(&l.source.kind) { l.source.artifact_id.unwrap_or(0) } else { 0 };
    let mut cite = |s: &Segment, label: &str, content: &str| sources.knowledge(&Passage { artifact_id: artifact, segment_ordinal: s.ordinal, label: label.into(), content: content.into(), kb: Some(kb.clone()) });
    use super::skills::files as views;
    match args["view"].as_str().unwrap_or("outline") {
        "read" => views::read_view("知识库", &name, &segs, args, budget, &mut cite),
        "find" => views::find_view("知识库", &[(name.as_str(), segs.as_slice())], args, budget, &mut |_, s, label, snippet| cite(s, label, snippet)),
        _ => {
            let mut text = views::outline(&name, &segs, 40);
            if super::context::estimate(&text) > budget {
                text = format!("{}\n……（目录太长，后面没给）", text.chars().take((budget * 2) as usize).collect::<String>());
            }
            super::data::Answer { module: None, label: format!("知识库 · 《{name}》的目录"), state: "ok", text, records: vec![] }
        }
    }
}

/// One file of the scope read whole (a folder's file is read off the main thread).
async fn browse(app: &AppHandle, scope: &Scope, sources: &mut super::cite::Sources, args: &serde_json::Value, budget: i64) -> super::data::Answer {
    let st = app.state::<AppState>();
    let file = args["file"].as_str().unwrap_or("").to_string();
    let l = match st.search.with_db(|c| listed(c, scope)).and_then(|all| pick(&all, &file).cloned()) {
        Ok(l) => l,
        Err(e) => return browse_failed(&format!("「{}」", file.chars().take(30).collect::<String>()), &e),
    };
    if l.source.kind == "folder" && is_image(&l.path) {
        return browse_failed(&format!("《{}》", l.shown), "这是图片，没有文字：用 view=look 看");
    }
    // PDFs are the PDF 工具箱's while it can read them; else read here like the other files
    if let Some(hint) = super::skills::files::pdf_hint().filter(|_| l.source.kind == "folder" && scans::is_pdf(&l.path)) {
        return browse_failed(&format!("《{}》", l.shown), &format!("{hint}；file 写「{}」", l.shown));
    }
    let read = if is_copy(&l.source.kind) {
        st.youzi.with_db(|c| Ok(whole(c, &st.youzi.scans, &l)))
    } else {
        let (one, sc) = (l.clone(), st.youzi.scans.clone());
        tauri::async_runtime::spawn_blocking(move || match read_file(&sc, &one.source, &one.path)? {
            ((_, _, segs), waiting) if segs.is_empty() && waiting > 0 => Err(scans::WAITING.to_string()),
            (read, _) => Ok::<Read, String>(read),
        })
        .await
        .map_err(|e| e.to_string())
    };
    match read.and_then(|r| r) {
        Ok(r) => whole_view(&l, r, sources, args, budget),
        Err(e) => browse_failed(&format!("《{}》", l.shown), &e),
    }
}

/// `view=images`: what a Word, PowerPoint or PDF of the scope holds (read off the main thread).
async fn images(app: &AppHandle, scope: &Scope, args: &serde_json::Value) -> super::data::Answer {
    let st = app.state::<AppState>();
    let file = args["file"].as_str().unwrap_or("").to_string();
    let l = match st.search.with_db(|c| listed(c, scope)).and_then(|all| pick(&all, &file).cloned()) {
        Ok(l) => l,
        Err(e) => return browse_failed(&format!("图片「{}」", file.chars().take(30).collect::<String>()), &e),
    };
    let ext = l.path.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
    if let Some(hint) = super::skills::files::pdf_hint().filter(|_| ext == "pdf") {
        return browse_failed(&format!("《{}》", l.shown), &format!("{hint}；file 写「{}」", l.shown));
    }
    if l.source.kind != "folder" || !super::office::holds_images(&ext) {
        return browse_failed(&format!("《{}》", l.shown), "能看图片的是 .docx、.pptx、.pdf");
    }
    let one = l.clone();
    let listed = tauri::async_runtime::spawn_blocking(move || {
        let data = std::fs::read(file_path(&one.source, &one.path)?).map_err(|e| format!("读不了：{e}"))?;
        super::office::images_text(&one.shown, &data, &ext)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    match listed {
        Ok(text) => super::data::Answer { module: None, label: format!("知识库 · 《{}》里的图片", l.shown), state: "ok", text, records: vec![] },
        Err(e) => browse_failed(&format!("《{}》", l.shown), &e),
    }
}

/// `view=look`: one image of the scope, shrunk for the model (sent after the tool results, chat.rs),
/// numbered as a 知识库 source (its citation opens the image); an image inside a Word, PowerPoint or PDF too
/// (its citation opens that file).
pub async fn look(app: &AppHandle, scope: &Scope, sources: &mut super::cite::Sources, args: &serde_json::Value) -> (super::data::Answer, Option<super::provider::Image>) {
    let st = app.state::<AppState>();
    let file = args["file"].as_str().unwrap_or("").to_string();
    let l = match st.search.with_db(|c| listed(c, scope)).and_then(|all| pick(&all, &file).cloned()) {
        Ok(l) => l,
        Err(e) => return (browse_failed(&format!("看图「{}」", file.chars().take(30).collect::<String>()), &e), None),
    };
    let doc_ext = l.path.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
    if doc_ext == "pdf" && super::skills::enginekit::known().has("pdf_render") {
        return (browse_failed(&format!("《{}》", l.shown), &format!("看 PDF 的某一页用 pdf_render（file 写「{}」，page 写第几页）", l.shown)), None);
    }
    if l.source.kind == "folder" && super::office::holds_images(&doc_ext) {
        let (one, wanted) = (l.clone(), args.clone());
        let tmp = std::env::temp_dir().join("pomelo-youzi-images");
        let shrunk = tauri::async_runtime::spawn_blocking(move || {
            let data = std::fs::read(file_path(&one.source, &one.path)?).map_err(|e| format!("读不了：{e}"))?;
            super::office::look_at(&data, &doc_ext, &wanted, &tmp)
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
        return match shrunk {
            Ok((place, media_type, data)) => {
                let kb = KbRef { source: l.source.id, path: l.path.clone(), library: l.library.clone() };
                let n = sources.knowledge(&Passage { artifact_id: 0, segment_ordinal: 0, label: format!("{} · {place}", l.shown), content: format!("（看的是图片：{place}）"), kb: Some(kb) });
                let text = format!("[{n}] 《{}》{place}（知识库 · {}）附在下面那条消息里：看了再回答，用到时标 [{n}]。", l.shown, l.library);
                (super::data::Answer { module: None, label: format!("知识库 · 看《{}》{place}", l.shown), state: "ok", text, records: vec![] }, Some(super::provider::Image { media_type, data }))
            }
            Err(e) => (browse_failed(&format!("《{}》", l.shown), &e), None),
        };
    }
    if l.source.kind != "folder" || !is_image(&l.path) {
        return (browse_failed(&format!("《{}》", l.shown), "这不是图片：文字用 outline / read 读"), None);
    }
    let one = l.clone();
    let tmp = std::env::temp_dir().join("pomelo-youzi-images");
    let shrunk = tauri::async_runtime::spawn_blocking(move || {
        let path = file_path(&one.source, &one.path)?;
        let ext = one.path.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
        let media = super::office::image_type(&ext).ok_or("不认识这种图片")?;
        if !path.is_file() {
            return Err("找不到这张图片，可能已经移走或删除了".to_string());
        }
        super::office::image_for_model(&path, media, &tmp)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    match shrunk {
        Ok((media_type, data)) => {
            let kb = KbRef { source: l.source.id, path: l.path.clone(), library: l.library.clone() };
            let n = sources.knowledge(&Passage { artifact_id: 0, segment_ordinal: 0, label: format!("{} · 图片", l.shown), content: String::new(), kb: Some(kb) });
            let text = format!("[{n}] 图片《{}》（知识库 · {}）附在下面那条消息里：看了再回答，用到时标 [{n}]。", l.shown, l.library);
            (super::data::Answer { module: None, label: format!("知识库 · 看图《{}》", l.shown), state: "ok", text, records: vec![] }, Some(super::provider::Image { media_type, data }))
        }
        Err(e) => (browse_failed(&format!("《{}》", l.shown), &e), None),
    }
}

/// What the composer's menu says about the scope.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KbPlan {
    pub libraries: Vec<String>,
    /// Files with passages (for the current embedding model) and files still to (re)build.
    pub ready: i64,
    pub pending: i64,
    /// Sources not sent to a cloud model.
    pub skipped: Vec<String>,
}

pub fn plan(search: &Connection, scope: &Scope, model: &str) -> Result<KbPlan, String> {
    let ids: Vec<i64> = scope.ids().into_iter().collect();
    let (ready, pending) = if ids.is_empty() {
        (0, 0)
    } else {
        search
            .query_row(
                &format!("SELECT coalesce(sum(model = ?1 AND error IS NULL), 0), coalesce(sum({PENDING}), 0) FROM kb_docs WHERE source_id IN ({})", id_list(&ids)),
                [model],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(err)?
    };
    Ok(KbPlan { libraries: scope.libraries.clone(), ready, pending, skipped: scope.skipped.clone() })
}

// ---------- page images (1.2.0) ----------

/// Page images that go with one question's (or one search's) 知识库 passages, at most.
pub const MAX_PAGE_IMAGES: usize = 6;
/// A page image's longer side (what a cloud model is sent).
const PAGE_SIDE: u32 = 1568;

/// A file's modification time as `walk` sees it (ns).
fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i64)
}

/// The PDF page a 知识库 passage is on.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub file: PathBuf,
    pub page: u32,
}

/// Which of `passages` (source, file, label) come with their page, and the pages (one per page, the first
/// `max`). Not for a web page, a source not sent to the cloud, a file gone or changed since it was indexed
/// (`seen`: the size and mtime its passages were made from), or a passage over several pages.
pub fn plan_shots(passages: &[(i64, String, String)], sources: &HashMap<i64, Source>, seen: &HashMap<(i64, String), (i64, i64)>, max: usize) -> (Vec<Option<usize>>, Vec<Shot>) {
    let mut shots: Vec<Shot> = vec![];
    let mut place = |(source, path, label): &(i64, String, String)| -> Option<usize> {
        let src = sources.get(source).filter(|s| s.kind == "folder" && s.cloud && !s.deleted)?;
        let page = u32::try_from(files::page_of(label).filter(|_| scans::is_pdf(path))?).ok()?;
        let &(size, mtime) = seen.get(&(*source, path.clone()))?;
        let file = file_path(src, path).ok()?;
        let meta = std::fs::metadata(&file).ok()?;
        if meta.len() as i64 != size || mtime_of(&meta) != mtime {
            return None;
        }
        let shot = Shot { file, page };
        match shots.iter().position(|s| *s == shot) {
            Some(i) => Some(i),
            None if shots.len() < max => {
                shots.push(shot);
                Some(shots.len() - 1)
            }
            None => None,
        }
    };
    let marks = passages.iter().map(&mut place).collect();
    (marks, shots)
}

/// The pages drawn as a cloud model gets them (each file read once); None where one can't be drawn.
pub fn render_shots(shots: &[Shot]) -> Vec<Option<super::provider::Image>> {
    let mut docs: HashMap<PathBuf, Option<engine_pdf::Document>> = HashMap::new();
    shots
        .iter()
        .map(|s| {
            let doc = docs.entry(s.file.clone()).or_insert_with(|| std::fs::read(&s.file).ok().and_then(|d| super::pdf::open(&d).ok()));
            let jpeg = doc.as_ref()?.render(s.page, engine_pdf::ImageFormat::Jpeg, PAGE_SIDE).ok()?;
            Some(super::provider::Image { media_type: "image/jpeg".into(), data: super::office::base64(&jpeg.bytes) })
        })
        .collect()
}

/// The page images of `passages` for a cloud model (at most `max`), and which image each passage has.
pub async fn page_images(app: &AppHandle, passages: Vec<(i64, String, String)>, max: usize) -> (Vec<Option<usize>>, Vec<super::provider::Image>) {
    let none = |n: usize| (vec![None; n], vec![]);
    if passages.is_empty() || max == 0 {
        return none(passages.len());
    }
    let st = app.state::<AppState>();
    let ids: HashSet<i64> = passages.iter().map(|p| p.0).collect();
    let Ok(srcs) = st.youzi.with_db(|c| sources(c, None)) else { return none(passages.len()) };
    let srcs: HashMap<i64, Source> = srcs.into_iter().filter(|s| ids.contains(&s.id)).map(|s| (s.id, s)).collect();
    let id_text = id_list(&ids.into_iter().collect::<Vec<_>>());
    let seen = st.search.with_db(|c| {
        let mut q = c.prepare(&format!("SELECT source_id, path, size, mtime FROM kb_docs WHERE fresh = 1 AND source_id IN ({id_text})")).map_err(err)?;
        let rows = q.query_map([], |r| Ok(((r.get::<_, i64>(0)?, r.get::<_, String>(1)?), (r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)))).map_err(err)?;
        rows.collect::<Result<HashMap<_, _>, _>>().map_err(err)
    });
    let Ok(seen) = seen else { return none(passages.len()) };
    let n = passages.len();
    tauri::async_runtime::spawn_blocking(move || {
        let (marks, shots) = plan_shots(&passages, &srcs, &seen, max);
        let drawn = render_shots(&shots);
        // drop the pages that couldn't be drawn, renumbering the rest
        let mut kept = vec![];
        let mut new_index = vec![None; drawn.len()];
        for (i, d) in drawn.into_iter().enumerate() {
            if let Some(image) = d {
                new_index[i] = Some(kept.len());
                kept.push(image);
            }
        }
        (marks.into_iter().map(|m| m.and_then(|i| new_index[i])).collect(), kept)
    })
    .await
    .unwrap_or_else(|_| none(n))
}

// ---------- the manager ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failed {
    pub path: String,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceView {
    #[serde(flatten)]
    pub source: Source,
    /// Files it holds (images and scanned PDFs apart); with passages; still to (re)build; that can't be read.
    pub files: i64,
    pub images: i64,
    /// PDFs without text (scans): by name only, like images.
    pub scans: i64,
    pub ready: i64,
    pub pending: i64,
    pub failed: Vec<Failed>,
    pub building: bool,
    /// The folder can't be found / it has more than MAX_FILES files (the last scan).
    pub missing: bool,
    pub truncated: bool,
    /// 本机识别 (scans.rs): files queued, the one being recognized now, Vision loading, 停下.
    pub waiting: i64,
    pub recognizing: Option<scans::Now>,
    pub preparing: bool,
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryView {
    pub id: i64,
    pub name: String,
    /// The Inbox (2.0 P6).
    pub inbox: bool,
    pub sources: Vec<SourceView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub libraries: Vec<LibraryView>,
    /// The last build stopped on this (the embedding service).
    pub error: Option<String>,
}

pub fn source_view(search: &Connection, s: Source, model: &str) -> Result<SourceView, String> {
    let (images, list): (Vec<Doc>, Vec<Doc>) = docs(search, s.id)?.into_iter().partition(|d| is_image(&d.path));
    let (scanned, list): (Vec<Doc>, Vec<Doc>) = list.into_iter().partition(|d| d.fresh && is_scan(d.error.as_deref()));
    let ready = list.iter().filter(|d| d.error.is_none() && d.model.as_deref() == Some(model)).count() as i64;
    let pending = list.iter().filter(|d| !d.fresh || (d.error.is_none() && d.model.as_deref() != Some(model))).count() as i64;
    let failed = list.iter().filter_map(|d| d.error.clone().map(|error| Failed { path: d.path.clone(), error })).collect();
    Ok(SourceView { files: list.len() as i64, images: images.len() as i64, scans: scanned.len() as i64, ready, pending, failed, building: false, missing: false, truncated: false, waiting: 0, recognizing: None, preparing: false, paused: false, source: s })
}

fn overview(app: &AppHandle) -> Result<Overview, String> {
    let st = app.state::<AppState>();
    let model = embed::model(&st.youzi);
    let (libs, srcs) = st.youzi.with_db(|c| Ok((libraries(c)?, sources(c, None)?)))?;
    let g = st.youzi.kb.lock();
    let (current, missing, truncated, error) = (g.current, g.missing.clone(), g.truncated.clone(), g.error.clone());
    drop(g);
    let ocr = st.youzi.scans.view()?;
    let mut out = vec![];
    for l in libs {
        let mut views = vec![];
        for s in srcs.iter().filter(|s| s.library_id == l.id) {
            let mut v = st.search.with_db(|c| source_view(c, s.clone(), &model))?;
            v.building = current == Some(s.id);
            v.missing = missing.contains(&s.id) || s.deleted;
            v.truncated = truncated.contains(&s.id);
            if let Some(o) = ocr.get(&s.id) {
                (v.waiting, v.recognizing, v.preparing, v.paused) = (o.waiting, o.now.clone(), o.preparing, o.paused);
            }
            views.push(v);
        }
        out.push(LibraryView { id: l.id, name: l.name, inbox: l.inbox, sources: views });
    }
    Ok(Overview { libraries: out, error })
}

// ---------- commands ----------

#[tauri::command]
pub fn youzi_kb_overview(app: AppHandle) -> Result<Overview, String> {
    overview(&app)
}

#[tauri::command]
pub fn youzi_kb_library_create(state: State<AppState>, name: String) -> Result<i64, String> {
    state.with_youzi_undo("新建知识库", |c| create_library(c, &name))
}

#[tauri::command]
pub fn youzi_kb_library_rename(state: State<AppState>, id: i64, name: String) -> Result<(), String> {
    state.with_youzi_undo("知识库改名", |c| rename_library(c, id, &name))
}

#[tauri::command]
pub fn youzi_kb_library_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_youzi_undo("删除知识库", |c| delete_library(c, id))
}

#[tauri::command]
pub fn youzi_kb_libraries_reorder(state: State<AppState>, ids: Vec<i64>) -> Result<(), String> {
    state.with_youzi_undo("调整知识库的顺序", |c| reorder_libraries(c, &ids))
}

#[tauri::command]
pub fn youzi_kb_folder_add(app: AppHandle, library_id: i64, path: String) -> Result<i64, String> {
    let st = app.state::<AppState>();
    let data = st.paths.root.clone();
    let id = st.with_youzi_undo("添加文件夹", |c| add_folder(c, library_id, Path::new(&path), &data))?;
    scan_and_build(&app, id);
    Ok(id)
}

/// After youzi_import_web saved the page.
#[tauri::command]
pub fn youzi_kb_web_add(app: AppHandle, library_id: i64, artifact_id: i64) -> Result<i64, String> {
    let id = app.state::<AppState>().with_youzi_undo("添加网页", |c| add_web(c, library_id, artifact_id))?;
    scan_and_build(&app, id);
    Ok(id)
}

/// A file stored by youzi_import_files, into the Inbox (2.0 P6).
#[tauri::command]
pub fn youzi_kb_file_add(app: AppHandle, artifact_id: i64) -> Result<i64, String> {
    let id = app.state::<AppState>().with_youzi_undo("添加文件", |c| add_file(c, artifact_id, false))?;
    scan_and_build(&app, id);
    Ok(id)
}

#[tauri::command]
pub fn youzi_kb_source_rename(state: State<AppState>, id: i64, name: String) -> Result<(), String> {
    state.with_youzi_undo("重命名", |c| rename_source(c, id, &name))
}

/// Attachments just sent: into the Inbox (as sending, not undoable), then scanned and built.
pub fn attach_to_inbox(app: &AppHandle, session: i64, artifacts: &[i64]) {
    if artifacts.is_empty() {
        return;
    }
    let added = app.state::<AppState>().youzi.with_db(|c| inbox_attach(c, session, artifacts)).unwrap_or_default();
    if added.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        scan(&app).await;
        request(&app, &added, false);
    });
}

#[tauri::command]
pub fn youzi_kb_source_remove(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_youzi_undo("从知识库移除", |c| remove_source(c, id))
}

#[tauri::command]
pub fn youzi_kb_source_cloud(state: State<AppState>, id: i64, on: bool) -> Result<(), String> {
    state.with_youzi_undo(if on { "知识库发给云端" } else { "知识库不发给云端" }, |c| set_cloud(c, id, on))
}

/// 重新建立 (starts 8081).
#[tauri::command]
pub fn youzi_kb_source_rebuild(app: AppHandle, id: i64) -> Result<(), String> {
    let st = app.state::<AppState>();
    st.youzi.with_db(|c| source(c, id))?;
    st.search.with_db(|c| force(c, id))?;
    scan_and_build(&app, id);
    Ok(())
}

/// 停下 a source's 本机识别 (until 接着识别 or the next launch).
#[tauri::command]
pub fn youzi_kb_scans_pause(app: AppHandle, id: i64) {
    app.state::<AppState>().youzi.scans.pause(id);
}

/// 接着识别.
#[tauri::command]
pub fn youzi_kb_scans_resume(app: AppHandle, id: i64) {
    app.state::<AppState>().youzi.scans.resume(id);
    scans::wake(&app);
}

/// Opening 柚子 (and the monitor every 10 minutes).
#[tauri::command]
pub fn youzi_kb_scan(app: AppHandle) {
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move { scan(&app2).await });
}

/// Opens a folder's file (or the folder: `path` empty), or a web page in the browser.
#[tauri::command]
pub fn youzi_kb_open(app: AppHandle, source_id: i64, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let src = app.state::<AppState>().youzi.with_db(|c| source(c, source_id))?;
    if let Some(url) = src.url.as_deref().filter(|_| src.kind == "web") {
        return app.opener().open_url(url, None::<&str>).map_err(|e| format!("打不开这个网页：{e}"));
    }
    // an Inbox file: its stored copy
    if let (Some(a), "file") = (src.artifact_id, src.kind.as_str()) {
        return super::files::youzi_open_file(app.clone(), a);
    }
    let target = if path.is_empty() { PathBuf::from(src.path.clone().unwrap_or_default()) } else { file_path(&src, &path)? };
    if !target.exists() {
        return Err(if path.is_empty() { "找不到这个文件夹".into() } else { "找不到这个文件，可能已经移走或删除了".into() });
    }
    app.opener().open_path(target.display().to_string(), None::<&str>).map_err(|e| format!("打不开：{e}"))
}

/// A conversation's 知识库 switch and its own libraries (2.0 P3: the page reads them here, the list rows are gone).
#[derive(Serialize)]
pub struct ConversationKb {
    pub on: bool,
    pub libraries: Vec<i64>,
}

#[tauri::command]
pub fn youzi_conversation_kb(state: State<AppState>, session_id: i64) -> Result<ConversationKb, String> {
    state.youzi.with_db(|c| {
        let on: bool = c.query_row("SELECT knowledge FROM sessions WHERE id = ?1", [session_id], |r| r.get(0)).map_err(err)?;
        Ok(ConversationKb { on, libraries: chosen(c, session_id)? })
    })
}

#[tauri::command]
pub fn youzi_conversation_knowledge(state: State<AppState>, session_id: i64, on: bool) -> Result<(), String> {
    state.with_youzi_undo(if on { "本会话查知识库" } else { "本会话不查知识库" }, |c| set_knowledge(c, session_id, on))
}

/// `library_ids` empty: all (a 子对话: none but the Inbox for 查知识库).
#[tauri::command]
pub fn youzi_conversation_libraries(state: State<AppState>, session_id: i64, library_ids: Vec<i64>) -> Result<(), String> {
    state.with_youzi_undo("选择知识库", |c| {
        set_knowledge(c, session_id, true)?;
        set_chosen(c, session_id, &library_ids)
    })
}

/// What a question would search: the conversation's 知识库 (a draft: `knowledge`), under the rules of 柚子现在选的.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RetrievalPlan {
    /// None when the switch is off or there is no library.
    pub knowledge: Option<KbPlan>,
}

fn question_scope(st: &AppState, session: Option<i64>, knowledge: Option<&Draft>) -> Result<Option<Scope>, String> {
    let cloud = st.youzi.selection().is_some_and(|p| p.cloud_id().is_some());
    st.youzi.with_db(|c| scope(c, session, knowledge, cloud))
}

#[tauri::command]
pub fn youzi_retrieval_plan(state: State<AppState>, session_id: Option<i64>, knowledge: Option<Draft>) -> Result<RetrievalPlan, String> {
    let model = embed::model(&state.youzi);
    let knowledge = match question_scope(&state, session_id, knowledge.as_ref())? {
        Some(scope) => Some(state.search.with_db(|c| plan(c, &scope, &model))?),
        None => None,
    };
    Ok(RetrievalPlan { knowledge })
}

/// The 知识库's passages for a question (empty when there is nothing to search); an error means 8081 couldn't be used
/// and the page asks what to do.
#[tauri::command]
pub async fn youzi_retrieve(app: AppHandle, session_id: Option<i64>, question: String, knowledge: Option<Draft>) -> Result<Vec<Passage>, String> {
    let st = app.state::<AppState>();
    match question_scope(&st, session_id, knowledge.as_ref())? {
        Some(scope) => retrieve(&app, question.trim(), &scope).await,
        None => Ok(vec![]),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::youzi::files::tests::add;
    use crate::youzi::runtime::LlmPaths;
    use crate::youzi::store::tests::memory_db;
    use crate::youzi::Mode;

    fn mock_rt() -> (Runtime, ServiceModel) {
        let rt = Runtime::new(Mode::Mock, LlmPaths::new(Path::new("/nonexistent-home")));
        let m = rt.service_model(Svc::Embedding).unwrap();
        (rt, m)
    }

    /// Builds every pending doc of `source` the way `drain` does; (passages embedded, passages whose
    /// vector was kept).
    pub async fn build_source(youzi: &Connection, search: &Connection, source: i64, rt: &Runtime, model: &ServiceModel) -> (usize, usize) {
        build_with(youzi, search, &scans::tests::memory(), source, rt, model).await
    }

    pub async fn build_with(youzi: &Connection, search: &Connection, scans: &Scans, source: i64, rt: &Runtime, model: &ServiceModel) -> (usize, usize) {
        let src = super::source(youzi, source).unwrap();
        let (mut embedded, mut kept) = (0, 0);
        while let Some(doc) = next_pending(search, &[source], &model.key).unwrap() {
            match read_doc(youzi, scans, &src, &doc) {
                Err(e) => fail(search, &doc, &e).unwrap(),
                Ok((read, waiting)) => {
                    let scan = before_embed(scans, &src, &doc, &read, waiting).unwrap();
                    let (name, sha, segs) = read;
                    if let Some(e) = scan {
                        fail(search, &doc, e).unwrap();
                    } else if doc.error.is_none() && doc.sha256.as_deref() == Some(sha.as_str()) && doc.model.as_deref() == Some(model.key.as_str()) {
                        unchanged(search, &doc).unwrap();
                    } else {
                        let old = if doc.model.as_deref() == Some(model.key.as_str()) { old_vectors(search, doc.id).unwrap() } else { HashMap::new() };
                        match embed_doc(rt, model, &name, &segs, &old).await.unwrap() {
                            Ok(made) => {
                                let reused = made.iter().filter(|m| old.contains_key(&(m.label.clone(), m.content.clone()))).count();
                                (embedded, kept) = (embedded + made.len() - reused, kept + reused);
                                save(search, &doc, &sha, &model.key, &made).unwrap()
                            }
                            Err(e) => fail(search, &doc, &e).unwrap(),
                        }
                    }
                    let queued = waiting > 0 && scans.is_queued(doc.source_id, &doc.path).unwrap();
                    after_save(search, &doc, waiting, queued).unwrap();
                }
            }
        }
        (embedded, kept)
    }

    /// With the mock model.
    pub fn build_all(youzi: &Connection, search: &Connection, source: i64) {
        let (rt, model) = mock_rt();
        tauri::async_runtime::block_on(build_source(youzi, search, source, &rt, &model));
    }

    fn scan_one(youzi: &Connection, search: &Connection, source: i64) -> bool {
        let s = super::source(youzi, source).unwrap();
        let (seen, _) = walk(Path::new(s.path.as_deref().unwrap())).unwrap();
        apply_scan(search, source, &seen).unwrap()
    }

    #[test]
    fn libraries_sources_and_choices() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("kb-sources");
        let (a, b) = (dir.join("工作"), dir.join("工作/子文件夹"));
        std::fs::create_dir_all(&b).unwrap();
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        assert!(create_library(&c, " ").is_err());
        let work = create_library(&c, "工作").unwrap();
        assert!(create_library(&c, "工作").unwrap_err().contains("已经有"));
        let life = create_library(&c, "生活").unwrap();
        assert_eq!(libraries(&c).unwrap().iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Inbox", "工作", "生活"]);
        reorder_libraries(&c, &[life, work]).unwrap();
        assert_eq!(libraries(&c).unwrap()[1].id, life); // the Inbox stays first
        assert!(reorder_libraries(&c, &[life]).is_err());
        rename_library(&c, life, "日常").unwrap();

        let f = add_folder(&c, work, &a, &data).unwrap();
        assert!(add_folder(&c, work, &a, &data).unwrap_err().contains("已经有"));
        assert!(add_folder(&c, work, &b, &data).unwrap_err().contains("重叠"));
        assert!(add_folder(&c, life, &b, &data).is_ok()); // another library may
        assert!(add_folder(&c, work, &data, &data).unwrap_err().contains("Pomelo 自己的数据"));
        assert!(add_folder(&c, work, &dir.join("没有"), &data).is_err());
        let s = source(&c, f).unwrap();
        assert_eq!((s.kind.as_str(), s.name.as_str(), s.cloud), ("folder", "工作", true));
        set_cloud(&c, f, false).unwrap();
        // a web page: only a saved page
        let note = add(&c, &dir, "笔记.md", b"# x\ny");
        assert!(add_web(&c, work, note).unwrap_err().contains("只能添加网页"));
        let page = files::store(&c, &dir.join("files"), &files::prepare_web("https://example.com/a", "租房指南", "# 租房\n押一付三")).unwrap();
        let w = add_web(&c, work, page).unwrap();
        assert!(add_web(&c, work, page).is_err());
        assert_eq!(source(&c, w).unwrap().name, "租房指南");

        // what a question searches: own > all; cloud leaves out what isn't allowed
        let sess = crate::youzi::chat::begin_run(&c, None, "问题", "local:x", "X").unwrap().session_id;
        c.execute("UPDATE sessions SET kind = 'temp' WHERE id = ?1", [sess]).unwrap(); // a 子对话 has only what it chose
        assert_eq!(scope(&c, Some(sess), None, false).unwrap(), None); // switch off
        set_knowledge(&c, sess, true).unwrap();
        let all = scope(&c, Some(sess), None, false).unwrap().unwrap();
        assert_eq!(all.libraries, ["Inbox", "日常", "工作"]); // all of them, the Inbox too
        set_chosen(&c, sess, &[work]).unwrap();
        let own = scope(&c, Some(sess), None, true).unwrap().unwrap();
        assert_eq!((own.libraries.clone(), own.sources.len(), own.skipped.clone()), (vec!["工作".to_string()], 1, vec!["工作".to_string()]));
        set_chosen(&c, sess, &[life]).unwrap();
        assert_eq!(scope(&c, Some(sess), None, false).unwrap().unwrap().libraries, ["日常"]);
        let d = Draft { on: true, libraries: vec![work] };
        assert_eq!(scope(&c, None, Some(&d), false).unwrap().unwrap().libraries, ["工作"]);
        // deleting a library takes its sources and choices
        delete_library(&c, life).unwrap();
        assert!(chosen(&c, sess).unwrap().is_empty());
        assert_eq!(scope(&c, Some(sess), None, false).unwrap().unwrap().libraries, ["Inbox", "工作"]); // all again
        remove_source(&c, w).unwrap();
        assert_eq!(sources(&c, None).unwrap().len(), 1);
    }

    #[test]
    fn scans_find_new_changed_and_gone_files() {
        let dir = crate::db::tests::temp_dir("kb-walk");
        let root = dir.join("库");
        std::fs::create_dir_all(root.join("子/更深")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("x.app")).unwrap();
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        for (p, t) in [("a.md", "A"), ("子/b.txt", "B"), ("子/更深/c.csv", "x,y\n1,2"), (".隐藏.md", "h"), ("~$临时.docx", "t"), ("图.png", "i"), ("空.txt", ""), (".git/d.md", "g"), ("x.app/e.md", "e"), ("node_modules/f.md", "f")] {
            std::fs::write(root.join(p), t).unwrap();
        }
        std::os::unix::fs::symlink(root.join("a.md"), root.join("链接.md")).unwrap();
        let (seen, cut) = walk(&root).unwrap();
        assert_eq!(seen.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(), ["a.md", "图.png", "子/b.txt", "子/更深/c.csv"]);
        assert!(!cut);
        assert!(walk(&dir.join("没有")).is_err());

        let s = crate::search::store::tests::memory_db();
        assert!(apply_scan(&s, 1, &seen).unwrap());
        assert!(!apply_scan(&s, 1, &seen).unwrap());
        assert_eq!(next_pending(&s, &[1], "m").unwrap().unwrap().path, "a.md");
        // an image is listed, never built
        assert!(is_image("图.png") && is_image("x/Y.JPG") && !is_image("a.md"));
        apply_scan(&s, 2, &seen[1..2]).unwrap();
        assert!(next_pending(&s, &[2], "m").unwrap().is_none());
        let src2 = Source { id: 2, library_id: 1, kind: "folder".into(), name: "图库".into(), path: Some(root.display().to_string()), url: None, artifact_id: None, deleted: false, cloud: true };
        let v = source_view(&s, src2, "m").unwrap();
        assert_eq!((v.files, v.images, v.pending), (0, 1, 0));
        let mut later = seen.clone();
        later[0].mtime += 1;
        later.remove(2);
        assert!(apply_scan(&s, 1, &later).unwrap());
        assert_eq!(docs(&s, 1).unwrap().iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), ["a.md", "图.png", "子/更深/c.csv"]);
        keep_sources(&s, &HashSet::new()).unwrap();
        assert!(docs(&s, 1).unwrap().is_empty());
        // paths never leave the folder
        let src = Source { id: 1, library_id: 1, kind: "folder".into(), name: "库".into(), path: Some(root.display().to_string()), url: None, artifact_id: None, deleted: false, cloud: true };
        assert!(file_path(&src, "../x.md").is_err() && file_path(&src, "/etc/hosts").is_err() && file_path(&src, "").is_err());
        assert_eq!(file_path(&src, "子/b.txt").unwrap(), root.join("子/b.txt"));
    }

    /// 查知识库 lists what the libraries hold and reads one file whole, citing what it read.
    #[test]
    fn browsing_and_reading_a_whole_file() {
        let c = memory_db();
        let s = crate::search::store::tests::memory_db();
        let dir = crate::db::tests::temp_dir("kb-browse");
        let root = dir.join("租房");
        std::fs::create_dir_all(root.join("合同")).unwrap();
        let body: String = (1..=5).map(|i| format!("# 第{i}条\n{}\n\n", if i == 4 { "押金在退房后七天内退还。" } else { "其他约定。" })).collect();
        std::fs::write(root.join("合同/租房合同.md"), body).unwrap();
        std::fs::write(root.join("清单.txt"), "钥匙两把").unwrap();
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let lib = create_library(&c, "生活").unwrap();
        let src = add_folder(&c, lib, &root, &data).unwrap();
        scan_one(&c, &s, src);
        let scope = Scope { libraries: vec!["生活".into()], sources: vec![(source(&c, src).unwrap(), "生活".into())], skipped: vec![] };
        // the files
        let a = files_view(&s, &scope, &serde_json::json!({ "view": "files" }), 4000).unwrap();
        assert!(a.text.contains("一共 2 个文件") && a.text.contains("- 租房/合同/租房合同.md（MD · 1 KB") && a.text.contains("- 租房/清单.txt（TXT"), "{}", a.text);
        let a = files_view(&s, &scope, &serde_json::json!({ "view": "files", "keyword": "合同" }), 4000).unwrap();
        assert!(a.label.contains("找文件「合同」· 1 个") && !a.text.contains("清单"), "{}", a.text);
        // a file by its path or its name
        let all = listed(&s, &scope).unwrap();
        assert_eq!(pick(&all, "租房合同.md").unwrap().path, "合同/租房合同.md");
        assert!(pick(&all, "没有.md").unwrap_err().contains("view=files"));
        let l = pick(&all, "租房/合同/租房合同.md").unwrap();
        // outline, read (cited as 知识库 passages: the citation opens the file), find
        let mut sources = crate::youzi::cite::Sources::default();
        let o = whole_view(l, whole(&c, &super::scans::tests::memory(), l).unwrap(), &mut sources, &serde_json::json!({ "view": "outline" }), 4000);
        assert!(o.text.contains("第 4 段 · 第4条：押金在退房后七天内退还"), "{}", o.text);
        let r = whole_view(l, whole(&c, &super::scans::tests::memory(), l).unwrap(), &mut sources, &serde_json::json!({ "view": "read", "from": 4 }), 4000);
        assert!(r.text.starts_with("【[1] 租房合同.md · 第4条】") && r.label == "知识库 · 读《租房合同.md》第 4 段", "{r:?}");
        assert_eq!((sources.0[0].kb_source, sources.0[0].kb_path.as_deref()), (Some(src), Some("合同/租房合同.md")));
        let f = whole_view(l, whole(&c, &super::scans::tests::memory(), l).unwrap(), &mut sources, &serde_json::json!({ "view": "find", "keyword": "押金" }), 4000);
        assert!(f.text.contains("找到 1 段") && f.label.contains("在《租房合同.md》里找「押金」"), "{f:?}");
    }

    #[test]
    fn passages_of_a_pdf_bring_their_page_unless_not_for_the_cloud_gone_or_changed() {
        let dir = crate::db::tests::temp_dir("kb-shots");
        let root = dir.join("资料");
        std::fs::create_dir_all(&root).unwrap();
        let pdf = crate::youzi::pdf::tests::sample_pdf(&["Page one words", "Page two words", "Page three words"]);
        std::fs::write(root.join("a.pdf"), &pdf).unwrap();
        std::fs::write(root.join("b.pdf"), &pdf).unwrap();
        let folder = |id: i64, cloud: bool| Source { id, library_id: 1, kind: "folder".into(), name: "资料".into(), path: Some(root.to_string_lossy().into()), url: None, artifact_id: None, deleted: false, cloud };
        let sources = HashMap::from([(1, folder(1, true)), (2, folder(2, false)), (3, Source { kind: "web".into(), path: None, ..folder(3, true) })]);
        let now = |name: &str| {
            let m = std::fs::metadata(root.join(name)).unwrap();
            (m.len() as i64, mtime_of(&m))
        };
        let seen = HashMap::from([((1, "a.pdf".to_string()), now("a.pdf")), ((1, "b.pdf".to_string()), (now("b.pdf").0 + 1, now("b.pdf").1)), ((2, "a.pdf".to_string()), now("a.pdf")), ((1, "gone.pdf".to_string()), (1, 1))]);
        let p = |source: i64, path: &str, label: &str| (source, path.to_string(), label.to_string());
        let passages = [
            p(1, "a.pdf", "a.pdf · 第 2 页"),
            p(1, "a.pdf", "a.pdf · 第 2 页 · 本机识别"), // the same page: the same image
            p(1, "a.pdf", "a.pdf · 第 3 页"),
            p(2, "a.pdf", "a.pdf · 第 1 页"),    // not sent to the cloud
            p(1, "b.pdf", "b.pdf · 第 1 页"),    // changed since indexed
            p(1, "gone.pdf", "gone.pdf · 第 1 页"), // gone
            p(3, "", "网页 · 第 1 页"),           // a web page
            p(1, "a.pdf", "a.pdf · 第 1–2 页"),   // over two pages
            p(1, "notes.md", "notes.md · 第 1 页"),
        ];
        let (marks, shots) = plan_shots(&passages, &sources, &seen, 6);
        assert_eq!(marks, [Some(0), Some(0), Some(1), None, None, None, None, None, None]);
        assert_eq!(shots.iter().map(|s| (s.file.file_name().unwrap().to_string_lossy().to_string(), s.page)).collect::<Vec<_>>(), [("a.pdf".into(), 2), ("a.pdf".into(), 3)]);
        // at most `max` pages
        let (marks, shots) = plan_shots(&passages, &sources, &seen, 1);
        assert_eq!((&marks[..3], shots.len()), (&[Some(0), Some(0), None][..], 1));
        // drawn as sent: the page asked for
        let drawn = render_shots(&plan_shots(&passages, &sources, &seen, 6).1);
        let want = crate::youzi::office::base64(&crate::youzi::pdf::page_jpeg(&pdf, 3, PAGE_SIDE).unwrap());
        assert_eq!(drawn[1].as_ref().map(|i| (i.media_type.as_str(), i.data == want)), Some(("image/jpeg", true)));
        assert!(render_shots(&[Shot { file: root.join("a.pdf"), page: 9 }])[0].is_none());
    }

    #[test]
    fn scans_are_recognized_in_the_background_then_built_again() {
        let c = memory_db();
        let s = crate::search::store::tests::memory_db();
        let sc = scans::tests::memory();
        let dir = crate::db::tests::temp_dir("kb-scans");
        let root = dir.join("资料");
        std::fs::create_dir_all(&root).unwrap();
        let words = "A page of text long enough to stand for the whole page.";
        std::fs::write(root.join("扫描.pdf"), scans::tests::scanned_pdf(&["", ""])).unwrap();
        std::fs::write(root.join("论文.pdf"), scans::tests::scanned_pdf(&[words, words, words, ""])).unwrap();
        std::fs::write(root.join("旧扫描.pdf"), scans::tests::scanned_pdf(&[""])).unwrap();
        let lib = create_library(&c, "生活").unwrap();
        let f = add_folder(&c, lib, &root, &dir.join("data")).unwrap();
        scan_one(&c, &s, f);
        let (rt, model) = mock_rt();
        let build = || tauri::async_runtime::block_on(build_with(&c, &s, &sc, f, &rt, &model));
        let labels = |path: &str| -> Vec<String> {
            let mut st = s.prepare("SELECT k.label FROM kb_chunks k JOIN kb_docs d ON d.id = k.doc_id WHERE d.path = ?1 ORDER BY k.ordinal").unwrap();
            st.query_map([path], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
        };
        build();
        // the scan waits (a scan by name, no passages); the paper has its text pages; both queued
        let list = docs(&s, f).unwrap();
        let doc = |p: &str| list.iter().find(|d| d.path == p).unwrap().clone();
        assert_eq!(doc("扫描.pdf").error.as_deref(), Some(scans::WAITING));
        assert!(doc("论文.pdf").error.is_none());
        assert_eq!(labels("论文.pdf"), ["第 1 页", "第 2 页", "第 3 页"]);
        assert!(sc.is_queued(f, "扫描.pdf").unwrap() && sc.is_queued(f, "论文.pdf").unwrap());
        // one seen before 1.2 (listed by name) joins the queue
        s.execute("UPDATE kb_docs SET error = ?1 WHERE path = '旧扫描.pdf'", [files::SCANNED_PDF]).unwrap();
        sc.unqueue(f, "旧扫描.pdf").unwrap();
        assert_eq!(scans::adopt(&s, &sc).unwrap(), 1);
        assert!(sc.is_queued(f, "旧扫描.pdf").unwrap());
        let v = source_view(&s, source(&c, f).unwrap(), &model.key).unwrap();
        assert_eq!((v.files, v.scans, v.ready), (1, 2, 1));
        // the worker, a file at a time (the old scan reads nothing), each built again
        let fake = |_: &engine_pdf::Document, page: u32, _: &engine_pdf::Cancel| Ok::<_, String>(format!("Recognized words of page {page}"));
        let nothing = |_: &engine_pdf::Document, _: u32, _: &engine_pdf::Cancel| Ok::<_, String>(String::new());
        while let Some(next) = sc.with_db(|q| q.query_row("SELECT path FROM queue ORDER BY seq LIMIT 1", [], |r| r.get::<_, String>(0)).optional().map_err(err)).unwrap() {
            let ocr: &dyn Fn(&engine_pdf::Document, u32, &engine_pdf::Cancel) -> Result<String, String> = if next == "旧扫描.pdf" { &nothing } else { &fake };
            let (source, path) = scans::tests::run_one(&sc, &root, ocr).unwrap();
            scans::build_again(&s, source, &path).unwrap();
        }
        build();
        assert_eq!(labels("扫描.pdf"), ["第 1 页 · 本机识别", "第 2 页 · 本机识别"]);
        assert_eq!(labels("论文.pdf"), ["第 1 页", "第 2 页", "第 3 页", "第 4 页 · 本机识别"]);
        let list = docs(&s, f).unwrap();
        assert_eq!(list.iter().find(|d| d.path == "旧扫描.pdf").unwrap().error.as_deref(), Some(scans::NOTHING));
        assert!(next_pending(&s, &[f], &model.key).unwrap().is_none());
        let v = source_view(&s, source(&c, f).unwrap(), &model.key).unwrap();
        assert_eq!((v.files, v.scans, v.ready), (2, 1, 2));
        let hits = similar(&s, &[f], &model.key, &embed::mock_vector("Recognized words of page 2"), 20, -1.0).unwrap();
        assert!(hits.iter().any(|h| h.path == "扫描.pdf" && h.label == "第 2 页 · 本机识别" && h.content.contains("page 2")));
        // reading it whole uses what was recognized
        let l = listed(&s, &Scope { libraries: vec!["生活".into()], sources: vec![(source(&c, f).unwrap(), "生活".into())], skipped: vec![] }).unwrap().into_iter().find(|l| l.path == "扫描.pdf").unwrap();
        assert_eq!(whole(&c, &sc, &l).unwrap().2.len(), 2);
    }

    #[test]
    fn building_keeps_unchanged_passages_and_retrieval_ranks() {
        let c = memory_db();
        let s = crate::search::store::tests::memory_db();
        let dir = crate::db::tests::temp_dir("kb-build");
        let root = dir.join("资料");
        std::fs::create_dir_all(&root).unwrap();
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(root.join("租房.md"), "# 押金\n租房合同的押金怎么退。\n\n# 周末\n周末去公园散步。").unwrap();
        std::fs::write(root.join("坏.pdf"), b"not a pdf").unwrap();
        std::fs::write(root.join("证书扫描.pdf"), crate::youzi::pdf::tests::sample_pdf(&[""])).unwrap();
        let lib = create_library(&c, "生活").unwrap();
        let f = add_folder(&c, lib, &root, &data).unwrap();
        scan_one(&c, &s, f);
        build_all(&c, &s, f);
        let list = docs(&s, f).unwrap();
        let model = mock_rt().1.key;
        assert_eq!(list.len(), 3);
        assert!(list.iter().any(|d| d.path == "坏.pdf" && d.error.is_some() && d.fresh));
        assert!(list.iter().any(|d| d.path == "证书扫描.pdf" && is_scan(d.error.as_deref())));
        let good = list.iter().find(|d| d.path == "租房.md").unwrap().clone();
        assert!(good.fresh && good.model.as_deref() == Some(model.as_str()));
        assert!(next_pending(&s, &[f], &model).unwrap().is_none());
        let v = source_view(&s, source(&c, f).unwrap(), &model).unwrap();
        // a scanned PDF is counted apart, like an image (by name only), not as unreadable
        assert_eq!((v.files, v.ready, v.pending, v.failed.len(), v.scans), (2, 1, 0, 1, 1));

        // retrieval: the passage about deposits ranks first, labelled with its file and section
        let sc = Scope { libraries: vec!["生活".into()], sources: vec![(source(&c, f).unwrap(), "生活".into())], skipped: vec![] };
        let hits = similar(&s, &[f], &model, &embed::mock_vector("押金怎么退"), 6, 0.1).unwrap();
        assert_eq!(hits[0].label, "押金");
        let p = passage(&hits[0], &sc);
        assert_eq!((p.label.as_str(), p.kb.as_ref().unwrap().path.as_str(), p.kb.as_ref().unwrap().library.as_str()), ("租房.md · 押金", "租房.md", "生活"));
        assert!(similar(&s, &[f], "another-model", &embed::mock_vector("押金"), 6, 0.1).unwrap().is_empty());
        // only under a sub-folder (Seeker's 公司资料)
        assert!(similar_under(&s, &[f], &model, &embed::mock_vector("押金怎么退"), 6, 0.1, "别的公司/").unwrap().is_empty());
        assert_eq!(similar_under(&s, &[f], &model, &embed::mock_vector("押金怎么退"), 6, 0.1, "租房").unwrap()[0].label, "押金");

        // touched without new bytes: only marked current; an edit keeps the unchanged passage's vector
        let first: Vec<u8> = s.query_row("SELECT vector FROM kb_chunks WHERE doc_id = ?1 AND label = '周末'", [good.id], |r| r.get(0)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(root.join("租房.md"), "# 押金\n租房合同的押金怎么退。\n\n# 周末\n周末去公园散步。").unwrap();
        assert!(scan_one(&c, &s, f));
        assert_eq!(next_pending(&s, &[f], &model).unwrap().unwrap().path, "租房.md");
        build_all(&c, &s, f);
        assert!(next_pending(&s, &[f], &model).unwrap().is_none());
        std::fs::write(root.join("租房.md"), "# 押金\n押金要在退房时结清。\n\n# 周末\n周末去公园散步。").unwrap();
        scan_one(&c, &s, f);
        build_all(&c, &s, f);
        let again: Vec<u8> = s.query_row("SELECT vector FROM kb_chunks WHERE doc_id = ?1 AND label = '周末'", [good.id], |r| r.get(0)).unwrap();
        assert_eq!(first, again);
        assert!(similar(&s, &[f], &model, &embed::mock_vector("退房时结清"), 1, 0.1).unwrap()[0].content.contains("退房"));

        // 重新建立 drops the passages until built again
        force(&s, f).unwrap();
        assert!(similar(&s, &[f], &model, &embed::mock_vector("押金"), 6, 0.0).unwrap().is_empty());
        build_all(&c, &s, f);
        assert!(!similar(&s, &[f], &model, &embed::mock_vector("押金"), 6, 0.1).unwrap().is_empty());

        // a web page is one doc read from its copy
        let page = files::store(&c, &dir.join("files"), &files::prepare_web("https://example.com/b", "租房指南", "# 合同\n合同要写清押金。")).unwrap();
        let w = add_web(&c, lib, page).unwrap();
        ensure_web(&s, w, 10).unwrap();
        build_all(&c, &s, w);
        let hits = similar(&s, &[w], &model, &embed::mock_vector("合同押金"), 6, 0.1).unwrap();
        assert_eq!((hits[0].path.as_str(), hits[0].label.as_str()), ("", "合同"));
        let sc = Scope { libraries: vec!["生活".into()], sources: vec![(source(&c, w).unwrap(), "生活".into())], skipped: vec![] };
        let p = passage(&hits[0], &sc);
        assert_eq!((p.label.as_str(), p.artifact_id), ("租房指南 · 合同", page));
        let kp = plan(&s, &sc, &model).unwrap();
        assert_eq!((kp.ready, kp.pending), (1, 0));
    }

    /// Against the real 8081 / 8082 services (both stopped before; started here and stopped at the end), on
    /// a made-up folder in a temporary directory: build, ask, change a file, ask again.
    ///   POMELO_REAL_LLM=1 cargo test real_knowledge -- --ignored --nocapture   (POMELO_ASK='问题1|问题2')
    #[test]
    #[ignore]
    fn real_knowledge() {
        if std::env::var("POMELO_REAL_LLM").as_deref() != Ok("1") {
            return;
        }
        use crate::youzi::rerank;
        use crate::youzi::runtime::LlmPaths;
        let home = std::env::var("HOME").unwrap();
        let rt = Runtime::new(Mode::Real, LlmPaths::new(Path::new(&home)));
        let dir = crate::db::tests::temp_dir("real-kb");
        let root = dir.join("我的资料");
        for d in ["租房", "工作", "读书", "旅行", "English"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let write = |p: &str, t: &str| std::fs::write(root.join(p), t).unwrap();
        write("租房/看房记录.md", "# 看房记录\n\n## 10 月 5 日 · 朝阳区两居\n\n朝南，采光很好，离地铁 600 米，通勤 35 分钟。月租 6800，押一付三。中介说可以谈到 6500。\n\n## 10 月 12 日 · 海淀一居\n\n朝北，有点暗，但小区安静，楼下有菜市场。月租 5200，押二付一。房东自己住在隔壁楼。\n\n## 结论\n\n倾向朝阳那套，周末再去看一次晚上的噪音。");
        let txt = dir.join("合同.txt");
        std::fs::write(&txt, "租房合同要点\n押金在退房验收后 7 个工作日内无息退还，扣除欠费和损坏赔偿。\n房屋自然损耗和家电故障由房东负责维修，人为损坏由租客承担。\n租期一年，提前退租需提前 30 天书面通知，并支付一个月租金作为违约金。\n水电燃气在入住当天抄表，物业费由房东承担。").unwrap();
        assert!(std::process::Command::new("/usr/bin/textutil").args(["-convert", "docx", "-output"]).arg(root.join("租房/合同要点.docx")).arg(&txt).status().unwrap().success());
        write("工作/周报-第41周.md", "# 第 41 周周报\n\n## 完成\n\n- Pomelo 知识库的方案定了：库里放文件夹和网页，文件夹原地读，只重算变了的文件。\n- 后台每 10 分钟扫一遍修改时间。\n\n## 下周\n\n- 做助手的框架和翻译。\n- 准备季度汇报的幻灯片。");
        write("工作/面试准备.txt", "面试准备清单\n1. 用 STAR 法准备三个项目故事：情境、任务、行动、结果。\n2. 想好为什么离开上一家公司，说成长而不是抱怨。\n3. 反问环节问团队的工作方式和三个月内的期望。\n4. 带两份打印的简历，提前 15 分钟到。");
        write("读书/读书笔记.md", "# 读书笔记\n\n## 《百年孤独》\n\n布恩迪亚家族七代人在马孔多的兴衰，魔幻现实主义。最喜欢的是开头冰块那一段。\n\n## 《三体》\n\n黑暗森林法则：宇宙就是一座黑暗森林，每个文明都是带枪的猎人。");
        let mut csv = String::from("日期,地点,项目,金额\n");
        for i in 1..=260 {
            let (place, item) = match i {
                137 => ("伏见稻荷大社", "千本鸟居，门票免费，早上七点去人少"),
                201 => ("岚山", "竹林小径和小火车，小火车票 880 日元"),
                _ => ("便利店", "饮料和饭团"),
            };
            csv.push_str(&format!("2026-11-{:02},{place},{item},{}\n", 1 + i % 7, 300 + i));
        }
        write("旅行/京都消费.csv", &csv);
        write("English/deploy.md", "# Deployment checklist\n\nBefore deploying to production: run the migrations on a copy of the database, check the health endpoint, and keep the previous build for a quick rollback.");
        std::fs::write(root.join("English/leave-policy.pdf"), crate::youzi::pdf::tests::sample_pdf(&["Annual leave: every employee gets 15 days per year.", "Unused days can be carried over until March 31."])).unwrap();
        std::fs::write(root.join("扫描件.pdf"), b"%PDF-1.4 not really a pdf").unwrap();
        std::fs::write(root.join("照片.png"), b"png").unwrap();

        let c = memory_db();
        let s = crate::search::store::tests::memory_db();
        let lib = create_library(&c, "我的资料").unwrap();
        let src = add_folder(&c, lib, &root, &dir.join("data")).unwrap();
        let scope = Scope { libraries: vec!["我的资料".into()], sources: vec![(super::source(&c, src).unwrap(), "我的资料".into())], skipped: vec![] };
        let mut problems: Vec<String> = vec![];
        tauri::async_runtime::block_on(async {
            let t = std::time::Instant::now();
            let (seen, _) = walk(&root).unwrap();
            apply_scan(&s, src, &seen).unwrap();
            println!("scan: {} files in {:.2} s", seen.len(), t.elapsed().as_secs_f32());
            let model = rt.ensure(Svc::Embedding).await.unwrap();
            let rerank_model = rt.ensure(Svc::Rerank).await.unwrap();
            let t = std::time::Instant::now();
            let (embedded, _) = build_source(&c, &s, src, &rt, &model).await;
            println!("build: {embedded} passages in {:.1} s ({})", t.elapsed().as_secs_f32(), model.key);
            let v = source_view(&s, super::source(&c, src).unwrap(), &model.key).unwrap();
            println!("files {} · ready {} · pending {} · failed {:?}", v.files, v.ready, v.pending, v.failed.iter().map(|f| format!("{}：{}", f.path, f.error)).collect::<Vec<_>>());
            if (v.files, v.ready, v.failed.len()) != (9, 8, 1) {
                problems.push(format!("expected 9 files, 8 ready, 1 failed; got {} / {} / {}", v.files, v.ready, v.failed.len()));
            }
            // a question: the pool by similarity, reordered by the rerank model (what `retrieve` does)
            let ask = |q: String| {
                let (rt, model, rerank_model, s, scope) = (&rt, &model, &rerank_model, &s, &scope);
                async move {
                    let t = std::time::Instant::now();
                    let qv = embed::embed(rt, model, std::slice::from_ref(&q), Input::PassageQuery).await.map_err(String::from).unwrap().remove(0);
                    let ids: Vec<i64> = scope.ids().into_iter().collect();
                    let pool: Vec<Passage> = similar(s, &ids, &model.key, &qv, index::POOL, index::POOL_MIN).unwrap().iter().map(|h| passage(h, scope)).collect();
                    let texts: Vec<String> = pool.iter().map(|p| format!("{}\n{}", p.label, p.content)).collect();
                    let scores = rerank::scores(rt, rerank_model, &q, &texts).await.unwrap();
                    let picked = rerank::order(&pool, &scores, index::LIMIT);
                    println!("\n==== {q}  ({:.1} s, pool {})", t.elapsed().as_secs_f32(), pool.len());
                    for p in &picked {
                        let i = pool.iter().position(|x| x == p).unwrap();
                        println!("  {:.3}  {}  {}", scores[i], p.label, p.content.replace('\n', " ").chars().take(50).collect::<String>());
                    }
                    picked
                }
            };
            let expect = [
                ("押金什么时候能退", "合同要点.docx"),
                ("租的房子家电坏了谁来修", "合同要点.docx"),
                ("我看过的房子里哪套采光好", "看房记录.md"),
                ("知识库这周做到哪了", "周报-第41周.md"),
                ("面试前要准备什么", "面试准备.txt"),
                ("京都哪天去的伏见稻荷", "京都消费.csv"),
                ("how many days of annual leave do I get", "leave-policy.pdf"),
                ("黑暗森林是什么意思", "读书笔记.md"),
            ];
            let asks: Vec<(String, Option<&str>)> = match std::env::var("POMELO_ASK") {
                Ok(a) => a.split('|').map(|q| (q.to_string(), None)).collect(),
                Err(_) => expect.iter().map(|(q, f)| (q.to_string(), Some(*f))).collect(),
            };
            for (q, want) in asks {
                let picked = ask(q.clone()).await;
                if let Some(f) = want {
                    if !picked.first().is_some_and(|p| p.label.starts_with(f)) {
                        problems.push(format!("「{q}」: expected {f} first"));
                    }
                }
            }
            // an edit: only the changed passages are embedded again, and the new text is found
            std::thread::sleep(std::time::Duration::from_millis(20));
            write("租房/看房记录.md", "# 看房记录\n\n## 10 月 5 日 · 朝阳区两居\n\n朝南，采光很好，离地铁 600 米，通勤 35 分钟。月租 6800，押一付三。中介说可以谈到 6500。\n\n## 10 月 12 日 · 海淀一居\n\n朝北，有点暗，但小区安静，楼下有菜市场。月租 5200，押二付一。房东自己住在隔壁楼。\n\n## 结论\n\n10 月 19 日签了朝阳那套，月租谈到 6500，11 月 1 日搬家。");
            let (seen, _) = walk(&root).unwrap();
            apply_scan(&s, src, &seen).unwrap();
            let pending = next_pending(&s, &[src], &model.key).unwrap().map(|d| d.path);
            let (embedded, kept) = build_source(&c, &s, src, &rt, &model).await;
            println!("\nafter an edit: pending {pending:?}, embedded {embedded}, kept {kept}");
            if pending.as_deref() != Some("租房/看房记录.md") || embedded == 0 {
                problems.push("the edited file was not rebuilt".into());
            }
            let picked = ask("最后租了哪套房子，什么时候搬家".into()).await;
            if !picked.first().is_some_and(|p| p.content.contains("11 月 1 日")) {
                problems.push("the edited passage was not found first".into());
            }
            // touched, same bytes: nothing to embed
            let bytes = std::fs::read(root.join("工作/面试准备.txt")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
            std::fs::write(root.join("工作/面试准备.txt"), &bytes).unwrap();
            let (seen, _) = walk(&root).unwrap();
            apply_scan(&s, src, &seen).unwrap();
            let (embedded, _) = build_source(&c, &s, src, &rt, &model).await;
            println!("touched without a change: embedded {embedded}");
            if embedded != 0 {
                problems.push("an unchanged file was embedded again".into());
            }
            rt.stop_ours_on_exit();
            let t = std::time::Instant::now();
            for svc in [Svc::Embedding, Svc::Rerank] {
                loop {
                    rt.service_refresh(svc, true).await;
                    if rt.service_status(svc).state == ServiceState::Stopped || t.elapsed() > std::time::Duration::from_secs(20) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                }
                println!("{} stopped: {}", svc.label(), rt.service_status(svc).state == ServiceState::Stopped);
            }
        });
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
