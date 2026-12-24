// The format bar, the menus and the suggestions (SuggestList.swift) on the editor: when each is there, and where. One place
// looks at how things stand (`now`), once for all that happened in a turn: the selection, the keyboard, the text, the window,
// an edge of the view. The host gives `target` (who changes the text) and takes `asked` and `menuAsked`.
import AppKit

enum BarMode: String {
  /// Fixed at the bottom; over what is selected; not at all.
  case always, select, none
}

final class Bars {
  fileprivate weak var editor: EditorView?
  let dress = Dress()
  /// (weak: it is the editor itself)
  weak var target: FormatTarget? { didSet { later() } }
  /// `attach` and `pin`: the page's.
  var asked: ((BarAction) -> Void)?
  var menuAsked: ((MenuAsk) -> Void)?
  /// 柚子's two rows in the right-click menu.
  var assistOn = true
  var mode = BarMode.none { didSet { if mode != oldValue { now() } } }
  private(set) var docked: FormatBar?
  private(set) var floating: FormatBar?
  let suggests: Suggests
  /// How a menu is opened (the tests only look at it): `at` in the view, y down.
  var open: (NSMenu, NSPoint, NSView) -> Void = { $0.popUp(positioning: nil, at: $1, in: $2) }
  private var waiting = false
  /// A box of the page's was asked for over this: until it is gone (`returned`), or something else is selected, no bar floats
  /// there: it would be in the picture the box lies over.
  private var lent: Place?
  private var watched: [Any] = []
  private weak var window: NSWindow?
  private var focus: NSKeyValueObservation?
  static let room: CGFloat = 80

  fileprivate init(_ e: EditorView) {
    editor = e
    suggests = Suggests(e)
    func on(_ n: Notification.Name, _ of: Any?, _ act: @escaping (Bars) -> Void) {
      watched.append(NotificationCenter.default.addObserver(forName: n, object: of, queue: nil) { [weak self] _ in if let self { act(self) } })
    }
    for v in [e.text, e.tables.cell] as [NSTextView] { on(NSTextView.didChangeSelectionNotification, v) { $0.later() } }
    on(NSView.boundsDidChangeNotification, e.contentView) { $0.follow() }
    on(NSWindow.didResignKeyNotification, nil) { if $0.window?.isKeyWindow == false { $0.suggests.close() } }
  }
  deinit { watched.forEach(NotificationCenter.default.removeObserver) }

  func moved(_ step: TextStep) {
    suggests.moved(step)
    later()
  }
  /// After this turn: in the middle of one the view is behind the text.
  func later() {
    if waiting { return }
    waiting = true
    RunLoop.main.perform(inModes: [.common]) { [weak self] in if self?.waiting == true { self?.now() } }
  }
  func now() {
    waiting = false
    guard let e = editor else { return }
    if window !== e.window {
      window = e.window
      focus = e.window?.observe(\.firstResponder) { [weak self] _, _ in self?.later() }
    }
    dock(e)
    float(e)
    suggests.now()
  }
  func lend() {
    lent = editor?.text.caret
    now()
  }
  func returned() {
    if lent != nil { later() }
    lent = nil
  }
  /// True: it was the list's. (What was typed right before it is looked at first.)
  func key(_ e: NSEvent) -> Bool {
    if waiting { now() }
    return suggests.key(e)
  }
  /// The view was scrolled.
  private func follow() {
    guard let e = editor else { return }
    if floating != nil { place(e) }
    if e.linkBox != nil { later() }
    suggests.place()
  }

  private func made(_ s: FormatBar.Shape, _ e: EditorView) -> FormatBar {
    let b = FormatBar(s, theme: e.theme, dress: dress)
    b.pressed = { [weak self] in self?.press($0, $1) }
    e.addSubview(b, positioned: .above, relativeTo: e.contentView)
    return b
  }
  private func light(_ b: FormatBar, _ e: EditorView) {
    // (what is being composed isn't in the text: nothing is said about it)
    guard !e.pending, !e.frozen else { return }
    let on = { [target] (f: Format) in target?.isOn(f) ?? false }
    b.show(on: { i in
      switch i.does {
      case .format(let f): return on(f)
      case .headings: return (1...6).contains { on(.heading($0)) }
      case .highlights: return FormatMenus.highlights.contains { on(.highlight($0.patch)) }
      case .pin: return b.shape != .floating
      case .more, .attach: return false
      }
    }, can: { [target] i in
      switch i.does {
      case .format(let f): return target?.canFormat(f) ?? false
      case .headings: return target?.canFormat(.heading(1)) ?? false
      case .highlights: return target?.canFormat(.highlight("")) ?? false
      case .more, .attach, .pin: return true
      }
    })
  }

  private func dock(_ e: EditorView) {
    let want: FormatBar.Shape? = mode == .always && !e.readOnly ? .docked(narrow: FormatBar.narrow(e.bounds.width)) : nil
    if docked?.shape != want {
      docked?.removeFromSuperview()
      docked = want.map { made($0, e) }
      e.barRoom = want == nil ? 0 : Self.room
    }
    guard let b = docked else { return }
    let at = FormatBar.dock(FormatBar.size(b.shape), in: e.bounds.size)
    if b.frame != at { b.frame = at }
    // (the box for a link is in the text, under it)
    b.isHidden = e.linkBox.map { $0.superview != nil && e.convert($0.bounds, from: $0).intersects(at) } ?? false
    light(b, e)
  }

  private func float(_ e: EditorView) {
    let input = window?.firstResponder as? NSTextView
    if lent != nil, lent != e.text.caret { lent = nil }
    let show = mode == .select && lent == nil && !e.readOnly && !e.frozen && !e.pending && !e.text.tracking && !e.tables.cell.still && e.linkBox == nil && e.tables.picked == nil
      && (input === e.text || input === e.tables.cell) && input!.selectedRange().length > 0
    guard show else {
      floating?.removeFromSuperview()
      floating = nil
      return
    }
    if floating == nil { floating = made(.floating, e) }
    place(e)
    light(floating!, e)
  }
  private func place(_ e: EditorView) {
    guard let b = floating, let input = window?.firstResponder as? NSTextView, let words = e.rect(input.selectedRange(), input) else { return }
    let at = FormatBar.float(FormatBar.size(.floating), over: words, in: e.bounds, avoid: e.finding ? [e.bar!.frame] : [])
    b.isHidden = at == nil
    if let at, b.frame != at { b.frame = at }
  }

  /// Another theme, or other drawings came.
  func restyle(_ t: Theme) {
    for b in [docked, floating] { b?.restyle(t) }
    suggests.close()
  }

  // MARK: what is pressed

  /// Whatever is being composed goes in first; what can't be finished, or an article that is being left, takes nothing.
  private func act(_ a: BarAction, revision: Int? = nil) {
    guard let e = editor, !e.readOnly, !e.frozen, e.finish(), revision == nil || e.document.revision == revision else { return }
    switch a {
    case .format(let f): target?.format(f)
    case .foldAll(let shut): target?.foldAll(shut)
    case .pastePlain: e.text.pasteAsPlainText(nil)
    case .pasteAsCode: e.text.pasteAsCode()
    case .attach, .pin: asked?(a)
    }
    later()
  }
  private func press(_ i: BarItem, _ b: NSView) {
    guard let e = editor, !e.frozen else { return }
    switch i.does {
    case .format(let f): act(.format(f))
    case .attach: act(.attach)
    case .pin: act(.pin)
    case .headings, .highlights, .more:
      guard e.finish(), let m = menus() else { return }
      let menu = i.does == .headings ? m.headings() : i.does == .highlights ? m.colours() : m.more(narrow: FormatBar.narrow(e.bounds.width))
      pop(menu, FormatMenus.origin(menu.size, button: e.convert(b.bounds, from: b), in: e.bounds.size), e)
    }
  }
  /// A menu may stay open while the page puts another article in: what is chosen then is for nobody.
  private func menus() -> FormatMenus? {
    guard let e = editor else { return nil }
    let revision = e.document.revision
    return FormatMenus(dress: dress, theme: e.theme, can: { [weak target] in target?.canFormat($0) ?? false }, on: { [weak target] in target?.isOn($0) ?? false },
      act: { [weak self] in self?.act($0, revision: revision) },
      ask: { [weak self] a in
        guard let self, let e = editor, !e.readOnly, !e.frozen, e.document.revision == revision else { return }
        menuAsked?(a)
      })
  }
  private func pop(_ menu: NSMenu, _ at: NSPoint, _ e: EditorView) {
    suggests.close()
    // (the host may let go of the editor while it is open)
    withExtendedLifetime((menu, e)) { open(menu, at, e) }
  }

  /// The right-click menu at a place in the text: on what is selected that stays, else the caret goes there first.
  fileprivate func context(_ e: NSEvent) {
    guard let editor, !editor.frozen, editor.finish(), editor.text.pointed(e) else { return }
    let words = editor.text.selectedRange().length > 0
    let menu = editor.readOnly ? FormatMenus.reading(words ? { [weak editor] in editor?.text.copy(nil) } : nil) : menus()!.context(assist: assistOn ? words : nil, plain: editor.text.canPastePlain, code: editor.text.canPasteAsCode)
    pop(menu, editor.convert(e.locationInWindow, from: nil), editor)
  }
}

private var key = 0
extension EditorView {
  /// Made when first asked for: `dressed` is there only then.
  var bars: Bars {
    if let b = dressed { return b }
    let b = Bars(self)
    objc_setAssociatedObject(self, &key, b, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return b
  }
  var dressed: Bars? { objc_getAssociatedObject(self, &key) as? Bars }
  var barMode: BarMode {
    get { dressed?.mode ?? .none }
    set { bars.mode = newValue }
  }
  var assistOn: Bool {
    get { dressed?.assistOn ?? true }
    set { bars.assistOn = newValue }
  }

  /// Around these words of the body or the cell, in here: their first line and their last letter.
  func rect(_ r: NSRange, _ v: NSTextView) -> NSRect? {
    guard let window, NSMaxRange(r) <= v.textStorage!.length else { return nil }
    func box(_ r: NSRange) -> NSRect { convert(window.convertFromScreen(v.firstRect(forCharacterRange: r, actualRange: nil)), from: nil) }
    // (asked for all of a long text it takes its time; no line has as many letters)
    return r.length > 1 ? box(NSRange(location: r.location, length: min(r.length, 1000))).union(box(NSRange(location: NSMaxRange(r) - 1, length: 1))) : box(r)
  }

  // the find bar and the box for a link come and go: the others make room
  override func didAddSubview(_ v: NSView) {
    super.didAddSubview(v)
    if v is FindBar { dressed?.later() }
  }
  override func willRemoveSubview(_ v: NSView) {
    super.willRemoveSubview(v)
    if v is FindBar { dressed?.later() }
  }
  /// The room under a short text is still the text's to click in.
  override func hitTest(_ p: NSPoint) -> NSView? {
    let v = super.hitTest(p)
    return contentInsets.bottom > 0 && (v === self || v === contentView) ? text : v
  }
  /// Whether something that floats over the text is under the mouse.
  func covered(_ e: NSEvent) -> Bool {
    let p = convert(e.locationInWindow, from: nil)
    return subviews.contains { ($0 is FormatBar || $0 is BarCard) && !$0.isHidden && $0.frame.contains(p) }
  }
}

extension EditorTextView {
  /// The caret goes to where a right click is, unless that is on what is selected, or on a preview it is in already. A preview
  /// gets it behind its source, as a click gives it.
  fileprivate func pointed(_ e: NSEvent) -> Bool {
    guard let w = window, w.firstResponder === self || w.makeFirstResponder(self) else { return false }
    let p = convert(e.locationInWindow, from: nil), at = NSPoint(x: p.x - textContainerOrigin.x, y: p.y - textContainerOrigin.y), t = document.parsed
    if selectedRange().length > 0, layout.character(at: at).map({ NSLocationInRange($0, selectedRange()) }) == true { return true }
    document.history.cut()
    if let hit = previewHit(p), hit.lines.upperBound <= t.lines.count {
      let lines = NSUnionRange(t.lineRange(hit.lines.lowerBound), t.lineRange(hit.lines.upperBound - 1))
      if source.location < lines.location || NSMaxRange(source) > NSMaxRange(lines) { go(Place(selection: NSRange(location: NSMaxRange(lines), length: 0))) }
      return true
    }
    guard let d = settledHit(at: p) else { return false }
    // (under a table the article ends with, behind it: only a click writes a line there)
    go(Place(selection: NSRange(location: map.source(d.0), length: 0)))
    return true
  }
  // (a click with ⌃ only asks for `menu(for:)`)
  override func rightMouseDown(with e: NSEvent) { editor?.bars.context(e) }
  override func menu(for e: NSEvent) -> NSMenu? {
    editor?.bars.context(e)
    return nil
  }
}
extension CellTextView {
  override func menu(for e: NSEvent) -> NSMenu? {
    rightMouseDown(with: e)
    return nil
  }
}
extension TableGrid {
  override func menu(for e: NSEvent) -> NSMenu? {
    rightMouseDown(with: e)
    return nil
  }
}
extension BarCard {
  // (a card in the text isn't the text)
  override func rightMouseDown(with e: NSEvent) {}
}
