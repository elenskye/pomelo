//! Undo / redo (⌘Z / ⌘⇧Z) for UI edits. Each mutating command runs inside a SQLite session
//! (`record`); the resulting changeset (all tables except `settings`, FK cascades included) goes
//! on an in-memory stack. Undo applies its inverse, redo re-applies it. Stacks live only while the
//! app runs, and import / restore clear them (their changesets would no longer match the data).
//! Two databases: each step remembers its store (pomelo.db or 柚子's youzi.db) and is replayed there.

use crate::backup::Store;
use crate::modules::common::err;
use crate::modules::links::{self, Loose};
use crate::AppState;
use rusqlite::session::{invert_strm, ConflictAction, ConflictType, Session};
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

const LIMIT: usize = 100;
/// Not user data (UI state like the last page; 芝麻开门 unlock state; 柚子 settings); never undone.
/// Search indexes live in search.db, outside undo.
const SKIP: &[&str] = &["settings", "vault_meta", "preferences"];

#[derive(Debug, Clone)]
struct Entry {
    store: Store,
    label: String,
    /// Forward changeset bytes (what the command did).
    forward: Vec<u8>,
    /// Links its last replay left to nothing (links.rs `sweep`): the next one, the other way, has them back.
    loose: Vec<Loose>,
}

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    /// A step couldn't be taken back and was left out: what the older ones rest on may still be in use (`apply`).
    skipped: bool,
}

impl History {
    pub fn clear(&mut self) {
        *self = History::default();
    }

    /// Steps (undone ones too) that changed this row are gone: what they hold must not come back.
    /// `links`: the rows of `links` an article has: they go with it.
    fn drop_row(&mut self, table: &str, id: i64, links: &[i64]) {
        // (one that can't be read goes too)
        let keep = |e: &Entry| e.store != Store::Pomelo || touches(&e.forward, table, id, links).is_ok_and(|yes| !yes);
        self.undo.retain(keep);
        self.redo.retain(keep);
    }

    /// The store the next undo (or redo) step belongs to.
    fn next_store(&self, redo: bool) -> Option<Store> {
        (if redo { &self.redo } else { &self.undo }).last().map(|e| e.store)
    }

    #[cfg(test)]
    pub(crate) fn contains_text(&self, text: &str) -> bool {
        self.undo.iter().chain(&self.redo).any(|e| e.forward.windows(text.len()).any(|w| w == text.as_bytes()))
    }

    pub(crate) fn push(&mut self, store: Store, label: &str, forward: Vec<u8>) {
        self.undo.push(Entry { store, label: label.into(), forward, loose: vec![] });
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
}

/// Runs `f`, recording its changes; returns the changeset bytes if anything changed.
pub fn record<T>(conn: &Connection, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<(T, Option<Vec<u8>>), String> {
    let mut s = Session::new(conn).map_err(err)?;
    s.table_filter(Some(|t: &str| !SKIP.contains(&t)));
    s.attach(None::<&str>).map_err(err)?;
    let out = f(conn)?;
    if s.is_empty() {
        return Ok((out, None));
    }
    let mut bytes = Vec::new();
    s.changeset_strm(&mut bytes).map_err(err)?;
    Ok((out, Some(bytes)))
}

/// The changeset already holds every cascaded change, so FK actions are switched off while it is
/// replayed (otherwise a replayed delete would cascade again and collide with its own rows).
/// Any conflict means the data moved on since the step was recorded → abort (all-or-nothing). `check`: nothing may be left
/// pointing at a row it takes away either (a group whose task couldn't be taken back).
fn apply(conn: &Connection, changeset: &[u8], check: bool, loose: &mut Vec<Loose>) -> Result<(), String> {
    conn.execute_batch("PRAGMA foreign_keys = OFF").map_err(err)?;
    let mut input: &[u8] = changeset;
    let r = crate::modules::common::Tx::begin(conn).and_then(|tx| {
        tx.apply_strm(&mut input, None::<fn(&str) -> bool>, |_: ConflictType, _| ConflictAction::SQLITE_CHANGESET_ABORT).map_err(err)?;
        links::rejoin(&tx, loose)?;
        let left = links::sweep(&tx)?;
        if check && tx.prepare("PRAGMA foreign_key_check").and_then(|mut st| st.exists([])).map_err(err)? {
            return Err("还有东西指着它".into());
        }
        tx.commit()?;
        *loose = left;
        Ok(())
    });
    conn.execute_batch("PRAGMA foreign_keys = ON").map_err(err)?;
    r.map_err(|_| "数据已经变了".to_string())
}

/// Whether a changeset has a row of `table` whose first column (its id) is `id`; or, for an article, one of its `links`
/// (an update has only a row's id and what changed: by those it has now; an id is used again once its row is gone).
fn touches(changeset: &[u8], table: &str, id: i64, links: &[i64]) -> Result<bool, String> {
    use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
    let mut bytes: &[u8] = changeset;
    let input: &mut dyn std::io::Read = &mut bytes;
    let mut iter = rusqlite::session::ChangesetIter::start_strm(&input).map_err(err)?;
    while let Some(item) = iter.next().map_err(err)? {
        let op = item.op().map_err(err)?;
        let (new, of_article) = (op.code() == rusqlite::hooks::Action::SQLITE_INSERT, table == "articles" && op.table_name() == "links");
        if op.table_name() != table && !of_article { continue; }
        let value = |col| if new { item.new_value(col) } else { item.old_value(col) };
        let row = value(0).map_err(err)?.as_i64().map_err(err)?;
        if of_article {
            let whole = op.code() != rusqlite::hooks::Action::SQLITE_UPDATE;
            if !whole && links.contains(&row) || whole && value(2).map_err(err)?.as_i64_or_null().map_err(err)? == Some(id) { return Ok(true); }
        } else if row == id { return Ok(true); }
    }
    Ok(false)
}

fn invert(changeset: &[u8]) -> Result<Vec<u8>, String> {
    let mut input: &[u8] = changeset;
    let mut out = Vec::new();
    invert_strm(&mut input, &mut out).map_err(err)?;
    Ok(out)
}

/// Returns the undone step's label, or None if there is nothing to undo. One that can't be (a daily chore changed its row
/// since) is left out, the older ones stay.
pub fn undo(conn: &Connection, h: &mut History) -> Result<Option<String>, String> {
    let Some(mut e) = h.undo.pop() else { return Ok(None) };
    if let Err(msg) = invert(&e.forward).and_then(|inv| apply(conn, &inv, h.skipped, &mut e.loose)) {
        h.skipped = true;
        return Err(format!("撤不了「{}」：{msg}", e.label));
    }
    let label = e.label.clone();
    h.redo.push(e);
    Ok(Some(label))
}

pub fn redo(conn: &Connection, h: &mut History) -> Result<Option<String>, String> {
    let Some(mut e) = h.redo.pop() else { return Ok(None) };
    if let Err(msg) = apply(conn, &e.forward, h.skipped, &mut e.loose) {
        h.skipped = true;
        return Err(format!("重做不了「{}」：{msg}", e.label));
    }
    let label = e.label.clone();
    h.undo.push(e);
    Ok(Some(label))
}

impl AppState {
    /// `with_db` for edits the user can undo; `label` names the step (「删除任务」).
    pub(crate) fn with_undo<T>(&self, label: &str, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        self.with_undo_in(Store::Pomelo, label, f)
    }

    /// Publish undo steps only after the outer savepoint has committed.
    pub(crate) fn with_undo_tx<T>(&self, label: &str, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        self.with_undo_steps(|c, steps| {
            let (out, change) = record(c, f)?;
            if let Some(change) = change { steps.push((label.to_string(), change)); }
            Ok(out)
        })
    }

    pub(crate) fn with_undo_steps<T>(&self, f: impl FnOnce(&Connection, &mut Vec<(String, Vec<u8>)>) -> Result<T, String>) -> Result<T, String> {
        self.with_db(|c| {
            let tx = crate::modules::common::Tx::begin(c)?;
            let mut steps = Vec::new();
            let out = f(&tx, &mut steps)?;
            let mut history = self.history.lock().map_err(|_| "撤销记录异常，请重启 App".to_string())?;
            tx.commit()?;
            for (label, change) in steps { history.push(Store::Pomelo, &label, change); }
            Ok(out)
        })
    }

    /// An edit that can't be undone, nor what was done to that row before it (an article encrypted or not any more: the steps
    /// have its text in the clear, and are there until the app quits).
    pub(crate) fn with_no_undo_of<T>(&self, table: &str, id: i64, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        self.with_db(|c| {
            let links = |c: &Connection| -> Result<Vec<i64>, String> {
                if table != "articles" { return Ok(vec![]); }
                let mut st = c.prepare("SELECT id FROM links WHERE from_article = ?1").map_err(err)?;
                let ids = st.query_map([id], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err);
                ids
            };
            let had = links(c)?;
            let out = f(c)?;
            self.history.lock().map_err(|_| "撤销记录异常，请重启 App".to_string())?.drop_row(table, id, &[had, links(c)?].concat());
            Ok(out)
        })
    }

    /// Same for 柚子's youzi.db.
    pub(crate) fn with_youzi_undo<T>(&self, label: &str, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        self.with_undo_in(Store::Youzi, label, f)
    }

    fn with_undo_in<T>(&self, store: Store, label: &str, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        self.with_store(store, |c| {
            let (out, cs) = record(c, f)?;
            if let Some(bytes) = cs {
                self.history.lock().map_err(|_| "撤销记录异常，请重启 App".to_string())?.push(store, label, bytes);
            }
            Ok(out)
        })
    }

    pub(crate) fn with_store<T>(&self, store: Store, f: impl FnOnce(&mut Connection) -> Result<T, String>) -> Result<T, String> {
        match store {
            Store::Pomelo => self.with_db(f),
            Store::Youzi => self.youzi.with_db(f),
        }
    }

    pub(crate) fn clear_history(&self) {
        if let Ok(mut h) = self.history.lock() {
            h.clear();
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    /// None: nothing to undo / redo.
    pub label: Option<String>,
}

/// Replays the next step on its own store. Lock order is always database → history (as in
/// `with_undo_in`), so the store is looked up first and checked again under both locks.
pub(crate) fn step_back(state: &AppState, redo_it: bool) -> Result<UndoResult, String> {
    let busy = || "撤销记录异常，请重启 App".to_string();
    let Some(store) = state.history.lock().map_err(|_| busy())?.next_store(redo_it) else {
        return Ok(UndoResult { label: None });
    };
    state.with_store(store, |c| {
        let mut h = state.history.lock().map_err(|_| busy())?;
        if h.next_store(redo_it) != Some(store) {
            return Err("撤销记录刚刚变了，请再试一次".into());
        }
        Ok(UndoResult { label: if redo_it { redo(c, &mut h)? } else { undo(c, &mut h)? } })
    })
}

#[tauri::command]
pub fn undo_last(state: State<AppState>) -> Result<UndoResult, String> {
    step_back(&state, false)
}

#[tauri::command]
pub fn redo_last(state: State<AppState>) -> Result<UndoResult, String> {
    step_back(&state, true)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::db::tests::memory_db;
    use crate::modules::todo;
    use serde_json::json;

    pub(crate) fn step(c: &Connection, h: &mut History, label: &str, f: impl FnOnce(&Connection) -> Result<(), String>) {
        let ((), cs) = record(c, f).unwrap();
        if let Some(b) = cs {
            h.push(Store::Pomelo, label, b);
        }
    }
    fn n(c: &Connection, table: &str) -> i64 {
        c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
    }

    /// Encrypting an article: what was done to it (undone steps too) is gone from the history, the rest can still be undone.
    #[test]
    fn steps_of_one_row_can_be_dropped() {
        use crate::modules::articles as ar;
        let c = memory_db();
        let mut h = History::default();
        let write = |c: &Connection, id: i64, text: &str| ar::update(c, id, ar::Patch { content: Some(text.into()), ..Default::default() }, None).map(|_| ());
        let new = |c: &Connection, text: &str| ar::create(c, ar::Patch { content: Some(text.into()), ..Default::default() }).unwrap().id;
        let (a, b) = (new(&c, "甲"), new(&c, "乙"));
        step(&c, &mut h, "一", |c| write(c, a, "甲秘密"));
        step(&c, &mut h, "二", |c| write(c, b, "乙改"));
        step(&c, &mut h, "三", |c| ar::delete(c, a));
        undo(&c, &mut h).unwrap();
        assert!(h.contains_text("甲秘密"));
        h.push(Store::Youzi, "柚子的", vec![1, 2, 3]);
        h.drop_row("articles", a, &[]);
        assert!(!h.contains_text("甲秘密"));
        assert_eq!(h.undo.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), ["二", "柚子的"]);
        assert!(h.redo.is_empty());
        h.undo.pop();
        assert_eq!(undo(&c, &mut h).unwrap().as_deref(), Some("二"));
        assert_eq!(ar::get(&c, b, None).unwrap().content, "乙");
    }

    /// What it linked to is only in the steps of the things that went.
    #[test]
    fn steps_with_a_locked_articles_links_go_too() {
        use crate::modules::{articles as ar, links};
        let c = memory_db();
        let mut h = History::default();
        let new = |c: &Connection, text: &str| ar::create(c, ar::Patch { content: Some(text.into()), ..Default::default() }).unwrap().id;
        let write = |c: &Connection, id: i64, text: &str| ar::update(c, id, ar::Patch { content: Some(text.into()), ..Default::default() }, None).map(|_| ());
        let ids = |c: &Connection, a: i64| c.prepare("SELECT id FROM links WHERE from_article = ?1").unwrap().query_map([a], |r| r.get(0)).unwrap().collect::<Result<Vec<i64>, _>>().unwrap();
        let (x, y) = (new(&c, "# 某某"), new(&c, "# 别的"));
        let (other, a) = (new(&c, "[[别的]]"), new(&c, "# 锁"));
        step(&c, &mut h, "删另一篇", |c| ar::delete(c, other));
        write(&c, a, "# 锁\n\n[[某某]]").unwrap(); // (its link has the row that one's had)
        step(&c, &mut h, "删", |c| ar::delete(c, x));
        step(&c, &mut h, "删别的", |c| ar::delete(c, y));
        let had = ids(&c, a);
        links::locked(&c, a, &crate::modules::vault::test_key(), "# 锁\n\n[[某某]]").unwrap();
        h.drop_row("articles", a, &[had, ids(&c, a)].concat());
        assert_eq!(h.undo.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), ["删另一篇", "删别的"]);
        assert_eq!(undo(&c, &mut h).unwrap().as_deref(), Some("删别的"));
    }

    #[test]
    fn transaction_commit_failure_rolls_back() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE p(id INTEGER PRIMARY KEY); CREATE TABLE child(id INTEGER PRIMARY KEY, parent INTEGER REFERENCES p(id) DEFERRABLE INITIALLY DEFERRED)").unwrap();
        let tx = crate::modules::common::Tx::begin(&c).unwrap();
        tx.execute("INSERT INTO child VALUES(1, 42)", []).unwrap();
        assert!(tx.commit().is_err());
        assert!(c.is_autocommit());
        assert_eq!(n(&c, "child"), 0);
    }

    #[test]
    fn undo_restores_cascaded_deletes_and_redo_repeats() {
        let c = memory_db();
        let mut h = History::default();
        let g = todo::create_group(&c, "A").unwrap().id;
        let root = todo::create_task(&c, serde_json::from_value(json!({"groupId": g, "title": "root"})).unwrap()).unwrap().id;
        todo::create_task(&c, serde_json::from_value(json!({"parentId": root, "title": "kid"})).unwrap()).unwrap();
        crate::settings::set(&c, "ui.last_route", &json!("/todo")).unwrap();

        step(&c, &mut h, "删除分组", |c| todo::delete_group(c, g));
        assert_eq!((n(&c, "todo_groups"), n(&c, "todo_tasks")), (0, 0));
        assert_eq!(undo(&c, &mut h).unwrap().as_deref(), Some("删除分组"));
        assert_eq!((n(&c, "todo_groups"), n(&c, "todo_tasks")), (1, 2));
        let kid_parent: i64 = c.query_row("SELECT parent_id FROM todo_tasks WHERE title = 'kid'", [], |r| r.get(0)).unwrap();
        assert_eq!(kid_parent, root); // same ids come back

        assert_eq!(redo(&c, &mut h).unwrap().as_deref(), Some("删除分组"));
        assert_eq!(n(&c, "todo_tasks"), 0);
        assert_eq!(undo(&c, &mut h).unwrap().as_deref(), Some("删除分组"));
        assert_eq!(undo(&c, &mut h).unwrap(), None);
    }

    #[test]
    fn deleted_records_take_their_attachments_and_undo_brings_them_back() {
        use crate::modules::attachments::{self as att, Owner};
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("att-undo");
        let mut h = History::default();
        let file = att::store(&c, &dir, "a.png", b"aaa").unwrap().id;
        let g = todo::create_group(&c, "A").unwrap().id;
        let goal = todo::create_goal(&c, serde_json::from_value(json!({"groupId": g, "name": "目标"})).unwrap()).unwrap().id;
        let t = todo::create_task(&c, serde_json::from_value(json!({"goalId": goal, "title": "t"})).unwrap()).unwrap().id;
        let note = att::tests::note(&c, "笔记");
        for (o, id) in [(Owner::Goal, goal), (Owner::Task, t), (Owner::Note, note)] {
            att::set(&c, o, id, &[file]).unwrap();
        }
        step(&c, &mut h, "删除分组", |c| todo::delete_group(c, g));
        step(&c, &mut h, "删除笔记", |c| crate::modules::notes::delete(c, note));
        assert_eq!(n(&c, "attachments"), 0);
        undo(&c, &mut h).unwrap();
        undo(&c, &mut h).unwrap();
        assert_eq!(n(&c, "attachments"), 3);
        assert_eq!(att::of(&c, Owner::Task, t).unwrap()[0].id, file);
        redo(&c, &mut h).unwrap();
        redo(&c, &mut h).unwrap();
        assert_eq!(n(&c, "attachments"), 0);
        undo(&c, &mut h).unwrap();
        assert_eq!(n(&c, "attachments"), 1); // the note's
    }

    #[test]
    fn set_null_cascade_round_trips() {
        let c = memory_db();
        let mut h = History::default();
        let comic = crate::modules::kinds::tests::kind_id(&c, "books", "漫画");
        c.execute("INSERT INTO books (title, kind_id) VALUES ('海贼王', ?1)", [comic]).unwrap();
        let kind_of = |c: &Connection| -> Option<i64> { c.query_row("SELECT kind_id FROM books", [], |r| r.get(0)).unwrap() };
        step(&c, &mut h, "删除类型", |c| crate::modules::kinds::delete(c, comic));
        assert_eq!(kind_of(&c), None);
        undo(&c, &mut h).unwrap();
        assert_eq!(kind_of(&c), Some(comic));
        redo(&c, &mut h).unwrap();
        assert_eq!(kind_of(&c), None);
        undo(&c, &mut h).unwrap();
        assert_eq!(kind_of(&c), Some(comic));
        let fk: i64 = c.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
        assert_eq!(fk, 1); // switched back on
    }

    #[test]
    fn undo_steps_in_order_and_skips_settings() {
        let c = memory_db();
        let mut h = History::default();
        let g = todo::create_group(&c, "A").unwrap().id;
        let t = todo::create_task(&c, serde_json::from_value(json!({"groupId": g, "title": "t"})).unwrap()).unwrap().id;
        step(&c, &mut h, "完成任务", |c| todo::set_done(c, t, true));
        step(&c, &mut h, "改名", |c| todo::update_task(c, t, serde_json::from_value(json!({"title": "t2"})).unwrap()).map(|_| ()));
        step(&c, &mut h, "设置", |c| crate::settings::set(c, "ui.last_route", &json!("/books")));
        assert_eq!(h.undo.len(), 2); // settings-only change records nothing

        assert_eq!(undo(&c, &mut h).unwrap().as_deref(), Some("改名"));
        assert_eq!(todo::task(&c, t).unwrap().title, "t");
        assert!(todo::task(&c, t).unwrap().done);
        assert_eq!(undo(&c, &mut h).unwrap().as_deref(), Some("完成任务"));
        assert!(!todo::task(&c, t).unwrap().done);
        // a new edit clears redo
        step(&c, &mut h, "新增", |c| todo::create_task(c, serde_json::from_value(json!({"groupId": g, "title": "x"})).unwrap()).map(|_| ()));
        assert_eq!(redo(&c, &mut h).unwrap(), None);
    }

    /// A check-in made yesterday, closed by the day's sweep since: that step can't be taken back, the ones before it can —
    /// but for one that would leave the task in a group that is gone.
    #[test]
    fn a_step_that_cannot_be_undone_leaves_the_older_ones() {
        let c = memory_db();
        let mut h = History::default();
        let days: Vec<String> = ["-1 day", "+0 day"].iter().map(|d| c.query_row("SELECT date('now', 'localtime', ?1)", [d], |r| r.get(0)).unwrap()).collect();
        step(&c, &mut h, "新分组", |c| todo::create_group(c, "旧").map(|_| ()));
        step(&c, &mut h, "新分组二", |c| todo::create_group(c, "家务").map(|_| ()));
        let g: i64 = c.query_row("SELECT id FROM todo_groups WHERE name = '家务'", [], |r| r.get(0)).unwrap();
        step(&c, &mut h, "新任务", |c| todo::create_task(c, serde_json::from_value(json!({"groupId": g, "title": "跑步", "taskType": "checkin", "repeatRule": "daily", "startDate": days[0], "dueDate": days[1]})).unwrap()).map(|_| ()));
        let tomorrow = crate::modules::common::add_days(&days[1], 1);
        assert_eq!(todo::close_ended(&c, &tomorrow).unwrap(), 1);
        assert_eq!(undo(&c, &mut h).unwrap_err(), "撤不了「新任务」：数据已经变了");
        assert_eq!(undo(&c, &mut h).unwrap_err(), "撤不了「新分组二」：数据已经变了");
        assert_eq!((n(&c, "todo_groups"), n(&c, "todo_tasks")), (2, 1));
        assert_eq!(undo(&c, &mut h).unwrap().as_deref(), Some("新分组"));
        assert_eq!(redo(&c, &mut h).unwrap().as_deref(), Some("新分组"));
        assert_eq!(c.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    /// Notes: derived tags and links in both directions come back with the note.
    #[test]
    fn notes_delete_and_tag_rename_undo() {
        use crate::modules::notes;
        let c = memory_db();
        let mut h = History::default();
        let np = |v| serde_json::from_value::<notes::NotePatch>(v).unwrap();
        let a = notes::create(&c, np(json!({"content": "#读书 a"}))).unwrap().id;
        let b = notes::create(&c, np(json!({"content": "#读书/摘抄 b", "refs": [a]}))).unwrap().id;
        let q = notes::create(&c, np(json!({"content": "q", "refs": [b]}))).unwrap().id;
        step(&c, &mut h, "删除笔记", |c| notes::delete(c, b));
        assert_eq!((n(&c, "notes"), n(&c, "note_tags"), n(&c, "note_refs")), (2, 1, 0));
        undo(&c, &mut h).unwrap();
        assert_eq!((n(&c, "notes"), n(&c, "note_tags"), n(&c, "note_refs")), (3, 2, 2));
        assert_eq!(notes::get(&c, q).unwrap().refs[0].id, b);
        step(&c, &mut h, "标签改名", |c| notes::rename_tag(c, "读书", "阅读").map(|_| ()));
        assert_eq!(notes::get(&c, b).unwrap().content, "#阅读/摘抄 b");
        undo(&c, &mut h).unwrap();
        assert_eq!(notes::get(&c, b).unwrap().content, "#读书/摘抄 b");
        let tags: Vec<String> = c.prepare("SELECT tag FROM note_tags ORDER BY tag").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(tags, ["读书", "读书/摘抄"]);
    }

    /// 柚子 steps carry their store and replay on youzi.db (cascades included; preferences skipped).
    #[test]
    fn youzi_steps_replay_on_youzi_db() {
        use crate::youzi::{chat, store};
        let c = store::tests::memory_db();
        let mut h = History::default();
        let b = chat::begin_run(&c, None, "q", "local:x", "X").unwrap();
        let ((), cs) = record(&c, |c| {
            store::pref_set(c, "model.selection", "cloud:x")?;
            c.execute("DELETE FROM sessions", []).map(|_| ()).map_err(err)
        })
        .unwrap();
        h.push(Store::Youzi, "删除对话", cs.unwrap());
        assert_eq!(h.next_store(false), Some(Store::Youzi));
        assert_eq!(n(&c, "messages"), 0);
        assert_eq!(undo(&c, &mut h).unwrap().as_deref(), Some("删除对话"));
        assert_eq!(chat::path(&c, b.session_id).unwrap().len(), 2);
        assert_eq!(store::pref_get::<String>(&c, "model.selection").unwrap().as_deref(), Some("cloud:x")); // not undone
        assert_eq!(h.next_store(true), Some(Store::Youzi));
    }

    /// 子对话: making, renaming, the order, 私密 and deleting come back whole; so does the persona.
    #[test]
    fn youzi_side_and_persona_changes_undo() {
        use crate::youzi::{chat, library, prompts, store};
        let c = store::tests::memory_db();
        let mut h = History::default();
        let a = chat::begin_run(&c, None, "a", "local:x", "X").unwrap().session_id;
        let snapshot = |c: &Connection| serde_json::to_string(&(library::list(c).unwrap(), prompts::persona(c).unwrap())).unwrap();
        let before = snapshot(&c);
        let step = |c: &Connection, h: &mut History, label: &str, f: &dyn Fn(&Connection) -> Result<(), String>| {
            let ((), cs) = record(c, f).unwrap();
            h.push(Store::Youzi, label, cs.unwrap());
        };
        step(&c, &mut h, "新建子对话", &|c| library::create(c, "考官", "你是考官", None).map(|_| ()));
        let b = library::list(&c).unwrap()[0].id;
        step(&c, &mut h, "调整顺序", &|c| library::reorder(c, &[a, b]));
        step(&c, &mut h, "重命名", &|c| library::rename(c, a, "新名字"));
        step(&c, &mut h, "设为私密", &|c| library::set_private(c, b, true));
        step(&c, &mut h, "改人格", &|c| prompts::set_persona(c, Some("# 柚子\n\n短。")));
        step(&c, &mut h, "删除子对话", &|c| library::delete(c, &[a]));
        assert_ne!(snapshot(&c), before);
        undo(&c, &mut h).unwrap();
        assert_eq!(chat::path(&c, a).unwrap().len(), 2); // its messages come back with it
        for _ in 0..5 {
            undo(&c, &mut h).unwrap();
        }
        assert_eq!(snapshot(&c), before);
    }

    /// 柚子's 知识库: deleting a library brings back its folders and the choices of it; the switch and
    /// 「发给云端」 are steps too.
    #[test]
    fn youzi_knowledge_changes_undo() {
        use crate::youzi::knowledge as kb;
        use crate::youzi::{chat, store};
        let c = store::tests::memory_db();
        let dir = crate::db::tests::temp_dir("undo-knowledge");
        std::fs::create_dir_all(dir.join("资料")).unwrap();
        let mut h = History::default();
        let s = chat::begin_run(&c, None, "q", "local:x", "X").unwrap().session_id;
        let step = |c: &Connection, h: &mut History, f: &dyn Fn(&Connection) -> Result<(), String>| {
            let ((), cs) = record(c, f).unwrap();
            h.push(Store::Youzi, "知识库", cs.unwrap());
        };
        step(&c, &mut h, &|c| kb::create_library(c, "工作").map(|_| ()));
        let lib = kb::libraries(&c).unwrap().iter().find(|l| !l.inbox).unwrap().id;
        step(&c, &mut h, &|c| kb::add_folder(c, lib, &dir.join("资料"), &dir.join("data")).map(|_| ()));
        let f = kb::sources(&c, None).unwrap()[0].id;
        step(&c, &mut h, &|c| kb::set_cloud(c, f, false));
        step(&c, &mut h, &|c| kb::set_chosen(c, s, &[lib]));
        step(&c, &mut h, &|c| kb::set_knowledge(c, s, true));
        step(&c, &mut h, &|c| kb::delete_library(c, lib));
        assert!(kb::sources(&c, None).unwrap().is_empty() && kb::chosen(&c, s).unwrap().is_empty());
        undo(&c, &mut h).unwrap();
        assert_eq!((kb::sources(&c, None).unwrap()[0].cloud, kb::chosen(&c, s).unwrap()), (false, vec![lib]));
        undo(&c, &mut h).unwrap();
        assert_eq!(kb::scope(&c, Some(s), None, false).unwrap(), None);
        undo(&c, &mut h).unwrap();
        undo(&c, &mut h).unwrap();
        assert!(kb::sources(&c, None).unwrap()[0].cloud);
        undo(&c, &mut h).unwrap();
        undo(&c, &mut h).unwrap();
        assert!(kb::libraries(&c).unwrap().iter().all(|l| l.inbox));
    }

    /// 柚子's 记忆本: every change (and its history) comes back.
    #[test]
    fn youzi_memory_changes_undo() {
        use crate::youzi::memory::{self, By};
        use crate::youzi::store;
        let c = store::tests::memory_db();
        let mut h = History::default();
        let g = memory::groups(&c).unwrap();
        let m = memory::add(&c, g[0].id, "论文引用用 APA 格式", "pinned", By::me()).unwrap();
        let n = memory::add(&c, g[0].id, "论文 12 月 20 日交", "pinned", By::me()).unwrap();
        let snapshot = |c: &Connection| {
            let hist: i64 = c.query_row("SELECT count(*) FROM memo_history", [], |r| r.get(0)).unwrap();
            format!("{}{hist}{}", serde_json::to_string(&memory::list(c).unwrap()).unwrap(), serde_json::to_string(&memory::groups(c).unwrap()).unwrap())
        };
        let before = snapshot(&c);
        let step = |c: &Connection, h: &mut History, f: &dyn Fn(&Connection) -> Result<(), String>| {
            let ((), cs) = record(c, f).unwrap();
            h.push(Store::Youzi, "记忆", cs.unwrap());
        };
        step(&c, &mut h, &|c| memory::edit(c, m, Some("论文引用改用 MLA 格式"), Some(g[2].id), By::youzi(Some(7))).map(|_| ()));
        step(&c, &mut h, &|c| memory::set_layer(c, n, "archive", By::me()).map(|_| ()));
        step(&c, &mut h, &|c| memory::merge(c, &[m, n], "论文用 MLA，12 月 20 日交", None, By::youzi(None)).map(|_| ()));
        step(&c, &mut h, &|c| memory::group_rename(c, g[5].id, "约定"));
        step(&c, &mut h, &|c| memory::delete(c, m, By::me()).map(|_| ()));
        for _ in 0..5 {
            undo(&c, &mut h).unwrap();
        }
        assert_eq!(snapshot(&c), before);
    }

    /// 柚子's prompt templates come back.
    #[test]
    fn youzi_template_changes_undo() {
        use crate::youzi::{store, templates as tpl};
        let c = store::tests::memory_db();
        let mut h = History::default();
        let before = serde_json::to_string(&tpl::list(&c).unwrap()).unwrap();
        let t = tpl::TemplateInput { title: "润色".into(), category: "写作".into(), body: "{{原文}}".into() };
        let ((), cs) = record(&c, &|c: &Connection| tpl::create(c, &t).and_then(|id| tpl::set_pinned(c, id, true))).unwrap();
        h.push(Store::Youzi, "新建模板", cs.unwrap());
        undo(&c, &mut h).unwrap();
        assert_eq!(serde_json::to_string(&tpl::list(&c).unwrap()).unwrap(), before);
    }

    #[test]
    fn stale_step_is_refused_and_history_cleared() {
        let c = memory_db();
        let mut h = History::default();
        let g = todo::create_group(&c, "A").unwrap().id;
        step(&c, &mut h, "改名", |c| todo::rename_group(c, g, "B").map(|_| ()));
        todo::rename_group(&c, g, "C").unwrap(); // not recorded (e.g. import)
        assert!(undo(&c, &mut h).is_err());
        assert_eq!(todo::group(&c, g).unwrap().name, "C");
        assert!(h.undo.is_empty() && h.redo.is_empty());
    }
}
