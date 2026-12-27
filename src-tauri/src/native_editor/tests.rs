use super::*;
use crate::{db::tests::{temp_dir, TempDir}, modules::{articles::{self, Patch}, attachments}, paths::DataPaths, undo, youzi::Mode};
use std::{path::PathBuf, sync::Arc};

#[derive(Default)]
struct Fake(Mutex<FakeDocument>, AtomicU64);
#[derive(Default)]
struct FakeDocument {
    open: u64,
    rev: u64,
    text: String,
    composing: bool,
    frozen: bool,
    read_only: bool,
    /// Where it stands now, and how it was opened: `new`, `top`, or the place and whether the text is its own.
    spot: Spot,
    start: String,
    files: Files,
    /// Asked, nothing back yet; what came back.
    asks: Vec<u64>,
    got: Vec<Attached>,
    /// Links are written as they come.
    writes: bool,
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
        if d.composing || !d.asks.is_empty() { return Frozen::Composing; }
        d.frozen = true;
        Frozen::Snap(Snap { rev: d.rev, text: d.text.clone() })
    }
    fn abandon(&self, open: u64) {
        let mut d = self.0.lock().unwrap();
        if d.open == open { (d.composing, d.frozen) = (false, true); d.asks.clear(); }
    }
    fn thaw(&self, open: u64) {
        let mut d = self.0.lock().unwrap();
        if d.open == open { d.frozen = false; }
    }
    fn load(&self, open: u64, old: u64, page: Page) -> bool {
        let mut d = self.0.lock().unwrap();
        if d.open != old || (old != 0 && !d.frozen) { return false; }
        let start = match &page.start {
            Start::New(caret) => format!("new {caret}"),
            Start::Top => "top".into(),
            Start::Left { spot, same } => format!("{} {}", spot.at, if *same { "same" } else { "other" }),
        };
        *d = FakeDocument { open, rev: d.rev + 1, text: page.text, read_only: page.read_only, start, files: page.files, ..Default::default() };
        true
    }
    fn spot(&self, open: u64) -> Option<(u64, Spot)> {
        let d = self.0.lock().unwrap();
        (d.open == open).then(|| (d.rev, d.spot.clone()))
    }
    fn files(&self, open: u64, files: &Files) {
        let mut d = self.0.lock().unwrap();
        if d.open == open { d.files = files.clone(); }
    }
    fn waiting(&self, open: u64) -> i32 {
        let d = self.0.lock().unwrap();
        i32::from(d.open == open && !d.asks.is_empty())
    }
    fn wants(&self, ask: u64) -> bool { self.0.lock().unwrap().asks.contains(&ask) }
    fn attached(&self, ask: u64, files: &[Attached]) {
        let mut d = self.0.lock().unwrap();
        d.asks.retain(|a| *a != ask);
        if d.writes {
            for f in files { d.text.push_str(&format!("\n![]({})", f.name)); }
            d.rev += 1;
        }
        d.got.extend(files.iter().map(|f| Attached { name: f.name.clone(), image: f.image }));
    }
    fn give_up(&self, open: u64) {
        let mut d = self.0.lock().unwrap();
        if d.open == open { d.asks.clear(); }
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
    fn wipe(&self) { self.1.fetch_add(1, Ordering::AcqRel); }
    fn hide(&self, _: u64) {}
}
#[derive(Default)]
struct Seen(Mutex<Vec<(u64, String)>>);
impl Events for Seen {
    fn saved(&self, open: u64, article: &Article) { self.0.lock().unwrap().push((open, article.content.clone())); }
    fn failed(&self, open: u64, message: &str) { self.0.lock().unwrap().push((open, message.into())); }
    fn conflict(&self, open: u64) { self.0.lock().unwrap().push((open, "conflict".into())); }
    fn gone(&self, open: u64) { self.0.lock().unwrap().push((open, "gone".into())); }
    fn shut(&self, open: u64) { self.0.lock().unwrap().push((open, "shut".into())); }
    fn refused(&self, open: u64, message: &str) { self.0.lock().unwrap().push((open, format!("refused {message}"))); }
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
        self.backend.open(&self.state, &self.editor, &self.events, n, id, Some("# ".into()), adopt, Some(2)).unwrap()
    }
    fn leave(&self, n: u64) -> Outcome { self.backend.leave(&self.state, &self.editor, &self.events, n, false) }
    fn due(&self, n: u64) -> Outcome {
        self.backend.with(n, Outcome::Ok, |o| o.due(&self.state, &self.editor, &self.events))
    }
    /// It stands there now; `scrolled`: and has for a moment.
    fn go(&self, at: i64) { self.editor.0.lock().unwrap().spot = Spot { at, ..Default::default() }; }
    fn scrolled(&self, n: u64, at: i64) {
        self.go(at);
        self.backend.with(n, (), |o| o.place(&self.state, &self.editor));
    }
    fn start(&self) -> String { self.editor.0.lock().unwrap().start.clone() }
    fn kept(&self, a: &Article) -> Option<(i64, String)> { self.state.places.read(a.id, &a.created_at).map(|s| (s.at, s.updated_at)) }
    fn attach(&self, n: u64, what: What) -> Vec<Attached> {
        {
            let mut d = self.editor.0.lock().unwrap();
            if d.open != n || d.read_only { return vec![]; }
            d.asks.push(1000);
        }
        self.backend.attach(&self.state, &self.editor, &self.events, 1000, what);
        std::mem::take(&mut self.editor.0.lock().unwrap().got)
    }
    /// Copies in the folder, registered or not.
    fn copies(&self) -> usize { std::fs::read_dir(attachments::folder_of(&self.state.paths.root)).map_or(0, |d| d.count()) }
    fn file(&self, folder: &str, name: &str, data: &str) -> PathBuf {
        let dir = self._dir.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), data).unwrap();
        dir.join(name)
    }
    fn refresh(&self, n: u64) {
        self.backend.refresh(&self.state, &self.editor, &self.events, n).unwrap();
    }
    fn resolve(&self, n: u64, mine: bool) -> &'static str {
        self.backend.resolve(&self.state, &self.editor, &self.events, n, mine)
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
fn a_name_means_the_file_it_did_when_the_article_was_opened() {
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
    assert_eq!(r.read(a.id).attachments[0].id, first);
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

#[test]
fn an_article_opens_where_it_was_left() {
    let r = Rig::new("native-place");
    let a = r.create("A"); let b = r.create("B");
    r.open(1, Some(a.id), None);
    assert_eq!(r.start(), "top");
    r.go(5);
    r.editor.type_text("甲");
    assert_eq!(r.leave(1), Outcome::Ok);
    assert_eq!(r.kept(&a), Some((5, r.read(a.id).updated_at)));
    // nothing written: left is left
    r.open(2, Some(b.id), None);
    r.go(1);
    r.open(3, Some(a.id), None);
    assert_eq!(r.start(), "5 same");
    assert_eq!(r.kept(&b), Some((1, b.updated_at.clone())));
    // scrolled, the keyboard gone elsewhere, closed
    r.scrolled(3, 7);
    assert_eq!(r.kept(&a).unwrap().0, 7);
    r.go(8);
    assert_eq!(r.due(3), Outcome::Ok);
    assert_eq!(r.kept(&a).unwrap().0, 8);
    r.go(9);
    r.close(3);
    r.open(4, Some(a.id), None);
    assert_eq!(r.start(), "9 same");
    // changed elsewhere since
    r.close(4);
    std::thread::sleep(std::time::Duration::from_millis(5));
    r.external(a.id, "A外");
    r.open(5, Some(a.id), None);
    assert_eq!(r.start(), "0 other");
    // … and while it is open, the same words: the place is that text's
    r.go(3);
    std::thread::sleep(std::time::Duration::from_millis(5));
    r.sql("UPDATE articles SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE content = 'A外'");
    r.refresh(5);
    r.scrolled(5, 4);
    assert_eq!(r.kept(&a), Some((4, r.read(a.id).updated_at)));
    r.close(5);
    r.open(6, Some(a.id), None);
    assert_eq!(r.start(), "4 same");
}

#[test]
fn a_place_is_written_only_for_what_is_saved_and_only_by_its_own_open() {
    let r = Rig::new("native-place-late");
    let a = r.create("A"); let b = r.create("B");
    r.open(1, Some(a.id), None);
    r.scrolled(1, 1);
    // not in the database yet: the save that follows says it
    r.editor.type_text("甲");
    r.scrolled(1, 2);
    assert_eq!(r.kept(&a).unwrap().0, 1);
    r.sql("CREATE TRIGGER no_write BEFORE UPDATE ON articles BEGIN SELECT RAISE(ABORT, 'disk failure'); END");
    assert_eq!(r.due(1), Outcome::Failed);
    assert_eq!(r.leave(1), Outcome::Failed);
    assert_eq!(r.kept(&a).unwrap().0, 1);
    r.sql("DROP TRIGGER no_write");
    assert_eq!(r.leave(1), Outcome::Ok);
    assert_eq!(r.kept(&a).unwrap().0, 2);
    // late, for the one before
    r.open(2, Some(b.id), None);
    r.scrolled(1, 9);
    assert_eq!((r.kept(&a).unwrap().0, r.kept(&b)), (2, None));
    // adopted: it goes on where it is
    r.scrolled(2, 3);
    r.open(3, Some(b.id), Some(2));
    assert_eq!(r.editor.0.lock().unwrap().spot.at, 3);
    r.close(3);
    r.scrolled(3, 8);
    assert_eq!(r.kept(&b).unwrap().0, 3);
    // a conflict keeps the place there was
    r.open(4, Some(a.id), None);
    r.editor.type_text("乙");
    r.external(a.id, "C");
    r.go(6);
    assert_eq!(r.due(4), Outcome::Conflict);
    assert_eq!(r.kept(&a).unwrap().0, 2);
}

#[test]
fn a_new_article_has_a_place_once_it_has_a_number_and_another_of_its_number_has_none() {
    let r = Rig::new("native-place-new");
    r.open(1, None, None);
    assert_eq!(r.start(), "new 2");
    r.scrolled(1, 1);
    r.editor.type_text("甲");
    r.go(3);
    assert_eq!(r.due(1), Outcome::Ok);
    let a = r.read(1);
    assert_eq!(r.kept(&a), Some((3, a.updated_at.clone())));
    r.close(1);
    r.state.with_db(|c| articles::delete(c, a.id)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let b = r.create("# 甲");
    assert_eq!(a.id, b.id);
    r.open(2, Some(b.id), None);
    assert_eq!(r.start(), "top");
}

#[test]
fn places_that_cannot_be_read_or_written_change_nothing() {
    let dir = temp_dir("native-place-broken");
    let paths = DataPaths::new(dir.to_path_buf());
    std::fs::create_dir_all(paths.places_db.join("in the way")).unwrap();
    let state = AppState::init(paths, &dir, Mode::Mock);
    let r = Rig { _dir: dir, state, backend: Coordinator::new(), editor: Fake::default(), events: Seen::default() };
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    assert_eq!(r.start(), "top");
    r.editor.type_text("甲");
    r.scrolled(1, 1);
    assert_eq!(r.leave(1), Outcome::Ok);
    r.close(1);
    assert_eq!(r.read(a.id).content, "A甲");
    r.open(2, Some(a.id), None);
    assert_eq!(r.start(), "top");
    assert!(r.events.0.lock().unwrap().iter().all(|e| e.1 == "A甲"));
}

#[test]
fn files_put_in_are_kept_with_the_article_and_named_once() {
    let r = Rig::new("native-attach");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    let got = r.attach(1, What::Files(vec![r.file("one", "一 二.png", "1"), r.file("one", "b.pdf", "2"), r._dir.join("none.txt")]));
    assert_eq!(got, [Attached { name: "一 二.png".into(), image: true }, Attached { name: "b.pdf".into(), image: false }]);
    let said = |r: &Rig| r.events.0.lock().unwrap().last().unwrap().1.clone();
    assert!(said(&r).starts_with("refused none.txt："), "{}", said(&r));
    // the editor knows where they are at once, and what is there is them
    let files = r.editor.0.lock().unwrap().files.clone();
    assert_eq!(files.keys().collect::<Vec<_>>(), ["b.pdf", "一 二.png"]);
    assert_eq!(std::fs::read_to_string(files["b.pdf"].as_ref().unwrap()).unwrap(), "2");
    // another one of a name there is, and again; the same one again
    for (folder, data, name) in [("two", "3", "b 2.pdf"), ("two", "3", "b 2.pdf"), ("three", "2", "b.pdf"), ("four", "5", "b 3.pdf")] {
        assert_eq!(r.attach(1, What::Files(vec![r.file(folder, "b.pdf", data)]))[0].name, name);
    }
    assert_eq!(r.copies(), 4);
    // only what the text names is the article's
    r.editor.type_text("\n[b.pdf](b.pdf)");
    assert_eq!(r.due(1), Outcome::Ok);
    let names = |r: &Rig| r.read(a.id).attachments.into_iter().map(|f| f.name).collect::<Vec<_>>();
    assert_eq!(names(&r), ["b.pdf"]);
    r.editor.type_text("\n![](一%20二.png)");
    assert_eq!(r.leave(1), Outcome::Ok);
    assert_eq!(names(&r).len(), 2);
    r.close(1);
    r.open(2, Some(a.id), None);
    assert_eq!(r.editor.0.lock().unwrap().files.len(), 2);
    assert_eq!(r.backend.with(2, None, |o| o.file("b.pdf")), Some(r.read(a.id).attachments.iter().find(|f| f.name == "b.pdf").unwrap().id));
    // for one that is gone, in the trash, or too late
    assert_eq!(r.attach(1, What::Files(vec![r.file("one", "c.pdf", "4")])), []);
    assert!(!r.editor.0.lock().unwrap().files.contains_key("c.pdf"));
    let b = r.create("B");
    r.state.with_db(|c| articles::trash(c, b.id)).unwrap();
    r.open(3, Some(b.id), None);
    assert_eq!(r.attach(3, What::Files(vec![r.file("one", "c.pdf", "4")])), []);
}

#[test]
fn pasted_pictures_are_named_by_the_time() {
    let r = Rig::new("native-paste");
    r.open(1, None, None);
    let names: Vec<_> = (0..3).flat_map(|i| r.attach(1, What::Picture(vec![i, 1, 2]))).map(|f| { assert!(f.image); f.name }).collect();
    assert_eq!(names.len(), 3, "{:?}", r.events.0.lock().unwrap());
    for n in &names { assert!(n.starts_with("截图 20") && n.ends_with(".png") && !n.contains(':'), "{n}"); }
    assert_eq!(names.iter().collect::<std::collections::BTreeSet<_>>().len(), 3);
    // a new article takes them along when it is written
    r.editor.type_text(&format!("甲\n![]({})", names[1].replace(' ', "%20")));
    assert_eq!(r.leave(1), Outcome::Ok);
    assert_eq!(r.read(1).attachments.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), [names[1].clone()]);
}

#[test]
fn a_file_of_a_name_the_text_gave_up_comes_in_beside_it() {
    let r = Rig::new("check3-reattach-orphan");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    // Attach v1 of b.pdf, write it, save
    assert_eq!(r.attach(1, What::Files(vec![r.file("v1", "b.pdf", "version1")])).len(), 1);
    r.editor.type_text("\n[b.pdf](b.pdf)");
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(r.read(a.id).attachments.len(), 1);
    // Delete [b.pdf](b.pdf) from text and save -> DB now has 0 attachments on this article
    r.editor.0.lock().unwrap().text = "A".into();
    r.editor.0.lock().unwrap().rev += 1;
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(r.read(a.id).attachments.len(), 0);
    let v2 = r.attach(1, What::Files(vec![r.file("v2", "b.pdf", "version2")]));
    assert_eq!(v2.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["b 2.pdf"]);
}

#[test]
fn a_file_keeps_its_own_name_whatever_another_article_calls_the_same_bytes() {
    let r = Rig::new("check3-same-bytes");
    let a1 = r.create("A1");
    r.open(1, Some(a1.id), None);
    assert_eq!(r.attach(1, What::Files(vec![r.file("d1", "old.png", "SAME")]))[0].name, "old.png");
    r.editor.type_text("\n![](old.png)");
    assert_eq!(r.leave(1), Outcome::Ok);
    let a2 = r.create("A2");
    r.open(2, Some(a2.id), None);
    assert_eq!(r.attach(2, What::Files(vec![r.file("d2", "old.png", "DIFF")]))[0].name, "old.png");
    let dropped = r.attach(2, What::Files(vec![r.file("d3", "brand_new.png", "SAME")]));
    assert_eq!(dropped.first().map(|f| f.name.as_str()), Some("brand_new.png"), "dropping brand_new.png collided with another article's old.png!");
}

#[test]
fn names_that_differ_only_in_case_are_the_same() {
    let r = Rig::new("check3-case-names");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    let c1 = r.attach(1, What::Files(vec![r.file("c1", "Photo.png", "UPPER")]));
    let c2 = r.attach(1, What::Files(vec![r.file("c2", "photo.png", "lower")]));
    assert_eq!((c1[0].name.as_str(), c2[0].name.as_str()), ("Photo.png", "photo 2.png"));
    // nor how an accent is written
    let got = r.attach(1, What::Files(vec![r.file("one", "é.png", "1"), r.file("two", "e\u{301}.png", "2"), r.file("three", "E\u{301}.png", "1")]));
    assert_eq!(got.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["é.png", "e\u{301} 2.png", "é.png"]);
    // the text has it its own way, and it stays so
    r.editor.type_text("\n![](e\u{301}.png)");
    assert_eq!(r.leave(1), Outcome::Ok);
    let saved = r.read(a.id);
    assert_eq!(saved.content, "A\n![](e\u{301}.png)");
    assert_eq!(saved.attachments.iter().map(|f| Some(f.id)).collect::<Vec<_>>(), [r.backend.with(1, None, |o| o.file("e\u{301}.png"))]);
    assert_eq!(saved.attachments[0].name, "é.png");
}

/// An older article may have two of them: each is the one its name is written as.
#[test]
fn two_names_that_differ_in_case_are_told_apart_when_there_are() {
    let r = Rig::new("native-two-cases");
    let a = r.create("![](A.png) ![](a.png)");
    let dir = attachments::folder_of(&r.state.paths.root);
    let ids = r.state.with_db(|c| {
        let ids = vec![attachments::store_exact(c, &dir, "A.png", b"1")?.id, attachments::store_exact(c, &dir, "a.png", b"2")?.id];
        articles::update(c, a.id, Patch { attachments: Some(ids.clone()), ..Default::default() }, None)?;
        Ok(ids)
    }).unwrap();
    r.open(1, Some(a.id), None);
    let file = |name: &str| r.backend.with(1, None, |o| o.file(name));
    assert_eq!([file("A.png"), file("a.png")], [Some(ids[0]), Some(ids[1])]);
    r.editor.type_text("!");
    assert_eq!(r.leave(1), Outcome::Ok);
    assert_eq!(r.read(a.id).attachments.iter().map(|f| f.id).collect::<Vec<_>>(), ids);
}

#[test]
fn the_editor_knows_of_attachments_that_are_not_on_this_mac() {
    use crate::modules::attachments;
    let r = Rig::new("check3-missing-file");
    let a = r.create("见 [report.pdf](report.pdf)");
    r.state.with_db(|c| {
        c.execute("INSERT INTO attachment_files (name, stored, kind, bytes, sha256) VALUES ('report.pdf', NULL, 'file', 0, '00')", []).map_err(|e| e.to_string())?;
        let fid = c.last_insert_rowid();
        attachments::set(c, attachments::Owner::Article, a.id, &[fid])
    }).unwrap();
    r.open(1, Some(a.id), None);
    assert!(r.backend.with(1, None, |o| o.file("report.pdf")).is_some());
    assert!(
        r.editor.0.lock().unwrap().files.contains_key("report.pdf"),
        "missing attachment is omitted from editor.files"
    );
}

#[test]
fn an_undo_that_brings_a_link_back_brings_its_file() {
    let r = Rig::new("native-attach-undo");
    let a = r.create("A");
    let (names, set) = (|| r.read(a.id).attachments.into_iter().map(|f| (f.name, f.id)).collect::<Vec<_>>(), |s: &str| {
        let mut d = r.editor.0.lock().unwrap();
        d.text = s.into();
        d.rev += 1;
    });
    r.open(1, Some(a.id), None);
    r.attach(1, What::Files(vec![r.file("v1", "b.pdf", "1")]));
    // taken out before it was ever saved
    set("A 甲");
    assert_eq!(r.due(1), Outcome::Ok);
    set("A\n[b.pdf](b.pdf)");
    assert_eq!(r.due(1), Outcome::Ok);
    let first = names();
    assert_eq!(first.len(), 1);
    set("A");
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(names(), []);
    assert!(r.editor.0.lock().unwrap().files["b.pdf"].as_ref().unwrap().exists());
    set("A\n[b.pdf](b.pdf)");
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(names(), first);
}

#[test]
fn no_copy_is_left_that_nothing_names() {
    let r = Rig::new("native-attach-orphan");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    // two of a name at once, and the same one twice
    let got = r.attach(1, What::Files(vec![r.file("1", "b.pdf", "1"), r.file("2", "B.pdf", "2"), r.file("3", "b.pdf", "1")]));
    assert_eq!(got.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["b.pdf", "B 2.pdf", "b.pdf"]);
    assert_eq!(r.copies(), 2);
    assert_eq!(r.attach(1, What::Files(vec![r.file("5", "空.pdf", "")])), []);
    assert_eq!(r.copies(), 2);
    // the article's own copy was changed: what comes in is another file
    let copy = r.editor.0.lock().unwrap().files["b.pdf"].clone().unwrap();
    std::fs::write(&copy, "改过").unwrap();
    for _ in 0..2 { assert_eq!(r.attach(1, What::Files(vec![r.file("1", "b.pdf", "1")]))[0].name, "b 3.pdf"); }
    assert_eq!((r.copies(), std::fs::read_to_string(&copy).unwrap()), (3, "改过".to_string()));
    // gone: the same bytes fill it in, under the same number
    let id = r.backend.with(1, None, |o| o.file("b.pdf"));
    std::fs::remove_file(&copy).unwrap();
    assert_eq!(r.attach(1, What::Files(vec![r.file("1", "b.pdf", "1")])).len(), 1);
    assert_eq!((r.copies(), r.backend.with(1, None, |o| o.file("b.pdf"))), (3, id));
    assert!(r.editor.0.lock().unwrap().files["b.pdf"].as_ref().unwrap().exists());
    // the database fails at the last step
    r.sql("CREATE TRIGGER no_file BEFORE INSERT ON attachment_files BEGIN SELECT RAISE(ABORT, 'disk failure'); END");
    assert_eq!(r.attach(1, What::Files(vec![r.file("1", "d.pdf", "d")])), []);
    assert_eq!(r.copies(), 3);
    r.sql("DROP TRIGGER no_file");
    // two of a name at once, the second one's bytes another article's under that very name: a copy of its own
    r.state.with_db(|c| attachments::store_exact(c, &attachments::folder_of(&r.state.paths.root), "E.pdf", b"e2")).unwrap();
    let got = r.attach(1, What::Files(vec![r.file("1", "e.pdf", "e1"), r.file("2", "E.pdf", "e2")]));
    assert_eq!(got.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["e.pdf", "E 2.pdf"]);
    assert_eq!(std::fs::read_to_string(r.editor.0.lock().unwrap().files["E 2.pdf"].as_ref().unwrap()).unwrap(), "e2");
    assert_eq!(r.copies(), 6);
}

/// `f` on a thread of its own must still be waiting after a moment; then the file comes.
fn meanwhile<T: Send>(r: &Rig, what: &str, f: impl FnOnce() -> T + Send) -> T {
    {
        let mut d = r.editor.0.lock().unwrap();
        d.asks.push(5);
        d.writes = true;
    }
    std::thread::scope(|s| {
        let t = s.spawn(f);
        std::thread::sleep(Duration::from_millis(80));
        assert!(!t.is_finished(), "{what} didn't wait");
        assert!(r.backend.gate.try_lock().is_ok() && r.editor.type_text("字"), "{what} holds the editor meanwhile");
        r.backend.attach(&r.state, &r.editor, &r.events, 5, What::Files(vec![r.file("in", &format!("{what}.png"), what)]));
        t.join().unwrap()
    })
}

#[test]
fn whatever_finishes_the_text_waits_for_files_on_their_way() {
    let r = Rig::new("native-attach-wait");
    let (a, b) = (r.create("A"), r.create("B"));
    let has = |a: &Article, name: &str| {
        let a = r.read(a.id);
        assert!(a.content.contains(&format!("字\n![]({name}.png)")) && a.attachments.iter().any(|f| f.name == format!("{name}.png")), "{name}: {} {:?}", a.content, a.attachments);
    };
    r.open(1, Some(a.id), None);
    assert_eq!(meanwhile(&r, "leave", || r.leave(1)), Outcome::Ok);
    has(&a, "leave");
    r.backend.with(1, (), |o| o.stay(&r.editor));
    // (closing it is said before it is done: its files come in all the same)
    meanwhile(&r, "close", || r.close(1));
    has(&a, "close");
    r.open(2, Some(a.id), None);
    meanwhile(&r, "open", || r.open(3, Some(b.id), None));
    has(&a, "open");
    // the text is as it was saved: what changed elsewhere would have taken its place
    r.external(b.id, "B 别处");
    meanwhile(&r, "refresh", || r.refresh(3));
    assert!(r.editor.peek(3).unwrap().text.contains("![](refresh.png)"));
    assert_eq!(meanwhile(&r, "resolve", || r.resolve(3, true)), "ok");
    has(&b, "resolve");
    // taken over by another open while it is kept
    r.editor.0.lock().unwrap().asks.push(5);
    r.open(4, Some(b.id), Some(3));
    r.backend.attach(&r.state, &r.editor, &r.events, 5, What::Files(vec![r.file("in", "adopt.png", "adopt")]));
    assert!(r.editor.peek(4).unwrap().text.ends_with("![](adopt.png)"));
}

#[test]
fn files_that_take_too_long_are_given_up_and_leave_nothing() {
    let mut r = Rig::new("native-attach-late");
    r.backend.patience = Duration::from_millis(60);
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    {
        let mut d = r.editor.0.lock().unwrap();
        d.asks.push(5);
        d.writes = true;
    }
    assert_eq!(r.leave(1), Outcome::Ok);
    assert_eq!(r.read(a.id).content, "A甲");
    assert_eq!(r.events.0.lock().unwrap().iter().filter(|e| e.1 == "refused 附件没存好，没有放进来").count(), 1);
    // it comes after all
    r.backend.attach(&r.state, &r.editor, &r.events, 5, What::Files(vec![r.file("in", "late.png", "late")]));
    assert_eq!((r.copies(), r.editor.peek(1).unwrap().text), (0, "A甲".to_string()));
    // given up just before the last step
    let mut file = Coming::read(&r.file("in", "late.png", "late")).unwrap();
    file.settle(&attachments::folder_of(&r.state.paths.root), &[]).unwrap();
    assert_eq!(r.copies(), 1);
    drop(file);
    assert_eq!(r.copies(), 0);
}

#[test]
fn a_large_file_holds_nobody_up() {
    let r = Rig::new("native-attach-large");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    let path = r.file("in", "大.bin", "");
    std::fs::File::create(&path).unwrap().set_len(120 << 20).unwrap();
    let start = Instant::now();
    let longest = std::thread::scope(|s| {
        let t = s.spawn(|| r.attach(1, What::Files(vec![path])));
        let mut longest = Duration::ZERO;
        while !t.is_finished() {
            let one = Instant::now();
            r.state.with_db(|_| Ok(())).unwrap();
            drop(r.backend.gate());
            longest = longest.max(one.elapsed());
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(t.join().unwrap().len(), 1);
        longest
    });
    assert!(longest < start.elapsed() / 4, "{longest:?} of {:?}", start.elapsed());
}

#[test]
fn a_link_undone_back_is_the_old_file_though_a_new_one_came() {
    let r = Rig::new("native-undo-two");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    let set = |s: &str| {
        let mut d = r.editor.0.lock().unwrap();
        d.rev += 1;
        d.text = s.into();
        drop(d);
        assert_eq!(r.due(1), Outcome::Ok);
    };
    for v in ["old", "new"] {
        assert_eq!(r.attach(1, What::Files(vec![r.file(v, "b.pdf", v)])).len(), 1);
        set("A\n\n[b.pdf](b.pdf)\n");
        set("A");
    }
    // Undo insertion of new (A), then undo deletion of old.
    set("A\n\n[b.pdf](b.pdf)\n");
    let id = r.read(a.id).attachments[0].id;
    let path = r.state.with_db(|c| attachments::path_of(c, &attachments::folder_of(&r.state.paths.root), id)).unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "old");
}

#[test]
fn taking_theirs_takes_their_files() {
    let r = Rig::new("native-theirs");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    r.editor.type_text("local");
    let dir = attachments::folder_of(&r.state.paths.root);
    // (one of the same name came in here)
    r.attach(1, What::Files(vec![r.file("mine", "other.png", "mine")]));
    r.state.with_db(|c| {
        let file = attachments::store_exact(c, &dir, "other.png", b"other")?;
        articles::update(c, a.id, Patch {content: Some("remote\n![](other.png)".into()), attachments: Some(vec![file.id]), ..Default::default()}, None)
    }).unwrap();
    r.refresh(1);
    assert_eq!(r.resolve(1, false), "ok");
    assert_eq!(r.read(a.id).attachments.len(), 1);
    assert_eq!(r.editor.peek(1).unwrap().text, "remote\n![](other.png)");
    let shown = r.editor.0.lock().unwrap().files["other.png"].clone().unwrap();
    assert_eq!(std::fs::read_to_string(shown).unwrap(), "other");
}

#[test]
fn keeping_mine_keeps_my_files() {
    let r = Rig::new("native-mine");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    r.attach(1, What::Files(vec![r.file("mine", "p.png", "local")]));
    r.editor.type_text(" local\n![](p.png) ![](q.png)");
    let local = r.backend.with(1, None, |o| o.file("p.png")).unwrap();
    let dir = attachments::folder_of(&r.state.paths.root);
    r.state.with_db(|c| {
        let file = attachments::store_exact(c, &dir, "p.png", b"remote")?;
        let more = attachments::store_exact(c, &dir, "q.png", b"more")?;
        articles::update(c, a.id, Patch {content: Some("remote\n![](p.png) ![](q.png)".into()), attachments: Some(vec![file.id, more.id]), ..Default::default()}, None)
    }).unwrap();
    let theirs = r.read(a.id).attachments;
    r.refresh(1);
    assert_eq!(r.resolve(1, true), "ok");
    let saved = r.read(a.id);
    assert_eq!(saved.content, "A local\n![](p.png) ![](q.png)");
    // (a name there is none of here is theirs)
    assert_eq!(saved.attachments.iter().map(|f| f.id).collect::<Vec<_>>(), [local, theirs[1].id]);
    let (p, q) = { let d = r.editor.0.lock().unwrap(); (d.files["p.png"].clone().unwrap(), d.files["q.png"].clone().unwrap()) };
    assert_eq!((std::fs::read_to_string(p).unwrap(), std::fs::read_to_string(q).unwrap()), ("local".to_string(), "more".to_string()));
    // theirs is still an attachment
    assert!(r.state.with_db(|c| attachments::path_of(c, &dir, theirs[0].id)).unwrap().exists());
}

#[test]
fn cleaning_up_leaves_the_open_article_its_files() {
    let r = Rig::new("native-clean");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    r.editor.0.lock().unwrap().writes = true;
    r.attach(1, What::Files(vec![r.file("in", "p.png", "x")]));
    let clean = || attachments::clean_now(&r.state).unwrap();
    let unused = || attachments::usage_now(&r.state).unwrap().unused;
    assert_eq!((unused(), clean()), (0, 0));
    assert_eq!(r.leave(1), Outcome::Ok);
    let saved = r.read(a.id);
    assert_eq!(saved.content, "A\n![](p.png)");
    assert!(!saved.attachments[0].missing);
    // taken out and saved: an undo may bring it back, until the article is left for another or closed
    let take_out = |no: u64, text: &str| {
        r.backend.with(no, (), |o| o.stay(&r.editor));
        { let mut d = r.editor.0.lock().unwrap(); d.text = text.into(); d.rev += 1; }
        assert_eq!(r.due(no), Outcome::Ok);
    };
    take_out(1, "A");
    assert_eq!((r.read(a.id).attachments.len(), unused(), clean()), (0, 0, 0));
    let b = r.create("B");
    r.open(2, Some(b.id), None);
    assert_eq!((unused(), clean()), (1, 1));
    r.attach(2, What::Files(vec![r.file("in", "q.png", "y")]));
    take_out(2, "B");
    assert_eq!((unused(), clean()), (0, 0));
    r.close(2);
    assert_eq!((unused(), clean()), (1, 1));
    // from the moment it is there
    r.open(3, Some(b.id), None);
    let file = Coming::read(&r.file("in", "r.png", "z")).unwrap();
    r.backend.with(3, (), |o| {
        let mut one = Come::new(file, "r.png", false);
        let had = o.look(&r.state, &mut one).unwrap();
        one.settle(&attachments::folder_of(&r.state.paths.root), &had).unwrap();
        assert_eq!(o.put(&r.state, vec![one]).0.len(), 1);
    });
    assert_eq!((unused(), clean()), (0, 0));
}

/// A copy there is may do for what comes in: until it is the article's, or won't be, it isn't cleaned up.
#[test]
fn a_copy_about_to_be_used_is_not_cleaned_up() {
    let r = Rig::new("native-eyed");
    let a = r.create("A");
    let dir = attachments::folder_of(&r.state.paths.root);
    r.state.with_db(|c| attachments::store_exact(c, &dir, "b.pdf", b"old")).unwrap();
    r.open(1, Some(a.id), None);
    let coming = || {
        let mut one = Come::new(Coming::read(&r.file("in", "b.pdf", "old")).unwrap(), "b.pdf", false);
        let had = r.backend.with(1, None, |o| Some(o.look(&r.state, &mut one).unwrap())).unwrap();
        assert_eq!(had.len(), 1);
        (one, had)
    };
    let clean = || attachments::clean_now(&r.state).unwrap();
    let (mut one, had) = coming();
    assert_eq!(clean(), 0);
    one.settle(&dir, &had).unwrap();
    // (two at once: one that is given up leaves the other's)
    let (other, _) = coming();
    drop(other);
    assert_eq!((clean(), attachments::usage_now(&r.state).unwrap().unused), (0, 0));
    drop(one);
    assert!(r.state.held_files().is_empty());
    let (mut one, had) = coming();
    one.settle(&dir, &had).unwrap();
    let put = r.backend.with(1, None, |o| Some(o.put(&r.state, vec![one]))).unwrap();
    assert_eq!((put.0.len(), put.1.len(), clean(), r.copies()), (1, 0, 0, 1));
    r.close(1);
    assert!(r.state.held_files().is_empty());
    assert_eq!(clean(), 1);
}

/// However many copies of it were changed, it comes in as it is; one that is still right is used again.
#[test]
fn what_comes_in_is_never_a_changed_copy() {
    let r = Rig::new("native-changed");
    let a = r.create("A");
    let dir = attachments::folder_of(&r.state.paths.root);
    // (another article's, under a name it will come to)
    let other = r.state.with_db(|c| attachments::store_exact(c, &dir, "b 4.pdf", b"old")).unwrap().id;
    r.open(1, Some(a.id), None);
    let file = r.file("in", "b.pdf", "old");
    let at = |name: &str| r.editor.0.lock().unwrap().files[name].clone().unwrap();
    let put = || {
        let got = r.attach(1, What::Files(vec![file.clone()]));
        assert_eq!(std::fs::read_to_string(at(&got[0].name)).unwrap(), "old");
        got[0].name.clone()
    };
    for name in ["b.pdf", "b 2.pdf", "b 3.pdf"] {
        assert_eq!((put().as_str(), put().as_str()), (name, name));
        std::fs::write(at(name), "changed").unwrap();
    }
    assert_eq!(put(), "b 4.pdf");
    assert_eq!(r.backend.with(1, None, |o| o.file("b 4.pdf")), Some(other));
    // the second one put right again; what takes the next name meanwhile doesn't matter to it
    std::fs::write(at("b 2.pdf"), "old").unwrap();
    assert_eq!(put(), "b 2.pdf");
    let mut one = Come::new(Coming::read(&file).unwrap(), "b.pdf", false);
    let had = r.backend.with(1, None, |o| Some(o.look(&r.state, &mut one).unwrap())).unwrap();
    one.settle(&dir, &had).unwrap();
    assert_eq!(r.attach(1, What::Files(vec![r.file("else", "b.pdf", "else")]))[0].name, "b 5.pdf");
    assert_eq!(r.backend.with(1, None, |o| Some(o.put(&r.state, vec![one]).0[0].name.clone())).unwrap(), "b 2.pdf");
    // a picture has no name to go by: any that is still right
    let shot = || r.attach(1, What::Picture(b"\x89PNG".to_vec()))[0].name.clone();
    let first = shot();
    assert_eq!(shot(), first);
    std::fs::write(at(&first), "changed").unwrap();
    let second = shot();
    std::fs::write(at(&second), "changed").unwrap();
    let third = shot();
    assert_eq!((std::fs::read(at(&third)).unwrap(), third == first, third == second), (b"\x89PNG".to_vec(), false, false));
}

/// Mine is `P.png` and named `p.png`, theirs is `p.png`: kept mine, it is my file for whoever reads the article next.
#[test]
fn mine_in_another_case_is_mine_for_everyone() {
    use crate::modules::articles::export;
    let r = Rig::new("native-mine-case");
    let a = r.create("A");
    r.open(1, Some(a.id), None);
    r.attach(1, What::Files(vec![r.file("mine", "P.png", "mine")]));
    r.editor.type_text(" local\n![](p.png)");
    let dir = attachments::folder_of(&r.state.paths.root);
    r.state.with_db(|c| {
        let theirs = attachments::store_exact(c, &dir, "p.png", b"theirs")?;
        articles::update(c, a.id, Patch { content: Some("remote\n![](p.png)".into()), attachments: Some(vec![theirs.id]), ..Default::default() }, None)
    }).unwrap();
    r.refresh(1);
    assert_eq!(r.resolve(1, true), "ok");
    let mine = r.backend.with(1, None, |o| o.file("p.png")).unwrap();
    r.close(1);
    let saved = r.read(a.id);
    assert_eq!((saved.content.as_str(), saved.attachments.iter().map(|f| (f.id, f.name.as_str())).collect::<Vec<_>>()), ("A local\n![](p.png)", vec![(mine, "P.png")]));
    assert_eq!(r.state.with_db(|c| articles::list(c, &Default::default())).unwrap()[0].thumb, Some(mine));
    r.open(2, Some(a.id), None);
    assert_eq!(r.backend.with(2, None, |o| o.file("p.png")), Some(mine));
    // saved again: by the editor, by a page that sends it, by one that sends none
    r.editor.type_text("!");
    assert_eq!(r.leave(2), Outcome::Ok);
    for sent in [vec![mine], vec![]] {
        let got = r.state.with_db(|c| articles::update(c, a.id, Patch { content: Some(format!("{} {}", saved.content, sent.len())), attachments: Some(sent), ..Default::default() }, None)).unwrap();
        assert_eq!(got.attachments.iter().map(|f| f.id).collect::<Vec<_>>(), [mine]);
    }
    let out = r._dir.join("out");
    r.state.with_db(|c| export::write_markdown(c, &dir, &export::plan(vec![articles::get(c, a.id, None)?], &out, "md"), &mut Default::default())).unwrap();
    assert!(std::fs::read_to_string(out.join("A local.md")).unwrap().contains("![](A%20local/P.png)"));
    assert_eq!(std::fs::read_to_string(out.join("A local/P.png")).unwrap(), "mine");
}

#[test]
fn files_and_whatever_ends_the_text_in_any_order() {
    let mut r = Rig::new("native-attach-race");
    r.backend.patience = Duration::from_millis(250);
    let a = r.create("A");
    let b = r.create("B");
    r.open(1, Some(a.id), None);
    let mut seed = 54u64;
    for n in 1..=12 {
        let id = if n % 2 == 1 { a.id } else { b.id };
        let next = if id == a.id { b.id } else { a.id };
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let name = format!("p{n}.png");
        let paths = [r.file("a",&name,"a"), r.file("b",&name,"b")];
        { let mut d = r.editor.0.lock().unwrap(); d.asks = vec![n*2,n*2+1]; d.writes = true; }
        std::thread::scope(|s| {
            let t = s.spawn(|| match n % 4 {
                0 => r.close(n),
                1 => { r.open(n+1, Some(next), None); },
                2 => r.refresh(n),
                _ => { assert!(r.backend.quiet(&r.editor, &r.events, n)); assert_eq!(r.leave(n), Outcome::Ok); },
            });
            for (i, path) in paths.into_iter().enumerate() {
                let r = &r;
                s.spawn(move || {
                    std::thread::sleep(Duration::from_millis(3 + ((seed >> (8*i)) % 18)));
                    r.backend.attach(&r.state, &r.editor, &r.events, n*2+i as u64, What::Files(vec![path]));
                });
            }
            t.join().unwrap();
        });
        if n % 4 != 1 { r.open(n+1, Some(next), None); }
        assert_eq!(r.read(id).content.matches(&name).count(), 1);
        assert!(!r.read(next).content.contains(&name));
        assert_eq!(r.read(id).content.matches(&format!("p{n} 2.png")).count(), 1);
        assert_eq!((r.read(id).attachments.iter().filter(|f| f.name.starts_with(&format!("p{n}"))).count() >= 2, r.copies()), (true, 2 * n as usize));
    }
    r.editor.0.lock().unwrap().asks.push(999);
    assert!(!r.backend.quiet(&r.editor, &r.events, 13));
    r.backend.attach(&r.state, &r.editor, &r.events, 999, What::Files(vec![r.file("late","late.png","3")]));
    assert_eq!(r.copies(), 24);
}

// ---------- encrypted articles ----------

impl Rig {
    /// 芝麻开门 is open, the article encrypted.
    fn locked(&self, content: &str) -> Article {
        let _ = self.state.with_db(|c| crate::modules::vault::setup(c, &mut *self.state.vault()?, "测试用的主密码 1")).unwrap();
        let a = self.create(content);
        self.lock(a.id, true);
        a
    }
    fn lock(&self, id: i64, lock: bool) {
        let key = self.state.vault_key().unwrap();
        self.state.with_no_undo_of("articles", id, |c| articles::set_locked(c, id, lock, &key)).unwrap();
    }
    fn unlock(&self) { self.state.with_db(|c| crate::modules::vault::unlock(c, &mut *self.state.vault()?, "测试用的主密码 1")).map(|_| ()).unwrap(); }
    fn unsealed(&self, id: i64) -> String {
        let key = self.state.vault_key().unwrap();
        self.state.with_db(|c| articles::get(c, id, Some(&key))).unwrap().content
    }
    /// As `vault_lock` does it.
    fn shut(&self) {
        self.backend.shut(&self.state, &self.editor, &self.events);
        self.state.vault_lock();
    }
    fn wiped(&self) -> bool { self.editor.0.lock().unwrap().open == 0 && self.editor.0.lock().unwrap().text.is_empty() && self.editor.1.load(Ordering::Acquire) > 0 }
}

#[test]
fn an_encrypted_article_is_written_like_any_other_and_stays_sealed() {
    let r = Rig::new("native-sealed");
    let a = r.locked("# 密\n甲");
    assert!(matches!(r.open(1, Some(a.id), None), Opened::Open { article: Some(Article { open: true, .. }) }));
    assert_eq!(r.editor.peek(1).unwrap().text, "# 密\n甲");
    r.editor.type_text("乙");
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(r.read(a.id).content, "", "written in the clear");
    assert_eq!(r.unsealed(a.id), "# 密\n甲乙");
    r.scrolled(1, 3);
    // a step back elsewhere, taken over; both have a text of their own: asked, theirs taken
    undo::step_back(&r.state, false).unwrap();
    r.refresh(1);
    assert_eq!(r.editor.peek(1).unwrap().text, "# 密\n甲");
    r.editor.type_text("丙");
    undo::step_back(&r.state, true).unwrap();
    assert_eq!(r.due(1), Outcome::Conflict);
    assert_eq!(r.resolve(1, false), "ok");
    assert_eq!(r.editor.peek(1).unwrap().text, "# 密\n甲乙");
    r.close(1);
    assert!(r.wiped());
    // nothing of it is anywhere in the clear
    let clear: i64 = r.state.with_db(|c| c.query_row("SELECT count(*) FROM articles WHERE content <> ''", [], |r| r.get(0)).map_err(|e| e.to_string())).unwrap();
    assert_eq!(clear, 0);
}

#[test]
fn an_encrypted_article_needs_the_vault_open() {
    let r = Rig::new("native-sealed-shut");
    let a = r.locked("密"); let b = r.create("B");
    r.state.vault_lock();
    r.open(1, Some(b.id), None);
    r.backend.asked.store(2, Ordering::Release);
    assert!(r.backend.open(&r.state, &r.editor, &r.events, 2, Some(a.id), None, None, None).is_err());
    // (the one that was open stays, and can be written in)
    assert!(r.editor.type_text("乙"));
    assert_eq!(r.backend.now(), Some(1));
}

#[test]
fn shutting_the_vault_saves_and_takes_it_away() {
    let r = Rig::new("native-sealed-lock");
    let a = r.locked("密");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    // it shut by itself a moment ago: what was written gets in all the same
    r.state.vault_lock();
    r.shut();
    assert!(r.wiped());
    assert_eq!(r.backend.now(), None);
    assert_eq!(r.events.0.lock().unwrap().last().unwrap(), &(1, "shut".to_string()));
    assert_eq!(r.leave(1), Outcome::Ok);
    r.close(1);
    r.unlock();
    assert_eq!(r.unsealed(a.id), "密甲");
    // one that isn't encrypted has nothing to do with it
    let b = r.create("B");
    r.open(2, Some(b.id), None);
    r.shut();
    assert!(r.editor.type_text("乙"));
}

#[test]
fn shutting_waits_for_nothing() {
    let r = Rig::new("native-sealed-composing");
    let a = r.locked("密");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    r.editor.0.lock().unwrap().composing = true;
    r.shut();
    assert!(r.wiped());
    r.unlock();
    assert_eq!(r.unsealed(a.id), "密甲");
    // changed elsewhere: both stay, and it is asked when it is open again
    r.open(2, Some(a.id), None);
    r.editor.type_text("乙");
    let key = r.state.vault_key().unwrap();
    r.state.with_undo("修改笔记", |c| articles::update(c, a.id, Patch { content: Some("那边".into()), ..Default::default() }, Some(&key))).unwrap();
    r.shut();
    assert!(r.wiped());
    r.unlock();
    assert_eq!(r.unsealed(a.id), "那边");
    r.open(3, Some(a.id), None);
    assert_eq!(r.editor.peek(3).unwrap().text, "密甲乙");
    assert_eq!(r.due(3), Outcome::Conflict);
    // (once more, before it was said which)
    r.shut();
    r.unlock();
    assert_eq!(r.unsealed(a.id), "那边");
    r.open(4, Some(a.id), None);
    assert_eq!(r.due(4), Outcome::Conflict);
    assert_eq!(r.resolve(4, true), "ok");
    assert_eq!(r.unsealed(a.id), "密甲乙");
    undo::step_back(&r.state, false).unwrap();
    assert_eq!(r.unsealed(a.id), "那边");
}

#[test]
fn what_was_kept_waits_in_the_trash_with_its_files() {
    let r = Rig::new("native-sealed-kept-trash");
    let a = r.locked("密");
    let dir = attachments::folder_of(&r.state.paths.root);
    r.open(1, Some(a.id), None);
    // a picture put in, known to nothing but the open article
    let file = r.state.with_db(|c| attachments::store(c, &dir, "图.png", b"picture")).unwrap();
    r.backend.with(1, (), |o| { o.files.insert(file.name.clone(), file.id); o.hold(&r.state); });
    r.editor.type_text("![](图.png)");
    r.sql("CREATE TRIGGER no_write BEFORE UPDATE ON articles BEGIN SELECT RAISE(ABORT, 'disk failure'); END");
    r.shut();
    assert!(r.wiped());
    r.sql("DROP TRIGGER no_write");
    assert!(r.state.held_files().contains(&file.id), "would be cleaned away");
    r.unlock();
    // looked at in the trash: what is kept stays kept
    r.state.with_db(|c| articles::trash(c, a.id)).unwrap();
    r.open(2, Some(a.id), None);
    assert_eq!(r.editor.peek(2).unwrap().text, "密");
    r.close(2);
    assert!(r.state.held_files().contains(&file.id));
    r.state.with_db(|c| articles::restore(c, a.id)).unwrap();
    r.open(3, Some(a.id), None);
    assert_eq!(r.editor.peek(3).unwrap().text, "密![](图.png)");
    assert_eq!(r.leave(3), Outcome::Ok);
    let key = r.state.vault_key().unwrap();
    let saved = r.state.with_db(|c| articles::get(c, a.id, Some(&key))).unwrap();
    assert_eq!(saved.attachments.iter().map(|f| f.id).collect::<Vec<_>>(), [file.id]);
    r.close(3);
    assert!(r.state.held_files().is_empty());
}

#[test]
fn an_encrypted_article_that_is_gone_comes_back_encrypted() {
    let r = Rig::new("native-sealed-gone");
    let a = r.locked("密");
    r.open(1, Some(a.id), None);
    r.editor.type_text("\n秘文");
    r.state.with_db(|c| articles::delete(c, a.id)).unwrap();
    assert_eq!(r.due(1), Outcome::Conflict);
    assert_eq!(r.resolve(1, true), "ok");
    let clear: i64 = r.state.with_db(|c| c.query_row("SELECT count(*) FROM articles WHERE content <> ''", [], |r| r.get(0)).map_err(|e| e.to_string())).unwrap();
    assert_eq!(clear, 0);
    assert!(!r.state.history.lock().unwrap().contains_text("秘文"));
    assert_eq!(r.backend.encrypted(), Some(1));
}

#[test]
fn what_could_not_be_saved_when_it_shut_is_there_again() {
    let r = Rig::new("native-sealed-kept");
    let a = r.locked("密"); let b = r.create("B");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    r.sql("CREATE TRIGGER no_write BEFORE UPDATE ON articles BEGIN SELECT RAISE(ABORT, 'disk failure'); END");
    r.shut();
    assert!(r.wiped());
    r.sql("DROP TRIGGER no_write");
    // others open meanwhile
    r.open(2, Some(b.id), None);
    r.close(2);
    r.unlock();
    r.open(3, Some(a.id), None);
    assert_eq!(r.editor.peek(3).unwrap().text, "密甲");
    assert_eq!(r.unsealed(a.id), "密");
    assert_eq!(r.leave(3), Outcome::Ok);
    assert_eq!(r.unsealed(a.id), "密甲");
    assert!(r.backend.gate().kept.is_empty());
}

#[test]
fn encrypted_or_not_any_more_while_it_is_open() {
    let r = Rig::new("native-sealed-turned");
    let a = r.locked("密");
    r.open(1, Some(a.id), None);
    r.lock(a.id, false);
    r.refresh(1);
    assert_eq!(r.backend.encrypted(), None);
    r.editor.type_text("甲");
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(r.read(a.id).content, "密甲");
    r.lock(a.id, true);
    r.editor.type_text("乙");
    assert_eq!(r.due(1), Outcome::Ok);
    assert_eq!(r.backend.encrypted(), Some(1));
    assert_eq!((r.read(a.id).content.as_str(), r.unsealed(a.id).as_str()), ("", "密甲乙"));
}

/// Something of it is kept: 芝麻开门 shut while nothing could be written.
fn kept(r: &Rig, n: u64, more: &str) {
    r.editor.type_text(more);
    r.sql("CREATE TRIGGER no_write BEFORE UPDATE ON articles BEGIN SELECT RAISE(ABORT, 'disk failure'); END");
    r.shut();
    r.sql("DROP TRIGGER no_write");
    assert!(r.wiped() && r.backend.now().is_none(), "{n}");
}

#[test]
fn what_was_kept_is_there_when_the_article_is_encrypted_no_longer() {
    let r = Rig::new("native-kept-plain");
    let a = r.locked("密"); let b = r.create("B");
    r.open(1, Some(a.id), None);
    kept(&r, 1, "甲");
    r.unlock();
    r.lock(a.id, false);
    // 芝麻开门 shut again: it can't be read, and its article isn't opened as if there were none
    r.state.vault_lock();
    r.open(2, Some(b.id), None);
    r.backend.asked.store(3, Ordering::Release);
    assert!(r.backend.open(&r.state, &r.editor, &r.events, 3, Some(a.id), None, None, None).is_err());
    assert!(r.editor.type_text("乙"));
    r.unlock();
    r.open(4, Some(a.id), None);
    assert_eq!(r.editor.peek(4).unwrap().text, "密甲");
    assert_eq!(r.leave(4), Outcome::Ok);
    assert_eq!(r.read(a.id).content, "密甲");
    assert!(r.backend.gate().kept.is_empty() && r.backend.encrypted().is_none());
    assert_eq!(r.read(b.id).content, "B乙");
}

#[test]
fn what_was_kept_and_changed_since_is_asked_about_encrypted_or_not() {
    let r = Rig::new("native-kept-plain-conflict");
    let a = r.locked("密");
    r.open(1, Some(a.id), None);
    kept(&r, 1, "甲");
    r.unlock();
    r.lock(a.id, false);
    r.external(a.id, "那边");
    r.open(2, Some(a.id), None);
    assert_eq!(r.editor.peek(2).unwrap().text, "密甲");
    assert_eq!(r.leave(2), Outcome::Conflict);
    assert_eq!(r.resolve(2, true), "ok");
    assert_eq!(r.read(a.id).content, "密甲");
}

#[test]
fn what_was_kept_and_cannot_be_read_is_said() {
    let r = Rig::new("native-kept-other-key");
    let a = r.locked("密");
    r.open(1, Some(a.id), None);
    kept(&r, 1, "甲");
    r.unlock();
    r.lock(a.id, false);
    // (as after a backup of before there was one)
    for k in &mut r.backend.gate().kept { k.text.fill(0); }
    r.open(2, Some(a.id), None);
    assert_eq!(r.editor.peek(2).unwrap().text, "密");
    assert!(r.events.0.lock().unwrap().iter().any(|(n, e)| *n == 2 && e.starts_with("refused")), "nothing was said");
    r.close(2);
    assert_eq!(r.backend.gate().kept.len(), 1, "thrown away");
    // nor is it in the way where there is no 芝麻开门 (a backup of before it was set up)
    r.state.with_db(|c| c.execute_batch("ALTER TABLE vault_meta RENAME TO away; CREATE TABLE vault_meta AS SELECT * FROM away WHERE 0").map_err(|e| e.to_string())).unwrap();
    r.state.vault_lock();
    r.open(20, Some(a.id), None);
    assert_eq!(r.editor.peek(20).unwrap().text, "密");
    r.close(20);
    r.state.with_db(|c| c.execute_batch("DROP TABLE vault_meta; ALTER TABLE away RENAME TO vault_meta").map_err(|e| e.to_string())).unwrap();
    r.unlock();
    // what is kept of it later isn't behind that
    r.lock(a.id, true);
    r.open(23, Some(a.id), None);
    kept(&r, 23, "乙");
    r.unlock();
    r.open(24, Some(a.id), None);
    assert_eq!(r.editor.peek(24).unwrap().text, "密乙");
}

#[test]
fn what_was_kept_never_leads_to_another_file() {
    // (whether the text there has a file of that name too, whether the same bytes are there under another number)
    for (named, back) in [(false, false), (true, false), (false, true)] {
        let r = Rig::new(&format!("native-kept-files-{named}-{back}"));
        let a = r.locked("密");
        let dir = attachments::folder_of(&r.state.paths.root);
        r.open(1, Some(a.id), None);
        let file = r.state.with_db(|c| attachments::store(c, &dir, "图.png", b"picture")).unwrap();
        r.backend.with(1, (), |o| { o.files.insert(file.name.clone(), file.id); o.hold(&r.state); });
        kept(&r, 1, "![](图.png)");
        // a backup of before it is restored, another file gets its number
        r.state.with_db(|c| c.execute("DELETE FROM attachment_files WHERE id = ?1", [file.id]).map_err(|e| e.to_string())).unwrap();
        let other = r.state.with_db(|c| attachments::store(c, &dir, if named { "图.png" } else { "别的.png" }, b"another")).unwrap();
        assert_eq!(other.id, file.id);
        let same = if back { r.state.with_db(|c| attachments::store(c, &dir, "图.png", b"picture")).unwrap().id } else { 0 };
        r.unlock();
        let key = r.state.vault_key().unwrap();
        if named { r.state.with_db(|c| articles::update(c, a.id, Patch { attachments: Some(vec![other.id]), ..Default::default() }, Some(&key))).unwrap(); }
        r.open(2, Some(a.id), None);
        assert_eq!(r.editor.peek(2).unwrap().text, "密![](图.png)");
        let shown = r.editor.0.lock().unwrap().files.get("图.png").cloned().flatten();
        assert_eq!(shown.map(|p| std::fs::read(p).unwrap()), back.then(|| b"picture".to_vec()));
        r.editor.type_text("甲");
        assert_eq!(r.leave(2), Outcome::Ok);
        let saved = r.state.with_db(|c| articles::get(c, a.id, Some(&key))).unwrap();
        assert_eq!(saved.content, "密![](图.png)甲");
        assert_eq!(saved.attachments.iter().map(|f| f.id).collect::<Vec<_>>(), if back { vec![same] } else { vec![] });
        r.close(2);
        r.open(3, Some(a.id), None);
        assert!(back || r.editor.0.lock().unwrap().files.values().all(Option::is_none));
    }
}

#[test]
fn a_file_kept_and_lost_leaves_its_name_to_no_other_though_no_letter_changed() {
    let r = Rig::new("native-kept-lost");
    let a = r.locked("![](图.png)");
    let dir = attachments::folder_of(&r.state.paths.root);
    r.open(1, Some(a.id), None);
    assert_eq!(r.attach(1, What::Files(vec![r.file("from", "图.png", "picture")])).len(), 1);
    kept(&r, 1, "");
    assert_eq!(r.backend.gate().kept.len(), 1);
    // a backup is restored: the same words, but another picture of that name
    r.sql("DELETE FROM attachments; DELETE FROM attachment_files");
    let other = r.state.with_db(|c| attachments::store(c, &dir, "图.png", b"another")).unwrap();
    r.unlock();
    let key = r.state.vault_key().unwrap();
    r.state.with_db(|c| articles::update(c, a.id, Patch { attachments: Some(vec![other.id]), ..Default::default() }, Some(&key))).unwrap();
    r.open(2, Some(a.id), None);
    assert_eq!(r.leave(2), Outcome::Ok);
    assert!(r.state.with_db(|c| articles::get(c, a.id, Some(&key))).unwrap().attachments.is_empty(), "another picture took its place");
}

#[test]
fn what_was_kept_and_taken_back_letter_by_letter_is_no_conflict() {
    let r = Rig::new("native-kept-undone");
    let a = r.locked("密![](图.png)");
    let dir = attachments::folder_of(&r.state.paths.root);
    let file = r.state.with_db(|c| attachments::store(c, &dir, "图.png", b"picture")).unwrap();
    r.unlock();
    let key = r.state.vault_key().unwrap();
    let write = |p: Patch| r.state.with_db(|c| articles::update(c, a.id, p, Some(&key))).unwrap();
    write(Patch { attachments: Some(vec![file.id]), ..Default::default() });
    r.open(1, Some(a.id), None);
    kept(&r, 1, "甲");
    r.unlock();
    write(Patch { content: Some("那边![](图.png)".into()), ..Default::default() });
    r.open(2, Some(a.id), None);
    let snap = r.editor.peek(2).unwrap();
    assert!(r.editor.replace(2, snap.rev, "密![](图.png)"));
    assert_eq!(r.leave(2), Outcome::Ok);
    assert_eq!(r.state.with_db(|c| articles::get(c, a.id, Some(&key))).unwrap().content, "那边![](图.png)");
}

#[test]
fn a_file_for_a_link_that_was_there_is_the_articles_though_no_letter_changed() {
    let r = Rig::new("native-files-only");
    let a = r.create("![](a.png)\n");
    r.open(1, Some(a.id), None);
    let path = r.file("from", "a.png", "picture");
    assert_eq!(r.attach(1, What::Files(vec![path])), [Attached { name: "a.png".into(), image: true }]);
    // (written in place of the same words: the revision may be a new one or not)
    assert_eq!(r.leave(1), Outcome::Ok);
    let saved = r.read(a.id);
    assert_eq!((saved.content.as_str(), saved.attachments.len()), ("![](a.png)\n", 1));
    r.close(1);
    r.open(2, Some(a.id), None);
    assert!(r.editor.0.lock().unwrap().files["a.png"].is_some());
    // one step, and nothing more is written while nothing is new
    let written = r.events.0.lock().unwrap().len();
    assert_eq!((r.due(2), r.leave(2)), (Outcome::Ok, Outcome::Ok));
    assert_eq!(r.events.0.lock().unwrap().len(), written);
    assert!(undo::step_back(&r.state, false).unwrap().label.is_some());
    assert!(r.read(a.id).attachments.is_empty());

    // kept when it couldn't be, it is still the article's
    let b = r.locked("![](b.png)");
    r.open(3, Some(b.id), None);
    let path = r.file("from", "b.png", "another");
    r.attach(3, What::Files(vec![path]));
    kept(&r, 3, "");
    r.unlock();
    r.open(4, Some(b.id), None);
    assert_eq!(r.leave(4), Outcome::Ok);
    let key = r.state.vault_key().unwrap();
    assert_eq!(r.state.with_db(|c| articles::get(c, b.id, Some(&key))).unwrap().attachments.len(), 1);
}

#[test]
fn a_file_put_in_is_not_lost_to_a_text_from_elsewhere_unasked() {
    let r = Rig::new("native-files-only-conflict");
    let a = r.create("![](a.png)");
    r.open(1, Some(a.id), None);
    let path = r.file("from", "a.png", "picture");
    r.attach(1, What::Files(vec![path]));
    r.external(a.id, "![](a.png) 那边");
    r.refresh(1);
    assert_eq!(r.leave(1), Outcome::Conflict);
    assert_eq!(r.resolve(1, true), "ok");
    assert_eq!(r.read(a.id).attachments.len(), 1);
}

#[test]
fn trashed_elsewhere_it_is_saved_first_then_read_only_and_written_in_again_once_it_is_back() {
    let r = Rig::new("native-trashed-elsewhere");
    let a = r.create("A #标签");
    r.open(1, Some(a.id), None);
    r.editor.type_text("甲");
    r.state.with_undo("删除标签", |c| articles::delete_tag(c, "标签", true, None)).unwrap();
    // (the page leaves it and opens it again: NativeEditor.tsx `turned`)
    assert_eq!(r.leave(1), Outcome::Ok);
    assert_eq!(r.read(a.id).content, "A #标签甲");
    r.open(2, Some(a.id), None);
    assert!(!r.editor.type_text("乙"));
    assert_eq!(r.leave(2), Outcome::Ok);
    r.state.with_db(|c| articles::restore(c, a.id)).unwrap();
    r.open(3, Some(a.id), None);
    assert!(r.editor.type_text("丙"));
    assert_eq!(r.leave(3), Outcome::Ok);
    assert_eq!(r.read(a.id).content, "A #标签甲丙");
}

#[test]
fn a_code_blocks_language_is_kept_without_an_undo_step() {
    let r = Rig::new("native-code-lang");
    assert_eq!(code_lang(&r.state), "");
    let a = r.create("甲");
    r.state.with_undo("改标题", |c| articles::update(c, a.id, Patch { content: Some("乙".into()), ..Default::default() }, None)).unwrap();
    for lang in ["rust", "C++", ""] {
        keep_code_lang(&r.state, lang);
        assert_eq!(code_lang(&r.state), lang);
    }
    // (another value than text is none; what was done before can still be taken back)
    r.state.with_db(|c| settings::set(c, CODE_LANG, &3.into())).unwrap();
    assert_eq!(code_lang(&r.state), "");
    keep_code_lang(&r.state, "go");
    assert!(undo::step_back(&r.state, false).unwrap().label.is_some());
    assert_eq!((r.read(a.id).content.as_str(), code_lang(&r.state).as_str()), ("甲", "go"));
}
