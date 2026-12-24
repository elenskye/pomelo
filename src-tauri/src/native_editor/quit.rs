//! All quit paths meet the AppKit termination delegate. The web reply is awaited before taking
//! the editor gate; a timeout always counts as an unsuccessful save. Files still being kept are waited for before the web is
//! asked (mod.rs `quiet`: twice the web's time, and a page being left waits for the same). When they are given up the text
//! is saved and the app stays, so that it is read; the next time there is nothing to wait for.
use super::{APP, SESSION, Native, on_main, post, Outcome};
use std::sync::{Mutex, atomic::{AtomicBool, AtomicU64, Ordering}, mpsc};
use std::time::Duration;
use tauri::{Emitter, Manager};

extern "C" {
    fn pomelo_quit_hook(callback: extern "C" fn() -> usize);
    fn pomelo_quit_request();
    fn pomelo_quit_reply(ok: bool);
    fn pomelo_quit_alert() -> bool;
}

#[derive(Default)]
struct Quit {
    listening: AtomicBool,
    allowed: AtomicBool,
    running: AtomicBool,
    next: AtomicU64,
    reply: Mutex<Option<(u64, mpsc::Sender<bool>)>>,
}
static QUIT: std::sync::LazyLock<Quit> = std::sync::LazyLock::new(Quit::default);

impl Quit {
    /// (AppKit reply, start the worker)
    fn begin(&self) -> (usize, bool) {
        if self.allowed.load(Ordering::Acquire) { return (1, false); }
        (2, !self.running.swap(true, Ordering::AcqRel))
    }
    fn finish(&self, allow: bool) {
        self.allowed.store(allow, Ordering::Release);
        self.running.store(false, Ordering::Release);
    }
    fn web(&self, timeout: Duration, emit: impl FnOnce(u64) -> bool) -> bool {
        if !self.listening.load(Ordering::Acquire) { return true; }
        let n = self.next.fetch_add(1, Ordering::AcqRel) + 1;
        let (tx, rx) = mpsc::channel();
        *self.reply.lock().unwrap() = Some((n, tx));
        let ok = emit(n) && rx.recv_timeout(timeout).unwrap_or(false);
        *self.reply.lock().unwrap() = None;
        ok
    }
    fn saved(&self, n: u64, ok: bool) {
        let mut reply = self.reply.lock().unwrap();
        if reply.as_ref().is_some_and(|(asked, _)| *asked == n) {
            let (_, tx) = reply.take().unwrap();
            let _ = tx.send(ok);
        }
    }
}

pub fn install() { unsafe { pomelo_quit_hook(should_terminate) } }
pub fn allowed() -> bool { QUIT.allowed.load(Ordering::Acquire) }
pub fn request() { post(|| unsafe { pomelo_quit_request() }); }

fn decision(web: impl FnOnce() -> bool, native: impl FnOnce() -> bool, discard: impl FnOnce() -> bool) -> bool {
    let web_ok = web();
    let native_ok = native();
    (web_ok && native_ok) || discard()
}
extern "C" fn should_terminate() -> usize {
    let (reply, start) = QUIT.begin();
    if start {
        std::thread::spawn(|| {
            let Some(app) = APP.get() else {
                QUIT.finish(true);
                on_main(|| unsafe { pomelo_quit_reply(true) });
                return;
            };
            if SESSION.now().is_some_and(|no| !SESSION.quiet(&Native, app, no)) {
                let _ = super::flush_current(app, true);
                crate::tray::show_main(app);
                on_main(|| {
                    QUIT.finish(false);
                    unsafe { pomelo_quit_reply(false) };
                });
                return;
            }
            let web_ok = QUIT.web(Duration::from_secs(5), |n| app.emit_to("main", "quit-save", serde_json::json!({"n":n})).is_ok());
            // Freeze through the final OS reply, including the alert. The web wait above holds no gate.
            let mut guard = SESSION.gate();
            let ok = decision(|| web_ok,
                || guard.document.as_mut().is_none_or(|o| o.leave(&app.state(), &Native, app, false) == Outcome::Ok) && guard.kept.is_empty(),
                || on_main(|| unsafe { pomelo_quit_alert() }));
            if !ok {
                if let Some(o) = guard.document.as_mut() { o.stay(&Native); }
            }
            on_main(move || {
                QUIT.finish(ok);
                unsafe { pomelo_quit_reply(ok) };
            });
            drop(guard);
            if !ok { let _ = app.emit_to("main", "quit-stay", ()); }
        });
    }
    reply
}

#[tauri::command]
pub async fn quit_listen() { QUIT.listening.store(true, Ordering::Release); }
#[tauri::command]
pub async fn quit_saved(n: u64, ok: bool) { QUIT.saved(n, ok); }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quit_decision() {
        assert!(decision(|| true, || true, || panic!("no alert")));
        assert!(!decision(|| false, || true, || false));
        assert!(!decision(|| true, || false, || false));
        assert!(decision(|| false, || false, || true));
    }
    #[test]
    fn quit_web_no_listener_timeout_and_old_reply() {
        let q = Quit::default();
        let timeout = Duration::from_millis(5);
        assert!(q.web(timeout, |_| panic!("no listener")));
        q.listening.store(true, Ordering::Release);
        assert!(!q.web(timeout, |_| true));
        assert!(!q.web(timeout, |n| { q.saved(n - 1, true); true }));
        assert!(q.web(timeout, |n| { q.saved(n, true); true }));
        assert!(!q.web(timeout, |n| { q.saved(n, false); true }));
    }
    #[test]
    fn quit_repeated_requests_and_stay_then_retry() {
        let q = Quit::default();
        assert_eq!(q.begin(), (2, true));
        assert_eq!(q.begin(), (2, false));
        q.finish(false);
        assert_eq!(q.begin(), (2, true));
        q.finish(true);
        assert_eq!(q.begin(), (1, false));
    }
}
