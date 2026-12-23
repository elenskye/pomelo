//! One native document in the main window. All persistence operations serialize on a worker-only
//! gate. The C bridge is touched on the main thread, without any SQLite or history lock held.
#[allow(dead_code)] mod places;
mod save;
pub(crate) mod quit;
pub(crate) mod render;
use save::{Events, Open, Opened, Outcome, Who};
use crate::{AppState, modules::articles::{self, Article}};
use std::{collections::VecDeque, ffi::{c_char, c_void, CStr}, sync::{Mutex, OnceLock, atomic::{AtomicU64, AtomicUsize, Ordering}}};
use tauri::{AppHandle, Emitter, Manager};
use serde::Serialize;

extern "C" {
    fn pomelo_editor_attach(web: *mut c_void, due: extern "C" fn(u64)) -> *mut c_void;
    fn pomelo_editor_frame(e: *mut c_void, open: u64, x: f64, y: f64, w: f64, h: f64);
    fn pomelo_editor_load(e: *mut c_void, open: u64, old: u64, text: *const u8, n: usize, read_only: bool, caret: usize) -> bool;
    fn pomelo_editor_adopt(e: *mut c_void, open: u64, old: u64) -> bool;
    fn pomelo_editor_snap(e: *mut c_void, open: u64, freeze: i32, rev: *mut u64, n: *mut usize, out: *mut *mut c_void) -> i32;
    fn pomelo_editor_thaw(e: *mut c_void, open: u64);
    fn pomelo_editor_replace(e: *mut c_void, open: u64, rev: u64, text: *const u8, n: usize) -> bool;
    fn pomelo_editor_forget(e: *mut c_void, open: u64);
    fn pomelo_editor_park(e: *mut c_void, open: u64);
    fn pomelo_editor_free(s: *mut c_void);
    fn pomelo_editor_focus(e: *mut c_void, open: u64, on: bool) -> bool;
    fn pomelo_editor_cover(e: *mut c_void, open: u64, on: bool) -> *mut c_char;
    fn pomelo_editor_theme(e: *mut c_void, dark: bool);
    fn pomelo_main_post(context: *mut c_void, callback: extern "C" fn(*mut c_void));
}

static APP: OnceLock<AppHandle> = OnceLock::new();
static EDITOR: AtomicUsize = AtomicUsize::new(0);
static SESSION: Coordinator = Coordinator::new();

pub(super) struct Snap { rev: u64, text: String }
pub(super) enum Frozen { Snap(Snap), Composing, Gone }
pub(super) trait Editor {
    fn peek(&self, open: u64) -> Option<Snap>;
    fn freeze(&self, open: u64) -> Frozen;
    fn abandon(&self, open: u64);
    fn thaw(&self, open: u64);
    fn load(&self, open: u64, old: u64, text: &str, read_only: bool, caret: usize) -> bool;
    fn adopt(&self, open: u64, old: u64) -> bool;
    fn replace(&self, open: u64, rev: u64, text: &str) -> bool;
    fn forget(&self, open: u64);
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
    fn load(&self, open: u64, old: u64, text: &str, read_only: bool, caret: usize) -> bool {
        let text = text.to_string();
        on_main(move || with(false, |e| unsafe { pomelo_editor_load(e, open, old, text.as_ptr(), text.len(), read_only, caret) }))
    }
    fn adopt(&self, open: u64, old: u64) -> bool { on_main(move || with(false, |e| unsafe { pomelo_editor_adopt(e, open, old) })) }
    fn replace(&self, open: u64, rev: u64, text: &str) -> bool {
        let text = text.to_string();
        on_main(move || with(false, |e| unsafe { pomelo_editor_replace(e, open, rev, text.as_ptr(), text.len()) }))
    }
    fn forget(&self, open: u64) { on_main(move || with((), |e| unsafe { pomelo_editor_forget(e, open) })) }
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
}

struct Session {
    document: Option<Open>,
    recent: VecDeque<(u64, Option<Who>)>,
}
struct Coordinator {
    gate: Mutex<Session>,
    asked: AtomicU64,
    closed: AtomicU64,
}
impl Coordinator {
    /// (a panic while it was held must not keep the app from saving or quitting)
    fn gate(&self) -> std::sync::MutexGuard<'_, Session> { self.gate.lock().unwrap_or_else(|e| e.into_inner()) }
    const fn new() -> Self { Self { gate: Mutex::new(Session { document: None, recent: VecDeque::new() }), asked: AtomicU64::new(0), closed: AtomicU64::new(0) } }
    fn open(&self, state: &AppState, editor: &impl Editor, events: &impl Events, no: u64, id: Option<i64>, seed: Option<String>, adopt: Option<u64>, caret: usize) -> Result<Opened, String> {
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
        let found = if let Some(adopt) = adopt {
            match guard.recent.iter().find(|(no, _)| *no == adopt) {
                Some((_, Some(who))) => match state.with_db(|c| save::current(c, who)) {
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
            id.map(|id| state.with_db(|c| articles::get(c, id, None))).transpose()
        };
        let article = match found {
            Ok(article) if article.as_ref().is_none_or(|a| !a.locked) => article,
            Ok(_) => {
                if let Some(old) = guard.document.as_mut() { old.stay(editor); }
                return Err("笔记已加密".into());
            }
            Err(e) => {
                if let Some(old) = guard.document.as_mut() { old.stay(editor); }
                return Err(e);
            }
        };
        let seed = seed.unwrap_or_default();
        let text = article.as_ref().map_or(seed.as_str(), |a| a.content.as_str());
        let old = guard.document.as_ref().map_or(0, |o| o.no);
        if stale() || !editor.load(no, old, text, article.as_ref().is_some_and(|a| a.trashed_at.is_some()), caret) {
            if let Some(old) = guard.document.as_mut() { old.stay(editor); }
            return Ok(Opened::Gone);
        }
        let rev = editor.peek(no).filter(|s| s.text == text).map_or(0, |s| s.rev);
        guard.document = Some(Open::new(no, article.as_ref(), seed, rev));
        Ok(Opened::Open { article })
    }

    fn close(&self, state: &AppState, editor: &impl Editor, events: &impl Events, no: u64) {
        let mut guard = self.gate();
        if let Some(old) = guard.document.as_mut().filter(|o| o.no == no) {
            if old.leave(state, editor, events, false) == Outcome::Ok {
                editor.forget(no);
                let who = old.who.clone();
                guard.recent.push_back((no, who));
                if guard.recent.len() > 8 { guard.recent.pop_front(); }
                guard.document = None;
            } else { editor.hide(no); }
        }
    }
    fn with<T>(&self, no: u64, default: T, f: impl FnOnce(&mut Open) -> T) -> T {
        self.gate().document.as_mut().filter(|o| o.no == no && no > self.closed.load(Ordering::Acquire)).map_or(default, f)
    }
}

pub fn enabled() -> bool {
    std::env::var("POMELO_NATIVE").as_deref() == Ok("1") && std::env::var_os(crate::paths::DATA_DIR_ENV).is_some() && EDITOR.load(Ordering::Acquire) != 0
}
pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
    quit::install();
    if std::env::var("POMELO_NATIVE").as_deref() != Ok("1") || std::env::var_os(crate::paths::DATA_DIR_ENV).is_none() { return; }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.with_webview(|v| {
            let e = unsafe { pomelo_editor_attach(v.inner().cast(), due) };
            EDITOR.store(e as usize, Ordering::Release);
        });
    }
    render::init();
}
extern "C" fn due(no: u64) {
    if let Some(app) = APP.get() {
        std::thread::spawn(move || {
            SESSION.with(no, (), |o| { if o.conflicted() { return; } if let Some(s) = Native.peek(no) { o.save(&app.state(), app, s); } });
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
    SESSION.gate().document.as_mut().map_or(Outcome::Ok, |o| o.leave(&app.state(), &Native, app, thaw))
}

async fn worker<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn native_open(app: AppHandle, open: u64, id: Option<i64>, seed: Option<String>, adopt: Option<u64>, caret: Option<usize>) -> Result<Opened, String> {
    SESSION.asked.fetch_max(open, Ordering::AcqRel);
    worker(move || SESSION.open(&app.state(), &Native, &app, open, id, seed, adopt, caret.unwrap_or(0))).await?
}
#[tauri::command]
pub async fn native_leave(app: AppHandle, open: u64) -> Result<Outcome, String> {
    worker(move || SESSION.with(open, Outcome::Ok, |o| o.leave(&app.state(), &Native, &app, false))).await
}
#[tauri::command]
pub async fn native_flush(app: AppHandle, open: u64) -> Result<Outcome, String> {
    worker(move || SESSION.with(open, Outcome::Ok, |o| o.leave(&app.state(), &Native, &app, true))).await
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
    worker(move || SESSION.with(open, Ok(()), |o| o.refresh(&app.state(), &Native, &app))).await?
}
#[tauri::command]
pub async fn native_resolve(app: AppHandle, open: u64, mine: bool) -> Result<&'static str, String> {
    worker(move || SESSION.with(open, "ok", |o| o.resolve(&app.state(), &Native, &app, mine))).await
}
#[tauri::command]
pub fn native_frame(open: u64, x: f64, y: f64, w: f64, h: f64) { with((), |e| unsafe { pomelo_editor_frame(e, open, x, y, w, h) }) }
#[tauri::command]
pub fn native_cover(open: u64, on: bool) -> Option<String> {
    with(None, |e| unsafe {
        let s = pomelo_editor_cover(e, open, on);
        if s.is_null() { return None; }
        let out = CStr::from_ptr(s).to_string_lossy().into_owned();
        pomelo_editor_free(s.cast());
        Some(out)
    })
}
#[tauri::command]
pub fn native_focus(open: u64, on: bool) -> bool { with(false, |e| unsafe { pomelo_editor_focus(e, open, on) }) }
#[tauri::command]
pub fn native_theme(dark: bool) { with((), |e| unsafe { pomelo_editor_theme(e, dark) }) }

#[cfg(test)]
mod tests;
