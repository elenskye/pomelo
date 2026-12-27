// The find bar, floating over the article, and what it shares with the link box (LinkBox.swift): a card, one-line boxes with
// an editor and an undo of their own, icon buttons. Hardly any words: a button's name is its tool tip and its accessibility
// label. The bar only asks its target; the wiring places it, hides it (findClosed) and gives the keyboard back.
// While something is being composed, keys are the input method's and nothing is looked for until it is in.
// open() with words in the box asks for them again (findChanged), so what is lit is never left over from before.
import AppKit

protocol FindBarTarget: AnyObject {
  /// Typed: look again, light all, go to the nearest from where the caret was.
  func findChanged(_ query: String)
  func findStep(_ forward: Bool)
  /// The current one, then on to the next.
  func findReplace(_ with: String)
  func findReplaceAll(_ with: String)
  func findClosed()
}

private func oneLine(_ s: String) -> String {
  s.replacingOccurrences(of: "\r\n", with: " ").components(separatedBy: .newlines).joined(separator: " ")
}

/// A box's own field editor: its own undo, one line only, the clipboard given to it.
class BarEditor: NSTextView {
  var board = NSPasteboard.general
  // (made when asked for: `init(frame:)` goes by way of the other init, what is made in it would be made twice, one never let go)
  private(set) lazy var history = UndoManager()
  var changed: (() -> Void)?
  /// Return, Esc and Tab, when nothing is being composed.
  var key: ((NSEvent) -> Bool)?
  var left: (() -> Void)?
  override var undoManager: UndoManager? { history }

  override func keyDown(with e: NSEvent) {
    if !hasMarkedText(), key?(e) == true { return }
    super.keyDown(with: e)
  }
  // (their keys are dealt with above; one an input method let through while composing must not end the editing)
  override func doCommand(by s: Selector) {
    if [#selector(insertNewline(_:)), #selector(insertLineBreak(_:)), #selector(insertNewlineIgnoringFieldEditor(_:)), #selector(insertTab(_:)), #selector(insertBacktab(_:)), #selector(cancelOperation(_:)), #selector(complete(_:))].contains(s) { return }
    super.doCommand(by: s)
  }
  override func insertText(_ string: Any, replacementRange: NSRange) {
    super.insertText(oneLine((string as? NSAttributedString)?.string ?? string as? String ?? ""), replacementRange: replacementRange)
  }
  override func readSelection(from board: NSPasteboard, type: NSPasteboard.PasteboardType) -> Bool {
    guard let s = board.string(forType: .string) else { return false }
    insertText(s, replacementRange: selectedRange())
    return true
  }
  override func didChangeText() {
    super.didChangeText()
    changed?()
  }
  override func unmarkText() {
    super.unmarkText()
    changed?()
  }
  override func resignFirstResponder() -> Bool {
    let ok = super.resignFirstResponder()
    if ok { left?() }
    return ok
  }

  func dropComposition() {
    setMarkedText("", selectedRange: NSRange(location: 0, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0))
    super.unmarkText()
    inputContext?.discardMarkedText()
  }
  @objc func undo(_ sender: Any?) {
    if hasMarkedText() { return dropComposition() }
    if history.canUndo { history.undo() }
    changed?() // (undoing tells no one by itself)
  }
  @objc func redo(_ sender: Any?) {
    if hasMarkedText() || !history.canRedo { return }
    history.redo()
    changed?()
  }
  override func copy(_ sender: Any?) {
    let r = selectedRange()
    guard r.length > 0 else { return }
    board.clearContents()
    board.setString((string as NSString).substring(with: r), forType: .string)
  }
  override func cut(_ sender: Any?) {
    guard selectedRange().length > 0 else { return }
    copy(sender)
    insertText("", replacementRange: selectedRange())
  }
  // (the menu's: the article's, not the system's find panel)
  override func performFindPanelAction(_ sender: Any?) { editor?.findAction(sender) }
  override func performTextFinderAction(_ sender: Any?) { editor?.findAction(sender) }
  override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
    [#selector(performFindPanelAction(_:)), #selector(performTextFinderAction(_:))].contains(item.action) ? editor?.canFind(item) ?? false : super.validateUserInterfaceItem(item)
  }
  override func paste(_ sender: Any?) { _ = readSelection(from: board, type: .string) }

  /// ⌘Z ⇧⌘Z ⌘A ⌘C ⌘V ⌘X are this box's, whatever the menus say. True: it was one.
  func command(_ e: NSEvent) -> Bool {
    let f = e.modifierFlags.intersection([.command, .shift, .option, .control])
    let c = e.charactersIgnoringModifiers?.lowercased() ?? ""
    if f == [.command, .shift], c == "z" { redo(nil); return true }
    guard f == .command else { return false }
    switch c {
    case "z": undo(nil)
    case "a": selectAll(nil)
    case "c": copy(nil)
    case "v": paste(nil)
    case "x": cut(nil)
    default: return false
    }
    return true
  }
}

private final class BarCell: NSTextFieldCell {
  var pen = NSColor.textColor
  lazy var editor: BarEditor = {
    let e = BarEditor(frame: .zero)
    e.isFieldEditor = true
    e.allowsUndo = true
    e.isRichText = false
    e.drawsBackground = false
    e.isContinuousSpellCheckingEnabled = false
    e.isAutomaticSpellingCorrectionEnabled = false
    e.isAutomaticTextReplacementEnabled = false
    e.isAutomaticQuoteSubstitutionEnabled = false
    e.isAutomaticDashSubstitutionEnabled = false
    return e
  }()
  override func fieldEditor(for controlView: NSView) -> NSTextView? { editor }
  override func setUpFieldEditorAttributes(_ text: NSText) -> NSText {
    let t = super.setUpFieldEditorAttributes(text)
    (t as? NSTextView)?.insertionPointColor = pen
    (t as? NSTextView)?.drawsBackground = false
    return t
  }
}

final class BarField: NSTextField {
  override class var cellClass: AnyClass? {
    get { BarCell.self }
    set {}
  }
  var editor: BarEditor { (cell as! BarCell).editor }
  /// The caret's.
  var pen: NSColor {
    get { (cell as! BarCell).pen }
    set { (cell as! BarCell).pen = newValue; editor.insertionPointColor = newValue }
  }
  var value: String { currentEditor() == nil ? stringValue : editor.string }
  var composing: Bool { currentEditor() != nil && editor.hasMarkedText() }

  convenience init(_ name: String, theme: Theme) {
    self.init(frame: .zero)
    isEditable = true
    isSelectable = true
    isBordered = false
    drawsBackground = false
    focusRingType = .none
    usesSingleLineMode = true
    cell?.isScrollable = true
    cell?.wraps = false
    font = theme.body(13)
    textColor = theme.text
    pen = theme.pen
    setAccessibilityLabel(name)
  }
  @objc(undoManagerForTextView:) func undoManager(for view: NSTextView) -> UndoManager? { editor.history }

  /// New words from outside: nothing of the old ones to undo.
  func set(_ s: String) {
    abortEditing()
    stringValue = oneLine(s)
    editor.history.removeAllActions()
  }
  func focus() {
    window?.makeFirstResponder(self)
    if currentEditor() != nil { editor.selectAll(nil) }
  }
}

/// The card both float as: rounded, a thin edge, a light shadow, the boxes drawn on it.
class BarCard: NSView {
  var theme: Theme
  var boxes: [NSRect] = []
  override var isFlipped: Bool { true }

  init(theme: Theme, size: NSSize) {
    self.theme = theme
    super.init(frame: NSRect(origin: .zero, size: size))
    wantsLayer = true
    let s = NSShadow()
    s.shadowColor = NSColor.black.withAlphaComponent(0.18)
    s.shadowBlurRadius = 8
    s.shadowOffset = NSSize(width: 0, height: -2)
    shadow = s
  }
  required init?(coder: NSCoder) { fatalError() }

  override func draw(_ dirty: NSRect) {
    let card = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 12, yRadius: 12)
    theme.card.setFill()
    card.fill()
    theme.muted.withAlphaComponent(0.3).setStroke()
    card.lineWidth = 1
    card.stroke()
    theme.code.setFill()
    for b in boxes where !b.isEmpty { NSBezierPath(roundedRect: b, xRadius: 7, yRadius: 7).fill() }
  }
  // a click on the card is not one on the article under it
  override func mouseDown(with e: NSEvent) {}

  /// Whether the keyboard is in here.
  var holdsKeys: Bool { (window?.firstResponder as? NSView)?.isDescendant(of: self) == true }

  func icon(_ symbol: String) -> NSImageView {
    let v = NSImageView()
    v.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: 12, weight: .medium))
    v.contentTintColor = theme.muted
    addSubview(v)
    return v
  }
  func button(_ symbol: String, _ name: String, _ action: Selector, size: CGFloat = 12) -> NSButton {
    let b = NSButton()
    b.isBordered = false
    b.imagePosition = .imageOnly
    b.image = NSImage(systemSymbolName: symbol, accessibilityDescription: name)?.withSymbolConfiguration(.init(pointSize: size, weight: .medium))
    b.contentTintColor = theme.muted
    b.toolTip = name
    b.setAccessibilityLabel(name)
    b.refusesFirstResponder = true
    b.target = self
    b.action = action
    addSubview(b)
    return b
  }
  /// A field in the middle of its box, `trailing` left free at the right.
  func place(_ field: BarField, in box: NSRect, trailing: CGFloat = 0) {
    let h = ceil(field.cell!.cellSize.height)
    field.frame = NSRect(x: box.minX + 5, y: box.minY + ((box.height - h) / 2).rounded(), width: max(0, box.width - 10 - trailing), height: h)
  }
}

final class FindBar: BarCard {
  weak var target: FindBarTarget?
  /// Nothing to replace in what cannot be written.
  var readOnly = false {
    didSet { if readOnly { expanded = false }; arrange() }
  }
  private(set) var expanded = false
  let query: BarField, replacement: BarField
  let counter = NSTextField(labelWithString: "")
  private(set) var previous: NSButton!, next: NSButton!, more: NSButton!, close: NSButton!, one: NSButton!, all: NSButton!
  private var glass: NSImageView!
  private var asked = ""

  init(theme: Theme, target: FindBarTarget) {
    self.target = target
    query = BarField("查找", theme: theme)
    replacement = BarField("替换为", theme: theme)
    super.init(theme: theme, size: NSSize(width: 300, height: 38))
    glass = icon("magnifyingglass")
    addSubview(query)
    counter.font = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
    counter.alignment = .right
    addSubview(counter)
    previous = button("chevron.up", "上一个", #selector(tapPrevious))
    next = button("chevron.down", "下一个", #selector(tapNext))
    more = button("arrowtriangle.right.fill", "替换", #selector(tapMore), size: 8)
    close = button("xmark", "关闭", #selector(tapClose))
    addSubview(replacement)
    one = button("arrow.2.squarepath", "换这处", #selector(tapOne))
    all = button("checklist", "全部换", #selector(tapAll))
    query.editor.changed = { [weak self] in self?.typed() }
    query.editor.key = { [weak self] e in self?.key(e, inReplacement: false) ?? false }
    replacement.editor.key = { [weak self] e in self?.key(e, inReplacement: true) ?? false }
    arrange()
  }
  required init?(coder: NSCoder) { fatalError() }

  private var height: CGFloat { expanded ? 70 : 38 }
  override var fittingSize: NSSize { NSSize(width: 300, height: height) }
  override func setFrameSize(_ s: NSSize) {
    super.setFrameSize(s)
    if close != nil { arrange() }
  }

  func open(query q: String?, replace: Bool) {
    if let q { query.set(q) }
    expand(replace && !readOnly)
    query.focus()
    asked = query.value
    if !asked.isEmpty { target?.findChanged(asked) } else { counter.stringValue = ""; arrange() }
  }

  /// Other words to look for; the keyboard stays where it is.
  func take(_ q: String) {
    let had = query.currentEditor() != nil
    query.set(q)
    if had { query.focus() }
    asked = query.value
  }

  /// 0: the number goes red.
  func show(count: Int, current: Int?) {
    let says = query.value.isEmpty ? "" : "\(count == 0 ? 0 : current ?? 0)/\(count)"
    if counter.stringValue == says, count > 0 { return }
    counter.stringValue = says
    counter.textColor = count == 0 ? .systemRed : theme.muted
    arrange()
  }

  /// Replacing could not be done: a small shake, nothing said.
  func refused() {
    let a = CAKeyframeAnimation(keyPath: "transform.translation.x")
    a.values = [0, -6, 5, -3, 2, 0]
    a.duration = 0.28
    layer?.add(a, forKey: "refused")
  }

  private func typed() {
    guard !query.composing, query.value != asked else { return }
    asked = query.value
    if asked.isEmpty { counter.stringValue = ""; arrange() }
    target?.findChanged(asked)
  }

  private func expand(_ on: Bool) {
    if !on, replacement.currentEditor() != nil { query.focus() }
    expanded = on
    let h = height
    if frame.height != h {
      var f = frame
      // (it keeps its top where it was put)
      if superview?.isFlipped == false { f.origin.y += f.height - h }
      f.size.height = h
      frame = f
    }
    arrange()
  }

  private func arrange() {
    let w = bounds.width, side: CGFloat = 22
    more.isHidden = readOnly
    for v in [replacement, one!, all!] as [NSView] { v.isHidden = !expanded }
    more.image = NSImage(systemSymbolName: expanded ? "arrowtriangle.down.fill" : "arrowtriangle.right.fill", accessibilityDescription: "替换")?.withSymbolConfiguration(.init(pointSize: 8, weight: .medium))
    let right = [previous!, next!] + (readOnly ? [] : [more!]) + [close!]
    let start = w - 6 - side * CGFloat(right.count)
    for (i, b) in right.enumerated() { b.frame = NSRect(x: start + side * CGFloat(i), y: 8, width: side, height: side) }
    glass.frame = NSRect(x: 8, y: 11, width: 16, height: 16)
    let box = NSRect(x: 28, y: 6, width: max(0, start - 4 - 28), height: 26)
    let below = box.offsetBy(dx: 0, dy: 32)
    let count = counter.stringValue.isEmpty ? 0 : ceil(counter.attributedStringValue.size().width) + 6
    place(query, in: box, trailing: count)
    counter.frame = NSRect(x: box.maxX - count - 5, y: box.minY + 6, width: count, height: 14)
    place(replacement, in: below)
    one.frame = NSRect(x: start, y: 40, width: side, height: side)
    all.frame = NSRect(x: start + side, y: 40, width: side, height: side)
    boxes = expanded ? [box, below] : [box]
    needsDisplay = true
  }

  private func replace(all: Bool) {
    guard !readOnly, !query.composing, !replacement.composing else { return }
    if all { target?.findReplaceAll(replacement.value) } else { target?.findReplace(replacement.value) }
  }

  private func key(_ e: NSEvent, inReplacement: Bool) -> Bool {
    let shift = e.modifierFlags.contains(.shift)
    switch e.keyCode {
    case 36, 76:
      if inReplacement { replace(all: false) } else { target?.findStep(!shift) }
    case 53: target?.findClosed()
    case 48:
      if expanded { (inReplacement ? query : replacement).focus() }
    default: return false
    }
    return true
  }

  override func performKeyEquivalent(with e: NSEvent) -> Bool {
    let inReplacement = replacement.currentEditor() != nil && window?.firstResponder === replacement.editor
    guard !isHidden, holdsKeys, e.modifierFlags.contains(.command) else { return super.performKeyEquivalent(with: e) }
    let field = inReplacement ? replacement : query
    let f = e.modifierFlags.intersection([.command, .shift, .option, .control])
    let c = e.charactersIgnoringModifiers?.lowercased() ?? ""
    if c == "g", f.subtracting(.shift) == .command {
      if !field.composing { target?.findStep(!f.contains(.shift)) }
    } else if c == "f", f == .command {
      if !field.composing { query.focus() }
    } else if c == "f", f == [.command, .option] {
      if !field.composing, !readOnly { expand(true) }
    } else if e.keyCode == 36 || e.keyCode == 76, f == [.command, .option] {
      if inReplacement { replace(all: true) }
    } else if !field.editor.command(e) {
      return super.performKeyEquivalent(with: e)
    }
    return true
  }

  @objc private func tapPrevious() { target?.findStep(false) }
  @objc private func tapNext() { target?.findStep(true) }
  @objc private func tapMore() { expand(!expanded) }
  @objc private func tapClose() { target?.findClosed() }
  @objc private func tapOne() { replace(all: false) }
  @objc private func tapAll() { replace(all: true) }
}
