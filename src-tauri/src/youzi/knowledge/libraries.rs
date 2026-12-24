//! 知识库 in youzi.db: libraries and sources, and each conversation's choices (rules: knowledge.rs).

use super::*;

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
    /// A stored copy's name in youzi-files/ (its extension says what it is).
    #[serde(skip)]
    pub copy: Option<String>,
}

impl Source {
    /// The file a doc of it is, for its extension: a folder's by its path, a copy's by its stored name (its doc's path is "").
    pub fn file<'a>(&'a self, path: &'a str) -> &'a str {
        self.copy.as_deref().unwrap_or(path)
    }

    /// Where that file is (`files`: youzi-files/).
    pub fn on_disk(&self, files: &Path, path: &str) -> Result<PathBuf, String> {
        match &self.copy {
            Some(name) => files::copy_path(files, name),
            None => file_path(self, path),
        }
    }
}

pub(super) fn folder_name(p: &str) -> String {
    Path::new(p).file_name().map_or_else(|| p.to_string(), |n| n.to_string_lossy().to_string())
}

pub(super) const SOURCE_COLS: &str = "s.id, s.library_id, s.kind, s.path, s.artifact_id, s.cloud, a.display_name, a.source_url, a.deleted_at IS NOT NULL, s.name, a.file_name";

pub(super) fn source_row(r: &rusqlite::Row) -> rusqlite::Result<Source> {
    let path: Option<String> = r.get(3)?;
    let title: Option<String> = r.get::<_, Option<String>>(9)?.or(r.get(6)?);
    let name = match &path {
        Some(p) => folder_name(p),
        None => title.unwrap_or_else(|| "网页".into()),
    };
    Ok(Source { id: r.get(0)?, library_id: r.get(1)?, kind: r.get(2)?, name, path, url: r.get(7)?, artifact_id: r.get(4)?, deleted: r.get::<_, Option<bool>>(8)?.unwrap_or(false), cloud: r.get(5)?, copy: r.get(10)? })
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

pub(super) fn fixed(conn: &Connection, id: i64) -> Result<bool, String> {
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

fn find(conn: &Connection, id: i64) -> Result<Option<Source>, String> {
    conn.query_row(&format!("SELECT {SOURCE_COLS} FROM kb_sources s LEFT JOIN artifacts a ON a.id = s.artifact_id WHERE s.id = ?1"), [id], source_row).optional().map_err(err)
}

pub fn source(conn: &Connection, id: i64) -> Result<Source, String> {
    find(conn, id)?.ok_or_else(|| "这个文件夹或网页已经不在知识库里了".into())
}

/// The source as it is now; None: taken out, or its copy deleted.
pub fn there_now(conn: &Connection, id: i64) -> Result<Option<Source>, String> {
    Ok(find(conn, id)?.filter(|s| !s.deleted))
}

/// The bytes (sha256) of PDFs and images attached or added once that no source holds any more.
pub(super) fn unheld(conn: &Connection) -> Result<HashSet<String>, String> {
    let mut st = conn
        .prepare(
            "SELECT DISTINCT sha256 FROM artifacts WHERE (media_type = 'application/pdf' OR media_type LIKE 'image/%')
               AND sha256 NOT IN (SELECT a.sha256 FROM kb_sources s JOIN artifacts a ON a.id = s.artifact_id WHERE a.deleted_at IS NULL)",
        )
        .map_err(err)?;
    let rows = st.query_map([], |r| r.get(0)).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

pub(super) fn library_name(conn: &Connection, name: &str, except: Option<i64>) -> Result<String, String> {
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

pub(super) fn library_exists(conn: &Connection, id: i64) -> Result<(), String> {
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

/// A new source's id: the time in microseconds, so never one a source before it had. (SQLite would hand out the last one
/// again; search.db, ocr.db and the citations of old replies go by the id.)
fn new_id(conn: &Connection) -> Result<i64, String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as i64);
    conn.query_row("SELECT max(coalesce(max(id), 0) + 1, ?1) FROM kb_sources", [now], |r| r.get(0)).map_err(err)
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
        "INSERT INTO kb_sources (id, library_id, kind, path, sort_order) VALUES (?3, ?1, 'folder', ?2, (SELECT coalesce(max(sort_order), -1) + 1 FROM kb_sources WHERE library_id = ?1))",
        params![library, real.to_string_lossy().to_string(), new_id(&tx)?],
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
        "INSERT INTO kb_sources (id, library_id, kind, artifact_id, sort_order) VALUES (?3, ?1, 'web', ?2, (SELECT coalesce(max(sort_order), -1) + 1 FROM kb_sources WHERE library_id = ?1))",
        [library, artifact, new_id(&tx)?],
    )
    .map_err(err)?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}

/// A stored file (or a page) into the Inbox (`quiet`: one already there is fine — sending; else it says so). Its source.
pub fn add_file(conn: &Connection, artifact: i64, quiet: bool) -> Result<i64, String> {
    let f = files::usable(conn, artifact)?;
    if files::is_recording_media(&files::media_of(conn, artifact)?) {
        return Err("录音和视频放不进知识库".into());
    }
    let tx = Tx::begin(conn)?;
    let library = inbox(&tx)?;
    let dup: Option<i64> = tx.query_row("SELECT id FROM kb_sources WHERE library_id = ?1 AND artifact_id = ?2", [library, artifact], |r| r.get(0)).optional().map_err(err)?;
    if let Some(d) = dup {
        return if quiet { Ok(d) } else { Err("Inbox 里已经有它了".into()) };
    }
    let kind = if f.url.is_some() { "web" } else { "file" };
    tx.execute(
        "INSERT INTO kb_sources (id, library_id, kind, artifact_id, sort_order) VALUES (?4, ?1, ?2, ?3, (SELECT coalesce(max(sort_order), -1) + 1 FROM kb_sources WHERE library_id = ?1))",
        params![library, kind, artifact, new_id(&tx)?],
    )
    .map_err(err)?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(id)
}

/// A question's attachments go into the Inbox (not its recordings: nothing to search in them) — unless they were sent in a 私密 子对话, or somewhere not a
/// conversation of mine (an assistant's, a 定时任务's). The sources added.
pub fn inbox_attach(conn: &Connection, session: i64, artifacts: &[i64]) -> Result<Vec<i64>, String> {
    let (kind, private): (String, bool) = conn.query_row("SELECT kind, private FROM sessions WHERE id = ?1", [session], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    let takes = kind == super::super::talk::MAIN || kind == super::super::talk::TEMP || (kind == super::super::talk::SIDE && !private);
    if !takes {
        return Ok(vec![]);
    }
    let mut out = vec![];
    for a in artifacts {
        if files::usable(conn, *a).is_ok() && !files::is_recording_media(&files::media_of(conn, *a)?) {
            out.push(add_file(conn, *a, true)?);
        }
    }
    Ok(out)
}

/// A 子对话 made 私密 afterwards: the Inbox copies only 私密 子对话 brought go (library.rs `set_private`, in its step): those
/// attached in its messages and in no conversation that isn't 私密, and made as one of them was attached there (within
/// a minute of a message; else the file was put in the Inbox by hand and stays — artifacts are shared by their bytes).
/// The sources taken out.
pub fn drop_private_copies(conn: &Connection, session: i64) -> Result<Vec<i64>, String> {
    let mut st = conn
        .prepare(
            "WITH sent AS (SELECT a.artifact_id, m.created_at, m.session_id, s.kind = 'side' AND s.private AS hidden
                             FROM message_attachments a JOIN messages m ON m.id = a.message_id JOIN sessions s ON s.id = m.session_id)
             SELECT k.id FROM kb_sources k
              WHERE k.library_id = (SELECT id FROM kb_libraries WHERE fixed = 'inbox') AND k.kind IN ('file', 'web') AND k.artifact_id IS NOT NULL
                AND EXISTS (SELECT 1 FROM sent WHERE artifact_id = k.artifact_id AND session_id = ?1)
                AND EXISTS (SELECT 1 FROM sent WHERE artifact_id = k.artifact_id AND hidden AND julianday(k.created_at) - julianday(created_at) BETWEEN 0 AND 1.0 / 1440)
                AND NOT EXISTS (SELECT 1 FROM sent WHERE artifact_id = k.artifact_id AND NOT hidden)",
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
