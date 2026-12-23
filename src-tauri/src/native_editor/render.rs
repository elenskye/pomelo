//! The window the native editor borrows pictures from (render.html, src/render/main.ts; the work is in
//! native/editor/Sources/Render/WebRenderer.swift): never shown, opened when Swift first has something to draw, closed when
//! it says so (five minutes without work, or the page hangs). Rules:
//! - Each page is a window of its own, `render-<n>` (destroy() can return before Tauri has released the old label).
//! - Swift decides on the main thread; windows are opened and closed on a thread of their own, one change at a time, and
//!   only the latest wish counts.
//! - It holds up nothing: the main window is hidden, never closed, so this one is never the last, and quitting ends it as
//!   it is. A page whose process ended is reloaded by Tauri as any window's is; no handler of ours, that would replace it for all.
//! - The page may call the commands in READS and nothing else: it has no capability, and `only_reads` stops the app's own.
use super::{quit, APP};
use std::{ffi::c_void, sync::{Mutex, atomic::{AtomicU64, Ordering}}};
use tauri::{ipc::Invoke, utils::config::BackgroundThrottlingPolicy, AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry};

extern "C" {
    fn pomelo_render_attach(web: *mut c_void, ask: extern "C" fn(bool));
    fn pomelo_render_detach();
}

const READS: [&str; 2] = ["settings_get", "links_lookup"];
fn is_render(label: &str) -> bool { label.starts_with("render-") }
fn allowed(label: &str, command: &str) -> bool { !is_render(label) || READS.contains(&command) }

/// The app's commands, for every window but this one.
pub fn only_reads(commands: impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static) -> impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if allowed(invoke.message.webview_ref().label(), invoke.message.command()) { return commands(invoke); }
        invoke.resolver.reject("not for the render page");
        true
    }
}

/// Which page is wanted (0: none), and which there is.
struct Pages { asked: AtomicU64, wanted: AtomicU64, open: Mutex<u64> }
static PAGES: Pages = Pages::new();
impl Pages {
    const fn new() -> Self { Self { asked: AtomicU64::new(0), wanted: AtomicU64::new(0), open: Mutex::new(0) } }
    fn ask(&self, on: bool) {
        let n = if on { self.asked.fetch_add(1, Ordering::AcqRel) + 1 } else { 0 };
        self.wanted.store(n, Ordering::Release);
    }
    fn wants(&self, n: u64) -> bool { self.wanted.load(Ordering::Acquire) == n }
    /// Closes the page that isn't wanted any more, opens the one that is.
    fn settle(&self, close: impl Fn(u64), open: impl Fn(u64) -> bool) {
        let mut now = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let n = self.wanted.load(Ordering::Acquire);
        if *now == n { return; }
        if *now != 0 { close(*now); }
        *now = if n != 0 && open(n) { n } else { 0 };
    }
}

pub fn init() { unsafe { pomelo_render_attach(std::ptr::null_mut(), ask) } }

extern "C" fn ask(on: bool) {
    PAGES.ask(on);
    std::thread::spawn(|| {
        let Some(app) = APP.get() else { return };
        PAGES.settle(
            |n| if let Some(w) = app.get_webview_window(&format!("render-{n}")) { let _ = w.destroy(); },
            |n| {
                if !super::enabled() || quit::allowed() { return false; }
                let made = open(app, n);
                if let Err(e) = &made {
                    eprintln!("[native] no render page: {e}");
                    super::post(move || if PAGES.wants(n) { unsafe { pomelo_render_detach() } });
                }
                made.is_ok()
            },
        );
    });
}

fn open(app: &AppHandle, n: u64) -> tauri::Result<()> {
    let w = WebviewWindowBuilder::new(app, format!("render-{n}"), WebviewUrl::App("render.html".into()))
        .title("画")
        .visible(false)
        .focused(false)
        .focusable(false)
        .skip_taskbar(true)
        .inner_size(900.0, 900.0)
        .background_throttling(BackgroundThrottlingPolicy::Disabled)
        .build()?;
    // (closed by something else)
    w.on_window_event(move |e| if matches!(e, WindowEvent::Destroyed) {
        super::post(move || if PAGES.wants(n) { unsafe { pomelo_render_detach() } });
    });
    w.with_webview(move |v| if PAGES.wants(n) { unsafe { pomelo_render_attach(v.inner().cast(), ask) } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    #[test]
    fn render_page_only_reads() {
        for c in READS { assert!(allowed("render-3", c)); }
        for c in ["settings_set", "article_update", "native_open", "links_thing"] {
            assert!(!allowed("render-3", c));
            for w in ["main", "capture", "print-1"] { assert!(allowed(w, c)); }
        }
    }
    #[test]
    fn render_page_the_latest_wish_counts() {
        let p = Pages::new();
        let did = RefCell::new(vec![]);
        let settle = |ok: bool| p.settle(|n| did.borrow_mut().push(format!("close {n}")), |n| { did.borrow_mut().push(format!("open {n}")); ok });
        p.ask(true);
        settle(true);
        settle(true);
        // a page that hangs: gone and asked for again before anything was done
        p.ask(false);
        p.ask(true);
        settle(true);
        settle(true);
        p.ask(false);
        settle(true);
        // one that couldn't be opened isn't closed; the next is another number
        p.ask(true);
        settle(false);
        p.ask(true);
        settle(true);
        assert_eq!(did.into_inner(), ["open 1", "close 1", "open 2", "close 2", "open 3", "open 4"]);
    }
}
