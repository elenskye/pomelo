//! places.db: where each article was left (the caret, the scrolling, what is folded): numbers only, never its words, so
//! an encrypted article's is no different. Opened as the computed databases are (db.rs `Derived`): never backed up,
//! exported or undone; one that is missing, broken or of another version is made again and every article opens at its start.
//! - An article is its id and its created_at (an id can be another article's after a restore); one that doesn't match is as
//!   good as none. Its updated_at is kept and given back: whether the text is still the one the place was in is the
//!   caller's to say.
//! - Nothing here may keep an article from opening or being saved: what goes wrong is only logged.
//! - The `KEEP` written last are kept.
use crate::db;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{path::{Path, PathBuf}, sync::Mutex};

const KEEP: i64 = 5000;
const SCHEMA: &str = "
CREATE TABLE places (
  article_id INTEGER PRIMARY KEY,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  seq        INTEGER NOT NULL UNIQUE,
  at         INTEGER NOT NULL,
  len        INTEGER NOT NULL,
  back       INTEGER NOT NULL,
  tbl        INTEGER,
  row        INTEGER,
  col        INTEGER,
  x          REAL NOT NULL,
  top        INTEGER NOT NULL,
  part       REAL NOT NULL,
  folds      TEXT NOT NULL,
  chars      INTEGER NOT NULL
) STRICT;";
const DB: db::Derived = db::Derived { what: "文章的位置", not_it: "不是文章的位置", version: 1, schema: SCHEMA, probe: "places" };

/// A table's cell: where the table starts, its row (the head is 0) and column.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub table: i64,
    pub row: i64,
    pub column: i64,
}

/// All offsets are UTF-16, into the Markdown.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spot {
    /// The article's, of the text the place is in (Rust's to say: the editor doesn't know it).
    #[serde(default)]
    pub updated_at: String,
    /// The selection; `back`: the end that moves is the lower one.
    pub at: i64,
    pub len: i64,
    pub back: bool,
    /// The cell the selection is in, and how far its table is scrolled sideways.
    pub cell: Option<Cell>,
    pub x: f64,
    /// The first visible line's first character, and how much of that line is scrolled away (0 to 1).
    pub top: i64,
    pub part: f64,
    /// Where the folded lines start.
    pub folds: Vec<i64>,
    /// How long the text was.
    pub chars: i64,
}

pub fn read(c: &Connection, id: i64, created_at: &str) -> Option<Spot> {
    let row = c
        .query_row("SELECT updated_at, at, len, back, tbl, row, col, x, top, part, folds, chars FROM places WHERE article_id = ?1 AND created_at = ?2", params![id, created_at], |r| {
            let cell = match (r.get(4)?, r.get(5)?, r.get(6)?) {
                (Some(table), Some(row), Some(column)) => Some(Cell { table, row, column }),
                _ => None,
            };
            let spot = Spot { updated_at: r.get(0)?, at: r.get(1)?, len: r.get(2)?, back: r.get(3)?, cell, x: r.get(7)?, top: r.get(8)?, part: r.get(9)?, folds: vec![], chars: r.get(11)? };
            Ok((spot, r.get::<_, String>(10)?))
        })
        .optional();
    match row {
        Ok(row) => row.map(|(spot, folds)| Spot { folds: serde_json::from_str(&folds).unwrap_or_default(), ..spot }),
        Err(e) => {
            eprintln!("[places] {e}");
            None
        }
    }
}

pub fn write(c: &Connection, id: i64, created_at: &str, spot: &Spot) {
    if let Err(e) = put(c, id, created_at, spot, KEEP) {
        eprintln!("[places] {e}");
    }
}

fn put(c: &Connection, id: i64, created_at: &str, s: &Spot, keep: i64) -> rusqlite::Result<()> {
    // (SQLite stores NaN as NULL)
    let real = |n: f64| if n.is_finite() { n } else { 0.0 };
    let folds = serde_json::to_string(&s.folds).expect("numbers");
    c.execute(
        "INSERT OR REPLACE INTO places (article_id, created_at, seq, updated_at, at, len, back, tbl, row, col, x, top, part, folds, chars)
         VALUES (?1, ?2, (SELECT coalesce(max(seq), 0) + 1 FROM places), ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![id, created_at, s.updated_at, s.at, s.len, s.back, s.cell.map(|c| c.table), s.cell.map(|c| c.row), s.cell.map(|c| c.column), real(s.x), s.top, real(s.part), folds, s.chars],
    )?;
    c.execute("DELETE FROM places WHERE seq <= (SELECT seq FROM places ORDER BY seq DESC LIMIT 1 OFFSET ?1)", [keep]).map(|_| ())
}

/// The database, opened when first asked for. One that doesn't open is tried again the next time.
pub struct Places {
    path: PathBuf,
    db: Mutex<Option<Connection>>,
}

impl Places {
    pub fn new(path: &Path) -> Self {
        Self { path: path.to_path_buf(), db: Mutex::new(None) }
    }

    pub fn read(&self, id: i64, created_at: &str) -> Option<Spot> {
        self.with(|c| read(c, id, created_at)).flatten()
    }

    pub fn write(&self, id: i64, created_at: &str, spot: &Spot) {
        self.with(|c| write(c, id, created_at, spot));
    }

    fn with<T>(&self, f: impl FnOnce(&Connection) -> T) -> Option<T> {
        let mut g = self.db.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none() {
            match DB.open(&self.path) {
                Ok(c) => *g = Some(c),
                Err(e) => eprintln!("[places] {e}"),
            }
        }
        g.as_ref().map(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::temp_dir;

    const DAY: &str = "2026-12-23T08:00:00.000Z";
    fn spot(at: i64) -> Spot {
        Spot { updated_at: "2026-12-23T09:30:00.123Z".into(), at, len: 7, back: true, cell: Some(Cell { table: 100, row: 0, column: 3 }), x: 41.5, top: 120, part: 0.25, folds: vec![0, 300, 42], chars: 60_000 }
    }

    #[test]
    fn places_come_back_as_they_were_written() {
        let dir = temp_dir("places-back");
        let path = dir.join("places.db");
        let p = Places::new(&path);
        assert_eq!(p.read(1, DAY), None);
        p.write(1, DAY, &spot(5));
        p.write(2, DAY, &Spot::default());
        assert_eq!(p.read(1, DAY), Some(spot(5)));
        p.write(1, DAY, &spot(9));
        drop(p);
        // another run of the App
        let p = Places::new(&path);
        assert_eq!(p.read(1, DAY), Some(spot(9)));
        assert_eq!(p.read(2, DAY), Some(Spot::default()));
        assert_eq!(serde_json::to_string(&spot(9)).unwrap(), r#"{"updatedAt":"2026-12-23T09:30:00.123Z","at":9,"len":7,"back":true,"cell":{"table":100,"row":0,"column":3},"x":41.5,"top":120,"part":0.25,"folds":[0,300,42],"chars":60000}"#);
        // a number that is none
        p.write(3, DAY, &Spot { part: f64::NAN, x: f64::INFINITY, cell: None, ..spot(1) });
        assert_eq!(p.read(3, DAY), Some(Spot { part: 0.0, x: 0.0, cell: None, ..spot(1) }));
    }

    #[test]
    fn places_of_another_article_with_the_same_id_are_none() {
        let dir = temp_dir("places-same-id");
        let p = Places::new(&dir.join("places.db"));
        p.write(1, DAY, &spot(5));
        assert_eq!(p.read(1, "2026-12-24T08:00:00.000Z"), None);
        p.write(1, "2026-12-24T08:00:00.000Z", &spot(6));
        assert_eq!(p.read(1, "2026-12-24T08:00:00.000Z"), Some(spot(6)));
        assert_eq!(p.read(1, DAY), None);
    }

    #[test]
    fn places_written_longest_ago_go_first() {
        let dir = temp_dir("places-keep");
        let c = DB.open(&dir.join("places.db")).unwrap();
        for id in 1..=4 {
            put(&c, id, DAY, &spot(id), 4).unwrap();
        }
        put(&c, 1, DAY, &spot(10), 4).unwrap(); // written again: the newest now
        put(&c, 5, DAY, &spot(5), 4).unwrap();
        assert_eq!((1..=5).filter(|id| read(&c, *id, DAY).is_some()).collect::<Vec<_>>(), [1, 3, 4, 5]);
        assert_eq!(KEEP, 5000);
    }

    #[test]
    fn places_that_are_broken_start_over_and_that_cannot_open_are_only_logged() {
        let dir = temp_dir("places-broken");
        let path = dir.join("places.db");
        std::fs::write(&path, "not a database at all, but long enough to be read as one".repeat(40)).unwrap();
        let p = Places::new(&path);
        assert_eq!(p.read(1, DAY), None);
        p.write(1, DAY, &spot(5));
        assert_eq!(p.read(1, DAY), Some(spot(5)));
        // no folder to put it in; then there is one
        let late = Places::new(&dir.join("gone/places.db"));
        late.write(1, DAY, &spot(5));
        assert_eq!(late.read(1, DAY), None);
        std::fs::create_dir(dir.join("gone")).unwrap();
        late.write(1, DAY, &spot(5));
        assert_eq!(late.read(1, DAY), Some(spot(5)));
        // the table is taken away under it
        let c = DB.open(&path).unwrap();
        c.execute_batch("DROP TABLE places").unwrap();
        write(&c, 1, DAY, &spot(5));
        assert_eq!(read(&c, 1, DAY), None);
        // the folds are no list: the rest still holds
        let c = DB.open(&dir.join("folds.db")).unwrap();
        write(&c, 1, DAY, &spot(5));
        c.execute_batch("UPDATE places SET folds = 'x'").unwrap();
        assert_eq!(read(&c, 1, DAY), Some(Spot { folds: vec![], ..spot(5) }));
    }
}
