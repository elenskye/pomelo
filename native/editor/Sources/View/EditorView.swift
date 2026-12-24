// The writing area: a scroll view with the article's text view in it, the column of words in the middle.
import AppKit

final class EditorView: NSScrollView {
  let document: EditorDocument
  let text: EditorTextView
  let tables: Tables
  var theme: Theme { text.styler.theme }
  /// A ⌘ shortcut neither the menu nor the text knows: the page's (⌘K). It never reaches the IME, which would take the letter.
  var shortcut: ((NSEvent) -> Void)?

  var frozen = false { didSet { editingChanged() } }
  var readOnly = false { didSet { editingChanged() } }
  var due: (() -> Void)?
  private var timer: Timer?
  private var revision = 0
  /// (Finding.swift)
  var bar: FindBar?
  var search = Search()
  /// (Links.swift)
  var linkBox: LinkBox? { didSet { dressed?.later() } }
  /// Where a note from 书架 would fall (Carry.swift).
  var gapMark: DropMark?
  /// How much of the window's end the format bar lies over.
  var barRoom: CGFloat = 0 { didSet { if barRoom != oldValue { roomy() } } }
  var pending: Bool { text.pending || tables.cell.pending }

  private func editingChanged() {
    text.isEditable = !frozen && !readOnly
    tables.cell.isEditable = text.isEditable
    text.frozen = frozen
    document.locked = !text.isEditable
    bar?.readOnly = readOnly
    if !text.isEditable {
      linkBox?.dismiss()
      tables.cancelGestures()
      timer?.invalidate(); timer = nil
    }
    dressed?.now()
  }
  func changed() {
    if document.revision != revision { searchAgain() }
    later()
    guard revision != document.revision else { return }
    revision = document.revision
    timer?.invalidate()
    guard text.isEditable else { return }
    timer = Timer(timeInterval: 0.6, repeats: false) { [weak self] _ in self?.saveDue() }
    RunLoop.main.add(timer!, forMode: .common)
  }
  func saveDue() {
    timer?.invalidate()
    timer = nil
    if text.isEditable { due?() }
  }
  func freeze() -> Bool {
    if frozen { return true }
    let responder = window?.firstResponder
    finish()
    if let responder, window?.firstResponder !== responder { window?.makeFirstResponder(responder) }
    guard !pending else { return false }
    arrivals.arrive()
    guard arrivals.isEmpty else { return false }
    frozen = true
    return true
  }
  /// Given up with whatever could not be finished; what only waited for that to be written goes in.
  func abandon() {
    if !frozen || arrivals.ready {
      frozen = false
      finish()
      tables.leave(discard: true)
      arrivals.arrive()
    }
    arrivals.clear()
    frozen = true
  }

  init(_ document: EditorDocument, theme: Theme = Theme()) {
    self.document = document
    text = EditorTextView(document, theme: theme)
    tables = Tables(text)
    super.init(frame: NSRect(x: 0, y: 0, width: theme.width + 120, height: 600))
    hasVerticalScroller = true
    drawsBackground = false
    // (the window's title bar is the page's business)
    automaticallyAdjustsContentInsets = false
    contentInsets = NSEdgeInsets()
    documentView = text
    fit()
    text.stepped = { [weak self] in self?.searchMoved($0); self?.dressed?.moved($0) }
    text.editLink = { [weak self] in self?.askLink($0) }
    text.changed = { [weak self] in self?.changed() }
    text.lostFocus = { [weak self] in self?.saveDue() }
    tables.cell.lostFocus = { [weak self] in self?.saveDue() }
    text.postsFrameChangedNotifications = true
    NotificationCenter.default.addObserver(self, selector: #selector(later), name: NSView.frameDidChangeNotification, object: text)
    NotificationCenter.default.addObserver(self, selector: #selector(windowLostFocus(_:)), name: NSWindow.didResignKeyNotification, object: nil)
    contentView.postsBoundsChangedNotifications = true
    NotificationCenter.default.addObserver(self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification, object: contentView)
  }
  /// What came into the window is drawn first.
  @objc private func scrolled() {
    NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(wantDrawings), object: nil)
    perform(#selector(wantDrawings), with: nil, afterDelay: 0.05)
  }
  /// Esc with nothing of ours to put away is the page's (out of 专心写); the system would offer to complete a word.
  func escaped() {
    if let e = NSApp.currentEvent, e.type == .keyDown { shortcut?(e) }
  }
  @objc private func wantDrawings() { text.wantDrawings() }
  /// (at the end of the turn: asked in the middle of a change the layout isn't done)
  @objc private func later() {
    guard foot != nil else { return }
    NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(footMoved), object: nil)
    perform(#selector(footMoved), with: nil, afterDelay: 0, inModes: [.common])
  }
  @objc private func footMoved() { placeFoot() }
  @objc private func windowLostFocus(_ note: Notification) {
    if note.object as? NSWindow === window { saveDue() }
  }
  required init?(coder: NSCoder) { fatalError() }
  deinit {
    timer?.invalidate()
    search.later?.invalidate()
  }

  override func setFrameSize(_ s: NSSize) {
    if window != nil, s.width != frame.width { text.layout.close() }
    super.setFrameSize(s)
    fit()
    placeBar()
    dressed?.now()
  }
  /// What is being composed goes into the text, in the place it was typed in (another article, a dialog, a save comes next).
  @discardableResult func finish() -> Bool {
    guard tables.cell.endComposing() else { return false }
    text.endComposing()
    return !pending
  }

  /// Another article in the same view. It always takes the old one's place (whoever loads has its text already, or gave it up):
  /// the host has the new one's number by now.
  func load(_ s: String) {
    finish()
    linkBox?.dismiss()
    if finding {
      if bar!.holdsKeys { window?.makeFirstResponder(text) }
      dropFind()
      search.opened = Folding()
    }
    tables.leave(discard: true)
    tables.cancelGestures(resetScroll: true)
    linked(from: [])
    document.load(s)
  }

  /// What draws what the web draws.
  var renders: Renders {
    get { text.drawings.renders }
    set { text.drawings.renders = newValue; text.drawAnew() }
  }
  /// The article's attachments: what each is called → the file. Given with every article.
  var files: [NSString: URL] {
    get { text.drawings.files }
    set {
      text.drawings.files = newValue
      text.drawings.forgetHeads()
      text.drawAnew()
    }
  }
  /// Attachments of the article that aren't on this Mac, by name.
  var missing: Set<NSString> {
    get { text.drawings.missing }
    set {
      text.drawings.missing = newValue
      text.drawAnew()
    }
  }
  /// A link, a note's 「打开」, an attachment, a tag was clicked.
  var opened: ((LinkTarget) -> Void)? {
    get { text.opened }
    set { text.opened = newValue }
  }
  /// Keeps what was pasted or dropped and answers with what it is called now (nothing: refused). Asked by `add`.
  var attach: ((AttachWhat, @escaping ([AttachedFile]) -> Void) -> Void)?
  /// A link's pencil was clicked: the whole `[words](address)`, in the text. Asked for here (`askLink`), beside `pencilRect`.
  var editLink: ((NSRange) -> Void)? {
    get { text.editLink }
    set { text.editLink = newValue }
  }
  /// That link's pencil on the screen; nil: it isn't showing.
  func pencilRect(_ link: NSRange) -> NSRect? {
    guard let window else { return nil }
    if let c = tables.active, NSIntersectionRange(tables.cell.span, link).length > 0 { return tables.cell.pencilFrame(link).map { window.convertToScreen(c.grid.convert(tables.cell.convert($0, to: c.grid).intersection(c.grid.bounds), to: nil)) } }
    return text.pencilFrame(link).map { window.convertToScreen(text.convert($0, to: nil)) }
  }

  /// The lines folded, by where they start in the text. Setting takes those that can be.
  var folds: [Int] {
    get { text.folds }
    set { text.fold(newValue) }
  }
  /// Folds or opens the line `at` is on. False: nothing to fold there.
  @discardableResult func toggleFold(at: Int) -> Bool { text.toggleFold(at: at) }
  /// Every heading, and only them; open: the lists too.
  func foldAll(_ shut: Bool) {
    let p = document.parsed
    text.fold(shut ? p.lines.indices.filter { if case .heading = p.lines[$0].kind { return hiddenLines(p, $0) != nil }; return false }.map { p.starts[$0] } : [])
  }

  /// The text's own shortcuts, whatever the menus say.
  private func own(_ e: NSEvent) -> Bool {
    let input = window?.firstResponder as? NSTextView
    // (nothing the page is to have when it is only read either)
    if let f = formatKey(e) { format(f); return true }
    switch (e.charactersIgnoringModifiers?.lowercased(), e.modifierFlags.intersection([.command, .shift, .option, .control])) {
    case ("v", [.command, .option, .shift]): input?.pasteAsPlainText(nil)
    case ("f", .command): find()
    case ("f", [.command, .option]): find(replace: !readOnly)
    case ("g", .command): findNext(true)
    case ("g", [.command, .shift]): findNext(false)
    default: return false
    }
    return true
  }
  /// True: it was one of those.
  func gaveAway(_ e: NSEvent) -> Bool {
    if dressed?.key(e) == true { return true }
    if own(e) { return true }
    guard let shortcut, e.modifierFlags.contains(.command), let c = e.charactersIgnoringModifiers?.unicodeScalars.first, (0x21...0x7E).contains(c.value) else { return false }
    // the text's own, when they have nothing to do (their menu items are off then): not the page's either
    if "zxcva".contains(e.charactersIgnoringModifiers?.lowercased() ?? "") { return true }
    guard finish() else { return true }
    shortcut(e)
    return true
  }

  /// The words' column keeps its width; the room left over is on both sides.
  func fit() {
    let side = max(20, ((contentSize.width - theme.width - theme.gutter) / 2).rounded())
    if text.textContainerInset.width != side { text.textContainerInset = NSSize(width: side, height: 10) }
    // (put in before the view has its height, the text would hang above the top)
    if text.frame.origin != .zero { text.setFrameOrigin(.zero) }
    // (the bar's room is the window's, not a short text's; the chips' is under it)
    let high = max(0, contentSize.height - barRoom)
    text.minSize = NSSize(width: 0, height: high)
    if text.frame.width != contentSize.width { text.setFrameSize(NSSize(width: contentSize.width, height: max(text.frame.height, high))) }
    tables.resize()
  }
}
