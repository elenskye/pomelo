// The C side of the editor, for src-tauri/src/native_editor.rs. All on the main thread. One editor per host view; it is a
// sibling of the page's WKWebView, above it (docs/editor/plan.md「嵌进主窗口」). Rectangles are the page's: CSS px from the
// web view's top left (the page isn't zoomed, so a px is a point).
import AppKit

/// Lies over the page where the article is; follows the web view when the window changes.
final class EditorHost: NSView {
  let editor: EditorView
  weak var web: NSView?
  /// What had the keyboard when it was covered (the body, or the cell).
  weak var held: NSView?
  /// Who had it when a shortcut was handed to the page, and when.
  var gave: (NSView, TimeInterval)?
  /// Hidden while something of the page's lies over it, or while the page shows no article.
  var covered = false { didSet { isHidden = covered || away } }
  var away = false { didSet { isHidden = covered || away } }
  init(_ web: NSView, _ editor: EditorView) {
    (self.web, self.editor) = (web, editor)
    super.init(frame: .zero)
    addSubview(editor)
    editor.shortcut = { [weak self] e in
      guard let self else { return }
      // (what the page opens for it takes the keyboard before it says it lies over the article)
      if let v = self.window?.firstResponder as? NSView { self.gave = (v, ProcessInfo.processInfo.systemUptime) }
      self.web?.keyDown(with: e)
    }
    web.superview!.addSubview(self, positioned: .above, relativeTo: web)
  }
  required init?(coder: NSCoder) { fatalError() }
  override var isFlipped: Bool { true }

  func lay(_ r: NSRect) {
    // the page has no room for it now (another tab): out of the way, laid out as it was
    let away = r.width <= 0 || r.height <= 0
    if away {
      editor.finish()
      if let v = window?.firstResponder as? NSView, v.isDescendant(of: self) { window?.makeFirstResponder(web) }
    }
    self.away = away
    guard !away, let web else { return }
    // the web view may or may not be flipped: go through its own coordinates
    let y = web.isFlipped ? r.minY : web.bounds.height - r.maxY
    frame = web.convert(NSRect(x: r.minX, y: y, width: r.width, height: r.height), to: superview)
    editor.frame = bounds
  }
}

private func host(_ p: UnsafeMutableRawPointer) -> EditorHost { Unmanaged<EditorHost>.fromOpaque(p).takeUnretainedValue() }
/// (the embed trial's log)
private func trace(_ s: String) { if ProcessInfo.processInfo.environment["POMELO_NATIVE_TRIAL"] != nil { fputs("[native] \(s)\n", stderr) } }
private func give(_ s: String) -> UnsafeMutablePointer<CChar>? { strdup(s) }

@_cdecl("pomelo_editor_attach")
public func editorAttach(_ web: UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? {
  let web = Unmanaged<NSView>.fromOpaque(web).takeUnretainedValue()
  guard web.superview != nil else { return nil }
  return Unmanaged.passRetained(EditorHost(web, EditorView(EditorDocument("")))).toOpaque()
}
@_cdecl("pomelo_editor_detach")
public func editorDetach(_ p: UnsafeMutableRawPointer) {
  let h = Unmanaged<EditorHost>.fromOpaque(p).takeRetainedValue()
  if let w = h.window, let r = w.firstResponder as? NSView, r.isDescendant(of: h) { w.makeFirstResponder(h.web) }
  h.removeFromSuperview()
}
@_cdecl("pomelo_editor_frame")
public func editorFrame(_ p: UnsafeMutableRawPointer, _ x: Double, _ y: Double, _ w: Double, _ h: Double) { host(p).lay(NSRect(x: x, y: y, width: w, height: h)) }

@_cdecl("pomelo_editor_load")
public func editorLoad(_ p: UnsafeMutableRawPointer, _ text: UnsafePointer<UInt8>, _ n: Int) {
  host(p).editor.load(String(decoding: UnsafeBufferPointer(start: text, count: n), as: UTF8.self))
}
/// The text (`n`: its bytes; it may hold a NUL), what was being composed finished first; free with `pomelo_editor_free`.
@_cdecl("pomelo_editor_text")
public func editorText(_ p: UnsafeMutableRawPointer, _ n: UnsafeMutablePointer<Int>) -> UnsafeMutableRawPointer? {
  host(p).editor.finish()
  let bytes = Array(host(p).editor.document.string.utf8)
  n.pointee = bytes.count
  let out = malloc(max(1, bytes.count))
  bytes.withUnsafeBytes { if let from = $0.baseAddress { memcpy(out!, from, bytes.count) } }
  return out
}
@_cdecl("pomelo_editor_free")
public func editorFree(_ s: UnsafeMutableRawPointer?) { free(s) }

/// The keyboard to the article (true) or back to the page; whether it went.
@_cdecl("pomelo_editor_focus")
public func editorFocus(_ p: UnsafeMutableRawPointer, _ on: Bool) -> Bool {
  let h = host(p)
  guard let w = h.window else { return false }
  guard let to: NSView = on ? h.editor.text : h.web else { return false }
  return w.makeFirstResponder(to) && w.firstResponder === to
}
/// Something of the page's is about to lie over the article: whatever is being composed is finished, a picture of what
/// shows goes to the page (PNG, base64) and the view hides. Off: it comes back, with the keyboard if it had it.
@_cdecl("pomelo_editor_cover")
public func editorCover(_ p: UnsafeMutableRawPointer, _ on: Bool) -> UnsafeMutablePointer<CChar>? {
  let h = host(p)
  if on {
    guard !h.covered else { return nil }
    let had = h.window?.firstResponder as? NSView
    h.held = had?.isDescendant(of: h) == true ? had : h.gave.flatMap { ProcessInfo.processInfo.systemUptime - $0.1 < 2 ? $0.0 : nil }
    h.gave = nil
    trace("covered: keyboard at \(had.map { "\(type(of: $0))" } ?? "-"), back to \(h.held.map { "\(type(of: $0))" } ?? "-")")
    h.editor.finish()
    if h.away {
      h.covered = true
      return nil
    }
    if h.held != nil { h.window?.makeFirstResponder(h.web) }
    // the picture is of an article nobody is writing in: no marks
    h.editor.text.showMarks()
    var out: String?
    if let rep = h.bitmapImageRepForCachingDisplay(in: h.bounds) {
      h.effectiveAppearance.performAsCurrentDrawingAppearance { h.cacheDisplay(in: h.bounds, to: rep) }
      out = rep.representation(using: .png, properties: [:])?.base64EncodedString()
    }
    h.covered = true
    return out.flatMap(give)
  }
  h.covered = false
  if let v = h.held { h.window?.makeFirstResponder(v.isDescendant(of: h) ? v : h.editor.text) }
  h.held = nil
  trace("back: keyboard at \(h.window?.firstResponder.map { "\(type(of: $0))" } ?? "-")")
  return nil
}
