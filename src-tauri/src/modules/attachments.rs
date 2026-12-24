//! 附件: files hung on records — 念念不忘 notes, 一步一步 tasks and goals, 见字如面 articles (written
//! into the text by name, articles.rs). Rules:
//! - Adding copies the file into <data>/attachments/ (random name, 0600, never overwriting), at most
//!   200 MB, any kind; images (by extension) show as pictures, the rest open in their default app.
//!   The same bytes are kept once (sha256) while that copy is intact. Storing is not undoable (it
//!   only adds a copy); `stored` is NULL for a file not on this Mac (from a data file).
//! - Links (`attachments`): owner + record id + file, ordered, at most 50 per record. They are
//!   written with the record by its module (one ⌘Z step) and removed in the same step as the
//!   record (`prune` after every delete: cascades included, no triggers so undo replays cleanly).
//! - Cleaning (设置 → 附件): copies no record uses (nor the article being written, nor what is on its way into it: `AppState::held_files`) go to the Trash under their own names (`Bin`: the system's only
//!   for the real app; dev, tests and scratch data dirs use <data>/attachments-trash); not undoable. The row stays as
//!   a file not on this Mac (name and checksum): ids are never reused (an undone step may link one again) and the
//!   same bytes added again fill it back in. The 速记小窗's draft (settings `capture.files`, capture.rs) counts as a use.
//! - Data files carry each record's attachments as { name, sha256 } only; importing relinks to a
//!   file with the same bytes, else keeps the name as a missing file. Not in backups.
//! - The page shows a stored image through `pomelo-file://localhost/<id>` (lib.rs); nothing else
//!   is served.

use super::common::{err, Tx};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::State;

pub const MAX_BYTES: u64 = 200 * 1024 * 1024;
pub const MAX_PER_RECORD: usize = 50;
const NAME_MAX: usize = 255;
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "tif", "tiff", "bmp", "avif"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Owner {
    Note,
    Task,
    Goal,
    Article,
}

impl Owner {
    pub const ALL: [Owner; 4] = [Owner::Note, Owner::Task, Owner::Goal, Owner::Article];
    fn code(self) -> &'static str {
        match self {
            Owner::Note => "note",
            Owner::Task => "task",
            Owner::Goal => "goal",
            Owner::Article => "article",
        }
    }
    fn table(self) -> &'static str {
        match self {
            Owner::Note => "notes",
            Owner::Task => "todo_tasks",
            Owner::Goal => "todo_goals",
            Owner::Article => "articles",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub id: i64,
    pub name: String,
    /// image | file
    pub kind: String,
    pub bytes: i64,
    /// Not on this Mac (imported from a data file, or cleaned up since).
    pub missing: bool,
}

/// What a data file keeps of an attachment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachmentRecord {
    pub name: String,
    pub sha256: String,
}

fn kind_of(name: &str) -> &'static str {
    let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if IMAGES.contains(&ext.as_str()) {
        "image"
    } else {
        "file"
    }
}

/// A file name to show: its last path part, no control characters, at most 255 chars.
fn clean_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let s: String = base.chars().filter(|c| !c.is_control()).take(NAME_MAX).collect();
    if s.is_empty() || s == "." || s == ".." {
        "附件".into()
    } else {
        s
    }
}

pub fn folder_of(data_root: &Path) -> PathBuf {
    data_root.join("attachments")
}

/// The folder for copies (created 0700 if missing; never a symlink).
fn ensure_folder(dir: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(dir) {
        Ok(m) if m.file_type().is_dir() => Ok(()),
        Ok(_) => Err("附件文件夹不是普通文件夹".into()),
        Err(_) => {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).recursive(true).create(dir).map_err(|e| format!("没能建立附件文件夹：{e}"))
        }
    }
}

fn random_name(ext: &str) -> String {
    let mut b = [0u8; 12];
    let _ = getrandom::fill(&mut b);
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect::<String>().to_lowercase();
    if ext.is_empty() {
        hex
    } else {
        format!("{hex}.{ext}")
    }
}

/// Where a file's copy is, checked to be a regular file inside `dir`.
pub fn path_of(conn: &Connection, dir: &Path, id: i64) -> Result<PathBuf, String> {
    let stored: Option<String> = conn
        .query_row("SELECT stored FROM attachment_files WHERE id = ?1", [id], |r| r.get(0))
        .optional()
        .map_err(err)?
        .ok_or("找不到这个附件")?;
    let stored = stored.ok_or("这个附件不在这台 Mac 上")?;
    if stored.contains('/') || stored.contains("..") {
        return Err("附件路径无效".into());
    }
    let p = dir.join(stored);
    match std::fs::symlink_metadata(&p) {
        Ok(m) if m.file_type().is_file() => Ok(p),
        _ => Err("附件文件不见了，可能已被删除".into()),
    }
}

const INFO: &str = "f.id, f.name, f.kind, f.bytes, f.stored IS NULL";

fn info_row(r: &rusqlite::Row) -> rusqlite::Result<FileInfo> {
    Ok(FileInfo { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, bytes: r.get(3)?, missing: r.get(4)? })
}

pub fn info(conn: &Connection, id: i64) -> Result<FileInfo, String> {
    conn.query_row(&format!("SELECT {INFO} FROM attachment_files f WHERE f.id = ?1"), [id], info_row).optional().map_err(err)?.ok_or_else(|| "找不到这个附件".into())
}

/// Keeps `data` as an attachment file named `name` (an intact copy of the same bytes is reused, whatever its name).
pub fn store(conn: &Connection, dir: &Path, name: &str, data: &[u8]) -> Result<FileInfo, String> {
    store_as(conn, dir, name, data, false)
}

/// Like `store`, but the row has exactly this name: only an intact copy of the same bytes under the same name is
/// reused, else another row (and copy) is made. For a text that names its files (见字如面: two files, two names).
pub fn store_exact(conn: &Connection, dir: &Path, name: &str, data: &[u8]) -> Result<FileInfo, String> {
    store_as(conn, dir, name, data, true)
}

/// `name` with ` n` before its extension (`图.png` → `图 2.png`); what there is no room for goes from the end of the words
/// before it, never from the number.
fn numbered(name: &str, n: usize) -> String {
    let n = format!(" {n}");
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && name[i..].chars().count() + n.len() < NAME_MAX => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let stem: String = stem.chars().take(NAME_MAX - n.len() - ext.chars().count()).collect();
    format!("{stem}{n}{ext}")
}

/// What two names of one article mustn't share: on the disk (an export's folder), as on every Mac's, neither case nor how an
/// accent is written makes another file. (api.ts `nameKey`, Drawings.swift `named`)
pub fn name_key(name: &str) -> String {
    // (which small sigma a capital one becomes depends on what is around it, and on who is asked)
    crate::youzi::assistants::janitor::backup::diff::nfc(name).to_lowercase().replace('ς', "σ")
}

/// What a name written in a text stands for among its files: the one called just so, else the first by its letters of those
/// `name_key` takes for the same. Everything that shows, opens, links or exports an article's files goes by this
/// (api.ts `fileNamed` and Drawings.swift `named` too; corpus/names.json `asked`): else a text would have one file here and
/// another there.
pub struct Names<'a, T> {
    exact: HashMap<&'a str, T>,
    keys: HashMap<String, &'a str>,
}

impl<'a, T: Copy> Names<'a, T> {
    pub fn new(files: impl IntoIterator<Item = (&'a str, T)>) -> Self {
        let exact: HashMap<&str, T> = files.into_iter().collect();
        let mut keys = HashMap::new();
        for name in exact.keys().copied() {
            let first = keys.entry(name_key(name)).or_insert(name);
            *first = name.min(first);
        }
        Self { exact, keys }
    }
    pub fn get(&self, name: &str) -> Option<T> {
        if self.exact.is_empty() {
            return None;
        }
        self.exact.get(name).or_else(|| self.exact.get(self.keys.get(&name_key(name))?)).copied()
    }
}

/// `name` (as a stored name), or `名字 2.ext`, `名字 3.ext`… until `taken` says no.
pub fn free_among(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let name = clean_name(name);
    let mut out = name.clone();
    let mut n = 2;
    while taken(&out) {
        out = numbered(&name, n);
        n += 1;
    }
    out
}

fn store_as(conn: &Connection, dir: &Path, name: &str, data: &[u8], exact: bool) -> Result<FileInfo, String> {
    keep(conn, dir, Coming::new(name, data.to_vec())?, exact)
}

fn keep(conn: &Connection, dir: &Path, mut file: Coming, exact: bool) -> Result<FileInfo, String> {
    let had = file.copies(conn, dir, exact)?;
    file.settle(dir, &had)?;
    let into = file.missing(conn, exact)?;
    file.register(conn, dir, into)
}

/// A file on its way in, in steps, so that the slow ones (reading, checksums, writing: `new`, `read`, `settle`) can be
/// done without holding a connection (native_editor). A copy that is never registered goes with it.
pub struct Coming {
    pub name: String,
    pub sha: String,
    data: Vec<u8>,
    bytes: i64,
    had: Option<i64>,
    copy: Option<PathBuf>,
}

impl Coming {
    pub fn new(name: &str, data: Vec<u8>) -> Result<Self, String> {
        if data.is_empty() {
            return Err("文件是空的".into());
        }
        if data.len() as u64 > MAX_BYTES {
            return Err("文件太大了（超过 200 MB）".into());
        }
        Ok(Self { name: clean_name(name), sha: crate::youzi::pdf::sha256_hex(&data), bytes: data.len() as i64, data, had: None, copy: None })
    }

    /// A file the user picked or dropped (a regular file, not a folder or symlink).
    pub fn read(path: &Path) -> Result<Self, String> {
        let meta = std::fs::symlink_metadata(path).map_err(|_| "文件不存在或没有读取权限".to_string())?;
        if !meta.file_type().is_file() {
            return Err("只能添加普通文件，不能添加文件夹".into());
        }
        if meta.len() > MAX_BYTES {
            return Err("文件太大了（超过 200 MB）".into());
        }
        let data = std::fs::read(path).map_err(|e| format!("无法读取文件：{e}"))?;
        Self::new(&path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), data)
    }

    /// The rows with these bytes (`exact`: and this name), those with a copy first, and whether they are missing.
    fn same(&self, conn: &Connection, exact: bool) -> Result<Vec<(i64, bool)>, String> {
        let mut st = conn.prepare("SELECT id, stored IS NULL FROM attachment_files WHERE sha256 = ?1 AND (NOT ?2 OR name = ?3) ORDER BY stored IS NULL, id").map_err(err)?;
        let rows = st.query_map(params![self.sha, exact, self.name], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    /// Where copies of it should be: `settle` looks at them.
    pub fn copies(&self, conn: &Connection, dir: &Path, exact: bool) -> Result<Vec<(i64, PathBuf)>, String> {
        Ok(self.same(conn, exact)?.into_iter().filter_map(|(id, _)| Some((id, path_of(conn, dir, id).ok()?))).collect())
    }

    /// A row for it that has no copy (cleaned up, or known from a data file).
    pub fn missing(&self, conn: &Connection, exact: bool) -> Result<Option<i64>, String> {
        Ok(self.same(conn, exact)?.into_iter().find(|(_, missing)| *missing).map(|(id, _)| id))
    }

    /// One of `had` that is intact will do, else a copy is written.
    pub fn settle(&mut self, dir: &Path, had: &[(i64, PathBuf)]) -> Result<(), String> {
        self.had = had.iter().find(|(_, p)| std::fs::read(p).is_ok_and(|b| crate::youzi::pdf::sha256_hex(&b) == self.sha)).map(|(id, _)| *id);
        let data = std::mem::take(&mut self.data);
        if self.had.is_some() {
            return Ok(());
        }
        ensure_folder(dir)?;
        let ext = Path::new(&self.name).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        let target = dir.join(random_name(&ext));
        use std::os::unix::fs::OpenOptionsExt;
        let failed = |e| format!("没能保存附件：{e}");
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&target).map_err(failed)?;
        self.copy = Some(target);
        f.write_all(&data).and_then(|_| f.sync_all()).map_err(failed)
    }

    /// The one whose intact copy will do.
    pub fn had(&self) -> Option<i64> {
        self.had
    }

    /// A copy of its own after all: the one there is belongs to another name. (A clone on this disk, it takes no time.)
    pub fn apart(&mut self, conn: &Connection, dir: &Path) -> Result<(), String> {
        let Some(id) = self.had.take() else { return Ok(()) };
        let from = path_of(conn, dir, id)?;
        let to = dir.join(random_name(&from.extension().unwrap_or_default().to_string_lossy()));
        self.copy = Some(to.clone());
        std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("没能保存附件：{e}"))
    }

    /// The row for it: the one `settle` found, else `into` (a row of these bytes without a copy) or a new one gets the copy.
    pub fn register(mut self, conn: &Connection, dir: &Path, into: Option<i64>) -> Result<FileInfo, String> {
        if let Some(id) = self.had {
            path_of(conn, dir, id)?;
            return info(conn, id);
        }
        let stored = self.copy.as_ref().and_then(|p| p.file_name()).ok_or("没能保存附件")?.to_string_lossy().into_owned();
        let id = match into {
            Some(id) => conn.execute("UPDATE attachment_files SET stored = ?1, bytes = ?2 WHERE id = ?3", params![stored, self.bytes, id]).map(|_| id),
            None => conn
                .execute("INSERT INTO attachment_files (name, stored, kind, bytes, sha256) VALUES (?1, ?2, ?3, ?4, ?5)", params![self.name, stored, kind_of(&self.name), self.bytes, self.sha])
                .map(|_| conn.last_insert_rowid()),
        }
        .map_err(err)?;
        self.copy = None;
        info(conn, id)
    }
}

impl Drop for Coming {
    fn drop(&mut self) {
        if let Some(p) = &self.copy {
            let _ = std::fs::remove_file(p); // the fresh copy just written, never the user's file
        }
    }
}

pub fn sha_of(conn: &Connection, id: i64) -> Result<String, String> {
    conn.query_row("SELECT sha256 FROM attachment_files WHERE id = ?1", [id], |r| r.get(0)).map_err(err)
}

/// The file of this name and these bytes: `id`, unless that is another's now.
pub fn same(conn: &Connection, id: i64, name: &str, sha: &str) -> Result<Option<i64>, String> {
    conn.query_row("SELECT id FROM attachment_files WHERE name = ?1 AND sha256 = ?2 ORDER BY id <> ?3, stored IS NULL, id", params![name, sha, id], |r| r.get(0)).optional().map_err(err)
}

/// Reads a file the user picked or dropped (a regular file, not a folder or symlink) and keeps it.
pub fn store_path(conn: &Connection, dir: &Path, path: &Path) -> Result<FileInfo, String> {
    keep(conn, dir, Coming::read(path)?, false)
}

// ---------- links ----------

/// A record's files, in order.
pub fn of(conn: &Connection, owner: Owner, record: i64) -> Result<Vec<FileInfo>, String> {
    let mut st = conn
        .prepare(&format!("SELECT {INFO} FROM attachments a JOIN attachment_files f ON f.id = a.file_id WHERE a.owner = ?1 AND a.record_id = ?2 ORDER BY a.sort_order, a.id"))
        .map_err(err)?;
    let rows = st.query_map(params![owner.code(), record], info_row).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// Every record of `owner` that has files → its files, in order.
pub fn all_of(conn: &Connection, owner: Owner) -> Result<HashMap<i64, Vec<FileInfo>>, String> {
    let mut st = conn
        .prepare(&format!("SELECT a.record_id, {INFO} FROM attachments a JOIN attachment_files f ON f.id = a.file_id WHERE a.owner = ?1 ORDER BY a.record_id, a.sort_order, a.id"))
        .map_err(err)?;
    let mut out: HashMap<i64, Vec<FileInfo>> = HashMap::new();
    let rows = st
        .query_map([owner.code()], |r| Ok((r.get::<_, i64>(0)?, FileInfo { id: r.get(1)?, name: r.get(2)?, kind: r.get(3)?, bytes: r.get(4)?, missing: r.get(5)? })))
        .map_err(err)?;
    for row in rows {
        let (id, f) = row.map_err(err)?;
        out.entry(id).or_default().push(f);
    }
    Ok(out)
}

/// The files a record will have (ids in order): duplicates dropped, each must exist.
pub fn clean_ids(conn: &Connection, ids: &[i64]) -> Result<Vec<i64>, String> {
    let mut seen = std::collections::HashSet::new();
    let out: Vec<i64> = ids.iter().copied().filter(|i| seen.insert(*i)).collect();
    if out.len() > MAX_PER_RECORD {
        return Err(format!("一条最多 {MAX_PER_RECORD} 个附件"));
    }
    for id in &out {
        info(conn, *id)?;
    }
    Ok(out)
}

fn current(conn: &Connection, owner: Owner, record: i64) -> Result<Vec<i64>, String> {
    let mut st = conn.prepare("SELECT file_id FROM attachments WHERE owner = ?1 AND record_id = ?2 ORDER BY sort_order, id").map_err(err)?;
    let rows = st.query_map(params![owner.code(), record], |r| r.get(0)).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// A record's files := `ids` (checked by `clean_ids`); only a real change is written.
pub fn set(conn: &Connection, owner: Owner, record: i64, ids: &[i64]) -> Result<(), String> {
    let ids = clean_ids(conn, ids)?;
    if current(conn, owner, record)? == ids {
        return Ok(());
    }
    let tx = Tx::begin(conn)?;
    tx.execute("DELETE FROM attachments WHERE owner = ?1 AND record_id = ?2", params![owner.code(), record]).map_err(err)?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute("INSERT INTO attachments (owner, record_id, file_id, sort_order) VALUES (?1, ?2, ?3, ?4)", params![owner.code(), record, id, i as i64 + 1])
            .map_err(err)?;
    }
    tx.commit()
}

/// Drops the links of records that are gone (after a delete, cascades included).
pub fn prune(conn: &Connection) -> Result<(), String> {
    for o in Owner::ALL {
        conn.execute(&format!("DELETE FROM attachments WHERE owner = ?1 AND record_id NOT IN (SELECT id FROM {})", o.table()), [o.code()]).map_err(err)?;
    }
    Ok(())
}

// ---------- data files ----------

pub fn records_of(files: &[FileInfo], conn: &Connection) -> Result<Vec<AttachmentRecord>, String> {
    files
        .iter()
        .map(|f| sha_of(conn, f.id).map(|sha256| AttachmentRecord { name: f.name.clone(), sha256 }))
        .collect()
}

pub fn check_records(recs: &[AttachmentRecord]) -> Result<(), String> {
    if recs.len() > MAX_PER_RECORD {
        return Err(format!("一条最多 {MAX_PER_RECORD} 个附件"));
    }
    for r in recs {
        let hex = r.sha256.len() == 64 && r.sha256.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
        if !hex {
            return Err(format!("附件「{}」的校验值不对", r.name));
        }
    }
    Ok(())
}

/// The file ids for imported attachments: the same bytes if known (best under the same name), else a missing-file row.
/// `named`: a text names them, so no two come under one name: one that has another's now goes by its own.
pub fn import_records(conn: &Connection, recs: &[AttachmentRecord], named: bool) -> Result<Vec<i64>, String> {
    check_records(recs)?;
    let known = |r: &AttachmentRecord, exact: bool| {
        conn.query_row(
            "SELECT id, name FROM attachment_files WHERE sha256 = ?1 AND (NOT ?3 OR name = ?2) ORDER BY stored IS NULL, name <> ?2, id LIMIT 1",
            params![r.sha256, clean_name(&r.name), exact],
            |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(err)
    };
    let take = |r: &AttachmentRecord, exact: bool| {
        if let Some(row) = known(r, exact)? {
            return Ok::<_, String>(row);
        }
        let name = clean_name(&r.name);
        conn.execute("INSERT INTO attachment_files (name, stored, kind, bytes, sha256) VALUES (?1, NULL, ?2, 0, ?3)", params![name, kind_of(&name), r.sha256]).map_err(err)?;
        Ok((conn.last_insert_rowid(), name))
    };
    let mut got = recs.iter().map(|r| take(r, false)).collect::<Result<Vec<_>, _>>()?;
    let mut own = vec![!named; recs.len()];
    let clash = |got: &[(i64, String)], i: usize| (0..recs.len()).any(|j| recs[j].sha256 != recs[i].sha256 && name_key(&got[j].1) == name_key(&got[i].1));
    while let Some(i) = (0..recs.len()).find(|&i| !own[i] && got[i].1 != clean_name(&recs[i].name) && clash(&got, i)) {
        got[i] = take(&recs[i], true)?;
        own[i] = true;
    }
    Ok(got.into_iter().map(|(id, _)| id).collect())
}

// ---------- space ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub files: i64,
    pub bytes: i64,
    /// Copies no record uses.
    pub unused: i64,
    pub unused_bytes: i64,
    pub dir: String,
}

const USED: &str = "(EXISTS (SELECT 1 FROM attachments a WHERE a.file_id = f.id AND (
    (a.owner = 'note' AND a.record_id IN (SELECT id FROM notes)) OR
    (a.owner = 'task' AND a.record_id IN (SELECT id FROM todo_tasks)) OR
    (a.owner = 'goal' AND a.record_id IN (SELECT id FROM todo_goals)) OR
    (a.owner = 'article' AND a.record_id IN (SELECT id FROM articles))))
  OR f.id IN (SELECT value FROM json_each((SELECT value FROM settings WHERE key = 'capture.files')))
  OR f.id IN (SELECT value FROM json_each(?1)))";

/// `open`: those of the article being written, saved with it or not yet.
pub fn usage(conn: &Connection, dir: &Path, open: &[i64]) -> Result<Usage, String> {
    let (files, bytes, unused, unused_bytes) = conn
        .query_row(
            &format!("SELECT count(*), coalesce(sum(bytes), 0), coalesce(sum(NOT {USED}), 0), coalesce(sum(CASE WHEN {USED} THEN 0 ELSE bytes END), 0) FROM attachment_files f WHERE stored IS NOT NULL"),
            [serde_json::json!(open).to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(err)?;
    Ok(Usage { files, bytes, unused, unused_bytes, dir: dir.display().to_string() })
}

/// Where cleaned copies go.
pub enum Bin {
    /// The Mac's Trash (the real app).
    System,
    /// A folder standing in for it (dev, tests, scratch data dirs).
    Folder(PathBuf),
}

/// `name`, or `名字 2.ext`, `名字 3.ext`… when taken in `dir`.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let mut to = dir.join(name);
    let mut n = 2;
    while std::fs::symlink_metadata(&to).is_ok() {
        to = dir.join(format!("{stem} {n}{ext}"));
        n += 1;
    }
    to
}

/// Moves one copy to the bin under the name it was added with (the Trash keeps a file's name, so it is renamed inside a
/// folder of its own first; a name the disk won't take goes as it is stored).
fn bin_copy(p: &Path, name: &str, bin: &Bin) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("没能把附件移到废纸篓：{e}");
    match bin {
        Bin::Folder(to) => {
            std::fs::create_dir_all(to).map_err(failed)?;
            std::fs::rename(p, free_name(to, name)).or_else(|_| std::fs::rename(p, free_name(to, &p.file_name().unwrap_or_default().to_string_lossy()))).map_err(failed)
        }
        Bin::System => {
            let out = p.with_file_name(format!(".out-{}", random_name("")));
            let named = out.join(name);
            let moved = std::fs::create_dir(&out).and_then(|_| std::fs::rename(p, &named)).is_ok();
            let done = crate::youzi::assistants::pub2md::move_to_trash(if moved { &named } else { p });
            if moved && done.is_err() {
                let _ = std::fs::rename(&named, p);
            }
            let _ = std::fs::remove_dir(&out);
            done
        }
    }
}

/// Moves the copies no record uses to the bin; their rows stay as files not on this Mac. Returns how many copies.
pub fn clean(conn: &Connection, dir: &Path, bin: &Bin, open: &[i64]) -> Result<i64, String> {
    let unused: Vec<(i64, String, String)> = {
        let mut st = conn.prepare(&format!("SELECT id, name, stored FROM attachment_files f WHERE stored IS NOT NULL AND NOT {USED}")).map_err(err)?;
        let rows = st.query_map([serde_json::json!(open).to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)?
    };
    let mut removed = 0;
    for (id, name, stored) in unused {
        if !stored.contains('/') && !stored.contains("..") {
            let p = dir.join(&stored);
            if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_file()) {
                bin_copy(&p, &clean_name(&name), bin)?;
            }
        }
        conn.execute("UPDATE attachment_files SET stored = NULL, bytes = 0 WHERE id = ?1", [id]).map_err(err)?;
        removed += 1;
    }
    Ok(removed)
}

// ---------- the page's view of an image ----------

/// (bytes, content type) of a stored image for `pomelo-file://localhost/<id>`.
pub fn image_bytes(conn: &Connection, dir: &Path, id: i64) -> Result<(Vec<u8>, &'static str), String> {
    let f = info(conn, id)?;
    if f.kind != "image" {
        return Err("不是图片".into());
    }
    let p = path_of(conn, dir, id)?;
    let ext = Path::new(&f.name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "tif" | "tiff" => "image/tiff",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        _ => "application/octet-stream",
    };
    Ok((std::fs::read(p).map_err(err)?, mime))
}

// ---------- commands ----------

impl AppState {
    fn attachments_dir(&self) -> PathBuf {
        folder_of(&self.paths.root)
    }
    /// The system Trash only for the real app (as 柚子 runs: youzi::mode).
    fn attachments_bin(&self) -> Bin {
        match self.youzi.mode {
            crate::youzi::Mode::Real => Bin::System,
            crate::youzi::Mode::Mock => Bin::Folder(self.paths.root.join("attachments-trash")),
        }
    }
}

/// Files the user picked or dropped; each one is kept or fails on its own (name: reason).
#[tauri::command]
pub fn attachments_add_paths(state: State<AppState>, paths: Vec<String>) -> Result<Vec<FileInfo>, String> {
    let dir = state.attachments_dir();
    let mut out = vec![];
    let mut failed = vec![];
    state.with_db(|c| {
        for p in &paths {
            match store_path(c, &dir, Path::new(p)) {
                Ok(f) => out.push(f),
                Err(e) => failed.push(format!("{}：{e}", clean_name(p))),
            }
        }
        Ok(())
    })?;
    if out.is_empty() && !failed.is_empty() {
        return Err(failed.join("\n"));
    }
    Ok(out)
}

/// Pasted or dragged-in bytes (raw body); `x-name`: the file name, percent-encoded.
#[tauri::command]
pub fn attachments_add_bytes(state: State<AppState>, request: tauri::ipc::Request<'_>) -> Result<FileInfo, String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("没有收到文件内容".into());
    };
    let name = request.headers().get("x-name").and_then(|v| v.to_str().ok()).map(percent_decode).unwrap_or_else(|| "粘贴的图片.png".into());
    let dir = state.attachments_dir();
    state.with_db(|c| store(c, &dir, &name, data))
}

pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[tauri::command]
pub fn attachments_of(state: State<AppState>, owner: Owner, record: i64) -> Result<Vec<FileInfo>, String> {
    state.with_db(|c| of(c, owner, record))
}

#[tauri::command]
pub fn attachment_open(app: tauri::AppHandle, state: State<AppState>, id: i64) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = state.attachments_dir();
    let path = state.with_db(|c| path_of(c, &dir, id))?;
    app.opener().open_path(path.display().to_string(), None::<&str>).map_err(|e| format!("打不开这个附件：{e}"))
}

#[tauri::command]
pub fn attachments_usage(state: State<AppState>) -> Result<Usage, String> { usage_now(&state) }
#[tauri::command]
pub fn attachments_clean(state: State<AppState>) -> Result<i64, String> { clean_now(&state) }

// (what is held is asked with the database held: what comes in is noted under it too)
pub(crate) fn usage_now(state: &AppState) -> Result<Usage, String> {
    let dir = state.attachments_dir();
    state.with_db(|c| usage(c, &dir, &state.held_files()))
}
pub(crate) fn clean_now(state: &AppState) -> Result<i64, String> {
    let (dir, bin) = (state.attachments_dir(), state.attachments_bin());
    state.with_db(|c| clean(c, &dir, &bin, &state.held_files()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::db::tests::{memory_db, temp_dir};

    pub fn note(c: &Connection, text: &str) -> i64 {
        crate::modules::notes::create(c, serde_json::from_value(serde_json::json!({ "content": text })).unwrap()).unwrap().id
    }

    /// (the page: editor-parity.mjs; the editor: PlaceTests.swift)
    #[test]
    fn a_name_means_the_same_file_everywhere() {
        #[derive(Deserialize)]
        struct Table {
            files: Vec<String>,
            asked: Vec<(String, Option<String>)>,
        }
        let t: Table = serde_json::from_str(include_str!("../../../native/editor/corpus/names.json")).unwrap();
        let names = Names::new(t.files.iter().map(|n| (n.as_str(), n)));
        for (name, want) in &t.asked {
            assert_eq!(names.get(name), want.as_ref(), "{name}");
        }
        assert_eq!(Names::<i64>::new([]).get("a"), None);
    }

    #[test]
    fn store_dedupes_and_keeps_names_and_kinds() {
        let c = memory_db();
        let dir = temp_dir("att-store");
        let a = store(&c, &dir, "/Users/x/截图 1.PNG", b"png-bytes").unwrap();
        assert_eq!((a.name.as_str(), a.kind.as_str(), a.bytes, a.missing), ("截图 1.PNG", "image", 9, false));
        let b = store(&c, &dir, "again.png", b"png-bytes").unwrap();
        assert_eq!(b.id, a.id); // same bytes, one copy
        let f = store(&c, &dir, "发票.pdf", b"%PDF").unwrap();
        assert_eq!(f.kind, "file");
        assert!(store(&c, &dir, "empty.txt", b"").is_err());
        let p = path_of(&c, &dir, a.id).unwrap();
        assert!(p.starts_with(&*dir) && std::fs::read(&p).unwrap() == b"png-bytes");
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name(""), "附件");
        assert_eq!(percent_decode("%E6%88%AA%E5%9B%BE.png"), "截图.png");
        // a folder is refused, a real file is read
        assert!(store_path(&c, &dir, &dir).is_err());
        let src = dir.join("outside.txt");
        std::fs::write(&src, "hello").unwrap();
        assert_eq!(store_path(&c, &dir, &src).unwrap().name, "outside.txt");
        let (bytes, mime) = image_bytes(&c, &dir, a.id).unwrap();
        assert_eq!((bytes.as_slice(), mime), (&b"png-bytes"[..], "image/png"));
        assert!(image_bytes(&c, &dir, f.id).is_err());
    }

    #[test]
    fn exact_names_do_not_share_rows_and_numbering_skips_taken_ones() {
        let c = memory_db();
        let dir = temp_dir("att-exact");
        let a = store(&c, &dir, "img.png", b"same").unwrap();
        // the same bytes under another name: `store` reuses the row, `store_exact` makes its own (and its own copy)
        assert_eq!(store(&c, &dir, "img 2.png", b"same").unwrap().id, a.id);
        let b = store_exact(&c, &dir, "img 2.png", b"same").unwrap();
        assert!(b.id != a.id && b.name == "img 2.png" && !b.missing);
        assert!(path_of(&c, &dir, a.id).unwrap() != path_of(&c, &dir, b.id).unwrap());
        // the same name and bytes again: that row
        assert_eq!(store_exact(&c, &dir, "img 2.png", b"same").unwrap().id, b.id);
        assert_eq!(store_exact(&c, &dir, "img.png", b"same").unwrap().id, a.id);
        // a missing row of that name is filled, one of another name is not
        c.execute("INSERT INTO attachment_files (name, stored, kind, bytes, sha256) VALUES ('x.png', NULL, 'image', 0, ?1)", [crate::youzi::pdf::sha256_hex(b"other")]).unwrap();
        let gone = c.last_insert_rowid();
        assert!(store_exact(&c, &dir, "y.png", b"other").unwrap().id != gone);
        assert_eq!(store_exact(&c, &dir, "x.png", b"other").unwrap().id, gone);
        assert!(!info(&c, gone).unwrap().missing);
        let taken = ["图.png", "图 2.png"];
        assert_eq!(free_among("图.png", |n| taken.contains(&n)), "图 3.png");
        assert_eq!(free_among("noext", |n| n == "noext"), "noext 2");
        assert_eq!(free_among(".hidden", |n| n == ".hidden"), ".hidden 2");
        assert_eq!(free_among("新.png", |n| taken.contains(&n)), "新.png");
        // a name with no room left: the number stays
        for long in ["x".repeat(255), format!("{}.png", "长".repeat(251)), format!("a.{}", "b".repeat(253))] {
            let mut had = vec![long.clone()];
            for _ in 0..12 {
                let next = free_among(&long, |n| had.iter().any(|h| h == n));
                assert!(next.chars().count() <= 255 && next.ends_with(".png") == long.ends_with(".png"), "{next}");
                had.push(next);
            }
        }
    }

    #[test]
    fn links_follow_their_records_and_cleaning_keeps_used_files() {
        let c = memory_db();
        let dir = temp_dir("att-links");
        let a = store(&c, &dir, "a.png", b"aaa").unwrap().id;
        let b = store(&c, &dir, "b.pdf", b"bbb").unwrap().id;
        let n = note(&c, "带图的笔记");
        set(&c, Owner::Note, n, &[b, a, b]).unwrap();
        assert_eq!(of(&c, Owner::Note, n).unwrap().iter().map(|f| f.id).collect::<Vec<_>>(), [b, a]);
        assert!(set(&c, Owner::Note, n, &[999]).is_err());
        assert_eq!(usage(&c, &dir, &[]).unwrap().unused, 0);
        // the record goes → its links go (prune), the copies stay until cleaned
        crate::modules::notes::delete(&c, n).unwrap();
        assert!(all_of(&c, Owner::Note).unwrap().is_empty());
        let u = usage(&c, &dir, &[]).unwrap();
        assert_eq!((u.files, u.unused, u.unused_bytes), (2, 2, 6));
        let keep = store(&c, &dir, "c.png", b"ccc").unwrap().id;
        let n2 = note(&c, "另一条");
        set(&c, Owner::Note, n2, &[keep]).unwrap();
        // cleaning: the unused copies go to the bin under their names, the rows stay as files not here
        let bin = temp_dir("att-bin");
        std::fs::write(bin.join("a.png"), "an older a.png").unwrap();
        assert_eq!(clean(&c, &dir, &Bin::Folder(bin.to_path_buf()), &[]).unwrap(), 2);
        assert!(path_of(&c, &dir, a).is_err() && path_of(&c, &dir, keep).is_ok());
        assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 1);
        assert_eq!((std::fs::read(bin.join("a 2.png")).unwrap(), std::fs::read(bin.join("b.pdf")).unwrap()), (b"aaa".to_vec(), b"bbb".to_vec()));
        assert!(info(&c, a).unwrap().missing && info(&c, b).unwrap().missing);
        let u = usage(&c, &dir, &[]).unwrap();
        assert_eq!((u.files, u.unused), (1, 0));
        assert_eq!(clean(&c, &dir, &Bin::Folder(bin.to_path_buf()), &[]).unwrap(), 0);
        // a step undone later may link a cleaned file again: it shows as missing, and no new file takes its id
        set(&c, Owner::Note, n2, &[keep, a]).unwrap();
        assert!(of(&c, Owner::Note, n2).unwrap()[1].missing);
        assert!(store(&c, &dir, "new.png", b"nnn").unwrap().id > keep);
        // the same bytes dragged back from the Trash fill it in again
        assert_eq!(store(&c, &dir, "a 2.png", b"aaa").unwrap().id, a);
        assert!(!of(&c, Owner::Note, n2).unwrap()[1].missing);
    }

    #[test]
    fn imported_names_relink_by_bytes_or_wait_as_missing() {
        let c = memory_db();
        let dir = temp_dir("att-import");
        let a = store(&c, &dir, "a.png", b"aaa").unwrap();
        let recs = records_of(std::slice::from_ref(&a), &c).unwrap();
        assert_eq!(import_records(&c, &recs, false).unwrap(), [a.id]);
        let other = AttachmentRecord { name: "别处.jpg".into(), sha256: crate::youzi::pdf::sha256_hex(b"elsewhere") };
        let ids = import_records(&c, std::slice::from_ref(&other), false).unwrap();
        let f = info(&c, ids[0]).unwrap();
        assert_eq!((f.name.as_str(), f.kind.as_str(), f.missing), ("别处.jpg", "image", true));
        assert_eq!(import_records(&c, &[other], false).unwrap(), ids); // known by name now
        // the same bytes added later fill the missing file
        assert_eq!(store(&c, &dir, "x.jpg", b"elsewhere").unwrap().id, ids[0]);
        assert!(!info(&c, ids[0]).unwrap().missing);
        assert!(check_records(&[AttachmentRecord { name: "x".into(), sha256: "zz".into() }]).is_err());
    }

    /// Really moves one made-up file to the Mac's Trash (it stays there as `pomelo-trash-check.png`).
    #[test]
    #[ignore]
    fn real_trash_takes_a_copy_under_its_own_name() {
        let dir = temp_dir("att-trash");
        let p = dir.join("0a1b2c.png");
        std::fs::write(&p, b"made up").unwrap();
        bin_copy(&p, "pomelo-trash-check.png", &Bin::System).unwrap();
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
    }
}
