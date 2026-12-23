// The C side of the render page, for src-tauri/src/native_editor/render.rs: its window is Rust's, the work is WebRenderer's.
// On the main thread.
import AppKit
import WebKit

/// What the main window's editor draws formulas, diagrams, notes and code with.
let webRenderer = WebRenderer()

/// Once without a page, to say who opens (true) and closes (false) one; then with each page that was opened.
@_cdecl("pomelo_render_attach")
func renderAttach(_ web: UnsafeMutableRawPointer?, _ ask: @escaping @convention(c) (Bool) -> Void) {
  webRenderer.ask = { ask($0) }
  guard let web else {
    NotificationCenter.default.addObserver(forName: NSApplication.willTerminateNotification, object: nil, queue: nil) { _ in webRenderer.stop() }
    return
  }
  if let web = Unmanaged<NSView>.fromOpaque(web).takeUnretainedValue() as? WKWebView { webRenderer.attach(web) } else { webRenderer.detach() }
}
/// The page couldn't be opened, or its window was closed.
@_cdecl("pomelo_render_detach")
func renderDetach() { webRenderer.detach() }
