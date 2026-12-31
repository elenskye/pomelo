//! One native document in the main window. All persistence operations serialize on a worker-only
//! gate. The C bridge is touched on the main thread, without any SQLite or history lock held.
//! Files put in are kept outside the gate (`Coordinator::attach`), so whatever finishes the text (leaving, another
//! article, quitting, taking what changed elsewhere) first waits for them to be in it (`quiet`), also outside the gate:
//! the user may write on. After `PATIENCE` they are given up and said so; what had been copied goes again.
pub(crate) mod places;
mod save;
pub(crate) mod quit;
pub(crate) mod render;
use places::Spot;
use save::{Attached, Come, Events, Files, Kept, Open, Opened, Outcome, What, Who};
use crate::{settings, AppState, modules::{articles::Article, attachments::{self, Coming}, vault}};
use std::{collections::VecDeque, ffi::{c_char, c_void, CStr}, sync::{Mutex, OnceLock, atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering}}, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager};
use serde::Serialize;

extern "C" {
    fn pomelo_editor_attach(web: *mut c_void, due: extern "C" fn(u64), moved: extern "C" fn(u64), opened: extern "C" fn(u64, *const u8, usize), attach: extern "C" fn(u64, u64, bool, *const u8, usize), active: extern "C" fn()) -> *mut c_void;
    fn pomelo_editor_lang(e: *mut c_void, lang: *const u8, n: usize);
    fn pomelo_editor_frame(e: *mut c_void, open: u64, x: f64, y: f64, w: f64, h: f64);
    fn pomelo_editor_load(e: *mut c_void, open: u64, old: u64, text: *const u8, n: usize, read_only: bool, caret: isize, spot: *const u8, spot_n: usize, same: bool, files: *const u8, files_n: usize, article: i64) -> bool;
    fn pomelo_editor_adopt(e: *mut c_void, open: u64, old: u64) -> bool;
    fn pomelo_editor_snap(e: *mut c_void, open: u64, freeze: i32, rev: *mut u64, n: *mut usize, out: *mut *mut c_void) -> i32;
    fn pomelo_editor_thaw(e: *mut c_void, open: u64);
    fn pomelo_editor_replace(e: *mut c_void, open: u64, rev: u64, text: *const u8, n: usize) -> bool;
    fn pomelo_editor_forget(e: *mut c_void, open: u64);
    fn pomelo_editor_wipe(e: *mut c_void);
    fn pomelo_editor_park(e: *mut c_void, open: u64);
    fn pomelo_editor_spot(e: *mut c_void, open: u64, rev: *mut u64) -> *mut c_char;
    fn pomelo_editor_files(e: *mut c_void, open: u64, files: *const u8, n: usize);
    fn pomelo_editor_attached(e: *mut c_void, ask: u64, files: *const u8, n: usize);
    fn pomelo_editor_waiting(e: *mut c_void, open: u64) -> i32;
    fn pomelo_editor_wants(e: *mut c_void, ask: u64) -> bool;
    fn pomelo_editor_give_up(e: *mut c_void, open: u64);
    fn pomelo_editor_forget_notes(e: *mut c_void);
    fn pomelo_editor_free(s: *mut c_void);
    fn pomelo_editor_focus(e: *mut c_void, open: u64, on: bool) -> bool;
    fn pomelo_editor_cover(e: *mut c_void, open: u64, on: bool) -> *mut c_char;
    fn pomelo_editor_hide(e: *mut c_void, open: u64);
    fn pomelo_editor_wear(e: *mut c_void, look: *const u8, n: usize);
    fn pomelo_editor_do(e: *mut c_void, open: u64, what: *const u8, n: usize) -> *mut c_char;
    fn pomelo_main_post(context: *mut c_void, callback: extern "C" fn(*mut c_void));
}

static APP: OnceLock<AppHandle> = OnceLock::new();
static EDITOR: AtomicUsize = AtomicUsize::new(0);
static SESSION: Coordinator = Coordinator::new();
const PATIENCE: Duration = Duration::from_secs(10);
/// `Editor::waiting`: some are still being kept.
const STORING: i32 = 1;

pub(super) struct Snap { rev: u64, text: String }
pub(super) enum Frozen { Snap(Snap), Composing, Gone }
/// Where an article opens. Only a new one takes the keyboard.
pub(super) enum Start { New(usize), Top, Left { spot: Spot, same: bool } }
/// An article for the editor to show (`id`: 0, a new one); `files`: its attachments, by the name its text has.
pub(super) struct Page { id: i64, text: String, read_only: bool, start: Start, files: Files }
pub(super) trait Editor {
    fn peek(&self, open: u64) -> Option<Snap>;
    fn freeze(&self, open: u64) -> Frozen;
    fn abandon(&self, open: u64);
    fn thaw(&self, open: u64);
    fn load(&self, open: u64, old: u64, page: Page) -> bool;
    fn adopt(&self, open: u64, old: u64) -> bool;
    fn replace(&self, open: u64, rev: u64, text: &str) -> bool;
    /// Where it is, and in which revision. Changes nothing (what is being composed stays so).
    fn spot(&self, open: u64) -> Option<(u64, Spot)>;
    fn files(&self, open: u64, files: &Files);
    /// Files on their way into the text: `STORING`, and 2 for those only to be written into it (those are never given up).
    fn waiting(&self, open: u64) -> i32;
    /// The answer is still waited for, by the article that is open.
    fn wants(&self, ask: u64) -> bool;
    fn attached(&self, ask: u64, files: &[Attached]);
    fn give_up(&self, open: u64);
    fn forget(&self, open: u64);
    /// Nothing stays of what is no longer open (an encrypted article).
    fn wipe(&self);
    fn hide(&self, open: u64);
}

pub(super) fn post(f: impl FnOnce() + Send + 'static) {
    extern "C" fn run(p: *mut c_void) {
        let f = unsafe { Box::from_raw(p.cast::<Box<dyn FnOnce() + Send>>()) };
        f();
    }
    let f: Box<dyn FnOnce() + Send> = Box::new(f);
    unsafe { pomelo_main_post(Box::into_raw(Box::new(f)).cast(), run) };
}

pub(super) fn on_main<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    post(move || { let _ = tx.send(f()); });
    rx.recv().expect("main thread went away")
}

fn json(v: &impl Serialize) -> String { serde_json::to_string(v).unwrap_or_default() }
/// A string of Swift's (malloc'd), or none.
unsafe fn taken(s: *mut c_char) -> Option<String> {
    if s.is_null() { return None; }
    let out = CStr::from_ptr(s).to_string_lossy().into_owned();
    pomelo_editor_free(s.cast());
    Some(out)
}
unsafe fn bytes(p: *const u8, n: usize) -> Vec<u8> { if n == 0 { vec![] } else { std::slice::from_raw_parts(p, n).to_vec() } }

fn with<T>(none: T, f: impl FnOnce(*mut c_void) -> T) -> T {
    let p = EDITOR.load(Ordering::Acquire) as *mut c_void;
    if p.is_null() { none } else { f(p) }
}

struct Native;
fn snapshot(open: u64, freeze: i32) -> Frozen {
    on_main(move || with(Frozen::Gone, |p| unsafe {
        let (mut rev, mut n, mut out) = (0, 0, std::ptr::null_mut());
        match pomelo_editor_snap(p, open, freeze, &mut rev, &mut n, &mut out) {
            1 => {
                let text = String::from_utf8_lossy(std::slice::from_raw_parts(out.cast::<u8>(), n)).into_owned();
                pomelo_editor_free(out);
                Frozen::Snap(Snap { rev, text })
            }
            2 => Frozen::Composing,
            _ => Frozen::Gone,
        }
    }))
}
impl Editor for Native {
    fn peek(&self, open: u64) -> Option<Snap> { match snapshot(open, 0) { Frozen::Snap(s) => Some(s), _ => None } }
    fn freeze(&self, open: u64) -> Frozen { snapshot(open, 1) }
    fn abandon(&self, open: u64) { snapshot(open, 2); }
    fn thaw(&self, open: u64) { on_main(move || with((), |e| unsafe { pomelo_editor_thaw(e, open) })) }
    fn load(&self, open: u64, old: u64, page: Page) -> bool {
        let (caret, spot, same) = match &page.start {
            Start::New(caret) => (*caret as isize, String::new(), false),
            Start::Top => (-1, String::new(), false),
            Start::Left { spot, same } => (-1, json(spot), *same),
        };
        let files = json(&page.files);
        on_main(move || with(false, |e| unsafe {
            pomelo_editor_load(e, open, old, page.text.as_ptr(), page.text.len(), page.read_only, caret, spot.as_ptr(), spot.len(), same, files.as_ptr(), files.len(), page.id)
        }))
    }
    fn spot(&self, open: u64) -> Option<(u64, Spot)> {
        on_main(move || with(None, |e| unsafe {
            let mut rev = 0;
            let spot = taken(pomelo_editor_spot(e, open, &mut rev))?;
            Some((rev, serde_json::from_str(&spot).ok()?))
        }))
    }
    fn files(&self, open: u64, files: &Files) {
        let files = json(files);
        on_main(move || with((), |e| unsafe { pomelo_editor_files(e, open, files.as_ptr(), files.len()) }))
    }
    fn waiting(&self, open: u64) -> i32 { on_main(move || with(0, |e| unsafe { pomelo_editor_waiting(e, open) })) }
    fn wants(&self, ask: u64) -> bool { on_main(move || with(false, |e| unsafe { pomelo_editor_wants(e, ask) })) }
    fn attached(&self, ask: u64, files: &[Attached]) {
        let files = json(&files);
        on_main(move || with((), |e| unsafe { pomelo_editor_attached(e, ask, files.as_ptr(), files.len()) }))
    }
    fn give_up(&self, open: u64) { on_main(move || with((), |e| unsafe { pomelo_editor_give_up(e, open) })) }
    fn adopt(&self, open: u64, old: u64) -> bool { on_main(move || with(false, |e| unsafe { pomelo_editor_adopt(e, open, old) })) }
    fn replace(&self, open: u64, rev: u64, text: &str) -> bool {
        let text = text.to_string();
        on_main(move || with(false, |e| unsafe { pomelo_editor_replace(e, open, rev, text.as_ptr(), text.len()) }))
    }
    fn forget(&self, open: u64) { on_main(move || with((), |e| unsafe { pomelo_editor_forget(e, open) })) }
    fn wipe(&self) { on_main(|| with((), |e| unsafe { pomelo_editor_wipe(e) })) }
    fn hide(&self, open: u64) { on_main(move || with((), |e| unsafe { pomelo_editor_park(e, open) })) }
}

impl Events for AppHandle {
    fn saved(&self, open: u64, article: &Article) {
        #[derive(Clone, Serialize)] struct Saved<'a> { open: u64, article: &'a Article }
        let _ = self.emit_to("main", "native-saved", Saved { open, article });
    }
    fn failed(&self, open: u64, message: &str) { let _ = self.emit_to("main", "native-failed", serde_json::json!({"open":open,"message":message})); }
    fn conflict(&self, open: u64) { let _ = self.emit_to("main", "native-conflict", serde_json::json!({"open":open})); }
    fn gone(&self, open: u64) { let _ = self.emit_to("main", "native-gone", serde_json::json!({"open":open})); }
    fn shut(&self, open: u64) { let _ = self.emit_to("main", "native-shut", serde_json::json!({"open":open})); }
    fn refused(&self, open: u64, message: &str) { let _ = self.emit_to("main", "native-refused", serde_json::json!({"open":open,"message":message})); }
}

struct Session {
    document: Option<Open>,
    recent: VecDeque<(u64, Option<Who>)>,
    kept: Vec<Kept>,
}
impl Session {
    /// The document is saved or kept: the editor has it no longer.
    fn done(&mut self, state: &AppState, editor: &impl Editor) {
        let Some(old) = self.document.take() else { return };
        editor.forget(old.no);
        if old.encrypted() { editor.wipe(); }
        self.recent.push_back((old.no, old.who));
        if self.recent.len() > 8 { self.recent.pop_front(); }
        state.hold_files(vec![]);
        self.keep(state);
    }
    fn keep(&self, state: &AppState) { state.keep_files(self.kept.iter().flat_map(Kept::files).collect()); }
}
struct Coordinator {
    gate: Mutex<Session>,
    asked: AtomicU64,
    closed: AtomicU64,
    patience: Duration,
}
impl Coordinator {
    /// (a panic while it was held must not keep the app from saving or quitting)
    fn gate(&self) -> std::sync::MutexGuard<'_, Session> { self.gate.lock().unwrap_or_else(|e| e.into_inner()) }
    const fn new() -> Self { Self { gate: Mutex::new(Session { document: None, recent: VecDeque::new(), kept: vec![] }), asked: AtomicU64::new(0), closed: AtomicU64::new(0), patience: PATIENCE } }
    /// Files put in are in the text now. False: they took too long, and won't be.
    fn quiet(&self, editor: &impl Editor, events: &impl Events, no: u64) -> bool {
        let until = Instant::now() + self.patience;
        while editor.waiting(no) & STORING != 0 {
            if Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            // (they are put in under the gate: now they are, or never will be)
            let _gate = self.gate();
            if editor.waiting(no) & STORING == 0 { break; }
            editor.give_up(no);
            events.refused(no, "附件没存好，没有放进来");
            return false;
        }
        true
    }
    fn now(&self) -> Option<u64> { self.gate().document.as_ref().map(|o| o.no) }
    fn open(&self, state: &AppState, editor: &impl Editor, events: &impl Events, no: u64, id: Option<i64>, seed: Option<String>, adopt: Option<u64>, caret: Option<usize>) -> Result<Opened, String> {
        if let Some(old) = self.now().filter(|old| *old != no && adopt != Some(*old)) { self.quiet(editor, events, old); }
        let mut guard = self.gate();
        let stale = || no < self.asked.load(Ordering::Acquire) || no <= self.closed.load(Ordering::Acquire);
        if stale() || quit::allowed() { return Ok(Opened::Gone); }
        if let Some(old) = guard.document.as_mut() {
            if old.no == no || adopt == Some(old.no) {
                if old.no != no {
                    if !editor.adopt(no, old.no) { return Ok(old.stuck()); }
                    old.no = no;
                    old.stay(editor);
                }
                let article = match old.article(state) {
                    Ok(article) => article,
                    Err(message) => { events.failed(no, &message); None }
                };
                old.report_conflict(events);
                return Ok(Opened::Open { article });
            }
            if old.leave(state, editor, events, false) != Outcome::Ok { return Ok(old.stuck()); }
        }
        if stale() {
            if let Some(old) = guard.document.as_mut() { old.stay(editor); }
            return Ok(Opened::Gone);
        }
        let mut key = None;
        let found = if let Some(adopt) = adopt {
            match guard.recent.iter().find(|(no, _)| *no == adopt) {
                Some((_, Some(who))) => match state.with_db(|c| save::current(state, c, who, &mut key)) {
                    Ok(None) => {
                        if let Some(old) = guard.document.as_mut() { old.stay(editor); }
                        return Ok(Opened::Gone);
                    }
                    result => result,
                },
                Some((_, None)) => Ok(None),
                None => {
                    if let Some(old) = guard.document.as_mut() { old.stay(editor); }
                    return Ok(Opened::Gone);
                }
            }
        } else {
            id.map(|id| state.with_db(|c| save::read(state, c, id, &mut key))).transpose()
        };
        let article = match found {
            Ok(article) => article,
            Err(e) => {
                if let Some(old) = guard.document.as_mut() { old.stay(editor); }
                return Err(e);
            }
        };
        let seed = seed.unwrap_or_default();
        let mut next = Open::new(no, article.as_ref(), key, seed.clone());
        // (the last: one before it that is still there couldn't be read)
        let kept = article.as_ref().and_then(|a| guard.kept.iter().rposition(|k| k.of(a)));
        // what was kept is as if it had just been written. The article may be encrypted no longer: it is all the same.
        let more = match kept.map(|i| (i, next.key().map_or_else(|| state.vault_key(), Ok))) {
            Some((i, Ok(key))) => next.resume(state, &guard.kept[i], &key).ok(),
            // (a backup of before there was a password: nothing opens it)
            Some((_, Err(_))) if state.with_db(|c| Ok(vault::status(c, &mut *state.vault()?)?.state == "new")).unwrap_or(false) => None,
            Some((_, Err(e))) => {
                if let Some(old) = guard.document.as_mut() { old.stay(editor); }
                return Err(e);
            }
            None => None,
        };
        let text = more.as_deref().unwrap_or_else(|| article.as_ref().map_or(seed.as_str(), |a| a.content.as_str()));
        let page = Page {
            id: article.as_ref().map_or(0, |a| a.id),
            text: text.into(),
            read_only: article.as_ref().is_some_and(|a| a.trashed_at.is_some()),
            start: match &article {
                Some(a) => state.places.read(a.id, &a.created_at).map_or(Start::Top, |spot| Start::Left { same: spot.updated_at == a.updated_at, spot }),
                None => caret.map_or(Start::Top, Start::New),
            },
            files: next.knows(state),
        };
        let old = guard.document.as_ref().map_or(0, |o| o.no);
        let wiped = guard.document.as_ref().is_some_and(|o| o.encrypted());
        if stale() || !editor.load(no, old, page) {
            if let Some(old) = guard.document.as_mut() { old.stay(editor); }
            return Ok(Opened::Gone);
        }
        if wiped { editor.wipe(); }
        if more.is_none() { next.shown(editor.peek(no).filter(|s| s.text == text).map_or(0, |s| s.rev)); }
        next.hold(state);
        guard.document = Some(next);
        match kept {
            Some(i) if more.is_some() => { guard.kept.remove(i); guard.keep(state); }
            Some(_) => events.refused(no, "没存上的字打不开了"),
            None => {}
        }
        Ok(Opened::Open { article })
    }

    fn close(&self, state: &AppState, editor: &impl Editor, events: &impl Events, no: u64) {
        self.quiet(editor, events, no);
        let mut guard = self.gate();
        if let Some(old) = guard.document.as_mut().filter(|o| o.no == no) {
            if old.leave(state, editor, events, false) == Outcome::Ok {
                guard.done(state, editor);
            } else { editor.hide(no); }
        }
    }
    /// Something of it is kept, and only the native editor can go on with that.
    fn kept(&self, id: i64, created_at: &str) -> bool { self.gate().kept.iter().any(|k| k.is(id, created_at)) }
    fn encrypted(&self) -> Option<u64> { self.gate().document.as_ref().filter(|o| o.encrypted()).map(|o| o.no) }
    /// 芝麻开门 shuts: an encrypted article is out of the editor when this is back.
    fn shut(&self, state: &AppState, editor: &impl Editor, events: &impl Events) {
        let (mut guard, no) = loop {
            let Some(no) = self.encrypted() else { return };
            self.quiet(editor, events, no);
            let guard = self.gate();
            // (another number: taken over by the page meanwhile, or another article, with files of its own to wait for)
            match &guard.document { Some(o) if o.no == no && o.encrypted() => break (guard, no), _ => {} }
        };
        let Some(old) = guard.document.as_mut() else { return };
        if let Some(kept) = old.shut(state, editor, events) { guard.kept.push(kept); }
        guard.done(state, editor);
        events.shut(no);
    }
    fn with<T>(&self, no: u64, default: T, f: impl FnOnce(&mut Open) -> T) -> T {
        self.gate().document.as_mut().filter(|o| o.no == no && no > self.closed.load(Ordering::Acquire)).map_or(default, f)
    }
    fn leave(&self, state: &AppState, editor: &impl Editor, events: &impl Events, no: u64, thaw: bool) -> Outcome {
        self.quiet(editor, events, no);
        self.with(no, Outcome::Ok, |o| o.leave(state, editor, events, thaw))
    }
    fn refresh(&self, state: &AppState, editor: &impl Editor, events: &impl Events, no: u64) -> Result<(), String> {
        self.quiet(editor, events, no);
        self.with(no, Ok(()), |o| o.refresh(state, editor, events))
    }
    fn resolve(&self, state: &AppState, editor: &impl Editor, events: &impl Events, no: u64, mine: bool) -> &'static str {
        self.quiet(editor, events, no);
        self.with(no, "ok", |o| o.resolve(state, editor, events, mine))
    }

    /// Keeps what was put in and has it written. Whose it is `ask` says, not the number: the article may have been taken over
    /// by another open, or be on its way out (`quiet` waits for this).
    fn attach(&self, state: &AppState, editor: &impl Editor, events: &impl Events, ask: u64, what: What) {
        fn mine<T>(c: &Coordinator, editor: &impl Editor, ask: u64, f: impl FnOnce(&mut Open) -> T) -> Option<T> {
            let mut gate = c.gate();
            editor.wants(ask).then(|| gate.document.as_mut().map(f)).flatten()
        }
        let dir = attachments::folder_of(&state.paths.root);
        let (all, picture): (Vec<(String, Box<dyn FnOnce() -> Result<Coming, String>>)>, bool) = match what {
            What::Files(paths) => (paths.into_iter().map(|p| (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), Box::new(move || Coming::read(&p)) as Box<_>)).collect(), false),
            What::Picture(png) => (vec![("截图".into(), Box::new(move || Coming::new("截图.png", png)))], true),
        };
        let (mut come, mut refused) = (vec![], vec![]);
        for (name, read) in all {
            let got = read().and_then(|file| {
                let mut come = Come::new(file, &name, picture);
                let Some(had) = mine(self, editor, ask, |o| o.look(state, &mut come)) else { return Ok(None) };
                come.settle(&dir, &had?)?;
                Ok(Some(come))
            });
            match got {
                Ok(Some(one)) => come.push(one),
                Ok(None) => return,
                Err(e) => refused.push(save::told(&name, e)),
            }
        }
        mine(self, editor, ask, |o| {
            let (files, more) = o.put(state, come);
            o.give(state, editor);
            editor.attached(ask, &files);
            refused.extend(more);
            if !refused.is_empty() { events.refused(o.no, &refused.join("\n")); }
        });
    }
}

/// The language last written on a block of code (CodeLang.swift), for the next one: a setting, no undo step. Kept here, not by the
/// page: the last word comes when its article has left the page already.
const CODE_LANG: &str = "articles.codeLang";
fn code_lang(state: &AppState) -> String { state.with_db(|c| settings::get(c, CODE_LANG)).ok().flatten().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default() }
fn keep_code_lang(state: &AppState, lang: &str) { if let Err(e) = state.with_db(|c| settings::set(c, CODE_LANG, &lang.into())) { eprintln!("{CODE_LANG}: {e}"); } }

/// It is in the window.
fn enabled() -> bool { EDITOR.load(Ordering::Acquire) != 0 }
pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
    quit::install();
    if let Some(w) = app.get_webview_window("main") {
        let lang = json(&code_lang(&app.state()));
        let _ = w.with_webview(move |v| {
            let e = unsafe { pomelo_editor_attach(v.inner().cast(), due, moved, opened, attach, active) };
            EDITOR.store(e as usize, Ordering::Release);
            with((), |e| unsafe { pomelo_editor_lang(e, lang.as_ptr(), lang.len()) });
        });
    }
    render::init();
}
extern "C" fn due(no: u64) {
    if let Some(app) = APP.get() {
        std::thread::spawn(move || {
            SESSION.with(no, (), |o| if !o.conflicted() { o.due(&app.state(), &Native, app); });
            watch(app.clone());
        });
    }
}
/// It has stood still a moment since it was scrolled.
extern "C" fn moved(no: u64) {
    if let Some(app) = APP.get() {
        std::thread::spawn(move || SESSION.with(no, (), |o| o.place(&app.state(), &Native)));
    }
}
/// Something in the text was clicked: `{"kind","to"}`, what the page does with it is NativeEditor.tsx's (a code block's language is ours). A file by its id:
/// one just added is known only here.
extern "C" fn opened(no: u64, target: *const u8, n: usize) {
    let (Some(app), Ok(mut target)) = (APP.get(), serde_json::from_slice::<serde_json::Value>(&unsafe { bytes(target, n) })) else { return };
    std::thread::spawn(move || {
        if target["kind"] == "lang" { return keep_code_lang(&app.state(), target["to"].as_str().unwrap_or_default()); }
        target["open"] = no.into();
        if target["kind"] == "file" {
            let Some(id) = SESSION.with(no, None, |o| o.file(target["to"].as_str()?)) else { return };
            target["id"] = id.into();
        }
        let _ = app.emit_to("main", "native-opened", target);
    });
}
/// Files (their paths, JSON) or a picture (PNG) were put in; the answer is what to write for them, nothing if nothing.
extern "C" fn attach(_no: u64, ask: u64, picture: bool, data: *const u8, n: usize) {
    let data = unsafe { bytes(data, n) };
    std::thread::spawn(move || {
        let what = if picture { What::Picture(data) } else { What::Files(serde_json::from_slice(&data).unwrap_or_default()) };
        if let Some(app) = APP.get() { SESSION.attach(&app.state(), &Native, app, ask, what); }
    });
}
/// 芝麻开门 was shut by hand.
pub async fn shut(app: &AppHandle) {
    let app = app.clone();
    let _ = worker(move || SESSION.shut(&app.state(), &Native, &app)).await;
}
/// It shuts by itself too, and nobody is told: looked after as long as an encrypted article is open.
fn watch(app: AppHandle) {
    static WATCHED: AtomicBool = AtomicBool::new(false);
    if SESSION.encrypted().is_none() || WATCHED.swap(true, Ordering::AcqRel) { return; }
    std::thread::spawn(move || {
        while SESSION.encrypted().is_some() {
            if app.state::<AppState>().vault_open() { std::thread::sleep(Duration::from_millis(500)); }
            else { SESSION.shut(&app.state(), &Native, &app); }
        }
        WATCHED.store(false, Ordering::Release);
        // (one opened just now)
        if SESSION.encrypted().is_some() { watch(app); }
    });
}
/// Written, clicked, scrolled in the editor: 芝麻开门 counts it as the page's own.
extern "C" fn active() {
    if let Some(app) = APP.get() {
        std::thread::spawn(move || {
            let state = app.state::<AppState>();
            if state.vault_open() { let _ = state.vault_key(); }
            let _ = app.emit_to("main", "native-active", ());
        });
    }
}
pub fn flush_hidden(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if flush_current(&app, true) != Outcome::Ok { crate::tray::show_main(&app); }
    });
}
fn flush_current(app: &AppHandle, thaw: bool) -> Outcome {
    if let Some(no) = SESSION.now() { SESSION.quiet(&Native, app, no); }
    SESSION.gate().document.as_mut().map_or(Outcome::Ok, |o| o.leave(&app.state(), &Native, app, thaw))
}

async fn worker<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn native_open(app: AppHandle, open: u64, id: Option<i64>, seed: Option<String>, adopt: Option<u64>, caret: Option<usize>) -> Result<Opened, String> {
    // (`Gone` would have the page choose again, for ever)
    if !enabled() { return Err("写字框没打开".into()); }
    SESSION.asked.fetch_max(open, Ordering::AcqRel);
    worker(move || {
        let out = SESSION.open(&app.state(), &Native, &app, open, id, seed, adopt, caret);
        watch(app);
        out
    }).await?
}
/// (whichever editor is asked for: ArticlesPage.tsx `Writer`)
#[tauri::command]
pub async fn native_kept(id: i64, created_at: String) -> Result<bool, String> { worker(move || SESSION.kept(id, &created_at)).await }
#[tauri::command]
pub async fn native_leave(app: AppHandle, open: u64) -> Result<Outcome, String> {
    worker(move || SESSION.leave(&app.state(), &Native, &app, open, false)).await
}
#[tauri::command]
pub async fn native_flush(app: AppHandle, open: u64) -> Result<Outcome, String> {
    worker(move || SESSION.leave(&app.state(), &Native, &app, open, true)).await
}
#[tauri::command]
pub async fn native_close(app: AppHandle, open: u64) -> Result<(), String> {
    SESSION.closed.fetch_max(open, Ordering::AcqRel);
    worker(move || SESSION.close(&app.state(), &Native, &app, open)).await
}
#[tauri::command]
pub async fn native_stay(open: u64) -> Result<(), String> {
    worker(move || SESSION.with(open, (), |o| o.stay(&Native))).await
}
#[tauri::command]
pub async fn native_drop(open: u64) -> Result<(), String> {
    worker(move || SESSION.with(open, Ok(()), |o| o.drop(&Native))).await?
}
#[tauri::command]
pub async fn native_refresh(app: AppHandle, open: u64) -> Result<(), String> {
    worker(move || {
        let out = SESSION.refresh(&app.state(), &Native, &app, open);
        // (encrypted while it was open)
        watch(app);
        out
    }).await?
}
#[tauri::command]
pub async fn native_resolve(app: AppHandle, open: u64, mine: bool) -> Result<&'static str, String> {
    worker(move || SESSION.resolve(&app.state(), &Native, &app, open, mine)).await
}
#[tauri::command]
pub fn native_frame(open: u64, x: f64, y: f64, w: f64, h: f64) { with((), |e| unsafe { pomelo_editor_frame(e, open, x, y, w, h) }) }
#[tauri::command]
pub fn native_cover(open: u64, on: bool) -> Option<String> {
    with(None, |e| unsafe { taken(pomelo_editor_cover(e, open, on)) })
}
/// The picture is up.
#[tauri::command]
pub fn native_hide(open: u64) { with((), |e| unsafe { pomelo_editor_hide(e, open) }) }
#[tauri::command]
pub fn native_focus(open: u64, on: bool) -> bool { with(false, |e| unsafe { pomelo_editor_focus(e, open, on) }) }
/// What the page asks of the open article (Does.swift; nativeDo.ts).
#[tauri::command]
pub fn native_do(open: u64, what: serde_json::Value) -> Option<serde_json::Value> {
    let what = json(&what);
    with(None, |e| unsafe { taken(pomelo_editor_do(e, open, what.as_ptr(), what.len())) }).and_then(|s| serde_json::from_str(&s).ok())
}
/// (Wear.swift `Worn`)
#[tauri::command]
pub fn native_wear(look: serde_json::Value) {
    let look = json(&look);
    with((), |e| unsafe { pomelo_editor_wear(e, look.as_ptr(), look.len()) })
}
/// The notes set into articles read otherwise now.
#[tauri::command]
pub fn native_forget_notes() { with((), |e| unsafe { pomelo_editor_forget_notes(e) }) }

#[cfg(test)]
mod tests;
