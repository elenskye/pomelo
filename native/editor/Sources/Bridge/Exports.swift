// The C side of the editor, for src-tauri/src/native_editor/mod.rs. All on the main thread. One editor per host view; it is a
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
  var open: UInt64 = 0
  var parked = false
  var focusOnShow = false
  var away = true { didSet { isHidden = covered || away } }
  init(_ web: NSView, _ editor: EditorView) {
    (self.web, self.editor) = (web, editor)
    super.init(frame: .zero)
    addSubview(editor)
    isHidden = true
    editor.due = { [weak self] in if let self, self.open != 0 { dueCallback?(self.open) } }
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
      held = nil
      gave = nil
      editor.finish()
      if let v = window?.firstResponder as? NSView, v.isDescendant(of: self) { window?.makeFirstResponder(web) }
    }
    self.away = away
    guard !away, let web else { return }
    // the web view may or may not be flipped: go through its own coordinates
    let y = web.isFlipped ? r.minY : web.bounds.height - r.maxY
    frame = web.convert(NSRect(x: r.minX, y: y, width: r.width, height: r.height), to: superview)
    editor.frame = bounds
    if focusOnShow && !covered {
      focusOnShow = false
      window?.makeFirstResponder(editor.tables.active == nil ? editor.text : editor.tables.cell)
    }
  }
}

private func host(_ p: UnsafeMutableRawPointer) -> EditorHost { Unmanaged<EditorHost>.fromOpaque(p).takeUnretainedValue() }
private var dueCallback: (@convention(c) (UInt64) -> Void)?

@_cdecl("pomelo_editor_attach")
func editorAttach(_ web: UnsafeMutableRawPointer, _ due: @convention(c) (UInt64) -> Void) -> UnsafeMutableRawPointer? {
  let web = Unmanaged<NSView>.fromOpaque(web).takeUnretainedValue()
  guard web.superview != nil else { return nil }
  dueCallback = due
  return Unmanaged.passRetained(EditorHost(web, EditorView(EditorDocument("")))).toOpaque()
}
@_cdecl("pomelo_editor_frame")
func editorFrame(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ x: Double, _ y: Double, _ w: Double, _ h: Double) {
  let hst = host(p)
  if hst.open == open && !hst.parked { hst.lay(NSRect(x: x, y: y, width: w, height: h)) }
}
@_cdecl("pomelo_editor_load")
func editorLoad(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ old: UInt64, _ text: UnsafePointer<UInt8>, _ n: Int, _ readOnly: Bool, _ caret: Int) -> Bool {
  let h = host(p)
  guard h.open == old, old == 0 || h.editor.frozen else { return false }
  let hadKeyboard = (h.window?.firstResponder as? NSView)?.isDescendant(of: h) == true
  if hadKeyboard { h.window?.makeFirstResponder(h.web) }
  h.focusOnShow = hadKeyboard || caret > 0
  h.open = open
  h.parked = false
  h.held = nil
  h.gave = nil
  h.covered = false
  h.away = true
  h.editor.frozen = true
  h.editor.load(String(decoding: UnsafeBufferPointer(start: text, count: n), as: UTF8.self))
  h.editor.text.go(Place(selection: NSRange(location: max(0, min(caret, h.editor.document.text.length)), length: 0)))
  h.editor.readOnly = readOnly
  h.editor.frozen = false
  return true
}
@_cdecl("pomelo_editor_adopt")
func editorAdopt(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ old: UInt64) -> Bool {
  let h = host(p)
  guard h.open == old else { return false }
  h.focusOnShow = h.parked
  h.open = open
  h.parked = false
  h.held = nil
  h.gave = nil
  h.covered = false
  h.editor.frozen = false
  return true
}
/// `freeze`: 0 as it is, 1 finished and frozen, 2 the same whatever can't be finished. → 0 gone, 1 snapshot, 2 composing.
@_cdecl("pomelo_editor_snap")
func editorSnap(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ freeze: Int32, _ rev: UnsafeMutablePointer<UInt64>, _ n: UnsafeMutablePointer<Int>, _ out: UnsafeMutablePointer<UnsafeMutableRawPointer?>) -> Int32 {
  let h = host(p)
  guard h.open == open else { return 0 }
  if freeze == 2 { h.editor.abandon() } else if freeze == 1 && !h.editor.freeze() { return 2 }
  let bytes = Array(h.editor.document.string.utf8)
  rev.pointee = UInt64(h.editor.document.revision)
  n.pointee = bytes.count
  out.pointee = malloc(max(1, bytes.count))
  bytes.withUnsafeBytes { if let from = $0.baseAddress { memcpy(out.pointee!, from, bytes.count) } }
  return 1
}
@_cdecl("pomelo_editor_thaw")
func editorThaw(_ p: UnsafeMutableRawPointer, _ open: UInt64) {
  let h = host(p)
  if h.open == open { h.editor.frozen = false }
}
@_cdecl("pomelo_editor_replace")
func editorReplace(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ rev: UInt64, _ text: UnsafePointer<UInt8>, _ n: Int) -> Bool {
  let h = host(p), e = h.editor
  guard h.open == open, e.document.revision == Int(rev), !e.pending else { return false }
  let at = (e.tables.active == nil ? e.text.place : e.tables.cell.place).selection.location
  let frozen = e.frozen
  e.frozen = true
  e.load(String(decoding: UnsafeBufferPointer(start: text, count: n), as: UTF8.self))
  e.text.go(Place(selection: NSRange(location: min(at, e.document.text.length), length: 0)))
  e.frozen = frozen
  return true
}
@_cdecl("pomelo_editor_forget")
func editorForget(_ p: UnsafeMutableRawPointer, _ open: UInt64) {
  let h = host(p)
  guard h.open == open else { return }
  h.open = 0
  h.focusOnShow = false
  h.parked = false
  h.held = nil
  h.gave = nil
  h.covered = false
  h.away = true
  h.editor.frozen = true
  h.editor.load("")
  h.window?.makeFirstResponder(h.web)
}
@_cdecl("pomelo_editor_park")
func editorPark(_ p: UnsafeMutableRawPointer, _ open: UInt64) {
  let h = host(p)
  guard h.open == open else { return }
  h.parked = true
  h.focusOnShow = false
  h.held = nil
  h.gave = nil
  h.covered = false
  h.away = true
  if !h.editor.pending {
    h.editor.frozen = true
    if let v = h.window?.firstResponder as? NSView, v.isDescendant(of: h) { h.window?.makeFirstResponder(h.web) }
  }
}
@_cdecl("pomelo_editor_free")
func editorFree(_ s: UnsafeMutableRawPointer?) { free(s) }

@_cdecl("pomelo_editor_focus")
func editorFocus(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ on: Bool) -> Bool {
  let h = host(p)
  guard h.open == open, !h.parked, let w = h.window else { return false }
  h.focusOnShow = on && (h.away || h.covered)
  if !on { h.held = nil; h.gave = nil }
  if h.focusOnShow { return false }
  guard let to: NSView = on ? h.editor.text : h.web else { return false }
  return w.makeFirstResponder(to) && w.firstResponder === to
}
@_cdecl("pomelo_editor_theme")
func editorTheme(_ p: UnsafeMutableRawPointer, _ dark: Bool) { host(p).appearance = NSAppearance(named: dark ? .darkAqua : .aqua) }
/// Something of the page's is about to lie over the article: whatever is being composed is finished, a picture of what
/// shows goes to the page (PNG, base64) and the view hides. Off: it comes back, with the keyboard if it had it.
@_cdecl("pomelo_editor_cover")
func editorCover(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ on: Bool) -> UnsafeMutablePointer<CChar>? {
  let h = host(p)
  guard h.open == open, !h.parked else { return nil }
  if on {
    guard !h.covered else { return nil }
    let had = h.window?.firstResponder as? NSView
    h.held = had?.isDescendant(of: h) == true ? had : h.gave.flatMap { ProcessInfo.processInfo.systemUptime - $0.1 < 2 ? $0.0 : nil }
    h.gave = nil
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
    return out.flatMap { strdup($0) }
  }
  h.covered = false
  if !h.away {
    if let v = h.held { h.window?.makeFirstResponder(v.isDescendant(of: h) ? v : h.editor.text) }
    else if h.focusOnShow { h.window?.makeFirstResponder(h.editor.text) }
    h.focusOnShow = false
  }
  h.held = nil
  return nil
}
