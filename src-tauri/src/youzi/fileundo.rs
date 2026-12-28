//! 改文件 without a click, and 一键撤销 (站主 2026-12-10, Pith's way): every file the toolboxes change (Word,
//! Excel / CSV, PowerPoint, PDF, Markdown / text) that isn't open, 柚子 writes itself at the reply's end; the card under the reply then
//! says 已写入 and has 撤销. The rest of the rules are here (`Place`):
//! - Held for a click (the card as before: ticks, 写入文件), `gate`: an Office file open now (`open`: its lock file
//!   beside it, `~$…` or LibreOffice's `.~lock.…#`, and the app that makes it running — a lock file left by a crash
//!   isn't open; PDF and text files can't tell, never open); a change the engine's list says to ask about every time
//!   (`confirm: always`: pdf_redact, drafts.rs, `CONFIRM`); a file in a protected place (janitor/rules.rs `Protected`: Pomelo's
//!   data, the keychain, ~/Documents/Studio/LLM, Seeker, the website…; VAULT is never even listed: toolbox.rs); mock mode (the
//!   dev app, tests, a `POMELO_DATA_DIR` build) outside the temporary folder and its own data folder (`roots`); a file
//!   over `MAX_DIRECT`. 写入文件 on a card whose file is still open is refused (「先关 Word」).
//! - Writing (`replace`): refused when the file isn't what 柚子 read (its sha256); the file as it was before this reply
//!   is copied once into `youzi-undo/<run_id>/` (several steps in a reply: one copy, the one before the first); then
//!   written as work.rs writes (a temporary file beside it, renamed over it, its permissions kept). The sha256 after
//!   is kept for 撤销. What is about to be written is noted beside the copy until the card says so (drafts.rs `Note`).
//! - New files (the write tools without `revises`: word_create, excel_create, pdf_split, image_prep, audio_prep…) go to the Desktop (mock mode: a pretend one in the data folder), never over a
//!   file (「 (2)」…); into a folder the user named in the conversation only once it was allowed (asked once with a 问我
//!   card, remembered: preference `work.folders`; never a protected one; nobody there to ask — a 定时任务 — the Desktop).
//! - 撤销 (`undo`): puts the copy back (a new file: into the Trash); when the file changed since Pomelo wrote it, it
//!   says so first (「改过 · 照样撤销」), and going ahead copies the file as it is now too. Open: refused.
//! - The copies go after `KEEP_DAYS` (`sweep`, from the monitor; a card older has no 撤销); never in backups, exports,
//!   search or ⌘Z (`with_youzi_undo` doesn't touch any of this; a card's state isn't undoable either).
//! - Tests and mock mode: the Desktop, the Trash and 「is Word running」 are pretend ones (`Place::test`, `Place::new`).

use super::assistants::janitor::rules::{self, Protected};
use super::pdf::{sha256_file, sha256_hex};
use super::store::{pref_get, pref_set};
use super::work;
use super::Mode;
use crate::AppState;
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// How long 撤销 stays.
pub const KEEP_DAYS: i64 = 30;
/// A file bigger than this isn't written without a click (its copy would be too).
pub const MAX_DIRECT: u64 = 50 * 1024 * 1024;
/// The folders new files may go into, besides the Desktop (allowed once each).
const FOLDERS: &str = "work.folders";

/// Why a card waits for a click (file_edits.held).
pub const OPEN: &str = "open";
pub const PROTECTED: &str = "protected";
pub const DEV: &str = "dev";
pub const BIG: &str = "big";
/// The tool asks every time (drafts.rs), whatever the file.
pub const CONFIRM: &str = "confirm";

/// The apps running (bundle ids).
pub type Apps = Arc<dyn Fn() -> HashSet<String> + Send + Sync>;
/// Moves a file to the Trash.
pub type Trash = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

/// Whether a file is written without a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Direct,
    /// Held for a click: `OPEN`, `PROTECTED`, `DEV`, `BIG`.
    Held(&'static str),
}

/// Where and how this run of Pomelo writes files.
#[derive(Clone)]
pub struct Place {
    /// youzi-undo/
    pub undo: PathBuf,
    /// Where new files go.
    pub desktop: PathBuf,
    /// Mock mode: the only folders written without a click (canonical); None: anywhere.
    roots: Option<Vec<PathBuf>>,
    protected: Protected,
    /// The temporary folder (canonical): `/private/…` there isn't the system's.
    tmp: PathBuf,
    apps: Apps,
    trash: Trash,
}

fn canonical(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// The data folder's youzi-undo/ (beside youzi-files/).
pub fn undo_dir(files_dir: &Path) -> PathBuf {
    files_dir.with_file_name("youzi-undo")
}

impl Place {
    /// This run of Pomelo's (not inside a `with_db` of pomelo.db: it reads the website's folder there).
    pub fn of(app: &AppHandle) -> Place {
        let st = app.state::<AppState>();
        let home = std::env::var("HOME").unwrap_or_default();
        let site = st.with_db(|c| crate::settings::get(c, crate::site::FOLDER_KEY)).ok().flatten().and_then(|v| v.as_str().map(str::to_string)).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("{home}/Documents/Forge/personal-website"));
        let files = st.youzi.files_dir();
        Place::new(st.youzi.mode, files.parent().unwrap_or(files), &home, &site)
    }

    /// The real app: the real Desktop, Trash and running apps. Mock mode: a pretend Desktop and Trash in the data folder,
    /// every Office app 「running」 (a lock file alone makes a file open), writing only in the temporary folder and the
    /// data folder.
    pub fn new(mode: Mode, data: &Path, home: &str, site: &str) -> Place {
        let undo = data.join("youzi-undo");
        let protected = Protected::new(home, site);
        let tmp = canonical(&std::env::temp_dir());
        match mode {
            Mode::Real => Place { undo, desktop: Path::new(home).join("Desktop"), roots: None, protected, tmp, apps: Arc::new(real_apps), trash: Arc::new(|p: &Path| super::assistants::pub2md::move_to_trash(p)) },
            Mode::Mock => {
                let bin = data.join("废纸篓");
                Place { undo, desktop: data.join("桌面"), roots: Some(vec![tmp.clone(), canonical(data)]), protected, tmp, apps: Arc::new(|| rules::OFFICE_APPS.iter().map(|a| a.to_string()).collect()), trash: Arc::new(move |p: &Path| pretend_trash(&bin, p)) }
            }
        }
    }

    /// Tests: everything in `dir` (Desktop, Trash, youzi-undo, a home with its protected places), no app running, writing
    /// in the temporary folder.
    #[cfg(test)]
    pub fn test(dir: &Path) -> Place {
        let home = dir.join("home");
        let bin = dir.join("Trash");
        let p = Place::new(Mode::Mock, &dir.join("data"), &home.to_string_lossy(), &home.join("Documents/Forge/personal-website").to_string_lossy());
        Place { desktop: dir.join("Desktop"), apps: Arc::new(HashSet::new), trash: Arc::new(move |p: &Path| pretend_trash(&bin, p)), ..p }
    }

    /// Tests: these apps running.
    #[cfg(test)]
    pub fn running(mut self, apps: &[&str]) -> Place {
        let apps: HashSet<String> = apps.iter().map(|a| a.to_string()).collect();
        self.apps = Arc::new(move || apps.clone());
        self
    }

    /// Tests: mock mode's rule with only these folders.
    #[cfg(test)]
    pub fn only_in(mut self, roots: &[&Path]) -> Place {
        self.roots = Some(roots.iter().map(|r| canonical(r)).collect());
        self
    }

    /// Why `path` is protected (VAULT, Seeker, the website…); None: it isn't.
    pub fn protected(&self, path: &Path) -> Option<&'static str> {
        let real = canonical(path);
        let why = self.protected.of(&path.to_string_lossy()).or_else(|| self.protected.of(&real.to_string_lossy()));
        // the temporary folder sits under /private: not the system's
        why.filter(|w| !(*w == "系统" && real.starts_with(&self.tmp)))
    }

    /// Mock mode: outside the folders it may write in.
    fn outside(&self, path: &Path) -> bool {
        let real = canonical(path);
        self.roots.as_ref().is_some_and(|roots| !roots.iter().any(|r| real.starts_with(r)))
    }

    /// Whether 柚子 writes `path` itself, or a card waits for a click.
    pub fn gate(&self, path: &Path) -> Gate {
        if self.protected(path).is_some() {
            return Gate::Held(PROTECTED);
        }
        if self.outside(path) {
            return Gate::Held(DEV);
        }
        if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_DIRECT) {
            return Gate::Held(BIG);
        }
        if self.open(path).is_some() {
            return Gate::Held(OPEN);
        }
        Gate::Direct
    }

    /// The app that has `path` open now (Word, Excel, PowerPoint, LibreOffice): its lock file is there and the app is running.
    pub fn open(&self, path: &Path) -> Option<&'static str> {
        let (app, ids) = lock_of(path)?;
        let running = (self.apps)();
        ids.iter().any(|id| running.contains(*id)).then_some(app)
    }

    /// A folder new files may go into without asking: the Desktop, or one allowed before. Never a protected one.
    pub fn allowed(&self, conn: &Connection, folder: &Path) -> bool {
        canonical(folder) == canonical(&self.desktop) || (self.protected(folder).is_none() && allowed_folders(conn).iter().any(|f| canonical(Path::new(f)) == canonical(folder)))
    }

    /// Where a new file goes for a `folder` the model asked for (None: the Desktop). `can_ask`: I'm there to be asked;
    /// nobody is (定时任务): only the Desktop, a folder allowed in a conversation neither.
    pub fn folder_for(&self, conn: &Connection, asked: Option<&str>, can_ask: bool) -> Folder {
        let Some(asked) = asked.map(str::trim).filter(|a| !a.is_empty()) else { return Folder::Use(self.desktop.clone()) };
        let home = std::env::var("HOME").unwrap_or_default();
        let p = match asked.strip_prefix("~/") {
            Some(rest) => Path::new(&home).join(rest),
            None if asked == "~" => PathBuf::from(&home),
            None => PathBuf::from(asked),
        };
        if canonical(&p) == canonical(&self.desktop) {
            return Folder::Use(self.desktop.clone());
        }
        if !p.is_absolute() || !p.is_dir() {
            return Folder::Desktop("没有这个文件夹");
        }
        if self.protected(&p).is_some() {
            return Folder::Desktop("那个文件夹受保护，不能存");
        }
        if self.outside(&p) {
            return Folder::Desktop("开发版只存进自己的文件夹");
        }
        if !can_ask {
            return Folder::Desktop("没人能答应存到别的文件夹");
        }
        if self.allowed(conn, &p) {
            Folder::Use(p)
        } else {
            Folder::Ask(p)
        }
    }

    /// Writes `bytes` over `path` (card `run_id`'s file): refused when it isn't `expected` (its sha256) any more; before
    /// that, the file as it is now is copied for 撤销, and `before` (given what is returned) says it may go on. (sha256
    /// after, the copy's place under youzi-undo/.)
    pub fn replace(&self, run_id: i64, path: &Path, name: &str, expected: &str, bytes: &[u8], before: impl FnOnce(&str, &str) -> Result<(), String>) -> Result<(String, String), String> {
        let now = std::fs::read(path).map_err(|_| "读不了这个文件，可能已经移走或删除了".to_string())?;
        if sha256_hex(&now) != expected {
            return Err(changed(name));
        }
        let (after, snap) = (sha256_hex(bytes), self.copy(run_id, path, "before", Some(&now))?);
        before(&after, &snap)?;
        // a symlink stays one: the file it points at is written
        work::replace_file(&canonical(path), name, bytes)?;
        Ok((after, snap))
    }

    /// A copy of `bytes` (None: the file at `path` as it is) under youzi-undo/<run>/ as `<what>.<ext>` (`<what>-2.<ext>`…
    /// when there).
    fn copy(&self, run_id: i64, path: &Path, what: &str, bytes: Option<&[u8]>) -> Result<String, String> {
        let dir = self.undo.join(run_id.to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("没能留撤销用的副本：{e}"))?;
        let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let mut k = 1;
        let file = loop {
            let f = if k == 1 { format!("{what}{ext}") } else { format!("{what}-{k}{ext}") };
            if !dir.join(&f).exists() {
                break f;
            }
            k += 1;
        };
        let to = dir.join(&file);
        bytes.map_or_else(|| std::fs::copy(path, &to).map(|_| ()), |b| std::fs::write(&to, b)).map_err(|e| format!("没能留撤销用的副本：{e}"))?;
        Ok(format!("{run_id}/{file}"))
    }

    /// 撤销 a card (`Undoable`, read from youzi.db). `force`: also when the file changed since (its state now is copied
    /// first).
    pub fn undo(&self, u: &Undoable, force: bool) -> Result<Undone, String> {
        let path = Path::new(&u.path);
        // (never read whole: a new recording can be long)
        let changed = sha256_file(path).map_err(|_| "找不到这个文件了".to_string())? != u.after;
        if changed && !force {
            return Ok(Undone::Changed);
        }
        if let Some(app) = self.open(path) {
            return Err(format!("先关 {app}"));
        }
        let before = match &u.snapshot {
            Some(s) => Some(std::fs::read(self.undo.join(s)).map_err(|_| "撤销用的副本已经清掉了".to_string())?),
            None if u.new => None,
            None => return Err("这次没有撤销用的副本".into()),
        };
        if changed {
            self.copy(u.run_id, path, "now", None)?;
        }
        match before {
            Some(b) => work::replace_file(&canonical(path), &u.name, &b)?,
            None => (self.trash)(path)?,
        }
        Ok(Undone::Done)
    }
}

/// What a new file's folder comes to.
#[derive(Debug, Clone, PartialEq)]
pub enum Folder {
    Use(PathBuf),
    /// Not allowed yet: ask the user.
    Ask(PathBuf),
    /// The Desktop instead, and why.
    Desktop(&'static str),
}

/// The folders allowed for new files (besides the Desktop).
pub fn allowed_folders(conn: &Connection) -> Vec<String> {
    pref_get::<Vec<String>>(conn, FOLDERS).ok().flatten().unwrap_or_default()
}

/// The user allowed `folder` for new files: remembered (never asked again).
pub fn allow_folder(conn: &Connection, folder: &Path) -> Result<(), String> {
    let mut all = allowed_folders(conn);
    let f = folder.display().to_string();
    if !all.contains(&f) {
        all.push(f);
    }
    pref_set(conn, FOLDERS, &all)
}

/// The question a 问我 card asks for a folder.
pub fn ask_folder(folder: &Path) -> super::ask::Question {
    let home = std::env::var("HOME").unwrap_or_default();
    let shown = folder.display().to_string();
    let shown = if !home.is_empty() && shown.starts_with(&home) { format!("~{}", &shown[home.len()..]) } else { shown };
    super::ask::Question { question: format!("柚子新建的文件存到「{shown}」？以后存这里不再问。"), kind: "judge".into(), options: vec!["是".into(), "否".into()] }
}

/// The app a lock file beside `path` says has it open, and the apps (bundle ids) that would make it so; text files have none.
fn lock_of(path: &Path) -> Option<(&'static str, &'static [&'static str])> {
    const WORD: &[&str] = &["com.microsoft.Word", "com.kingsoft.wpsoffice.mac", "com.kingsoft.wpsoffice.mac.global"];
    const PPT: &[&str] = &["com.microsoft.Powerpoint", "com.kingsoft.wpsoffice.mac", "com.kingsoft.wpsoffice.mac.global"];
    const EXCEL: &[&str] = &["com.microsoft.Excel", "com.kingsoft.wpsoffice.mac", "com.kingsoft.wpsoffice.mac.global"];
    const LIBRE: &[&str] = &["org.libreoffice.script"];
    let (dir, name) = (path.parent()?, path.file_name()?.to_str()?);
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let office = match ext.as_str() {
        "pptx" | "pptm" => ("PowerPoint", PPT),
        "docx" | "docm" | "doc" => ("Word", WORD),
        "xlsx" | "xlsm" | "xls" | "csv" | "tsv" => ("Excel", EXCEL),
        _ => return None,
    };
    if name.starts_with("~$") {
        return None;
    }
    let len = name.chars().count();
    let libre = format!(".~lock.{name}#");
    let mut found = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let n = e.file_name();
        let Some(n) = n.to_str() else { continue };
        if n == libre {
            return Some(("LibreOffice", LIBRE));
        }
        // Accept both full and shortened Office owner names after ~$
        if let Some(rest) = n.strip_prefix("~$") {
            if !rest.is_empty() && name.ends_with(rest) && rest.chars().count() + 2 >= len {
                found = Some(office);
            }
        }
    }
    found
}

/// The apps running now (bundle ids): DevJanitor's way (`ps`, each app's Info.plist).
fn real_apps() -> HashSet<String> {
    super::assistants::janitor::system::Sys::Real.running().1
}

/// Mock mode's and the tests' Trash: a folder (never the real one).
fn pretend_trash(bin: &Path, p: &Path) -> Result<(), String> {
    std::fs::create_dir_all(bin).map_err(|e| e.to_string())?;
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    let mut to = bin.join(&name);
    let mut k = 2;
    while to.exists() {
        to = bin.join(format!("{k} {name}"));
        k += 1;
    }
    std::fs::rename(p, &to).map_err(|e| format!("没能移到废纸篓：{e}"))
}

pub fn changed(name: &str) -> String {
    format!("「{name}」在这之间被改过了，没写进去：让柚子重新改一次")
}

// ---------- youzi.db ----------

/// A written card 撤销 can put back.
#[derive(Debug, Clone)]
pub struct Undoable {
    pub run_id: i64,
    pub path: String,
    pub name: String,
    pub new: bool,
    pub after: String,
    pub snapshot: Option<String>,
}

/// What 撤销 came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undone {
    Done,
    /// The file changed since Pomelo wrote it: nothing done, ask first.
    Changed,
}

/// Since when a written card can still be undone (an SQL expression, like `NOW`).
pub fn since() -> String {
    format!("strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-{KEEP_DAYS} days')")
}

/// The card `run_id` as 撤销 needs it: written by this version (its sha256 after), within `KEEP_DAYS`.
pub fn undoable(conn: &Connection, run_id: i64) -> Result<Undoable, String> {
    super::drafts::catch_up(conn, run_id)?;
    let row: Option<(String, String, String, String, Option<String>, Option<String>, bool)> = conn
        .query_row(&format!("SELECT path, name, kind, state, after_sha256, snapshot, decided_at >= {} FROM file_edits WHERE run_id = ?1", since()), [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get::<_, Option<bool>>(6)?.unwrap_or(false))))
        .ok();
    let Some((path, name, kind, state, after, snapshot, recent)) = row else { return Err("找不到这些改动".into()) };
    if state == "undone" {
        return Err("已经撤销了".into());
    }
    let Some(after) = after.filter(|_| state == "written") else { return Err("这些改动撤销不了".into()) };
    if !recent {
        return Err(format!("超过 {KEEP_DAYS} 天，撤销不了了"));
    }
    Ok(Undoable { run_id, new: work::is_new(&kind), path, name, after, snapshot })
}

/// The card after 撤销.
pub fn undone(conn: &Connection, run_id: i64) -> Result<(), String> {
    conn.execute(&format!("UPDATE file_edits SET state = 'undone', undone_at = {} WHERE run_id = ?1", super::store::NOW), [run_id]).map_err(crate::modules::common::err)?;
    Ok(())
}

/// The copies past `KEEP_DAYS`, and those of cards gone (a conversation deleted): removed. How many folders went.
pub fn sweep(conn: &Connection, undo: &Path) -> Result<usize, String> {
    let Ok(dirs) = std::fs::read_dir(undo) else { return Ok(0) };
    let mut gone = 0;
    for d in dirs.flatten() {
        let keep = d.file_name().to_str().and_then(|n| n.parse::<i64>().ok()).is_some_and(|run| {
            conn.query_row(&format!("SELECT count(*) FROM file_edits WHERE run_id = ?1 AND (decided_at IS NULL OR decided_at >= {})", since()), params![run], |r| r.get::<_, i64>(0)).unwrap_or(1) > 0
        });
        if !keep && std::fs::remove_dir_all(d.path()).is_ok() {
            gone += 1;
        }
    }
    Ok(gone)
}

#[cfg(test)]
mod tests;
