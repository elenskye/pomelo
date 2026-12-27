// The active cell uses TextKit; its source range and history belong to the document.
import AppKit

/// The text view of the cell being written. Same bargain as the body: the system types, the document is told once nothing is
/// being composed, and the history is the document's.
final class CellTextView: NSTextView, NSTextStorageDelegate {
  let document: EditorDocument
  weak var tables: Tables?
  var styler: Styler
  private var theme: Theme { styler.theme }
  let layout = EditorLayout()
  private(set) var at: CellPlace?
  /// Its words in the text, and how they read.
  private(set) var span = NSRange()
  private var text = CellText("")
  private var before: Place?
  private var edited: (old: NSRange, new: NSRange)?
  private var ours = 0
  private var typing = 0
  private var dropping = false
  private var halves = Halves()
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

  init(_ d: EditorDocument, _ styler: Styler) {
    (document, self.styler) = (d, styler)
    (layout.theme, layout.drawings, layout.cell) = (styler.theme, styler.drawings, true)
    let storage = NSTextStorage()
    storage.addLayoutManager(layout)
    let box = NSTextContainer(size: NSSize(width: 100, height: CGFloat.greatestFiniteMagnitude))
    box.lineFragmentPadding = 0
    box.widthTracksTextView = true
    layout.addTextContainer(box)
    super.init(frame: .zero, textContainer: box)
    storage.delegate = self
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
    insertionPointColor = styler.theme.pen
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

  /// The theme is another one (its words are dressed anew by `Tables.came`).
  func restyle() {
    guard at != nil, !hasMarkedText(), textStorage?.length == 0 else { return }
    typingAttributes = plain
    layout.lookAgain()
    caret.again()
  }
  /// It is in no cell: what it had of the last one goes too.
  func wipe() {
    forget()
    text = CellText("")
    halves = Halves()
    ours += 1
    textStorage!.setAttributedString(NSAttributedString())
    ours -= 1
  }

  func load(_ c: CellPlace, _ s: NSRange) {
    at = c
    span = s
    revision = document.revision
    text = CellText(document.text.substring(with: s))
    ours += 1
    if !same(string, text.words) { textStorage!.setAttributedString(NSAttributedString(string: text.words, attributes: plain)) }
    typingAttributes = plain
    ours -= 1
    before = nil
    edited = nil
    dress(new: true)
  }
  /// What is looked for, in it (Finding.swift).
  func light() {
    layout.removeTemporaryAttribute(.backgroundColor, forCharacterRange: NSRange(location: 0, length: textStorage!.length))
    guard let at, let body = tables?.body, same(string, text.words) else { return }
    for h in body.hits(at) {
      let r = h.pencil.flatMap { $0.length > 0 && NSMaxRange($0) <= textStorage!.length && textStorage!.attribute(.pmAtom, at: $0.location, effectiveRange: nil) != nil ? $0 : nil } ?? h.range
      if NSMaxRange(r) <= textStorage!.length { layout.addTemporaryAttribute(.backgroundColor, value: EditorTextView.colour(theme, h.now), forCharacterRange: r) }
    }
  }
  private var plain: [NSAttributedString.Key: Any] { TableGrid.attributes(theme, head: at?.row == 0, align: at.flatMap { tables?.alignment($0) }) }

  // MARK: its look

  /// (the mouse is selecting)
  var still = false { didSet { if oldValue, !still { dress() }; if still != oldValue { editor?.dressed?.later() } } }
  /// While the keyboard is in the box of a link (in the text): it shows as if the caret were in it.
  var looking: Int? { didSet { if looking != oldValue { dress() } } }
  /// As the body's: the marks at the ends of the selection show, the others are hidden. Not while something isn't in the text.
  /// `new`: other words than before, whoever put them here sees to the room they take.
  func dress(new: Bool = false) {
    guard let c = at, textStorage != nil, !still, !hasMarkedText(), before == nil, settling || revision == document.revision, same(string, text.words) else { return }
    let p = document.parsed, i = p.lineIndex(at: min(span.location, p.string.length)), words = NSRange(location: span.location - p.starts[i], length: span.length)
    guard NSMaxRange(words) <= p.lines[i].length else { return }
    let cell = Cell(p.string.substring(with: p.lineRange(i)) as NSString, p.lines[i], words)
    var reveal = Reveal()
    if window?.firstResponder === self, window?.isKeyWindow != false {
      let s = place.selection
      reveal.ends = s.length == 0 ? [s.location] : [s.location, NSMaxRange(s)]
    } else if let looking { reveal.ends = [looking] }
    let look = styler.cell(cell, head: c.row == 0, align: tables?.alignment(c), width: tables?.width(c), reveal: reveal, at: span.location)
    var changed = false
    let high = new ? 0 : measuredHeight()
    ours += 1
    textStorage!.beginEditing()
    look.enumerateAttributes(in: NSRange(location: 0, length: look.length)) { a, r, _ in if textStorage!.put(a, r) { changed = true } }
    textStorage!.endEditing()
    ours -= 1
    light()
    if !new, changed, measuredHeight() != high { tables?.resize() }
  }
  var keys: [RenderKey] {
    var out: [RenderKey] = []
    guard at != nil else { return out }
    textStorage!.enumerateAttribute(.pmAtom, in: NSRange(location: 0, length: textStorage!.length)) { v, _, _ in if case .drawn(let k)? = (v as? AtomBox)?.kind { out.append(k) } }
    return out
  }
  func uses(_ come: Set<Drawings.Come>) -> Bool { keys.contains { come.contains(.render($0)) } }
  /// A place in its words, in the text.
  func source(_ d: Int) -> Int { span.location + text.at[min(d, text.at.count - 1)] }
  func pencilFrame(_ link: NSRange) -> NSRect? {
    var out: NSRect?
    textStorage!.enumerateAttribute(.pmAtom, in: NSRange(location: 0, length: textStorage!.length)) { v, r, stop in
      guard (v as? AtomBox)?.kind == .pencil, NSLocationInRange(source(r.location), link) else { return }
      out = glyph(r.location, 1)
      stop.pointee = true
    }
    return out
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
    dress()
  }

  /// A key moves the caret: out of an atom it goes on the way it came.
  private var moving = false
  /// The end of the selection that stays.
  private var anchor = 0
  private var head: Int { let r = selectedRange(); return r.location == anchor ? NSMaxRange(r) : r.location }
  override func setSelectedRanges(_ r: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
    guard ours == 0, typing == 0, !hasMarkedText(), let s = textStorage, let to = r.first?.rangeValue else { return super.setSelectedRanges(r, affinity: affinity, stillSelecting: stillSelecting) }
    let was = selectedRange()
    let a = s.outside(to.location, moving && to.location != was.location ? to.location > was.location : nil)
    if to.length == 0 || to.location != anchor && NSMaxRange(to) != anchor { anchor = a }
    let b = to.length == 0 ? a : max(a, s.outside(NSMaxRange(to), moving && NSMaxRange(to) != NSMaxRange(was) ? NSMaxRange(to) > NSMaxRange(was) : nil))
    super.setSelectedRanges([NSValue(range: NSRange(location: a, length: b - a))], affinity: affinity, stillSelecting: stillSelecting)
    document.history.cut()
    tables?.body.goalX = nil
    dress()
    tables?.revealCaret()
  }

  private func system(_ run: () -> Void) {
    let marked = hasMarkedText()
    if !marked { typeLike(plain) }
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
    document.edit(TextEdit(range: NSRange(location: start + w.range.location, length: w.range.length), text: w.text, selection: NSRange(location: to, length: 0)), a + b == new.length ? .delete : .type, before: was, cell: c)
    (settling, revision) = (false, document.revision)
    dress()
    return !pending
  }

  /// (see EditorTextView)
  @discardableResult func endComposing() -> Bool {
    endHalf()
    let marked = hasMarkedText()
    if marked {
      unmarkText()
      inputContext?.discardMarkedText()
    }
    let ok = settle()
    if marked { tables?.resize() }
    return ok
  }

  private func endHalf() {
    halves.stand(place, document.revision)
    if let r = halves.end() { insertText("\u{FFFD}", replacementRange: r) }
  }

  override func insertText(_ s: Any, replacementRange r: NSRange) {
    guard isEditable else { return }
    halves.stand(place, document.revision)
    let replace = tables?.picked != nil
    var r = replace ? NSRange(location: NSNotFound, length: 0) : whole(r)
    guard let s = halves.take((s as? NSAttributedString)?.string ?? s as? String ?? "", &r, caret: selectedRange()) else { return }
    if replace { tables?.replacePick() }
    let half = halves
    halves = Halves()
    system { super.insertText(s, replacementRange: r) }
    halves = half
    halves.follow(place, document.revision)
  }
  override func setMarkedText(_ s: Any, selectedRange a: NSRange, replacementRange r: NSRange) {
    guard isEditable else { return }
    if typing == 0, hasMarkedText(), ((s as? NSAttributedString)?.string ?? s as? String ?? "").isEmpty { return emptied { super.setMarkedText(s, selectedRange: a, replacementRange: r) } }
    if !hasMarkedText(), r.location == NSNotFound { endHalf() }
    let replace = tables?.picked != nil
    if replace { tables?.replacePick() }
    system { super.setMarkedText(marked(s), selectedRange: a, replacementRange: replace ? NSRange(location: NSNotFound, length: 0) : whole(r)) }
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
    _ = halves.end()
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
    if ok {
      DispatchQueue.main.async { [weak self] in self?.dress() }
      lostFocus?()
    }
    return ok
  }
  override func validateUserInterfaceItem(_ i: NSValidatedUserInterfaceItem) -> Bool {
    switch i.action {
    case #selector(undo(_:)): return hasMarkedText() || document.history.canUndo
    case #selector(redo(_:)): return !hasMarkedText() && document.history.canRedo
    case #selector(performFindPanelAction(_:)), #selector(performTextFinderAction(_:)): return editor?.canFind(i) ?? false
    case #selector(paste(_:)), #selector(pasteAsPlainText(_:)): return isEditable && board.availableType(from: takenTypes) != nil
    case #selector(copy(_:)), #selector(cut(_:)): return tables?.picked != nil || super.validateUserInterfaceItem(i)
    default: return super.validateUserInterfaceItem(i)
    }
  }

  /// How high its row must be in columns this wide, for as long as its words and their look stay (one change asks a dozen times).
  private var tall: [CGFloat: CGFloat] = [:]
  func textStorage(_ s: NSTextStorage, didProcessEditing mask: NSTextStorageEditActions, range: NSRange, changeInLength delta: Int) { tall = [:] }
  /// How high its row must be; `column`: in one that wide.
  func measuredHeight(_ column: CGFloat? = nil) -> CGFloat {
    guard let textContainer else { return theme.lineHeight() + 6 }
    if let column, abs(column - TableGrid.pad * 2 - bounds.width) > 0.5 {
      if let h = tall[column] { return h }
      let h = max(theme.lineHeight(), TableMeasure.Laid(textStorage!, width: column - TableGrid.pad * 2, styler).height) + 6
      tall[column] = h
      return h
    }
    layout.ensureLayout(for: textContainer)
    return max(theme.lineHeight(), layout.usedRect(for: textContainer).height, layout.extraLineFragmentUsedRect.maxY) + 6
  }
  func glyph(_ at: Int, _ len: Int) -> NSRect {
    let start = min(max(0, at), textStorage!.length)
    let r = NSRange(location: start, length: min(max(0, len), textStorage!.length - start))
    let g = layout.glyphRange(forCharacterRange: r, actualCharacterRange: nil)
    return layout.box(of: g).offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
  }
  func placeVertically(x: CGFloat, down: Bool) {
    guard let body = tables?.body else { return }
    let p = convert(NSPoint(x: x + body.textContainerOrigin.x, y: 0), from: body)
    let y = down ? textContainerOrigin.y + theme.lineHeight() / 2 : measuredHeight() - 3 - theme.lineHeight() / 2
    setSelectedRange(NSRange(location: characterIndexForInsertion(at: NSPoint(x: p.x, y: y)), length: 0))
  }
  func caretPoint(_ at: Int) -> NSPoint { let r = caretRow(at); return NSPoint(x: r.x, y: r.row.midY) }
  /// The caret's x at `at`, and the row it is on.
  private func caretRow(_ at: Int) -> (x: CGFloat, row: NSRect) {
    guard let container = textContainer else { return (0, .zero) }
    layout.ensureLayout(for: container)
    let o = textContainerOrigin
    if at >= textStorage!.length, layout.extraLineFragmentRect.height > 0 { return (layout.extraLineFragmentUsedRect.minX + o.x, layout.extraLineFragmentRect.offsetBy(dx: o.x, dy: o.y)) }
    guard textStorage!.length > 0 else { return (0, NSRect(x: 0, y: o.y, width: 0, height: theme.lineHeight())) }
    let g = layout.glyphIndexForCharacter(at: min(at, textStorage!.length - 1))
    let row = layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil)
    let x = at == textStorage!.length ? layout.box(of: NSRange(location: g, length: 1)).maxX : row.minX + layout.location(forGlyphAt: g).x
    return (x + o.x, row.offsetBy(dx: o.x, dy: o.y))
  }
  private func vertical(_ down: Bool) {
    guard let t = tables else { return }
    t.clearPick()
    let body = t.body
    let now = caretRow(down ? NSMaxRange(selectedRange()) : selectedRange().location)
    let x = body.goalX ?? (convert(NSPoint(x: now.x, y: 0), to: body).x - body.textContainerOrigin.x)
    let y = down ? now.row.maxY + theme.lineHeight() / 2 : now.row.minY - theme.lineHeight() / 2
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
    let r = selectedRange()
    if r.length == 0 && r.location == 0 { tables?.horizontal(false) }
    else { to(r.length > 0 ? r.location : textStorage!.step(r.location, false)) }
  }
  override func moveRight(_ sender: Any?) {
    tables?.clearPick()
    let r = selectedRange()
    if r.length == 0 && r.location == textStorage!.length { tables?.horizontal(true) }
    else { to(r.length > 0 ? NSMaxRange(r) : textStorage!.step(r.location, true)) }
  }
  /// (the system's own steps jump over hidden marks: they would never show)
  private func to(_ d: Int) {
    setSelectedRange(NSRange(location: d, length: 0))
    scrollRangeToVisible(selectedRange())
  }
  private func extend(_ forward: Bool) {
    tables?.clearPick()
    // (what is written moves the caret without a word to `setSelectedRanges`)
    let r = selectedRange()
    if r.length == 0 || r.location != anchor && NSMaxRange(r) != anchor { anchor = r.location }
    let a = anchor, h = textStorage!.step(head, forward)
    setSelectedRange(NSRange(location: min(a, h), length: abs(a - h)))
    anchor = a
  }
  override func moveLeftAndModifySelection(_ sender: Any?) { extend(false) }
  override func moveRightAndModifySelection(_ sender: Any?) { extend(true) }
  override func moveBackwardAndModifySelection(_ sender: Any?) { extend(false) }
  override func moveForwardAndModifySelection(_ sender: Any?) { extend(true) }
  override func moveBackward(_ sender: Any?) { moveLeft(sender) }
  override func moveForward(_ sender: Any?) { moveRight(sender) }
  override func deleteBackward(_ sender: Any?) {
    guard isEditable else { return }
    if tables?.picked != nil { return tables?.erasePick() ?? () }
    // (an atom goes whole)
    let r = selectedRange()
    if r.length == 0, r.location > 0, textStorage!.attribute(.pmUnit, at: r.location - 1, effectiveRange: nil) != nil { super.setSelectedRanges([NSValue(range: NSRange(location: textStorage!.step(r.location, false), length: r.location - textStorage!.step(r.location, false)))], affinity: .downstream, stillSelecting: true) }
    if r.length > 0 || r.location > 0 { super.deleteBackward(sender) }
  }
  override func deleteForward(_ sender: Any?) {
    guard isEditable else { return }
    if tables?.picked != nil { return tables?.erasePick() ?? () }
    let r = selectedRange()
    if r.length == 0, r.location < textStorage!.length, textStorage!.attribute(.pmUnit, at: r.location, effectiveRange: nil) != nil { super.setSelectedRanges([NSValue(range: NSRange(location: r.location, length: textStorage!.step(r.location, true) - r.location))], affinity: .downstream, stillSelecting: true) }
    if r.length > 0 || r.location < textStorage!.length { super.deleteForward(sender) }
  }
  override func performFindPanelAction(_ sender: Any?) { editor?.findAction(sender) }
  override func performTextFinderAction(_ sender: Any?) { editor?.findAction(sender) }
  override func cancelOperation(_ sender: Any?) {
    if tables?.picked != nil { tables?.clearPick() }
    else if let e = editor, e.finding { e.closeFind() }
    else { editor?.escaped() }
  }
  private lazy var caret = Caret(self)
  override func didAddSubview(_ v: NSView) { super.didAddSubview(v); caret.came(v) }
  /// None while cells are picked.
  func ink() { insertionPointColor = tables?.picked == nil ? theme.pen : .clear }
  private var normalSelection: [NSAttributedString.Key: Any]?
  func showPick(_ picked: Bool) {
    ink()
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
    if e.modifierFlags.intersection([.command, .option, .control, .shift]) == [.command, .option], let c = at, let t = tables, let op = [126: TableOp.moveRow(-1), 125: .moveRow(1), 123: .moveColumn(-1), 124: .moveColumn(1)][e.keyCode] {
      // (at the end, too, it is nobody else's key)
      if t.picked == nil { t.change(c, op) }
      return
    }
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
      case "c" where !e.modifierFlags.contains(.shift): copy(nil); return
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
    moving = true
    defer { moving = false }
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
  override func paste(_ s: Any?) { paste(from: board, plain: false) }
  override func pasteAsPlainText(_ s: Any?) { paste(from: board, plain: true) }
  /// What was put in can't be written: the cell as it was.
  func takeBack(_ c: CellPlace, _ was: Place) {
    load(c, span)
    pick(was.selection)
    tables?.resize()
  }
  /// What is selected, as a copy holds it.
  var picked: String { at.flatMap { tables?.body.cellWords(place.selection, $0) } ?? "" }
  override func copy(_ s: Any?) {
    guard endComposing() else { return }
    if tables?.picked != nil { _ = tables?.copyPick() }
    else if selectedRange().length > 0 {
      board.clearContents()
      board.setString(picked, forType: .string)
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
      if board.setString(picked, forType: .string) { deleteBackward(s) }
    }
    document.history.cut()
  }
  /// The cell first; when that is what is selected, or it is empty, all of the article.
  override func selectAll(_ s: Any?) {
    guard endComposing() else { return }
    if let t = tables, t.picked == nil, selectedRange().length == textStorage!.length || string.allSatisfy({ $0.isWhitespace && !$0.isNewline }) {
      if t.leave() { t.body.selectEverything() }
      return
    }
    selectCell()
  }
  func selectCell() {
    tables?.clearPick()
    super.selectAll(nil)
  }
  override func mouseDown(with e: NSEvent) {
    if e.askedForMenu || dragSelection(e) { return }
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
