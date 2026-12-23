use super::*;
use crate::{db::tests::{temp_dir, TempDir}, modules::{articles::Patch, attachments}, paths::DataPaths, undo, youzi::Mode};
use std::sync::Arc;

#[derive(Default)]
struct Fake(Mutex<FakeDocument>);
#[derive(Default)]
struct FakeDocument {
    open: u64,
    rev: u64,
    text: String,
    composing: bool,
    frozen: bool,
    read_only: bool,
}
impl Fake {
    fn type_text(&self, s: &str) -> bool {
        let mut d = self.0.lock().unwrap();
        if d.frozen || d.read_only || d.open == 0 { return false; }
        d.text.push_str(s);
        d.rev += 1;
        true
    }
}
impl Editor for Fake {
    fn peek(&self, open: u64) -> Option<Snap> {
        let d = self.0.lock().unwrap();
        (d.open == open).then(|| Snap { rev: d.rev, text: d.text.clone() })
    }
    fn freeze(&self, open: u64) -> Frozen {
        let mut d = self.0.lock().unwrap();
        if d.open != open { return Frozen::Gone; }
        if d.composing { return Frozen::Composing; }
        d.frozen = true;
        Frozen::Snap(Snap { rev: d.rev, text: d.text.clone() })
    }
    fn abandon(&self, open: u64) {
        let mut d = self.0.lock().unwrap();
        if d.open == open { (d.composing, d.frozen) = (false, true); }
    }
    fn thaw(&self, open: u64) {
        let mut d = self.0.lock().unwrap();
        if d.open == open { d.frozen = false; }
    }
    fn load(&self, open: u64, old: u64, text: &str, read_only: bool, _: usize) -> bool {
        let mut d = self.0.lock().unwrap();
        if d.open != old || (old != 0 && !d.frozen) { return false; }
        *d = FakeDocument { open, rev: d.rev + 1, text: text.into(), read_only, ..Default::default() };
        true
    }
    fn adopt(&self, open: u64, old: u64) -> bool {
        let mut d = self.0.lock().unwrap();
        if d.open != old { return false; }
        d.open = open;
        d.frozen = false;
        true
    }
    fn replace(&self, open: u64, rev: u64, text: &str) -> bool {
        let mut d = self.0.lock().unwrap();
        if d.open != open || d.rev != rev || d.composing { return false; }
        d.text = text.into();
        d.rev += 1;
        true
    }
    fn forget(&self, open: u64) {
        let mut d = self.0.lock().unwrap();
        if d.open == open { *d = FakeDocument::default(); }
    }
    fn hide(&self, _: u64) {}
}
#[derive(Default)]
struct Seen(Mutex<Vec<(u64, String)>>);
impl Events for Seen {
    fn saved(&self, open: u64, article: &Article) { self.0.lock().unwrap().push((open, article.content.clone())); }
    fn failed(&self, open: u64, message: &str) { self.0.lock().unwrap().push((open, message.into())); }
    fn conflict(&self, open: u64) { self.0.lock().unwrap().push((open, "conflict".into())); }
    fn gone(&self, open: u64) { self.0.lock().unwrap().push((open, "gone".into())); }
}

struct Rig {
    _dir: TempDir,
    state: AppState,
    backend: Coordinator,
    editor: Fake,
    events: Seen,
}
impl Rig {
    fn new(name: &str) -> Self {
        let dir = temp_dir(name);
        let state = AppState::init(DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
        Self { _dir: dir, state, backend: Coordinator::new(), editor: Fake::default(), events: Seen::default() }
    }
    fn create(&self, content: &str) -> Article {
        self.state.with_db(|c| articles::create(c, Patch { content: Some(content.into()), ..Default::default() })).unwrap()
    }
    fn read(&self, id: i64) -> Article { self.state.with_db(|c| articles::get(c, id, None)).unwrap() }
    fn external(&self, id: i64, content: &str) {
        self.state.with_db(|c| articles::update(c, id, Patch { content: Some(content.into()), ..Default::default() }, None)).unwrap();
    }
    fn open(&self, n: u64, id: Option<i64>, adopt: Option<u64>) -> Opened {
        self.backend.asked.fetch_max(n, Ordering::AcqRel);
        self.backend.open(&self.state, &self.editor, &self.events, n, id, Some("# ".into()), adopt, 0).unwrap()
    }
    fn leave(&self, n: u64) -> Outcome {
        self.backend.with(n, Outcome::Ok, |o| o.leave(&self.state, &self.editor, &self.events, false))
    }
    fn due(&self, n: u64) -> Outcome {
        self.backend.with(n, Outcome::Ok, |o| self.editor.peek(n).map_or(Outcome::Failed, |s| o.save(&self.state, &self.events, s)))
    }
    fn refresh(&self, n: u64) {
        self.backend.with(n, Ok(()), |o| o.refresh(&self.state, &self.editor, &self.events)).unwrap();
    }
    fn resolve(&self, n: u64, mine: bool) -> &'static str {
        self.backend.with(n, "ok", |o| o.resolve(&self.state, &self.editor, &self.events, mine))
    }
    fn close(&self, n: u64) {
        self.backend.closed.fetch_max(n, Ordering::AcqRel);
        self.backend.close(&self.state, &self.editor, &self.events, n);
    }
    fn sql(&self, sql: &str) { self.state.with_db(|c| c.execute_batch(sql).map_err(|e| e.to_string())).unwrap(); }
    fn count(&self) -> i64 { self.state.with_db(|c| c.query_row("SELECT count(*) FROM articles", [], |r| r.get(0)).map_err(|e| e.to_string())).unwrap() }
}

#[test]
fn leave_freezes_until_close_and_stale_commands_cannot_touch_next() {
    let r = Rig::new("native-leave");
    let a = r.create("A"); let b = r.create("B");
    r.open(1, Some(a.id), None);
    assert!(r.editor.type_text("甲"));
    assert_eq!(r.leave(1), Outcome::Ok);
    assert_eq!(r.backend.with(1, Outcome::Ok, |o| o.leave(&r.state, &r.editor, &r.events, true)), Outcome::Ok);
    assert!(!r.editor.type_text("丢不得"));
    r.close(1);
    r.open(2, Some(b.id), None);
    assert_eq!(r.due(1), Outcome::Ok);
    r.close(1);
    assert!(r.editor.type_text("乙"));
    assert_eq!(r.leave(2), Outcome::Ok);
    assert_eq!(r.read(a.id).content, "A甲");
    assert_eq!(r.read(b.id).content, "B乙");
}

#[test]
fn failed_close_sticks_and_adoption_retains_words() {
    let r = Rig::new("native-stuck");
    let a = r.create("A"); let b = r.create("B");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    assert_eq!(r.due(1), Outcome::Ok);
    r.editor.type_text("乙");
    r.sql("CREATE TRIGGER no_write BEFORE UPDATE ON articles BEGIN SELECT RAISE(ABORT, 'disk failure'); END");
    r.close(1);
    assert!(matches!(r.open(2, Some(b.id), None), Opened::Stuck { open: 1, .. }));
    assert_eq!(r.editor.peek(1).unwrap().text, "A甲乙");
    assert!(matches!(r.open(3, Some(a.id), Some(1)), Opened::Open { .. }));
    r.sql("DROP TRIGGER no_write");
    assert_eq!(r.leave(3), Outcome::Ok);
    assert_eq!(r.read(a.id).content, "A甲乙");
    assert_eq!(r.read(b.id).content, "B");
}

#[test]
fn adoption_does_not_require_a_successful_database_read() {
    let r = Rig::new("native-adopt-read");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    r.sql("ALTER TABLE notes RENAME TO saved_notes");
    assert_eq!(r.leave(1), Outcome::Failed);
    assert!(matches!(r.open(2, Some(a.id), Some(1)), Opened::Open { article: None }));
    assert_eq!(r.editor.peek(2).unwrap().text, "A甲");
    r.sql("ALTER TABLE saved_notes RENAME TO notes");
    assert_eq!(r.leave(2), Outcome::Ok);
    assert_eq!(r.read(a.id).content, "A甲");
}

#[test]
fn create_readback_failure_does_not_duplicate_or_publish_undo() {
    let r = Rig::new("native-readback");
    r.open(1, None, None);
    r.editor.type_text("甲");
    // Backlinks to an article are assembled only on readback.
    r.sql("ALTER TABLE notes RENAME TO saved_notes");
    assert_eq!(r.due(1), Outcome::Failed);
    assert_eq!(r.count(), 0);
    assert!(undo::step_back(&r.state, false).unwrap().label.is_none());
    r.sql("ALTER TABLE saved_notes RENAME TO notes");
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(r.count(), 1);
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(r.count(), 1);
}

#[test]
fn commit_failure_after_changeset_leaves_no_row_or_history() {
    let r = Rig::new("native-commit");
    r.sql("CREATE TABLE native_parent(id INTEGER PRIMARY KEY); CREATE TABLE native_child(id INTEGER PRIMARY KEY, parent INTEGER REFERENCES native_parent(id) DEFERRABLE INITIALLY DEFERRED); CREATE TRIGGER bad_commit AFTER INSERT ON articles BEGIN INSERT INTO native_child VALUES(new.id, 99); END");
    r.open(1, None, None);
    r.editor.type_text("甲");
    assert_eq!(r.due(1), Outcome::Failed);
    assert_eq!(r.count(), 0);
    assert!(undo::step_back(&r.state, false).unwrap().label.is_none());
    r.sql("DROP TRIGGER bad_commit");
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(r.count(), 1);
}

#[test]
fn reused_id_and_conflict_third_write_are_never_overwritten() {
    let r = Rig::new("native-conflict");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    r.external(a.id, "B");
    assert_eq!(r.due(1), Outcome::Conflict);
    r.external(a.id, "C");
    r.refresh(1);
    assert_eq!(r.resolve(1, true), "again");
    assert_eq!(r.read(a.id).content, "C");
    assert_eq!(r.resolve(1, false), "ok");
    assert_eq!(r.editor.peek(1).unwrap().text, "C");
    assert_eq!(r.read(a.id).content, "C");
    assert!(undo::step_back(&r.state, false).unwrap().label.is_some());
    assert_eq!(r.read(a.id).content, "A甲");

    r.refresh(1);
    r.editor.type_text("乙");
    r.state.with_db(|c| articles::delete(c, a.id)).unwrap();
    let b = r.create("A甲");
    assert_eq!(a.id, b.id);
    r.sql("UPDATE articles SET created_at='2000-01-01T00:00:00.000Z'");
    assert_eq!(r.due(1), Outcome::Conflict);
    assert_eq!(r.read(b.id).content, "A甲");
    assert_eq!(r.resolve(1, true), "ok");
    assert_eq!(r.read(b.id).content, "A甲");
    assert_eq!(r.count(), 2);
}

#[test]
fn same_name_files_prefer_current_article() {
    let r = Rig::new("native-files");
    let a = r.create("A ![](a.png)");
    let (first, second) = r.state.with_db(|c| {
        let first = attachments::store(c, &r._dir, "a.png", b"original")?;
        let second = attachments::store(c, &r._dir, "b.png", b"replacement")?;
        Ok((first.id, second.id))
    }).unwrap();
    r.state.with_db(|c| attachments::set(c, attachments::Owner::Article, a.id, &[first])).unwrap();
    r.open(1, Some(a.id), None);
    r.state.with_db(|c| {
        c.execute("UPDATE attachment_files SET name='a.png' WHERE id=?1", [second]).map_err(|e| e.to_string())?;
        attachments::set(c, attachments::Owner::Article, a.id, &[second])
    }).unwrap();
    r.editor.type_text("甲");
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(r.read(a.id).attachments[0].id, second);
}

#[test]
fn latest_open_wins_and_composing_blocks_leave() {
    let r = Rig::new("native-latest");
    let a = r.create("A"); let b = r.create("B"); let c = r.create("C");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    r.editor.0.lock().unwrap().composing = true;
    assert_eq!(r.leave(1), Outcome::Composing);
    assert!(matches!(r.open(2, Some(b.id), None), Opened::Stuck { open: 1, .. }));
    r.editor.0.lock().unwrap().composing = false;
    r.backend.asked.store(4, Ordering::Release);
    assert!(matches!(r.open(3, Some(b.id), None), Opened::Gone));
    assert!(matches!(r.open(4, Some(c.id), None), Opened::Open { .. }));
    assert_eq!(r.read(a.id).content, "A甲");
    assert_eq!(r.editor.peek(4).unwrap().text, "C");
}

#[test]
fn drop_only_discards_when_leave_finishes_and_cannot_bypass_conflict() {
    let r = Rig::new("native-drop");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    r.backend.with(1, Ok(()), |o| o.drop(&r.editor)).unwrap();
    assert!(!r.editor.type_text("乙"));
    r.backend.with(1, (), |o| o.stay(&r.editor));
    r.editor.type_text("乙");
    assert_eq!(r.due(1), Outcome::Ok);
    r.editor.type_text("丙");
    r.external(a.id, "B");
    assert_eq!(r.due(1), Outcome::Conflict);
    assert!(r.backend.with(1, Ok(()), |o| o.drop(&r.editor)).is_err());
    assert_eq!(r.resolve(1, true), "ok");
    assert_eq!(r.read(a.id).content, "A甲乙丙");
}

#[test]
fn clean_refresh_replaces_and_missing_dirty_can_be_recovered_from_trash() {
    let r = Rig::new("native-refresh");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    r.external(a.id, "B");
    r.refresh(1);
    assert_eq!(r.editor.peek(1).unwrap().text, "B");
    assert_eq!(r.due(1), Outcome::Ok);
    r.editor.type_text("甲");
    r.state.with_db(|c| articles::delete(c, a.id)).unwrap();
    r.refresh(1);
    assert_eq!(r.leave(1), Outcome::Conflict);
    assert_eq!(r.resolve(1, false), "ok");
    let recover = r.state.with_db(|c| c.query_row("SELECT id FROM articles WHERE trashed_at IS NOT NULL", [], |row| row.get(0)).map_err(|e| e.to_string())).unwrap();
    assert_eq!(r.read(recover).content, "B甲");
    assert!(undo::step_back(&r.state, false).unwrap().label.is_some());
    assert!(r.read(recover).trashed_at.is_none());
}

#[test]
fn second_conflict_write_failure_rolls_back_both_steps() {
    let r = Rig::new("native-conflict-atomic");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    r.external(a.id, "B");
    assert_eq!(r.due(1), Outcome::Conflict);
    r.sql("CREATE TRIGGER block_conflict BEFORE UPDATE ON articles WHEN new.content='B' BEGIN SELECT RAISE(ABORT, 'second step'); END");
    assert_eq!(r.resolve(1, false), "failed");
    assert_eq!(r.read(a.id).content, "B");
    assert_eq!(r.editor.peek(1).unwrap().text, "A甲");
    assert!(undo::step_back(&r.state, false).unwrap().label.is_none());
    r.sql("DROP TRIGGER block_conflict");
    assert_eq!(r.resolve(1, false), "ok");
    assert_eq!(r.read(a.id).content, "B");
    assert!(undo::step_back(&r.state, false).unwrap().label.is_some());
    assert_eq!(r.read(a.id).content, "A甲");
    assert!(undo::step_back(&r.state, false).unwrap().label.is_some());
    assert_eq!(r.read(a.id).content, "B");
}

#[test]
fn seed_and_empty_heading_do_not_create_and_trashed_open_is_read_only() {
    let r = Rig::new("native-empty");
    r.open(1, None, None);
    assert_eq!(r.due(1), Outcome::Ok);
    r.editor.type_text("\n##  ");
    assert_eq!(r.leave(1), Outcome::Ok);
    r.close(1);
    assert_eq!(r.count(), 0);
    let a = r.create("A");
    r.state.with_db(|c| articles::trash(c, a.id)).unwrap();
    r.open(2, Some(a.id), None);
    assert!(!r.editor.type_text("甲"));
    assert_eq!(r.leave(2), Outcome::Ok);
    assert_eq!(r.read(a.id).content, "A");
}

#[test]
fn seeded_interleavings_do_not_cross_articles_or_deadlock() {
    let r = Arc::new(Rig::new("native-race"));
    let a = r.create("A"); let b = r.create("B");
    r.open(1, Some(a.id), None);
    let (done, wait) = std::sync::mpsc::channel();
    let sequence = Arc::new(AtomicU64::new(1));
    let typed = Arc::new(Mutex::new(Vec::<(char, String)>::new()));
    for worker in 0..4 {
        let (r, done, sequence, typed) = (r.clone(), done.clone(), sequence.clone(), typed.clone());
        let ids = [a.id, b.id];
        std::thread::spawn(move || {
            let mut seed: u64 = 17 + worker;
            for turn in 0..100 {
                seed = (seed * 48271) % 2147483647;
                let open = r.editor.0.lock().unwrap().open;
                match seed % 8 {
                    0 => { r.due(open); }
                    1 => { r.leave(open); r.backend.with(open, (), |o| o.stay(&r.editor)); }
                    2 => { r.refresh(open); }
                    3 => {
                        let n = sequence.fetch_add(1, Ordering::AcqRel) + 1;
                        r.open(n, Some(ids[seed as usize % 2]), None);
                    }
                    4 if turn % 3 == 0 => {
                        let mut d = r.editor.0.lock().unwrap();
                        if !d.frozen && d.open != 0 {
                            let letter = d.text.chars().next().unwrap();
                            let token = format!("[{letter}-{worker}-{turn}]");
                            d.text.push_str(&token);
                            d.rev += 1;
                            typed.lock().unwrap().push((letter, token));
                        }
                    }
                    5 if turn % 3 == 0 => {
                        let id = ids[seed as usize % 2];
                        r.state.with_undo_tx("外部修改", |c| {
                            let text = articles::get(c, id, None)?.content + "外";
                            articles::update(c, id, Patch { content: Some(text), ..Default::default() }, None)
                        }).unwrap();
                    }
                    6 => {
                        // Exercise replay under the very same database/history lock order. Redo immediately,
                        // so this scenario never intentionally discards a character the invariant requires.
                        r.state.with_db(|c| {
                            let mut h = r.state.history.lock().unwrap();
                            if undo::undo(c, &mut h)?.is_some() { undo::redo(c, &mut h)?; }
                            Ok(())
                        }).unwrap();
                    }
                    7 => { r.resolve(open, seed % 16 < 8); }
                    _ => {}
                }
            }
            done.send(()).unwrap();
        });
    }
    for _ in 0..4 { wait.recv_timeout(std::time::Duration::from_secs(20)).unwrap(); }
    let a = r.read(a.id).content; let b = r.read(b.id).content;
    let d = r.editor.0.lock().unwrap();
    let h = r.state.history.lock().unwrap();
    for (letter, token) in typed.lock().unwrap().iter() {
        let (correct, wrong) = if *letter == 'A' { (&a, &b) } else { (&b, &a) };
        assert!(!wrong.contains(token), "{token} was written into the other article");
        if d.text.starts_with(*letter) {
            assert!(correct.contains(token) || d.text.contains(token) || h.contains_text(token), "{token} was lost");
        } else {
            assert!(!d.text.contains(token), "{token} was loaded into the other article");
            assert!(correct.contains(token) || h.contains_text(token), "{token} was lost");
        }
    }
}

#[test]
fn delayed_close_and_adopt_keep_the_same_article() {
    for close_first in [true, false] {
        let r = Rig::new("native-adopt-close");
        r.open(1, None, None);
        r.editor.type_text("甲");
        r.sql("CREATE TRIGGER no_write BEFORE INSERT ON articles BEGIN SELECT RAISE(ABORT, 'disk failure'); END");
        assert!(matches!(r.open(2, None, None), Opened::Stuck { open: 1, id: None, .. }));
        r.sql("DROP TRIGGER no_write");
        if close_first { r.close(1); }
        assert!(matches!(r.open(3, None, Some(1)), Opened::Open { .. }));
        if !close_first { r.close(1); }
        assert_eq!(r.editor.peek(3).unwrap().text, "# 甲");
        r.editor.type_text("乙");
        assert_eq!(r.leave(3), Outcome::Ok);
        assert_eq!(r.count(), 1);
        assert_eq!(r.read(1).content, "# 甲乙");
    }
}

#[test]
fn closed_adoption_checks_identity_and_allows_an_empty_seed() {
    let r = Rig::new("native-adopt-identity");
    r.open(1, None, None);
    r.close(1);
    assert!(matches!(r.open(2, None, Some(1)), Opened::Open { article: None }));
    r.editor.type_text("甲");
    r.close(2);
    assert_eq!(r.count(), 1);
    r.state.with_db(|c| articles::delete(c, 1)).unwrap();
    let b = r.create("B");
    assert_eq!(b.id, 1);
    r.sql("UPDATE articles SET created_at='2000-01-01T00:00:00.000Z'");
    assert!(matches!(r.open(3, None, Some(2)), Opened::Gone));
    assert!(matches!(r.open(4, None, Some(99)), Opened::Gone));
    assert_eq!(r.read(1).content, "B");
}
