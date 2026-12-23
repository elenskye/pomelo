//! Data directory layout. Debug builds (`tauri dev`, `cargo test`) use a separate
//! "Pomelo OS Dev" folder so development never touches real data.
//! `POMELO_DATA_DIR` overrides the location (used for measurements / scratch runs).

use std::path::{Path, PathBuf};

pub const DATA_DIR_ENV: &str = "POMELO_DATA_DIR";

pub fn is_dev() -> bool {
    cfg!(debug_assertions)
}

pub fn data_dir_name() -> &'static str {
    if is_dev() {
        "Pomelo OS Dev"
    } else {
        "Pomelo OS"
    }
}

/// `base` = ~/Library/Application Support.
pub fn resolve_root(base: &Path, env_override: Option<PathBuf>) -> PathBuf {
    env_override.unwrap_or_else(|| base.join(data_dir_name()))
}

/// One Pomelo per data folder. At login the LaunchAgent (autostart.rs) and macOS's "reopen windows when logging back
/// in" each start one: two icons in the Dock, two processes on the same databases. Whoever locks `<root>/.lock` first
/// stays (`keep` holds the lock until the process ends, however it ends); true = another Pomelo has it, and this one
/// leaves before it draws anything (lib.rs `run`). The dev build and scratch folders (`POMELO_DATA_DIR`) have their own
/// roots, so they run beside the installed app. A lock that can't be made or asked about never keeps Pomelo from opening.
pub fn already_open(root: &Path, keep: &std::sync::OnceLock<std::fs::File>) -> bool {
    if std::fs::create_dir_all(root).is_err() {
        return false;
    }
    let Ok(file) = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(root.join(".lock")) else { return false };
    match file.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => true,
        Err(_) => false,
        Ok(()) => {
            let _ = keep.set(file);
            false
        }
    }
}

/// The data folder before Tauri is up (`run`'s first line); None: no home folder to look in.
pub fn root_at_start() -> Option<PathBuf> {
    let overridden = std::env::var_os(DATA_DIR_ENV).map(PathBuf::from);
    if overridden.is_some() {
        return overridden;
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(resolve_root(&home.join("Library/Application Support"), None))
}

#[derive(Debug, Clone)]
pub struct DataPaths {
    pub root: PathBuf,
    pub db: PathBuf,
    /// 柚子 (AI): its own database + attachment folder, so pomelo.db never changes for it.
    pub youzi_db: PathBuf,
    pub youzi_files: PathBuf,
    /// everything search computes from the data (rebuilt when missing; never backed up).
    pub search_db: PathBuf,
    /// where each article was left (native_editor/places.rs; never backed up).
    pub places_db: PathBuf,
    pub backups: PathBuf,
}

/// 柚子's copies sit beside youzi.db (files.rs `renew` finds them from the connection).
pub fn youzi_files_beside(youzi_db: &Path) -> PathBuf {
    youzi_db.with_file_name("youzi-files")
}

impl DataPaths {
    pub fn new(root: PathBuf) -> Self {
        Self {
            db: root.join("pomelo.db"),
            youzi_db: root.join("youzi.db"),
            youzi_files: youzi_files_beside(&root.join("youzi.db")),
            search_db: root.join("search.db"),
            places_db: root.join("places.db"),
            backups: root.join("backups"),
            root,
        }
    }

    pub fn ensure(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.backups)
            .map_err(|e| format!("无法创建数据目录 {}：{e}", self.root.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_data_folder_is_held_by_one_pomelo() {
        let dir = crate::db::tests::temp_dir("one-pomelo");
        let root: &Path = dir.as_ref();
        let (first, second, other) = (std::sync::OnceLock::new(), std::sync::OnceLock::new(), std::sync::OnceLock::new());
        assert!(!already_open(root, &first) && first.get().is_some());
        // a second one on the same folder leaves; one on another folder (dev, scratch) stays
        assert!(already_open(root, &second) && second.get().is_none());
        assert!(!already_open(&root.join("scratch"), &other));
        // the first is gone (its lock with it): the next one stays
        drop(first);
        assert!(!already_open(root, &second) && second.get().is_some());
    }

    #[test]
    fn debug_builds_use_dev_dir() {
        assert_eq!(data_dir_name(), "Pomelo OS Dev");
        let base = Path::new("/base");
        assert_eq!(resolve_root(base, None), base.join("Pomelo OS Dev"));
        assert_eq!(resolve_root(base, Some("/x".into())), PathBuf::from("/x"));
    }

    #[test]
    fn layout() {
        let p = DataPaths::new("/r".into());
        assert_eq!(p.db, PathBuf::from("/r/pomelo.db"));
        assert_eq!(p.backups, PathBuf::from("/r/backups"));
        assert_eq!(p.youzi_db, PathBuf::from("/r/youzi.db"));
        assert_eq!(p.youzi_files, PathBuf::from("/r/youzi-files"));
        assert_eq!(p.search_db, PathBuf::from("/r/search.db"));
        assert_eq!(p.places_db, PathBuf::from("/r/places.db"));
    }
}
