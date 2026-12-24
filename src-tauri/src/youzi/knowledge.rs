//! 知识库: libraries of folders and saved web pages that a conversation searches
//! while its 知识库 switch is on (the composer's button, kept per conversation like 思考).
//! - The Inbox: a fixed library (`kb_libraries.fixed = 'inbox'`, never renamed or deleted) of stored copies:
//!   every attachment sent in the main conversation, a temp one or a 子对话 that isn't 私密 goes in (`inbox_attach`, as
//!   sending; a web page as kind 'web', any other file as 'file'), and I add files and pages on its page, rename them
//!   (`kb_sources.name`) and take them out (the attachment stays with its message). Built like a saved web page, its PDFs and
//!   images like a folder's (from the stored copy, with what 本机识别 read: scans.rs). A copy deleted or taken out takes its
//!   passages and recognized words along (`tidy`). 查知识库
//!   always has it in a conversation (`scope_with`): the main one and temp ones search their libraries (none chosen: all)
//!   and the Inbox, a 子对话 only its own libraries and the Inbox.
//! - youzi.db (undoable, `with_youzi_undo`): libraries (name, order); their sources — a folder (its
//!   absolute path: files are read in place, never copied) or a saved web page (its article, a copy
//!   like 添加网页) — each with 「发给云端」 (default on); the libraries a conversation chose; the conversation's
//!   switch.
//! - What a question searches (`scope`; the page asks `youzi_retrieval_plan`, then `youzi_retrieve`): the
//!   conversation's own libraries, else all (a 子对话: only its own). With a cloud model, sources not allowed there are left out (`Scope::skipped`, shown in the menu);
//!   one closed while a reply is written stops there (chat/gate.rs).
//! - search.db (derived, never undone): every readable file of each folder (`kb_docs`: path, size and
//!   mtime last seen, what its passages were made from) and its passages with int8 vectors
//!   (`kb_chunks`). `scan` (opening 柚子, every 10 minutes, after adding) compares size and mtime:
//!   new and changed files become pending, gone ones go. Building a pending file reads it again
//!   (`read_file`: files::read, the formats attachments take, whole tables; a PDF with what 本机识别 has
//!   done so far, scans.rs), cuts it into passages (index::pieces) and embeds what changed —
//!   passages whose text is the same keep their vectors; the same bytes only mark it current. Subtitles are cut by
//!   time (files.rs: a passage's label is when it starts). An image is built from the words 本机识别 finds in it
//!   (scans.rs; an SVG from its own, office.rs `svg_text`, if it has any); a PDF whose pages all wait for
//!   本机识别, or where nothing was recognized, is listed by name the same way (`is_scan`); tables built before youzi v56
//!   are built again once (`rebuild_old_tables`); a cloud model
//!   looks at one with `view=look` (`look`: shrunk like an attached image, sent in a user message after
//!   the tool results — chat.rs).
//! - When (the user's choice): pending files are built while 8081 runs anyway (after a scan), or
//!   when a question searches them (`prepare`, which starts 8081); adding a source and 重新建立 start
//!   it too. One build at a time: a running one takes new requests (`Inner::want`), and a question
//!   meanwhile uses what is ready.
//! - Folders: hidden files and folders, Office lock files (~$), symlinks, packages (.app…) and
//!   node_modules are skipped; at most 2000 files, 200 MB each. A folder that can't be found keeps
//!   its passages (shown as missing); a web page whose copy was deleted loses them.
//! - Retrieval (index.rs's numbers): a pool of 50 passages ≥ 0.30 by similarity, reordered
//!   by the rerank model, at most 6 (without it: ≥ 0.35, the best 6). Each passage carries its
//!   source (`KbRef`) for its citation, which opens the file (or the page) it came from.
//! - 查知识库 (`kb_tool`) also lists the files of the libraries searched (`files_view`: as last
//!   scanned, by a word of their path) and reads one whole, fresh from its folder (`browse`: outline /
//!   read / find, shared with 读文件), what it reads numbered as 知识库 passages.

use super::catalog::ServiceModel;
use super::embed::{self, EmbedError, Input, Space};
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

mod libraries;
mod folders;
mod jobs;
mod retrieval;
pub use libraries::*;
pub use folders::*;
pub use jobs::*;
pub use retrieval::*;

const NAME_CHARS: usize = 30;
pub const MAX_FILES: usize = 2000;
const READABLE: &[&str] = &["txt", "text", "md", "markdown", "srt", "vtt", "pdf", "docx", "doc", "pptx", "xlsx", "xlsm", "xls", "ods", "csv"];
/// Read by 本机识别 (scans.rs; an SVG by its own words first), looked at by a cloud model.
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "tif", "tiff", "avif", "bmp", "svg"];

/// A scanned PDF: no passages of its own (waiting for 本机识别, or nothing recognized).
pub fn is_scan(error: Option<&str>) -> bool {
    scans::is_scan(error)
}

/// A folder's image (by its extension).
pub fn is_image(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, x)| IMAGES.contains(&x.to_lowercase().as_str()))
}

pub fn is_svg(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, x)| x.eq_ignore_ascii_case("svg"))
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

pub fn tool() -> serde_json::Value {
    use super::skills::files::{view_params, IMAGES, VIEWS};
    use serde_json::json;
    let mut props = view_params("outline / read / find / images / look：文件的路径（files 列出的）");
    props.insert("view".into(), json!({ "type": "string", "enum": ["search", "files", "outline", "read", "find", "images", "look"] }));
    props.insert("query".into(), json!({ "type": "string", "description": "search：要找的事，用自然的说法（一句话说清）" }));
    props.insert("keyword".into(), json!({ "type": "string", "description": "files：路径里的字；find：要找的字（空格隔开的几个字都要有）" }));
    props.insert("page".into(), json!({ "type": "integer", "description": "look：PDF、TIFF 的第几页" }));
    let description = format!("查用户的知识库（自己的文件夹和保存的网页）。view=search（默认）：按意思找和问题有关的段落，重排后最多 6 段；问到用户自己的资料、文档里的内容时先用它，可以换个说法再查。view=files：列出库里有哪些文件（keyword 按路径里的字筛）。要读完整的一份（file 写 files 列出的路径）：{VIEWS}。图片里的字在这台 Mac 上认过（出处标「本机识别」），能找能读；要看样子用 view=look 看一张（要看几张就调用几次）。{IMAGES}。");
    json!({ "type": "function", "function": { "name": TOOL, "description": description, "parameters": { "type": "object", "properties": props, "required": ["view"] } } })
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
    // 查知识库 in a conversation always has the Inbox; a 子对话 nothing it didn't choose besides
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
    /// Files it holds (images and scanned PDFs apart) and those with passages; still to (re)build and that can't be read (images too).
    pub files: i64,
    pub images: i64,
    /// PDFs without text (scans): by name only.
    pub scans: i64,
    /// Of both, those 本机识别 found no words in.
    pub blank: i64,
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
    /// The Inbox.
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

pub fn source_view(search: &Connection, s: Source, space: &Space) -> Result<SourceView, String> {
    let all = docs(search, s.id)?;
    let pending = all.iter().filter(|d| !d.fresh || (d.error.is_none() && !d.made_in(space))).count() as i64;
    let blank = all.iter().filter(|d| matches!(d.error.as_deref(), Some(scans::NOTHING | scans::IMAGE_NOTHING))).count() as i64;
    let (images, list): (Vec<Doc>, Vec<Doc>) = all.into_iter().partition(|d| is_image(s.file(&d.path)));
    let (scanned, list): (Vec<Doc>, Vec<Doc>) = list.into_iter().partition(|d| d.fresh && is_scan(d.error.as_deref()));
    let ready = list.iter().filter(|d| d.error.is_none() && d.made_in(space)).count() as i64;
    let failed = list.iter().chain(images.iter().filter(|d| !scans::is_unread_image(d.error.as_deref()))).filter_map(|d| d.error.clone().map(|error| Failed { path: d.path.clone(), error })).collect();
    Ok(SourceView { files: list.len() as i64, images: images.len() as i64, scans: scanned.len() as i64, blank, ready, pending, failed, building: false, missing: false, truncated: false, waiting: 0, recognizing: None, preparing: false, paused: false, source: s })
}

fn overview(app: &AppHandle) -> Result<Overview, String> {
    let st = app.state::<AppState>();
    let space = embed::space(&st.youzi, index::CHUNKS);
    let (libs, srcs) = st.youzi.with_db(|c| Ok((libraries(c)?, sources(c, None)?)))?;
    let g = st.youzi.kb.lock();
    let (current, missing, truncated, error) = (g.current, g.missing.clone(), g.truncated.clone(), g.error.clone());
    drop(g);
    let ocr = st.youzi.scans.view()?;
    let mut out = vec![];
    for l in libs {
        let mut views = vec![];
        for s in srcs.iter().filter(|s| s.library_id == l.id) {
            let mut v = st.search.with_db(|c| source_view(c, s.clone(), &space))?;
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

/// A file stored by youzi_import_files, into the Inbox.
#[tauri::command]
pub fn youzi_kb_file_add(app: AppHandle, artifact_id: i64) -> Result<i64, String> {
    let id = app.state::<AppState>().with_youzi_undo("添加文件", |c| add_file(c, artifact_id, false))?;
    recognize_first(&app, &[id]);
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
        recognize_first(&app, &added);
        scan(&app).await;
        request(&app, &added, false);
    });
}

#[tauri::command]
pub fn youzi_kb_source_remove(app: AppHandle, id: i64) -> Result<(), String> {
    app.state::<AppState>().with_youzi_undo("从知识库移除", |c| remove_source(c, id))?;
    tidy(&app);
    Ok(())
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

/// A conversation's 知识库 switch and its own libraries (the page reads them here).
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
    let space = embed::space(&state.youzi, index::CHUNKS);
    let knowledge = match question_scope(&state, session_id, knowledge.as_ref())? {
        Some(scope) => Some(state.search.with_db(|c| plan(c, &scope, &space))?),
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
pub mod tests;
