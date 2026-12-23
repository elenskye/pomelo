// The active cell uses TextKit; its source range and history belong to the document.
import AppKit

/// The text view of the cell being written. Same bargain as the body: the system types, the document is told once nothing is
/// being composed, and the history is the document's.
final class CellTextView: NSTextView {
  let document: EditorDocument
  weak var tables: Tables?
  private let theme: Theme
  private(set) var at: CellPlace?
  /// Its words in the text, and how they read.
  private(set) var span = NSRange()
  private var text = CellText("")
  private var before: Place?
  private var edited: (old: NSRange, new: NSRange)?
  private var ours = 0
  private var typing = 0
  private var dropping = false
  /// (the document is told, and shows the cell again before it returns)
  private var settling = false
  var log: ((String) -> Void)?
  lazy var board = NSPasteboard.general
  var lostFocus: (() -> Void)?
  /// Something of it isn't in the text yet.
  var pending: Bool { at != nil && (hasMarkedText() || before != nil || !same(string, text.words)) }
  override func shouldChangeText(in r: NSRange, replacementString s: String?) -> Bool {
    guard isEditable, super.shouldChangeText(in: r, replacementString: s) else { return false }
    if ours == 0, at != nil, let s {
      if before == nil { before = place }
      let delta = s.utf16.count - r.length
      if let e = edited {
        let from = min(e.new.location, r.location), to = max(NSMaxRange(e.new), NSMaxRange(r))
        edited = (NSRange(location: from, length: e.old.length + e.new.location - from + to - NSMaxRange(e.new)),
                  NSRange(location: from, length: to - from + delta))
      } else {
        edited = (r, NSRange(location: r.location, length: s.utf16.count))
      }
    }
    return true
  }
  override func performDragOperation(_ sender: NSDraggingInfo) -> Bool { isEditable && super.performDragOperation(sender) }

  init(_ d: EditorDocument, _ theme: Theme) {
    (document, self.theme) = (d, theme)
    let storage = NSTextStorage(), layout = NSLayoutManager()
    storage.addLayoutManager(layout)
    let box = NSTextContainer(size: NSSize(width: 100, height: CGFloat.greatestFiniteMagnitude))
    box.lineFragmentPadding = 0
    box.widthTracksTextView = true
    layout.addTextContainer(box)
    super.init(frame: .zero, textContainer: box)
    isRichText = false
    allowsUndo = false
    isAutomaticQuoteSubstitutionEnabled = false
    isAutomaticDashSubstitutionEnabled = false
    isAutomaticTextReplacementEnabled = false
    isAutomaticSpellingCorrectionEnabled = false
    isContinuousSpellCheckingEnabled = false
    smartInsertDeleteEnabled = false
    inlinePredictionType = .no
    writingToolsBehavior = .none
    drawsBackground = false
    textContainerInset = NSSize(width: 0, height: 3)
  }
  required init?(coder: NSCoder) { fatalError() }
  override init(frame: NSRect, textContainer: NSTextContainer?) { fatalError() }

  /// (while composing: where that began — what is composed has no place in the text yet)
  var place: Place {
    if let before { return before }
    let n = text.words.utf16.count, s = selectedRange(), from = min(s.location, n)
    let r = text.source(NSRange(location: from, length: min(NSMaxRange(s), n) - from))
    return Place(selection: NSRange(location: span.location + r.location, length: r.length), cell: at)
  }

  /// It is this cell, and nothing but what was written in it changed the text since: its own idea of where the words end is
  /// the better one (spaces at their end count).
  func holds(_ c: CellPlace) -> Bool { at == c && (settling || revision == document.revision) }
  private var revision = -1
  /// What was just written reads otherwise than it was typed (`<br>` is a break).
  func again() { if let c = at, !same(string, text.words) { load(c, span) } }
  func forget() {
    (at, before, edited) = (nil, nil, nil)
    span = NSRange()
  }

  func load(_ c: CellPlace, _ s: NSRange) {
    at = c
    span = s
    revision = document.revision
    text = CellText(document.text.substring(with: s))
    ours += 1
    let look = TableGrid.attributes(theme, head: c.row == 0, align: tables?.alignment(c))
    if !same(string, text.words) { textStorage!.setAttributedString(NSAttributedString(string: text.words, attributes: look)) }
    else if textStorage!.length > 0 { textStorage!.setAttributes(look, range: NSRange(location: 0, length: textStorage!.length)) }
    typingAttributes = look
    ours -= 1
    before = nil
    edited = nil
  }
  func pick(_ r: NSRange?) {
    let n = textStorage!.length
    ours += 1
    if let r {
      let a = min(n, text.display(r.location - span.location)), b = min(n, text.display(NSMaxRange(r) - span.location))
      setSelectedRange(NSRange(location: a, length: max(0, b - a)))
    } else {
      setSelectedRange(NSRange(location: 0, length: n))
    }
    ours -= 1
  }

  override func setSelectedRanges(_ r: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
    super.setSelectedRanges(r, affinity: affinity, stillSelecting: stillSelecting)
    if ours == 0, typing == 0, !hasMarkedText() { document.history.cut(); tables?.body.goalX = nil; tables?.revealCaret() }
  }

  private func system(_ run: () -> Void) {
    let marked = hasMarkedText()
    if before == nil { before = place }
    typing += 1
    run()
    typing -= 1
    settle()
    if marked || hasMarkedText() { tables?.resize() }
  }
  /// What changed in the cell, and only that, into the text.
  @discardableResult func settle() -> Bool {
    if settling { return true }
    if at == nil { before = nil; edited = nil; return true }
    guard !dropping, !hasMarkedText(), let c = at else { return false }
    let was = before ?? place
    let new = string as NSString, old = text.words as NSString
    if same(string, text.words) { before = nil; edited = nil; return true }
    guard !document.locked, revision == document.revision else { return false }
    let p = document.parsed
    var (a, b) = common(old, new)
    if let e = edited, e.old.location == e.new.location,
      NSMaxRange(e.old) <= old.length, NSMaxRange(e.new) <= new.length,
      same(old.substring(to: e.old.location), new.substring(to: e.new.location)),
      same(old.substring(from: NSMaxRange(e.old)), new.substring(from: NSMaxRange(e.new))) {
      (a, b) = (e.old.location, old.length - NSMaxRange(e.old))
    }
    let line = p.lineIndex(at: min(span.location, p.string.length)), start = p.starts[line]
    let gone = text.source(NSRange(location: a, length: old.length - a - b))
    let inLine = { (r: NSRange) in NSRange(location: r.location - start, length: r.length) }
    let caret = selectedRange().location
    // the text must still have, right there, the words this began from
    guard NSMaxRange(span) <= NSMaxRange(p.lineRange(line)), same(CellText(p.string.substring(with: span)).words, text.words),
      let w = cellWrite(p.string.substring(with: p.lineRange(line)) as NSString, c.column, span: inLine(span), gone: NSRange(location: span.location - start + gone.location, length: gone.length), put: new.substring(with: NSRange(location: a, length: new.length - a - b)), words: string)
    else {
      log?("cell \(c): \(string.debugDescription) can't be written")
      // (its words stay where they are to be seen; nothing takes this cell away meanwhile)
      before = was
      return false
    }
    before = nil
    edited = nil
    span = NSRange(location: start + w.span.location, length: w.span.length)
    let line2 = (p.string.substring(with: p.lineRange(line)) as NSString).replacingCharacters(in: w.range, with: w.text) as NSString
    text = CellText(line2.substring(with: w.span))
    let to = span.location + text.at[min(caret, text.at.count - 1)]
    settling = true
    defer { (settling, revision) = (false, document.revision) }
    document.edit(TextEdit(range: NSRange(location: start + w.range.location, length: w.range.length), text: w.text, selection: NSRange(location: to, length: 0)), a + b == new.length ? .delete : .type, before: was, cell: c)
    return !pending
  }

  /// (see EditorTextView)
  @discardableResult func endComposing() -> Bool {
    let marked = hasMarkedText()
    if marked {
      unmarkText()
      inputContext?.discardMarkedText()
    }
    let ok = settle()
    if marked { tables?.resize() }
    return ok
  }

  override func insertText(_ s: Any, replacementRange r: NSRange) {
    guard isEditable else { return }
    let replace = tables?.picked != nil
    if replace { tables?.replacePick() }
    system { super.insertText(s, replacementRange: replace ? NSRange(location: NSNotFound, length: 0) : r) }
  }
  override func setMarkedText(_ s: Any, selectedRange a: NSRange, replacementRange r: NSRange) {
    guard isEditable else { return }
    if typing == 0, hasMarkedText(), ((s as? NSAttributedString)?.string ?? s as? String ?? "").isEmpty { return emptied { super.setMarkedText(s, selectedRange: a, replacementRange: r) } }
    let replace = tables?.picked != nil
    if replace { tables?.replacePick() }
    system { super.setMarkedText(s, selectedRange: a, replacementRange: replace ? NSRange(location: NSNotFound, length: 0) : r) }
  }
  override func unmarkText() { system { super.unmarkText() } }
  override func didChangeText() {
    super.didChangeText()
    if typing == 0, ours == 0 { settle() }
  }

  /// ⌘Z while composing: only what is being composed goes.
  private func dropComposition() {
    emptied { inputContext?.discardMarkedText() }
    document.history.cut()
  }
  /// (see EditorTextView)
  private func emptied(_ run: () -> Void) {
    guard let was = before, let c = at else { return }
    (typing, dropping) = (typing + 1, true)
    run()
    if hasMarkedText() { super.unmarkText() }
    load(c, span)
    pick(was.selection)
    (typing, dropping) = (typing - 1, false)
    tables?.resize()
  }
  @objc func undo(_ sender: Any?) {
    guard isEditable else { return }
    if hasMarkedText() { return dropComposition() }
    guard settle() else { return }
    tables?.cancelGestures()
    document.undo()
  }
  @objc func redo(_ sender: Any?) {
    guard isEditable else { return }
    if hasMarkedText() { return }
    guard settle() else { return }
    tables?.cancelGestures()
    document.redo()
  }
  override func resignFirstResponder() -> Bool {
    if typing == 0, !endComposing() { return false }
    let ok = super.resignFirstResponder()
    if ok { lostFocus?() }
    return ok
  }
  override func validateUserInterfaceItem(_ i: NSValidatedUserInterfaceItem) -> Bool {
    switch i.action {
    case #selector(undo(_:)): return hasMarkedText() || document.history.canUndo
    case #selector(redo(_:)): return !hasMarkedText() && document.history.canRedo
    case #selector(copy(_:)), #selector(cut(_:)): return tables?.picked != nil || super.validateUserInterfaceItem(i)
    default: return super.validateUserInterfaceItem(i)
    }
  }

  /// How high its row must be; `column`: in one that wide.
  func measuredHeight(_ column: CGFloat? = nil) -> CGFloat {
    guard let layoutManager, let textContainer else { return theme.lineHeight() + 6 }
    if let column, abs(column - TableGrid.pad * 2 - bounds.width) > 0.5 {
      let (storage, layout, container) = TableMeasure.layout(string, width: column, attributes: TableGrid.attributes(theme, head: at?.row == 0))
      return withExtendedLifetime(storage) { max(theme.lineHeight(), layout.usedRect(for: container).height, layout.extraLineFragmentUsedRect.maxY) } + 6
    }
    layoutManager.ensureLayout(for: textContainer)
    return max(theme.lineHeight(), layoutManager.usedRect(for: textContainer).height, layoutManager.extraLineFragmentUsedRect.maxY) + 6
  }
  func glyph(_ at: Int, _ len: Int) -> NSRect {
    guard let layoutManager, let textContainer else { return .zero }
    let start = min(max(0, at), textStorage!.length)
    let r = NSRange(location: start, length: min(max(0, len), textStorage!.length - start))
    let g = layoutManager.glyphRange(forCharacterRange: r, actualCharacterRange: nil)
    return layoutManager.boundingRect(forGlyphRange: g, in: textContainer).offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
  }
  func placeVertically(x: CGFloat, down: Bool) {
    guard let body = tables?.body else { return }
    let p = convert(NSPoint(x: x + body.textContainerOrigin.x, y: 0), from: body)
    let y = down ? textContainerOrigin.y + theme.lineHeight() / 2 : measuredHeight() - 3 - theme.lineHeight() / 2
    setSelectedRange(NSRange(location: characterIndexForInsertion(at: NSPoint(x: p.x, y: y)), length: 0))
  }
  func caretPoint(_ at: Int) -> NSPoint {
    guard let lm = layoutManager, let container = textContainer else { return .zero }
    lm.ensureLayout(for: container)
    if at >= textStorage!.length, lm.extraLineFragmentRect.height > 0 {
      return NSPoint(x: lm.extraLineFragmentUsedRect.minX + textContainerOrigin.x, y: lm.extraLineFragmentRect.midY + textContainerOrigin.y)
    }
    guard textStorage!.length > 0 else { return .zero }
    let g = lm.glyphIndexForCharacter(at: min(at, textStorage!.length - 1))
    let rect = lm.lineFragmentRect(forGlyphAt: g, effectiveRange: nil)
    let x = at == textStorage!.length ? lm.boundingRect(forGlyphRange: NSRange(location: g, length: 1), in: container).maxX : rect.minX + lm.location(forGlyphAt: g).x
    return NSPoint(x: x + textContainerOrigin.x, y: rect.midY + textContainerOrigin.y)
  }
  private func vertical(_ down: Bool) {
    guard let t = tables else { return }
    t.clearPick()
    let body = t.body
    let current = caretPoint(down ? NSMaxRange(selectedRange()) : selectedRange().location)
    let x = body.goalX ?? (convert(current, to: body).x - body.textContainerOrigin.x)
    let y = current.y + (down ? theme.lineHeight() : -theme.lineHeight())
    if y >= 3 && y < measuredHeight() - 3 {
      let local = convert(NSPoint(x: x + body.textContainerOrigin.x, y: 0), from: body)
      setSelectedRange(NSRange(location: characterIndexForInsertion(at: NSPoint(x: local.x, y: y)), length: 0))
    } else { t.vertical(down, x: x) }
    body.goalX = x
  }
  override func moveUp(_ sender: Any?) { vertical(false) }
  override func moveDown(_ sender: Any?) { vertical(true) }
  override func moveLeft(_ sender: Any?) {
    tables?.clearPick()
    if selectedRange().length == 0 && selectedRange().location == 0 { tables?.horizontal(false) }
    else { super.moveLeft(sender) }
  }
  override func moveRight(_ sender: Any?) {
    tables?.clearPick()
    if selectedRange().length == 0 && selectedRange().location == textStorage!.length { tables?.horizontal(true) }
    else { super.moveRight(sender) }
  }
  override func moveBackward(_ sender: Any?) { moveLeft(sender) }
  override func moveForward(_ sender: Any?) { moveRight(sender) }
  override func deleteBackward(_ sender: Any?) {
    guard isEditable else { return }
    if tables?.picked != nil { return tables?.erasePick() ?? () }
    if selectedRange().length > 0 || selectedRange().location > 0 { super.deleteBackward(sender) }
  }
  override func deleteForward(_ sender: Any?) {
    guard isEditable else { return }
    if tables?.picked != nil { return tables?.erasePick() ?? () }
    if selectedRange().length > 0 || selectedRange().location < textStorage!.length { super.deleteForward(sender) }
  }
  override func cancelOperation(_ sender: Any?) {
    if tables?.picked != nil { tables?.clearPick() }
    else { super.cancelOperation(sender) }
  }
  override func drawInsertionPoint(in rect: NSRect, color: NSColor, turnedOn: Bool) {
    if tables?.picked == nil { super.drawInsertionPoint(in: rect, color: color, turnedOn: turnedOn) }
  }
  private var normalSelection: [NSAttributedString.Key: Any]?
  func showPick(_ picked: Bool) {
    if picked {
      if normalSelection == nil { normalSelection = selectedTextAttributes }
      selectedTextAttributes = [.backgroundColor: NSColor.clear]
    } else if let normalSelection {
      selectedTextAttributes = normalSelection
      self.normalSelection = nil
    }
    needsDisplay = true
  }

  override func keyDown(with e: NSEvent) {
    if e.modifierFlags.contains([.control, .command]), let c = at, let t = tables {
      let op: TableOp?
      switch e.keyCode {
      case 126: op = .rowAbove
      case 125: op = .rowBelow
      case 123: op = .columnLeft
      case 124: op = .columnRight
      case 51: op = e.modifierFlags.contains(.shift) ? .deleteColumn : .deleteRow
      default: op = nil
      }
      if let op { t.change(c, op); return }
    }
    if e.modifierFlags.contains(.command), e.modifierFlags.intersection([.control, .option]).isEmpty {
      switch e.charactersIgnoringModifiers?.lowercased() {
      case "a": selectAll(nil); return
      case "c": copy(nil); return
      case "x": cut(nil); return
      case "v": paste(nil); return
      case "z": if e.modifierFlags.contains(.shift) { redo(nil) } else { undo(nil) }; return
      default: break
      }
    }
    if (enclosingScrollView as? EditorView)?.gaveAway(e) == true { return }
    if !hasMarkedText() { document.keyStart() }
    super.keyDown(with: e)
  }
  override func doCommand(by s: Selector) {
    let ok = endComposing()
    if ok || s == #selector(deleteBackward(_:)) || s == #selector(deleteForward(_:)) { super.doCommand(by: s) }
  }
  override func insertTab(_ s: Any?) { tables?.tab(false) }
  override func insertBacktab(_ s: Any?) { tables?.tab(true) }
  override func insertNewline(_ s: Any?) {
    if NSApp.currentEvent?.type == .keyDown, NSApp.currentEvent?.modifierFlags.contains(.shift) == true { return insertLineBreak(s) }
    tables?.newline()
  }
  override func insertLineBreak(_ s: Any?) { insertText("\n", replacementRange: NSRange(location: NSNotFound, length: 0)) }
  override func insertNewlineIgnoringFieldEditor(_ s: Any?) { insertLineBreak(s) }
  override func paste(_ s: Any?) {
    guard isEditable, let t = board.string(forType: .string) else { return }
    guard endComposing() else { return }
    document.history.cut()
    insertText(t.split(whereSeparator: \.isNewline).joined(separator: " "), replacementRange: NSRange(location: NSNotFound, length: 0))
    document.history.cut()
  }
  override func pasteAsPlainText(_ s: Any?) { paste(s) }
  override func copy(_ s: Any?) {
    guard endComposing() else { return }
    if tables?.picked != nil { _ = tables?.copyPick() }
    else if selectedRange().length > 0 {
      board.clearContents()
      board.setString((string as NSString).substring(with: selectedRange()), forType: .string)
    }
  }
  override func cut(_ s: Any?) {
    guard isEditable else { return }
    guard endComposing() else { return }
    document.history.cut()
    if let tables, tables.picked != nil {
      if tables.copyPick() { tables.erasePick() }
    } else if selectedRange().length > 0 {
      board.clearContents()
      if board.setString((string as NSString).substring(with: selectedRange()), forType: .string) { deleteBackward(s) }
    }
    document.history.cut()
  }
  override func selectAll(_ s: Any?) {
    guard endComposing() else { return }
    tables?.clearPick()
    super.selectAll(s)
  }
  override func mouseDown(with e: NSEvent) {
    if let grid = superview as? TableGrid { grid.mouseDown(with: e) }
    else { super.mouseDown(with: e) }
  }
  override func rightMouseDown(with e: NSEvent) {
    if let grid = superview as? TableGrid { grid.rightMouseDown(with: e) }
    else { super.rightMouseDown(with: e) }
  }
  override func scrollWheel(with e: NSEvent) {
    if let grid = superview as? TableGrid { grid.scrollWheel(with: e) }
    else { super.scrollWheel(with: e) }
  }
}
