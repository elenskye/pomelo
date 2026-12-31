// The C side of the editor, for src-tauri/src/native_editor/mod.rs. All on the main thread. One editor per host view; it is a
// sibling of the page's WKWebView, above it (docs/architecture.md「见字如面的写字框（原生）」). Rectangles are the page's: CSS px from the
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
  /// The page has its picture, and says when that is up (`pomelo_editor_hide`): until then this stays, nothing flashes.
  var covering = false
  /// Hidden while something of the page's lies over it, or while the page shows no article.
  var covered = false { didSet { isHidden = covered || away } }
  var open: UInt64 = 0
  var parked = false
  var focusOnShow = false
  var away = true { didSet { isHidden = covered || away } }
  /// What was handed to Rust to be kept, by its number.
  private var asked: [UInt64: ([AttachedFile]) -> Void] = [:]
  private var asks: UInt64 = 0
  /// The page sees nothing of what is done over it: it is told that something is, now and then (芝麻开门 stays open).
  private var watch: Any?
  private var told: TimeInterval = 0
  private var swipes = Swipes()
  /// Those that came before it was clear whose the gesture is.
  private var kept: [NSEvent] = []
  /// (View/Carry.swift)
  var carried: Carry?
  var carryNo = 0
  /// What the page was last asked for the suggestions, and who waits for it (Tools.swift).
  var wondered = 0
  var wonder: (no: Int, done: ([Suggestion]) -> Void)?
  /// What the page's boxes were asked for over, in the text as it is (Tools.swift): what they have goes there.
  var lent: [(revision: Int, place: Place)] = []
  /// What the article links to, as the page was told last, and when to look whether that is still so (Tools.swift).
  var aimed = Set<NSString>(), aiming: Timer?
  init(_ web: NSView, _ editor: EditorView) {
    (self.web, self.editor) = (web, editor)
    super.init(frame: .zero)
    addSubview(editor)
    isHidden = true
    editor.due = { [weak self] in if let self, self.open != 0 { calls?.due(self.open) } }
    editor.places.moved = { [weak self] in if let self, self.open != 0, !self.parked { calls?.moved(self.open) } }
    editor.opened = { [weak self] target in
      guard let self, self.open != 0 else { return }
      send(target.message) { calls?.opened(self.open, $0, $1) }
    }
    editor.attach = { [weak self] what, done in
      guard let self, self.open != 0 else { return done([]) }
      self.asks += 1
      self.asked[self.asks] = done
      let data: Data, picture: Bool
      switch what {
      case .files(let urls): (data, picture) = (json(urls.map(\.path)), false)
      case .image(let png): (data, picture) = (png, true)
      }
      send(data) { calls?.attach(self.open, self.asks, picture, $0, $1) }
    }
    editor.shortcut = { [weak self] e in
      guard let self else { return }
      // (what the page opens for it takes the keyboard before it says it lies over the article)
      if let v = self.window?.firstResponder as? NSView { self.gave = (v, ProcessInfo.processInfo.systemUptime) }
      self.web?.keyDown(with: e)
    }
    equip()
    web.superview!.addSubview(self, positioned: .above, relativeTo: web)
    watch = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .leftMouseDown, .rightMouseDown, .leftMouseDragged, .mouseMoved, .scrollWheel, .magnify]) { [weak self] e in
      guard let self else { return e }
      used(e)
      if carrying(e) { return nil }
      return e.type != .scrollWheel || swiped(e) ? e : nil
    }
  }
  required init?(coder: NSCoder) { fatalError() }
  deinit { aiming?.invalidate(); if let watch { NSEvent.removeMonitor(watch) } }
  func used(_ e: NSEvent) {
    guard open != 0, !isHidden, e.window != nil, e.window === window, e.timestamp - told >= 5 || e.timestamp < told else { return }
    let over = e.type == .keyDown ? (window?.firstResponder as? NSView)?.isDescendant(of: self) == true : bounds.contains(convert(e.locationInWindow, from: nil))
    guard over else { return }
    told = e.timestamp
    calls?.active()
  }
  /// False: it isn't the article's.
  func swiped(_ e: NSEvent) -> Bool {
    guard open != 0, !isHidden, e.window != nil, e.window === window else { return true }
    if e.phase == .began { kept = [] }
    // (a gesture stays whose it is wherever the pointer gets to; one that began elsewhere is none of ours)
    guard e.phase != .began && swipes.whose != .text || bounds.contains(convert(e.locationInWindow, from: nil)) else { return true }
    let fold = swipes.feed(x: e.scrollingDeltaX, y: e.scrollingDeltaY, phase: e.phase, momentum: e.momentumPhase) { x in
      editor.tables.grids.contains { g in !g.isHiddenOrHasHiddenAncestor && g.visibleRect.contains(g.convert(e.locationInWindow, from: nil)) && (x > 0 ? g.offset > 0 : g.offset < g.maxOffset) }
    }
    if let fold { say(["kind": "fold", "to": fold]) }
    switch swipes.whose {
    case .unknown: kept.append(e); return false
    case .columns: kept = []; return false
    case .text:
      let first = kept
      kept = []
      first.forEach { window?.sendEvent($0) }
      return true
    }
  }
  /// To the page (`native-opened`): `kind`, and what goes with it.
  func say(_ v: [String: Any]) {
    guard open != 0, let d = try? JSONSerialization.data(withJSONObject: v) else { return }
    send(d) { calls?.opened(open, $0, $1) }
  }
  /// What shows now, for the page (PNG, base64), hidden or not.
  func picture() -> String? {
    guard !away, bounds.width > 0, let rep = bitmapImageRepForCachingDisplay(in: bounds) else { return nil }
    // (the picture is of an article nobody is writing in: no marks)
    editor.text.showMarks()
    // (nor what is there only for whoever has the keyboard)
    editor.dressed?.now()
    effectiveAppearance.performAsCurrentDrawingAppearance { editor.cacheDisplay(in: editor.bounds, to: rep) }
    return rep.representation(using: .png, properties: [:])?.base64EncodedString()
  }
  override var isFlipped: Bool { true }
  /// Where the page's notes (toasts) lie over the article for a moment: nothing of ours is drawn there, so they are seen
  /// whole while the writing goes on. The clicks stay ours, the notes take none.
  var holes: [NSRect] = [] { didSet { if holes != oldValue { cut() } } }
  private func cut() {
    wantsLayer = true
    guard let layer, !holes.isEmpty else { self.layer?.mask = nil; return }
    let mask = layer.mask as? CAShapeLayer ?? CAShapeLayer(), path = CGMutablePath()
    path.addRect(bounds)
    // (one over another would be filled again by the even-odd rule: joined first)
    path.addPath(holes.reduce(CGPath(rect: .null, transform: nil)) { $0.union(CGPath(rect: $1.intersection(bounds), transform: nil)) })
    mask.fillRule = .evenOdd
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    (mask.frame, mask.path) = (bounds, path)
    layer.mask = mask
    CATransaction.commit()
  }

  /// What is being written in: the body, or the cell.
  var writer: NSView { editor.tables.active == nil ? editor.text : editor.tables.cell }
  func attached(_ ask: UInt64, _ files: [AttachedFile]) { asked.removeValue(forKey: ask)?(files) }
  func wants(_ ask: UInt64) -> Bool { asked[ask] != nil }
  /// What is still being kept isn't waited for any more; what is kept is written all the same.
  func giveUp() {
    asked = [:]
    editor.arrivals.giveUp()
  }
  /// Another article is on its way in: nothing meant for the last one gets into it.
  func fresh() {
    _ = letGo(nil, nil)
    asked = [:]
    wonder = nil
    lent = []
    aiming?.invalidate()
    aimed = []
    editor.text.drawings.forgetLinks()
    editor.dressed?.returned()
    editor.arrivals.clear()
    (editor.places.waiting, editor.places.short) = (nil, nil)
  }
  /// The article's attachments: `{name: path}`, null for one that isn't on this Mac.
  func give(_ p: UnsafePointer<UInt8>?, _ n: Int) {
    // (not `read`: to its `String`s two names that differ in how an accent is written are one)
    let all = n == 0 ? nil : try? JSONSerialization.jsonObject(with: Data(UnsafeBufferPointer(start: p, count: n))) as? NSDictionary
    var files: [NSString: URL] = [:], missing = Set<NSString>()
    for (name, path) in all ?? [:] {
      if let path = path as? String { files[name as! NSString] = URL(fileURLWithPath: path) } else { missing.insert(name as! NSString) }
    }
    // (all is drawn again for either)
    if editor.files != files { editor.files = files }
    if editor.missing != missing { editor.missing = missing }
  }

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
    if !holes.isEmpty { cut() }
    editor.scrollBack()
    if focusOnShow && !covered && !covering {
      focusOnShow = false
      window?.makeFirstResponder(writer)
    }
  }
}

func host(_ p: UnsafeMutableRawPointer) -> EditorHost { Unmanaged<EditorHost>.fromOpaque(p).takeUnretainedValue() }
/// Rust's side, each with the number of the article it is about: to be saved; stands still since it was scrolled; something
/// was clicked (`LinkTarget.message`); files to be kept (paths, JSON; or a picture, PNG), answered by `pomelo_editor_attached`.
/// And `active`: somebody is there (at most every five seconds).
private var calls: (
  due: @convention(c) (UInt64) -> Void, moved: @convention(c) (UInt64) -> Void,
  opened: @convention(c) (UInt64, UnsafePointer<UInt8>?, Int) -> Void, attach: @convention(c) (UInt64, UInt64, Bool, UnsafePointer<UInt8>?, Int) -> Void,
  active: @convention(c) () -> Void
)?
private func send(_ d: Data, _ to: (UnsafePointer<UInt8>?, Int) -> Void) { d.withUnsafeBytes { to($0.bindMemory(to: UInt8.self).baseAddress, $0.count) } }
private func json(_ v: some Encodable) -> Data { (try? JSONEncoder().encode(v)) ?? Data() }
func read<T: Decodable>(_ p: UnsafePointer<UInt8>?, _ n: Int) -> T? { n == 0 ? nil : try? JSONDecoder().decode(T.self, from: Data(UnsafeBufferPointer(start: p, count: n))) }

extension LinkTarget {
  /// `{"kind","to"}`; a note by its number.
  var message: Data {
    struct Said: Encodable { var kind: String, to: String?, id: Int?
      init(_ kind: String, _ to: String? = nil, id: Int? = nil) { (self.kind, self.to, self.id) = (kind, to, id) }
    }
    switch self {
    case .url(let s): return json(Said("web", s))
    case .wiki(let s): return json(Said("link", s))
    case .file(let s): return json(Said("file", s))
    case .tag(let s): return json(Said("tag", s))
    case .note(let n): return json(Said("note", id: n))
    }
  }
}

@_cdecl("pomelo_editor_attach")
func editorAttach(
  _ web: UnsafeMutableRawPointer, _ due: @convention(c) (UInt64) -> Void, _ moved: @convention(c) (UInt64) -> Void,
  _ opened: @convention(c) (UInt64, UnsafePointer<UInt8>?, Int) -> Void, _ attach: @convention(c) (UInt64, UInt64, Bool, UnsafePointer<UInt8>?, Int) -> Void,
  _ active: @convention(c) () -> Void
) -> UnsafeMutableRawPointer? {
  let web = Unmanaged<NSView>.fromOpaque(web).takeUnretainedValue()
  guard web.superview != nil else { return nil }
  calls = (due, moved, opened, attach, active)
  let editor = EditorView(EditorDocument(""))
  editor.renders = Renders(webRenderer)
  return Unmanaged.passRetained(EditorHost(web, editor)).toOpaque()
}
/// What the next block of code is in, as it was told last (`{"kind":"lang"}`): once, right after `attach`.
@_cdecl("pomelo_editor_lang")
func editorLang(_ p: UnsafeMutableRawPointer, _ given: UnsafePointer<UInt8>?, _ n: Int) { host(p).editor.text.lang.last = read(given, n) ?? "" }
@_cdecl("pomelo_editor_frame")
func editorFrame(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ x: Double, _ y: Double, _ w: Double, _ h: Double) {
  let hst = host(p)
  if hst.open == open && !hst.parked { hst.lay(NSRect(x: x, y: y, width: w, height: h)) }
}
/// `caret`: a new article's, which takes the keyboard; -1: one there is, at `spot` (JSON, none: the start), `same`: in the text
/// the spot was in. The keyboard stays where it is, unless the article before this one had it.
@_cdecl("pomelo_editor_load")
func editorLoad(
  _ p: UnsafeMutableRawPointer, _ open: UInt64, _ old: UInt64, _ text: UnsafePointer<UInt8>, _ n: Int, _ readOnly: Bool, _ caret: Int,
  _ spot: UnsafePointer<UInt8>?, _ spotN: Int, _ same: Bool, _ given: UnsafePointer<UInt8>?, _ givenN: Int, _ article: Int
) -> Bool {
  let h = host(p)
  guard h.open == old, old == 0 || h.editor.frozen else { return false }
  let hadKeyboard = (h.window?.firstResponder as? NSView)?.isDescendant(of: h) == true
  if hadKeyboard { h.window?.makeFirstResponder(h.web) }
  h.focusOnShow = hadKeyboard || caret >= 0
  h.fresh()
  h.open = open
  h.parked = false
  h.held = nil
  h.gave = nil
  h.covering = false
  h.covered = false
  h.away = true
  h.editor.frozen = true
  h.give(given, givenN)
  h.editor.text.drawings.article = article
  h.editor.load(String(decoding: UnsafeBufferPointer(start: text, count: n), as: UTF8.self))
  h.editor.readOnly = readOnly
  h.editor.frozen = false
  if caret >= 0 { h.editor.restore(Spot(at: caret), same: false, laid: false) }
  else if let s: Spot = read(spot, spotN) { h.editor.restore(s, same: same, laid: false) }
  else { h.editor.restore(Spot(), same: false, laid: false) }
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
  h.covering = false
  h.covered = false
  h.editor.frozen = false
  return true
}
/// `freeze`: 0 as it is, 1 finished and frozen, 2 the same whatever can't be finished (attachments that are kept go in, those
/// still being kept don't). → 0 gone, 1 snapshot, 2 composing.
@_cdecl("pomelo_editor_snap")
func editorSnap(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ freeze: Int32, _ rev: UnsafeMutablePointer<UInt64>, _ n: UnsafeMutablePointer<Int>, _ out: UnsafeMutablePointer<UnsafeMutableRawPointer?>) -> Int32 {
  let h = host(p)
  guard h.open == open else { return 0 }
  if freeze == 2 { h.giveUp(); h.editor.abandon() } else if freeze == 1 && !h.editor.freeze() { return 2 }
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
  guard h.open == open, UInt64(e.document.revision) == rev, !e.pending else { return false }
  // (one that isn't shown now is laid out as it was: it can be asked and scrolled all the same)
  let spot = e.spot(), waiting = e.places.waiting != nil
  let frozen = e.frozen
  e.frozen = true
  e.load(String(decoding: UnsafeBufferPointer(start: text, count: n), as: UTF8.self))
  e.restore(spot, same: false, laid: !waiting)
  e.frozen = frozen
  return true
}
@_cdecl("pomelo_editor_forget")
func editorForget(_ p: UnsafeMutableRawPointer, _ open: UInt64) {
  let h = host(p)
  guard h.open == open else { return }
  h.fresh()
  h.open = 0
  h.focusOnShow = false
  h.parked = false
  h.held = nil
  h.gave = nil
  h.covering = false
  h.covered = false
  h.away = true
  h.editor.frozen = true
  h.editor.load("")
  h.give(nil, 0)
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
  h.covering = false
  h.covered = false
  h.away = true
  if !h.editor.pending {
    h.editor.frozen = true
    if let v = h.window?.firstResponder as? NSView, v.isDescendant(of: h) { h.window?.makeFirstResponder(h.web) }
  }
}
/// Where it is (JSON, malloc'd) and in which revision; null: gone.
@_cdecl("pomelo_editor_spot")
func editorSpot(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ rev: UnsafeMutablePointer<UInt64>) -> UnsafeMutablePointer<CChar>? {
  let h = host(p)
  guard h.open == open else { return nil }
  rev.pointee = UInt64(h.editor.document.revision)
  return strdup(String(decoding: json(h.editor.spot()), as: UTF8.self))
}
@_cdecl("pomelo_editor_files")
func editorFiles(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ given: UnsafePointer<UInt8>?, _ n: Int) {
  let h = host(p)
  if h.open == open { h.give(given, n) }
}
/// Files on their way into the text: 1 some are being kept, 2 some only wait to be written (for what is composed).
@_cdecl("pomelo_editor_waiting")
func editorWaiting(_ p: UnsafeMutableRawPointer, _ open: UInt64) -> Int32 {
  let h = host(p)
  guard h.open == open else { return 0 }
  return (h.editor.arrivals.storing ? 1 : 0) | (h.editor.arrivals.ready ? 2 : 0)
}
/// False: it was given up, or its article is gone.
@_cdecl("pomelo_editor_wants")
func editorWants(_ p: UnsafeMutableRawPointer, _ ask: UInt64) -> Bool { host(p).wants(ask) }
@_cdecl("pomelo_editor_give_up")
func editorGiveUp(_ p: UnsafeMutableRawPointer, _ open: UInt64) {
  let h = host(p)
  if h.open == open { h.giveUp() }
}
/// What was handed over as `ask` is kept (`[{name, image}]`; none: it wasn't).
@_cdecl("pomelo_editor_attached")
func editorAttached(_ p: UnsafeMutableRawPointer, _ ask: UInt64, _ got: UnsafePointer<UInt8>?, _ n: Int) { host(p).attached(ask, read(got, n) ?? []) }
/// A note set into an article reads otherwise now.
@_cdecl("pomelo_editor_forget_notes")
func editorForgetNotes(_ p: UnsafeMutableRawPointer) {
  let e = host(p).editor
  e.renders.forget { $0.kind == .note }
  e.text.drawAnew()
}
/// An encrypted article was in it: nothing of its is to stay, not what was drawn, looked for or put into a link either.
@_cdecl("pomelo_editor_wipe")
func editorWipe(_ p: UnsafeMutableRawPointer) {
  host(p).editor.wipe()
}
@_cdecl("pomelo_editor_free")
func editorFree(_ s: UnsafeMutableRawPointer?) { free(s) }

/// Off: the page's something has it. On: it goes back to where it was, the cell too; not under what lies over the article,
/// then when that goes (`cover`).
@_cdecl("pomelo_editor_focus")
func editorFocus(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ on: Bool) -> Bool {
  let h = host(p)
  guard h.open == open, !h.parked, let w = h.window else { return false }
  h.focusOnShow = on && (h.away || h.covered || h.covering)
  if !on { h.held = nil; h.gave = nil }
  if on { h.editor.dressed?.returned() }
  if h.focusOnShow { return false }
  guard let to: NSView = on ? h.writer : h.web else { return false }
  return w.makeFirstResponder(to) && w.firstResponder === to
}
/// How it looks from now on (`Worn`, JSON).
@_cdecl("pomelo_editor_wear")
func editorWear(_ p: UnsafeMutableRawPointer, _ given: UnsafePointer<UInt8>?, _ n: Int) {
  let h = host(p)
  guard let look: Worn = read(given, n) else { return }
  h.editor.wear(look)
  h.appearance = NSAppearance(named: look.dark ? .darkAqua : .aqua)
}
/// Something of the page's is about to lie over the article: whatever is being composed is finished, a picture of what
/// shows goes to the page (PNG, base64), which says when it is up (`hide`). Asked again meanwhile: another picture, it looks
/// otherwise now. Off: it comes back, with the keyboard if it had it.
@_cdecl("pomelo_editor_cover")
func editorCover(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ on: Bool) -> UnsafeMutablePointer<CChar>? {
  let h = host(p)
  guard h.open == open, !h.parked else { return nil }
  if on {
    guard !h.covered, !h.covering else { return h.picture().flatMap { strdup($0) } }
    let had = h.window?.firstResponder as? NSView
    h.held = had?.isDescendant(of: h) == true ? had : h.gave.flatMap { ProcessInfo.processInfo.systemUptime - $0.1 < 2 ? $0.0 : nil }
    h.gave = nil
    h.editor.finish()
    if h.away {
      h.covered = true
      return nil
    }
    if h.held != nil { h.window?.makeFirstResponder(h.web) }
    h.covering = true
    return h.picture().flatMap { strdup($0) }
  }
  (h.covering, h.covered) = (false, false)
  if !h.away {
    // (what the page wrote may be in another cell than the one that had it)
    if let v = h.held { h.window?.makeFirstResponder(v.isDescendant(of: h) && v !== h.editor.text && v !== h.editor.tables.cell ? v : h.writer) }
    else if h.focusOnShow { h.window?.makeFirstResponder(h.writer) }
    h.focusOnShow = false
  }
  h.held = nil
  h.editor.dressed?.returned()
  return nil
}
@_cdecl("pomelo_editor_hide")
func editorHide(_ p: UnsafeMutableRawPointer, _ open: UInt64) {
  let h = host(p)
  if h.open == open, h.covering { (h.covering, h.covered) = (false, true) }
}
