// Tables in the text: each is one attachment there (TableRoom) with a TableGrid lying over it; at most one cell in the whole
// article has a text view (CellTextView), moved to the cell being written. Phase 2–3 of docs/editor/plan.md: enough to try
// 拼音, Tab and one history across the body and a cell; picking several cells, dragging columns, sideways scrolling are Phase 4.
import AppKit

final class Tables {
  unowned let body: EditorTextView
  private var grids: [TableGrid] = []
  let cell: CellTextView
  private(set) var active: (grid: TableGrid, place: CellPlace)?

  init(_ body: EditorTextView) {
    self.body = body
    cell = CellTextView(body.document, body.styler.theme)
    cell.tables = self
    body.tableSize = { [unowned self] b in self.size(b) }
    body.tablesChanged = { [unowned self] in self.lay() }
    body.enterCell = { [unowned self] p in self.enter(p) }
    body.leaveCell = { [unowned self] in self.leave() }
    body.documentChanged(0..<body.document.parsed.lines.count, place: nil)
    body.resizeTables()
    lay()
  }

  /// Measured once for the same Markdown: a key pressed in the body asks for every table's.
  private var shapes: [NSString: TableGrid.Shape] = [:]
  private var asked: Set<NSString> = []
  func shape(_ block: Int) -> TableGrid.Shape {
    let p = body.document.parsed, lines = p.blocks[block].lines
    let from = p.starts[lines.lowerBound]
    let key = p.string.substring(with: NSRange(location: from, length: NSMaxRange(p.lineRange(lines.upperBound - 1)) - from)) as NSString
    asked.insert(key)
    if let s = shapes[key] { return s }
    let s = TableGrid.measure(p, block, body.styler.theme)
    shapes[key] = s
    return s
  }
  private func size(_ block: Int) -> NSSize {
    let g = shape(block)
    return NSSize(width: g.widths.reduce(0, +) + 1, height: g.heights.reduce(0, +) + 1)
  }

  /// One grid per table, over its room; the cell's text view stays in the grid it is in.
  func lay() {
    let pieces = body.map.pieces
    while grids.count > pieces.count { grids.removeLast().removeFromSuperview() }
    while grids.count < pieces.count {
      let g = TableGrid(self)
      grids.append(g)
      body.addSubview(g)
    }
    for (g, q) in zip(grids, pieces) {
      g.show(shape(q.block), q.source.location, body.styler.theme)
      g.frame = body.tableFrame(q)
    }
    shapes = shapes.filter { asked.contains($0.key) }
    asked = []
    if let a = active {
      guard let q = pieces.firstIndex(where: { $0.source.location == a.place.table }), let r = grids[q].rect(a.place.row, a.place.column) else { return leave() }
      active = (grids[q], a.place)
      if cell.superview !== grids[q] { grids[q].addSubview(cell) }
      cell.frame = r.insetBy(dx: TableGrid.pad, dy: 0)
    }
  }

  /// Into a cell (`p.cell`), its words picked as `p.selection` says (in the text; nil: all of them).
  func enter(_ p: Place, all: Bool = false) {
    guard let c = p.cell else { return }
    cell.endComposing()
    guard let i = body.map.pieces.firstIndex(where: { $0.source.location == c.table }), let s = spot(c) else {
      leave()
      return body.go(Place(selection: p.selection, backward: p.backward))
    }
    active = (grids[i], c)
    if cell.holds(c) {
      cell.again()
    } else {
      // the caret may stand past the words, in spaces just written
      let r = p.selection.location >= s.outer.location && NSMaxRange(p.selection) <= NSMaxRange(s.outer) ? NSUnionRange(s.words, p.selection) : s.words
      cell.load(c, r)
    }
    lay()
    if cell.window?.firstResponder !== cell { cell.window?.makeFirstResponder(cell) }
    cell.pick(all ? nil : p.selection)
  }

  /// No cell is being written any more; the keyboard, if it was in one, is the body's.
  func leave() {
    guard active != nil else { return }
    active = nil
    cell.forget()
    if cell.window?.firstResponder === cell { cell.window?.makeFirstResponder(body) }
    cell.removeFromSuperview()
    grids.forEach { $0.needsDisplay = true }
  }
  /// To the body's caret at `p` (in the text).
  func out(_ p: Int) {
    cell.endComposing()
    leave()
    body.window?.makeFirstResponder(body)
    body.go(Place(selection: NSRange(location: p, length: 0)))
  }

  /// Where a cell is in the text.
  func spot(_ c: CellPlace) -> CellSpot? {
    let p = body.document.parsed
    guard c.table <= p.string.length else { return nil }
    let first = p.lineIndex(at: c.table)
    guard let b = p.lines[first].block, p.blocks[b].kind == .table, p.blocks[b].lines.lowerBound == first else { return nil }
    let line = first + (c.row == 0 ? 0 : c.row + 1)
    guard line < p.blocks[b].lines.upperBound else { return nil }
    let l = p.string.substring(with: p.lineRange(line)) as NSString
    var s = CellSpot(l, c.column)
    // (nothing can be put after a row whose last cell leaves code open)
    if !s.tail.isEmpty, opensCode(l) { return nil }
    s.words.location += p.starts[line]
    s.outer.location += p.starts[line]
    return s
  }

  func go(_ c: CellPlace, all: Bool = true) {
    // (what is being composed in another cell of its row moves it)
    cell.endComposing()
    guard let s = spot(c) else { return }
    enter(Place(selection: NSRange(location: s.words.location, length: 0), cell: c), all: all)
  }
  func size(of table: Int) -> (rows: Int, columns: Int) {
    let p = body.document.parsed
    let first = p.lineIndex(at: table)
    guard let b = p.lines[first].block else { return (0, 0) }
    return (p.blocks[b].lines.count - 1, shape(b).widths.count)
  }

  /// Tab / ⇧Tab from the cell being written; past the last one a row is added (one step of its own).
  func tab(_ back: Bool) {
    guard let c = active?.place else { return }
    cell.endComposing()
    body.document.history.cut()
    let n = size(of: c.table)
    if back {
      if c.column > 0 { go(CellPlace(table: c.table, row: c.row, column: c.column - 1)) } else if c.row > 0 { go(CellPlace(table: c.table, row: c.row - 1, column: n.columns - 1)) }
    } else if c.column < n.columns - 1 {
      go(CellPlace(table: c.table, row: c.row, column: c.column + 1))
    } else if c.row < n.rows - 1 {
      go(CellPlace(table: c.table, row: c.row + 1, column: 0))
    } else {
      addRow(after: c, columns: n.columns)
    }
  }
  func addRow(after c: CellPlace, columns: Int) {
    let p = body.document.parsed
    let line = p.lineIndex(at: c.table) + (c.row == 0 ? 1 : c.row + 1)
    let end = NSMaxRange(p.lineRange(line))
    let row = "\n|" + String(repeating: "  |", count: columns)
    body.document.edit(TextEdit(range: NSRange(location: end, length: 0), text: row, selection: NSRange(location: end + 3, length: 0)), .other, before: cell.place, cell: CellPlace(table: c.table, row: c.row + 1, column: 0))
  }
}

/// A table as drawn: lines, the head's ground, the words of every cell but the one being written.
final class TableGrid: NSView {
  static let pad: CGFloat = 10
  struct Shape { var widths: [CGFloat]; var heights: [CGFloat]; var words: [[String]] }
  unowned let tables: Tables
  private var shape = Shape(widths: [], heights: [], words: [])
  private var theme = Theme()
  private var table = 0

  init(_ t: Tables) {
    tables = t
    super.init(frame: .zero)
  }
  required init?(coder: NSCoder) { fatalError() }
  override var isFlipped: Bool { true }

  static func measure(_ p: ParsedText, _ block: Int, _ theme: Theme) -> Shape {
    let lines = p.blocks[block].lines
    var words: [[String]] = []
    for i in lines where i != lines.lowerBound + 1 {
      let l = p.string.substring(with: p.lineRange(i)) as NSString
      words.append(cellSpans(l).map { CellText(l.substring(with: $0.words)).words.trimmingCharacters(in: .whitespaces) })
    }
    let n = max(1, words.map(\.count).max() ?? 1)
    var widths = [CGFloat](repeating: 0, count: n)
    for (r, row) in words.enumerated() {
      for (c, w) in row.enumerated() { widths[c] = max(widths[c], (w as NSString).size(withAttributes: [.font: theme.body(bold: r == 0)]).width) }
    }
    widths = widths.map { min(theme.size * 24, max(theme.size * 3, ($0 + pad * 2 + 2).rounded(.up))) }
    let line = theme.lineHeight()
    let heights = words.enumerated().map { r, row in
      row.enumerated().map { c, w in
        ceil((w as NSString).boundingRect(with: NSSize(width: widths[c] - pad * 2, height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin], attributes: attributes(theme, head: r == 0)).height)
      }.max().map { max($0, line) + 6 } ?? line + 6
    }
    return Shape(widths: widths, heights: heights, words: words)
  }
  static func attributes(_ theme: Theme, head: Bool) -> [NSAttributedString.Key: Any] {
    let s = NSMutableParagraphStyle()
    s.minimumLineHeight = theme.lineHeight()
    s.maximumLineHeight = theme.lineHeight()
    let f = theme.body(bold: head)
    return [.font: f, .foregroundColor: theme.text, .paragraphStyle: s, .baselineOffset: (theme.lineHeight() - (f.ascender - f.descender)) / 2]
  }

  func show(_ shape: Shape, _ table: Int, _ theme: Theme) {
    (self.shape, self.table, self.theme) = (shape, table, theme)
    needsDisplay = true
  }
  func rect(_ row: Int, _ column: Int) -> NSRect? {
    guard row < shape.heights.count, column < shape.widths.count else { return nil }
    return NSRect(x: shape.widths[..<column].reduce(0, +), y: shape.heights[..<row].reduce(0, +), width: shape.widths[column], height: shape.heights[row])
  }

  override func draw(_ dirty: NSRect) {
    var y: CGFloat = 0
    let line = theme.muted.withAlphaComponent(0.35)
    for (r, h) in shape.heights.enumerated() {
      defer { y += h }
      guard y + h >= dirty.minY, y <= dirty.maxY else { continue }
      if r == 0 { theme.muted.withAlphaComponent(0.14).setFill(); NSRect(x: 0, y: y, width: bounds.width, height: h).fill() }
      var x: CGFloat = 0
      for c in shape.widths.indices {
        let writing = tables.active.map { $0.grid === self && $0.place.row == r && $0.place.column == c } ?? false
        if !writing, c < shape.words[r].count {
          (shape.words[r][c] as NSString).draw(with: NSRect(x: x + Self.pad, y: y + 3, width: shape.widths[c] - Self.pad * 2, height: h), options: [.usesLineFragmentOrigin], attributes: Self.attributes(theme, head: r == 0))
        }
        line.setFill()
        NSRect(x: x, y: y, width: 1, height: h).fill()
        x += shape.widths[c]
      }
      line.setFill()
      NSRect(x: 0, y: y, width: bounds.width, height: 1).fill()
    }
    line.setFill()
    NSRect(x: 0, y: bounds.height - 1, width: bounds.width, height: 1).fill()
    NSRect(x: bounds.width - 1, y: 0, width: 1, height: bounds.height).fill()
  }

  override func mouseDown(with e: NSEvent) {
    let p = convert(e.locationInWindow, from: nil)
    guard let c = cell(at: p) else { return }
    tables.body.document.history.cut()
    tables.go(c, all: false)
    guard tables.active?.place == c else { return }
    tables.cell.mouseDown(with: e)
  }
  func cell(at p: NSPoint) -> CellPlace? {
    var y: CGFloat = 0
    guard let r = shape.heights.firstIndex(where: { y += $0; return p.y < y }) else { return nil }
    var x: CGFloat = 0
    let c = shape.widths.firstIndex { x += $0; return p.x < x } ?? shape.widths.count - 1
    return CellPlace(table: table, row: r, column: max(0, c))
  }
}

/// The text view of the cell being written. Same bargain as the body: the system types, the document is told once nothing is
/// being composed, and the history is the document's.
final class CellTextView: NSTextView {
  let document: EditorDocument
  weak var tables: Tables?
  private let theme: Theme
  private(set) var at: CellPlace?
  /// Its words in the text, and how they read.
  private var span = NSRange()
  private var text = CellText("")
  private var before: Place?
  private var ours = 0
  private var typing = 0
  private var dropping = false
  /// (the document is told, and shows the cell again before it returns)
  private var settling = false
  var log: ((String) -> Void)?
  var board = NSPasteboard.general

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
    (at, before) = (nil, nil)
    span = NSRange()
  }

  func load(_ c: CellPlace, _ s: NSRange) {
    at = c
    span = s
    revision = document.revision
    text = CellText(document.text.substring(with: s))
    ours += 1
    let look = TableGrid.attributes(theme, head: c.row == 0)
    if !same(string, text.words) { textStorage!.setAttributedString(NSAttributedString(string: text.words, attributes: look)) }
    typingAttributes = look
    ours -= 1
    before = nil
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
    if ours == 0, typing == 0, !hasMarkedText() { document.history.cut() }
  }

  private func system(_ run: () -> Void) {
    if before == nil { before = place }
    typing += 1
    run()
    typing -= 1
    settle()
  }
  /// What changed in the cell, and only that, into the text.
  func settle() {
    guard !dropping, !settling, !hasMarkedText(), let c = at else { return }
    let was = before ?? place
    before = nil
    let new = string as NSString, old = text.words as NSString
    guard !same(string, text.words) else { return }
    let p = document.parsed
    let (a, b) = common(old, new)
    let line = p.lineIndex(at: min(span.location, p.string.length)), start = p.starts[line]
    let gone = text.source(NSRange(location: a, length: old.length - a - b))
    let inLine = { (r: NSRange) in NSRange(location: r.location - start, length: r.length) }
    let caret = selectedRange().location
    // the text must still have, right there, the words this began from
    guard NSMaxRange(span) <= NSMaxRange(p.lineRange(line)), same(CellText(p.string.substring(with: span)).words, text.words),
      let w = cellWrite(p.string.substring(with: p.lineRange(line)) as NSString, c.column, span: inLine(span), gone: NSRange(location: span.location - start + gone.location, length: gone.length), put: new.substring(with: NSRange(location: a, length: new.length - a - b)), words: string)
    else {
      log?("cell \(c): \(string.debugDescription) can't be written")
      tables?.leave()
      return
    }
    span = NSRange(location: start + w.span.location, length: w.span.length)
    let line2 = (p.string.substring(with: p.lineRange(line)) as NSString).replacingCharacters(in: w.range, with: w.text) as NSString
    text = CellText(line2.substring(with: w.span))
    let to = span.location + text.at[min(caret, text.at.count - 1)]
    settling = true
    defer { (settling, revision) = (false, document.revision) }
    document.edit(TextEdit(range: NSRange(location: start + w.range.location, length: w.range.length), text: w.text, selection: NSRange(location: to, length: 0)), a + b == new.length ? .delete : .type, before: was, cell: c)
  }

  /// (see EditorTextView)
  func endComposing() {
    if hasMarkedText() {
      unmarkText()
      inputContext?.discardMarkedText()
    }
    settle()
  }

  override func insertText(_ s: Any, replacementRange r: NSRange) { system { super.insertText(s, replacementRange: r) } }
  override func setMarkedText(_ s: Any, selectedRange a: NSRange, replacementRange r: NSRange) {
    if typing == 0, hasMarkedText(), ((s as? NSAttributedString)?.string ?? s as? String ?? "").isEmpty { return emptied { super.setMarkedText(s, selectedRange: a, replacementRange: r) } }
    system { super.setMarkedText(s, selectedRange: a, replacementRange: r) }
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
  }
  @objc func undo(_ sender: Any?) {
    if hasMarkedText() { return dropComposition() }
    settle()
    document.undo()
  }
  @objc func redo(_ sender: Any?) {
    if hasMarkedText() { return }
    settle()
    document.redo()
  }
  override func resignFirstResponder() -> Bool {
    if typing == 0 { endComposing() }
    return super.resignFirstResponder()
  }
  override func validateUserInterfaceItem(_ i: NSValidatedUserInterfaceItem) -> Bool {
    switch i.action {
    case #selector(undo(_:)): return hasMarkedText() || document.history.canUndo
    case #selector(redo(_:)): return !hasMarkedText() && document.history.canRedo
    default: return super.validateUserInterfaceItem(i)
    }
  }

  override func keyDown(with e: NSEvent) {
    if (enclosingScrollView as? EditorView)?.gaveAway(e) == true { return }
    if !hasMarkedText() { document.keyStart() }
    super.keyDown(with: e)
  }
  override func doCommand(by s: Selector) {
    endComposing()
    super.doCommand(by: s)
  }
  override func insertTab(_ s: Any?) { tables?.tab(false) }
  override func insertBacktab(_ s: Any?) { tables?.tab(true) }
  override func insertNewline(_ s: Any?) {
    if NSApp.currentEvent?.type == .keyDown, NSApp.currentEvent?.modifierFlags.contains(.shift) == true { return insertText("\n", replacementRange: NSRange(location: NSNotFound, length: 0)) }
    guard let c = at, let t = tables else { return }
    endComposing()
    document.history.cut()
    let n = t.size(of: c.table)
    if c.row < n.rows - 1 { t.go(CellPlace(table: c.table, row: c.row + 1, column: c.column)) } else { t.addRow(after: c, columns: n.columns) }
  }
  override func paste(_ s: Any?) {
    guard let t = board.string(forType: .string) else { return }
    endComposing()
    document.history.cut()
    insertText(t.split(whereSeparator: \.isNewline).joined(separator: " "), replacementRange: NSRange(location: NSNotFound, length: 0))
    document.history.cut()
  }
  override func pasteAsPlainText(_ s: Any?) { paste(s) }
  override func cut(_ s: Any?) {
    endComposing()
    super.cut(s)
  }
  override func selectAll(_ s: Any?) {
    endComposing()
    super.selectAll(s)
  }
  override func mouseDown(with e: NSEvent) {
    endComposing()
    super.mouseDown(with: e)
    document.history.cut()
  }
}
