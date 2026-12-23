//! The native editor (native/editor, Swift, linked in by build.rs) in the main window: 见字如面's text in 2.2.0. Rust hands
//! the window's web view over, passes where the article is on the page and what the page asks for. docs/editor/plan.md.
//!
//! Until Phase 6 this is a trial only: `POMELO_NATIVE_TRIAL=1` with a scratch data folder (`POMELO_DATA_DIR`) lays it over
//! 见字如面's text on a sample of its own, nothing is saved. `TRIAL` is what the page does for it meanwhile.

use std::ffi::{c_char, c_void, CStr};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};

extern "C" {
    fn pomelo_editor_attach(web: *mut c_void) -> *mut c_void;
    fn pomelo_editor_frame(e: *mut c_void, x: f64, y: f64, w: f64, h: f64);
    fn pomelo_editor_load(e: *mut c_void, text: *const u8, n: usize);
    fn pomelo_editor_text(e: *mut c_void, n: *mut usize) -> *mut u8;
    fn pomelo_editor_free(s: *mut c_void);
    fn pomelo_editor_focus(e: *mut c_void, on: bool) -> bool;
    fn pomelo_editor_cover(e: *mut c_void, on: bool) -> *mut c_char;
}

/// Only touched on the main thread; the pointer itself may travel.
struct Handle(*mut c_void);
unsafe impl Send for Handle {}
static EDITOR: Mutex<Option<Handle>> = Mutex::new(None);

fn taken(s: *mut c_char) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let out = unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned();
    unsafe { pomelo_editor_free(s.cast()) };
    Some(out)
}

/// The article as it stands (by its length: a NUL in it is one more character).
fn article(e: *mut c_void) -> String {
    let mut n = 0;
    let p = unsafe { pomelo_editor_text(e, &mut n) };
    if p.is_null() {
        return String::new();
    }
    let out = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(p, n) }).into_owned();
    unsafe { pomelo_editor_free(p.cast()) };
    out
}

const SAMPLE: &str = include_str!("../../native/editor/corpus/trial.md");

/// The page's part of the trial: tells where the writing box is on every frame it moved, and covers the native view while a
/// dialog of the page is open.
const TRIAL: &str = r#"
(() => {
  const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args);
  let last = "", covered = false, busy = false, seen = null;
  const hide = document.createElement("style");
  hide.textContent = ".ar-text { visibility: hidden }";
  document.head.append(hide);
  const tick = async () => {
    requestAnimationFrame(tick);
    if (busy) return;
    const el = document.querySelector(".ar-scroll");
    const r = el?.getBoundingClientRect();
    const now = r ? [r.x, r.y, r.width, r.height].join() : "0,0,0,0";
    if (now !== last) { last = now; const [x, y, w, h] = now.split(",").map(Number); call("native_trial_frame", { x, y, w, h }); }
    if (el && el !== seen) {
      // (each article mounts a box of its own)
      if (seen) call("native_trial_load", { text: el.querySelector(".ar-text")?.textContent ?? "" });
      seen = el;
    }
    const want = !!document.querySelector("dialog[open], [popover]:popover-open");
    if (want === covered) return;
    busy = true;
    const png = await call("native_trial_cover", { on: want });
    covered = want;
    document.getElementById("native-shot")?.remove();
    if (want && png && el) {
      const i = document.createElement("img");
      i.id = "native-shot"; i.src = "data:image/png;base64," + png;
      i.style.cssText = `position:fixed;left:${r.x}px;top:${r.y}px;width:${r.width}px;height:${r.height}px;z-index:50;pointer-events:none`;
      document.body.append(i);
    }
    busy = false;
  };
  tick();
})();
"#;

pub fn trial_on() -> bool {
    std::env::var_os("POMELO_NATIVE_TRIAL").is_some() && std::env::var_os(crate::paths::DATA_DIR_ENV).is_some()
}

pub fn trial(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main").filter(|_| trial_on()) else { return };
    attach(&w, SAMPLE);
    // (the page is still loading: again once it is up)
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        let _ = w.eval(TRIAL);
    });
}

fn attach(w: &WebviewWindow, text: &'static str) {
    let _ = w.with_webview(move |v| {
        let e = unsafe { pomelo_editor_attach(v.inner().cast()) };
        if e.is_null() {
            return eprintln!("[native] no view to stand beside");
        }
        unsafe { pomelo_editor_load(e, text.as_ptr(), text.len()) };
        *EDITOR.lock().unwrap() = Some(Handle(e));
    });
}

/// `f` with the editor, or `none` (commands run on the main thread unless async).
fn with<T>(none: T, f: impl FnOnce(*mut c_void) -> T) -> T {
    let e = EDITOR.lock().unwrap().as_ref().map(|h| h.0);
    e.map_or(none, f)
}

#[tauri::command]
pub fn native_trial_frame(x: f64, y: f64, w: f64, h: f64) {
    eprintln!("[native] at {x:.0} {y:.0} {w:.0}×{h:.0}");
    with((), |e| unsafe { pomelo_editor_frame(e, x, y, w, h) });
}

#[tauri::command]
pub fn native_trial_cover(on: bool) -> Option<String> {
    let t = std::time::Instant::now();
    let shot = with(None, |e| taken(unsafe { pomelo_editor_cover(e, on) }));
    let text = with(String::new(), article);
    eprintln!("[native] {} {:.1} ms, picture {}, text {:?}", if on { "covered" } else { "back" }, t.elapsed().as_secs_f64() * 1000.0, shot.as_ref().map_or(0, String::len), text);
    shot
}

/// Another article in the same view: its text, and the keyboard.
#[tauri::command]
pub fn native_trial_load(text: String) -> (String, bool) {
    with((String::new(), false), |e| {
        let was = article(e);
        unsafe { pomelo_editor_load(e, text.as_ptr(), text.len()) };
        let focus = unsafe { pomelo_editor_focus(e, true) };
        eprintln!("[native] another article ({} bytes), focus {focus}; the one before {was:?}", text.len());
        (was, focus)
    })
}
