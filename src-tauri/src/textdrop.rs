//! Words dragged onto a web page. wry's drag handler (Tauri needs it on: a dropped file's path comes only that way) answers
//! every drag itself, so a page never heard of one: words dropped in a box did nothing. Here a drag without files goes to
//! WebKit's own handling (the page gets dragover / drop), one with files to wry's, as ever; a drag stays on the side it came
//! in on. Done by putting other implementations under wry's four methods, once for all web windows (one class). If any of
//! it isn't as expected (another wry), nothing is touched.
//! What the page does with it: shared/editor/LiveText.tsx, shared/textdrop.ts (nothing falls outside a box).
use std::{cell::Cell, sync::OnceLock};

use objc2::{
    encode::{EncodeArguments, EncodeReturn},
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
    sel,
};
use tauri::WebviewWindow;

/// Any web window (they are all of one class). On the main thread.
pub fn init(w: &WebviewWindow) {
    let _ = w.with_webview(|wv| {
        // SAFETY: wry's web view, alive and on the main thread here
        let Some(view) = (unsafe { (wv.inner() as *const AnyObject).as_ref() }) else { return };
        let Some(web) = AnyClass::get(c"WKWebView") else { return };
        // the class right on WKWebView (observing the view puts one of the system's on top)
        let mut class = view.class();
        while let Some(up) = class.superclass() {
            if up == web {
                if !take_over(class, web) {
                    eprintln!("[textdrop] wry's drag methods aren't as expected: left alone");
                }
                return;
            }
            class = up;
        }
    });
}

type Op = usize;
type Asks = unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> Op;
type Does = unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> Bool;
type Tells = unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject);

/// What was there: WebKit's methods and wry's.
struct Kept {
    web: [Imp; 4],
    wry: [Imp; 4],
}
static KEPT: OnceLock<Kept> = OnceLock::new();

const ENTERED: usize = 0;
const UPDATED: usize = 1;
const PERFORM: usize = 2;
const EXITED: usize = 3;
fn names() -> [Sel; 4] {
    [sel!(draggingEntered:), sel!(draggingUpdated:), sel!(performDragOperation:), sel!(draggingExited:)]
}

/// `class`'s own four methods replaced; false: they (or WebKit's) aren't there as expected, nothing is changed.
fn take_over(class: &AnyClass, web: &AnyClass) -> bool {
    let own = class.instance_methods();
    let mut mine = Vec::new();
    let mut theirs = Vec::new();
    for (i, name) in names().into_iter().enumerate() {
        let (Some(m), Some(w)) = (own.iter().find(|m| m.name() == name), web.instance_method(name)) else { return false };
        let ret = match i {
            ENTERED | UPDATED => <Op as EncodeReturn>::ENCODING_RETURN.to_string(),
            PERFORM => <Bool as EncodeReturn>::ENCODING_RETURN.to_string(),
            _ => <() as EncodeReturn>::ENCODING_RETURN.to_string(),
        };
        let args = <(*mut AnyObject,) as EncodeArguments>::ENCODINGS.len() + 2;
        if [m, &w].iter().any(|x| x.arguments_count() != args || x.return_type().to_str() != Ok(ret.as_str())) {
            return false;
        }
        mine.push(*m);
        theirs.push(w.implementation());
    }
    let (Ok(web), Ok(wry)) = (<[Imp; 4]>::try_from(theirs), <[Imp; 4]>::try_from(mine.iter().map(|m| m.implementation()).collect::<Vec<_>>())) else { return false };
    if KEPT.set(Kept { web, wry }).is_err() {
        return true; // (done before)
    }
    // SAFETY: same signatures as what they replace (checked above); on the main thread, where drags are answered
    unsafe {
        mine[ENTERED].set_implementation(std::mem::transmute::<Asks, Imp>(entered));
        mine[UPDATED].set_implementation(std::mem::transmute::<Asks, Imp>(updated));
        mine[PERFORM].set_implementation(std::mem::transmute::<Does, Imp>(perform));
        mine[EXITED].set_implementation(std::mem::transmute::<Tells, Imp>(exited));
    }
    true
}

thread_local! {
    /// The drag over a view now: which view, and whether it is WebKit's.
    static DRAG: Cell<Option<(usize, bool)>> = const { Cell::new(None) };
}
fn place(this: &AnyObject) -> usize {
    this as *const AnyObject as usize
}
/// Whose the drag is: as when it came in.
fn is_webs(this: &AnyObject, info: *mut AnyObject) -> bool {
    match DRAG.get() {
        Some((view, webs)) if view == place(this) => webs,
        _ => !info.is_null() && !has_files(info),
    }
}
fn method(i: usize, webs: bool) -> Imp {
    let k = KEPT.get().expect("set before these run");
    if webs { k.web[i] } else { k.wry[i] }
}

// SAFETY (all four): called by AppKit as the methods they stand in for; what they call has the same signature
unsafe extern "C-unwind" fn entered(this: &AnyObject, name: Sel, info: *mut AnyObject) -> Op {
    let webs = !info.is_null() && !has_files(info);
    DRAG.set(Some((place(this), webs)));
    unsafe { std::mem::transmute::<Imp, Asks>(method(ENTERED, webs))(this, name, info) }
}
unsafe extern "C-unwind" fn updated(this: &AnyObject, name: Sel, info: *mut AnyObject) -> Op {
    unsafe { std::mem::transmute::<Imp, Asks>(method(UPDATED, is_webs(this, info)))(this, name, info) }
}
unsafe extern "C-unwind" fn perform(this: &AnyObject, name: Sel, info: *mut AnyObject) -> Bool {
    let webs = is_webs(this, info);
    DRAG.set(None);
    unsafe { std::mem::transmute::<Imp, Does>(method(PERFORM, webs))(this, name, info) }
}
unsafe extern "C-unwind" fn exited(this: &AnyObject, name: Sel, info: *mut AnyObject) {
    let webs = is_webs(this, info);
    DRAG.set(None);
    unsafe { std::mem::transmute::<Imp, Tells>(method(EXITED, webs))(this, name, info) }
}

/// The drag carries files, or promises some (a picture out of a browser or 照片).
fn has_files(info: *mut AnyObject) -> bool {
    // SAFETY: an NSDraggingInfo; every object is checked before it is asked
    unsafe {
        let board: Option<Retained<AnyObject>> = msg_send![info, draggingPasteboard];
        let Some(board) = board else { return true };
        let types: Option<Retained<AnyObject>> = msg_send![&*board, types];
        let Some(types) = types else { return true };
        let n: usize = msg_send![&*types, count];
        let names: Vec<String> = (0..n)
            .filter_map(|i| {
                let t: Option<Retained<objc2_foundation::NSString>> = msg_send![&*types, objectAtIndex: i];
                t.map(|t| t.to_string())
            })
            .collect();
        let url = names.iter().any(|t| t == URL).then(|| {
            let s: Option<Retained<objc2_foundation::NSString>> = msg_send![&*board, stringForType: &*objc2_foundation::NSString::from_str(URL)];
            s.map(|s| s.to_string())
        });
        means_files(&names, url.flatten().as_deref())
    }
}
const URL: &str = "public.url";

/// From the types on its pasteboard and the address there. (wry takes an address of a file for one too.)
fn means_files(types: &[String], url: Option<&str>) -> bool {
    types.is_empty()
        || url.is_some_and(|u| u.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:")))
        || types.iter().any(|t| {
            let t = t.to_lowercase();
            t == "public.file-url" || t == "nsfilenamespboardtype" || t.contains("promise")
        })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use objc2::{
        define_class,
        runtime::{ClassBuilder, NSObject},
        AnyThread, ClassType, DefinedClass,
    };
    use objc2_foundation::NSString;

    use super::*;

    #[test]
    fn what_counts_as_files() {
        let ask = |types: &[&str], url: Option<&str>| means_files(&types.iter().map(|t| t.to_string()).collect::<Vec<_>>(), url);
        for words in [&["public.utf8-plain-text", "NSStringPboardType"][..], &["public.html", "public.utf8-plain-text", "com.apple.webarchive"], &["com.apple.flat-rtfd", "public.rtf"]] {
            assert!(!ask(words, None), "{words:?}");
        }
        assert!(!ask(&["public.url", "public.utf8-plain-text"], Some("https://a.com/file:x")));
        assert!(ask(&["public.url"], Some("FILE:///tmp/a.txt")));
        for files in ["public.file-url", "NSFilenamesPboardType", "Apple files promise pasteboard type", "com.apple.pasteboard.promised-file-url", "com.apple.NSFilePromiseItemMetaData", "com.apple.pasteboard.promised-file-content-type"] {
            assert!(ask(&["public.utf8-plain-text", files], None), "{files}");
        }
        assert!(ask(&[], None)); // (nothing known of it: as ever)
    }

    /// Which of the two answered, in order.
    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
    fn said() -> Vec<String> {
        std::mem::take(&mut SAID.lock().unwrap())
    }
    macro_rules! asked {
        ($name:ident, $who:literal, $ret:ty, $value:expr) => {
            unsafe extern "C-unwind" fn $name(_: &AnyObject, name: Sel, _: *mut AnyObject) -> $ret {
                SAID.lock().unwrap().push(format!("{} {}", $who, name.name().to_str().unwrap()));
                $value
            }
        };
    }
    asked!(web_op, "web", Op, 16);
    asked!(web_done, "web", Bool, Bool::NO);
    asked!(web_gone, "web", (), ());
    asked!(wry_op, "wry", Op, 1);
    asked!(wry_done, "wry", Bool, Bool::YES);
    asked!(wry_gone, "wry", (), ());

    define_class!(
        #[unsafe(super(NSObject))]
        #[ivars = Retained<AnyObject>]
        struct Info;
        impl Info {
            #[unsafe(method(draggingPasteboard))]
            fn board(&self) -> *const AnyObject {
                Retained::as_ptr(self.ivars())
            }
        }
    );
    /// A drag with `kind` on a pasteboard of its own (never the clipboard).
    fn drag(kind: &str, value: &str) -> Retained<Info> {
        let board: Retained<AnyObject> = unsafe { msg_send![AnyClass::get(c"NSPasteboard").unwrap(), pasteboardWithUniqueName] };
        let _: isize = unsafe { msg_send![&*board, clearContents] };
        let _: Bool = unsafe { msg_send![&*board, setString: &*NSString::from_str(value), forType: &*NSString::from_str(kind)] };
        let this = Info::alloc().set_ivars(board);
        unsafe { msg_send![super(this), init] }
    }

    /// The two classes as they stand in the app, without a window.
    #[test]
    fn words_go_to_webkit_files_to_wry() {
        let mut b = ClassBuilder::new(c"PomeloDropWeb", NSObject::class()).unwrap();
        unsafe {
            b.add_method(sel!(draggingEntered:), web_op as unsafe extern "C-unwind" fn(_, _, _) -> _);
            b.add_method(sel!(draggingUpdated:), web_op as unsafe extern "C-unwind" fn(_, _, _) -> _);
            b.add_method(sel!(performDragOperation:), web_done as unsafe extern "C-unwind" fn(_, _, _) -> _);
            b.add_method(sel!(draggingExited:), web_gone as unsafe extern "C-unwind" fn(_, _, _) -> _);
        }
        let web = b.register();
        // a wry with one of them missing: hands off
        let mut b = ClassBuilder::new(c"PomeloDropOdd", web).unwrap();
        unsafe { b.add_method(sel!(draggingEntered:), wry_op as unsafe extern "C-unwind" fn(_, _, _) -> _) };
        let odd = b.register();
        assert!(!take_over(odd, web));
        let mut b = ClassBuilder::new(c"PomeloDropWry", web).unwrap();
        unsafe {
            b.add_method(sel!(draggingEntered:), wry_op as unsafe extern "C-unwind" fn(_, _, _) -> _);
            b.add_method(sel!(draggingUpdated:), wry_op as unsafe extern "C-unwind" fn(_, _, _) -> _);
            b.add_method(sel!(performDragOperation:), wry_done as unsafe extern "C-unwind" fn(_, _, _) -> _);
            b.add_method(sel!(draggingExited:), wry_gone as unsafe extern "C-unwind" fn(_, _, _) -> _);
        }
        let wry = b.register();
        assert!(take_over(wry, web) && take_over(wry, web));

        let view: Retained<AnyObject> = unsafe { msg_send![wry, new] };
        let words = drag("public.utf8-plain-text", "甲乙");
        let file = drag("public.file-url", "file:///tmp/a.txt");
        for (info, who, op, done) in [(&words, "web", 16, false), (&file, "wry", 1, true)] {
            unsafe {
                let a: Op = msg_send![&*view, draggingEntered: &**info];
                let b: Op = msg_send![&*view, draggingUpdated: &**info];
                let c: Bool = msg_send![&*view, performDragOperation: &**info];
                assert_eq!((a, b, c.as_bool()), (op, op, done));
                let _: Op = msg_send![&*view, draggingEntered: &**info];
                // (it may leave without saying what it was)
                let _: () = msg_send![&*view, draggingExited: std::ptr::null_mut::<AnyObject>()];
            }
            let want: Vec<String> = ["draggingEntered:", "draggingUpdated:", "performDragOperation:", "draggingEntered:", "draggingExited:"].iter().map(|m| format!("{who} {m}")).collect();
            assert_eq!(said(), want);
        }
    }
}
