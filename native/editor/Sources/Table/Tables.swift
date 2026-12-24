// Tables in the text: each is one attachment there (`Room`) with a TableGrid lying over it; at most one cell in the whole
// article has a text view (CellTextView), moved to the cell being written.
import AppKit

final class Tables {
  unowned let body: EditorTextView
  private(set) var grids: [TableGrid] = []
  let cell: CellTextView
  private(set) var picked: CellPick?
  private(set) var gestureVersion = 0
  private(set) var active: (grid: TableGrid, place: CellPlace)?

  init(_ body: EditorTextView) {
    self.body = body
    cell = CellTextView(body.document, body.styler)
    cell.tables = self
    body.tables = self
    body.tableSize = { [weak self] b in self?.size(b) ?? .zero }
    body.tablesChanged = { [weak self] in self?.lay() }
    body.enterCell = { [weak self] p in self?.enter(p) }
    body.leaveCell = { [weak self] in self?.leave() ?? true }
    resize()
  }

  /// A cell is being composed in, cells are picked with the mouse, a column's line is dragged.
  var busy: Bool { cell.hasMarkedText() || grids.contains { $0.gesturing } }
  private let measure = TableMeasure()
  /// The cell being written makes its row taller than it is otherwise.
  private var grown = false
  private var shapes: [Int: TableGrid.Shape] = [:]
  private var revision = -1
  func shape(_ block: Int) -> TableGrid.Shape {
    let p = body.document.parsed
    if revision != body.document.revision { revision = body.document.revision; shapes.removeAll() }
    let table = p.starts[p.blocks[block].lines.lowerBound]
    let preview = grids.first(where: { $0.table == table })?.preview
    var s: TableGrid.Shape
    if preview != nil { s = measure.measure(p, block, body.styler, preview: preview) }
    else if let cached = shapes[block] { s = cached }
    else { s = measure.measure(p, block, body.styler); shapes[block] = s }
    if let a = active, a.place.table == table, cell.at == a.place, s.heights.indices.contains(a.place.row), s.widths.indices.contains(a.place.column) {
      // (what is being composed isn't in the text yet: its column makes room for it as it will once it is; spaces before the
      // words are no words of the cell, but here they stand)
      var wider = false
      let lead = String(cell.string.prefix(while: \.isWhitespace))
      if cell.hasMarkedText() || !lead.isEmpty, s.columns.indices.contains(a.place.column), s.columns[a.place.column].width == nil {
        let row = s.cells[a.place.row], theme = body.styler.theme
        var w = TableMeasure.width(cell.string, theme, head: a.place.row == 0)
        // (the marks of what is in it show, and go again)
        if a.place.column < row.count, !row[a.place.column].inlines.isEmpty {
          let more = ((cell.hasMarkedText() ? (cell.string as NSString).substring(with: cell.markedRange()) : lead) as NSString).size(withAttributes: [.font: theme.body(bold: a.place.row == 0)]).width
          w = min(theme.size * 24, ceil(measure.width(row[a.place.column], head: a.place.row == 0, body.styler) + more))
        }
        wider = w > s.widths[a.place.column]
        s.widths[a.place.column] = max(s.widths[a.place.column], w)
      }
      // (and marks that show take room)
      let tall = ceil(cell.measuredHeight(s.widths[a.place.column]))
      grown = wider || tall > s.heights[a.place.row]
      s.heights[a.place.row] = max(s.heights[a.place.row], tall)
    }
    return s
  }
  /// The row of a table, as it is drawn now, `y` is in, and how far into it.
  func row(_ table: Int, _ y: CGFloat) -> (row: Int, into: CGFloat)? {
    guard y > 0, let g = grids.first(where: { $0.table == table }), let c = g.cell(at: NSPoint(x: 0, y: y)), let r = g.rect(c.row, 0) else { return nil }
    return (c.row, y - r.minY)
  }
  /// How far down in its table a row begins, as that is to be drawn.
  func top(_ table: Int, _ row: Int) -> CGFloat? {
    guard let q = body.map.table(table), let b = body.document.parsed.lines[q.lines.lowerBound].block else { return nil }
    return shape(b).heights.prefix(row).reduce(0, +)
  }
  private func size(_ block: Int) -> NSSize {
    let g = shape(block)
    let available = max(1, body.bounds.width - body.textContainerInset.width * 2 - body.styler.theme.gutter)
    return NSSize(width: min(available, g.widths.reduce(0, +) + 1), height: g.heights.reduce(0, +) + 1)
  }

  /// What the cells are drawn with (of the tables in `r`).
  func keys(_ r: NSRect? = nil) -> [RenderKey] {
    var out = Set<RenderKey>()
    for g in grids where r?.intersects(g.frame) != false { out.formUnion(measure.keys(g.shape.cells)) }
    return Array(out) + cell.keys
  }
  /// The room a cell's words have.
  func width(_ c: CellPlace) -> CGFloat? {
    let p = body.document.parsed
    guard c.table <= p.string.length, let b = p.lines[p.lineIndex(at: c.table)].block, p.blocks[b].kind == .table else { return nil }
    let w = shape(b).widths
    return c.column < w.count ? w[c.column] - TableGrid.pad * 2 : nil
  }
  func laid(_ c: Cell, head: Bool, align: TableColumn.Align?, width: CGFloat) -> TableMeasure.Laid { measure.laid(c, head: head, align: align, width: width, body.styler) }
  /// What cells are drawn with is there now; nil: all of it is another (the light, the files).
  func came(_ come: Set<Drawings.Come>?) {
    if let come, !measure.uses(come), !cell.uses(come) { return }
    measure.forget(come)
    shapes.removeAll()
    cell.dress()
    grids.forEach { $0.needsDisplay = true }
  }

  func resize() { body.resizeTables(); lay() }

  /// One grid per table, over its room; the cell's text view stays in the grid it is in.
  func lay() {
    let pieces = body.map.tables
    while grids.count > pieces.count { grids.removeLast().removeFromSuperview() }
    while grids.count < pieces.count {
      let g = TableGrid(self)
      grids.append(g)
      body.addSubview(g)
    }
    for (g, q) in zip(grids, pieces) {
      g.show(shape(body.document.parsed.lines[q.lines.lowerBound].block!), q.source.location, body.styler.theme)
      g.frame = body.tableFrame(q)
    }
    positionCell()
  }
  /// The words round them moved.
  func follow() {
    for (g, q) in zip(grids, body.map.tables) {
      let f = body.tableFrame(q)
      if g.frame != f { g.frame = f }
    }
  }
  func positionCell() {
    if let a = active {
      guard let q = body.map.tables.firstIndex(where: { $0.source.location == a.place.table }), let r = grids[q].rect(a.place.row, a.place.column) else { leave(); return }
      active = (grids[q], a.place)
      if cell.superview !== grids[q] { grids[q].addSubview(cell, positioned: .below, relativeTo: nil) }
      cell.frame = r.insetBy(dx: TableGrid.pad, dy: 0)
    }
  }

  func revealCaret() {
    guard let a = active, cell.superview === a.grid, cell.selectedRange().length == 0 else { return }
    let x = a.grid.convert(cell.caretPoint(cell.selectedRange().location), from: cell).x
    if x < 0 { a.grid.scroll(to: a.grid.offset + x - TableGrid.pad) }
    else if x > a.grid.bounds.width { a.grid.scroll(to: a.grid.offset + x - a.grid.bounds.width + TableGrid.pad) }
  }

  /// A cell is put back where it was: the keyboard is somebody else's, and stays there.
  var quiet = false
  /// A column gets another width: caret, selection and keyboard stay where they are, whoever has them, and nothing scrolls to them.
  private(set) var widening = false

  /// Into a cell (`p.cell`), its words picked as `p.selection` says (in the text; nil: all of them).
  func enter(_ p: Place, all: Bool = false) {
    guard let c = p.cell else { return }
    guard cell.endComposing() else { return }
    guard let i = body.map.tables.firstIndex(where: { $0.source.location == c.table }), let s = spot(c) else {
      leave()
      return body.go(Place(selection: p.selection, backward: p.backward))
    }
    clearPick()
    // (the table it comes from may be taller for it)
    let both = [active?.place.table, c.table].compactMap { $0 }
    // (and somewhere else by now: a step taken back put another before it)
    let tall = grown && active?.place != c
    if active?.place != c { body.clearForCell(c.table) }
    if i >= grids.count { lay() }
    active = (grids[i], c)
    if cell.holds(c) {
      cell.again()
    } else {
      // the caret may stand past the words, in spaces just written
      let r = p.selection.location >= s.outer.location && NSMaxRange(p.selection) <= NSMaxRange(s.outer) ? NSUnionRange(s.words, p.selection) : s.words
      cell.load(c, r)
    }
    lay()
    if !quiet, !widening, cell.window?.firstResponder !== cell { cell.window?.makeFirstResponder(cell) }
    cell.pick(all ? nil : p.selection)
    if tall || both.compactMap(body.map.table).contains(where: { body.roomSize($0) != size(body.document.parsed.lines[$0.lines.lowerBound].block!) }) { resize() }
    if widening { return }
    grids[i].reveal(c)
    revealCaret()
    if let box = grids[i].rect(c.row, c.column) { body.scrollToVisible(grids[i].convert(box.intersection(grids[i].bounds), to: body)) }
  }

  /// No cell is being written any more; the keyboard, if it was in one, is the body's.
  @discardableResult func leave(discard: Bool = false) -> Bool {
    guard active != nil else { return true }
    guard discard || cell.endComposing() else { return false }
    clearPick()
    active = nil
    cell.forget()
    if cell.window?.firstResponder === cell { cell.window?.makeFirstResponder(body) }
    cell.removeFromSuperview()
    grids.forEach { $0.needsDisplay = true }
    if grown { grown = false; resize() }
    return true
  }

  func cancelGestures(resetScroll: Bool = false) {
    gestureVersion += 1
    clearPick()
    let hadPreview = grids.contains { $0.preview != nil }
    for g in grids { g.cancelGesture(resetScroll: resetScroll) }
    if resetScroll {
      if hadPreview { resize() } else { positionCell() }
    }
  }

  /// To the body's caret at `p` (in the text).
  func out(_ p: Int) {
    guard cell.endComposing(), leave() else { return }
    body.window?.makeFirstResponder(body)
    body.go(Place(selection: NSRange(location: p, length: 0)))
  }

  /// Where a cell is in the text.
  func spot(_ c: CellPlace) -> CellSpot? {
    let p = body.document.parsed
    // (one read back from places.db can be anywhere)
    guard c.table >= 0, c.table <= p.string.length, c.row >= 0, c.row < p.lines.count, c.column >= 0 else { return nil }
    let first = p.lineIndex(at: c.table)
    guard let b = p.lines[first].block, p.blocks[b].kind == .table, p.blocks[b].lines.lowerBound == first else { return nil }
    let line = first + (c.row == 0 ? 0 : c.row + 1)
    guard c.column < shape(b).widths.count, line < p.blocks[b].lines.upperBound else { return nil }
    let l = p.string.substring(with: p.lineRange(line)) as NSString
    var s = CellSpot(l, c.column)
    s.words.location += p.starts[line]
    s.outer.location += p.starts[line]
    return s
  }

  func alignment(_ c: CellPlace) -> TableColumn.Align? {
    let p = body.document.parsed
    let first = p.lineIndex(at: c.table)
    guard first + 1 < p.lines.count else { return nil }
    let columns = tableColumns(p.string.substring(with: p.lineRange(first + 1)) as NSString)
    return c.column < columns.count ? columns[c.column].align : nil
  }

  func go(_ c: CellPlace, all: Bool = true) {
    // (what is being composed in another cell of its row moves it)
    guard cell.endComposing() else { return }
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
    guard cell.endComposing() else { return }
    body.document.history.cut()
    clearPick()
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
    guard cell.endComposing(), var edit = tableChange(body.document.parsed, c, .rowBelow) else { return }
    let next = CellPlace(table: c.table, row: c.row + 1, column: 0)
    var p = body.document.parsed
    for piece in edit.pieces.reversed() { _ = p.replace(piece.range, with: piece.text) }
    let line = p.lineIndex(at: c.table) + next.row + 1
    let spot = CellSpot(p.string.substring(with: p.lineRange(line)) as NSString, 0)
    edit.place = Place(selection: NSRange(location: p.starts[line] + spot.words.location, length: 0), cell: next)
    body.document.edit(edit, before: cell.place)
  }

  func change(_ c: CellPlace, _ op: TableOp) {
    guard !body.document.locked, cell.endComposing() else { return }
    guard var edit = tableChange(body.document.parsed, c, op) else { return }
    let before = active == nil ? body.place : cell.place, was = spot(c), pick = picked
    switch op {
    case .width, .autoWidths:
      func shift(_ x: Int) -> Int { edit.pieces.reduce(x) { NSMaxRange($1.range) <= x ? $0 + $1.text.utf16.count - $1.range.length : $0 } }
      func shift(_ c: CellPlace) -> CellPlace { CellPlace(table: shift(c.table), row: c.row, column: c.column) }
      let s = before.selection, from = shift(s.location)
      edit.place = Place(selection: NSRange(location: from, length: shift(NSMaxRange(s)) - from), backward: before.backward, cell: before.cell.map { shift($0) })
      body.document.history.cut()
      widening = true
      body.document.edit(edit, before: before)
      widening = false
      if let pick, active != nil {
        picked = CellPick(start: shift(pick.start), end: shift(pick.end))
        cell.showPick(true)
        active?.grid.needsDisplay = true
      }
      return
    case .moveRow, .moveColumn:
      // (what is selected in it goes with it)
      if before.cell == c, let was, let to = edit.place.cell {
        var p = body.document.parsed
        for q in edit.pieces.reversed() { _ = p.replace(q.range, with: q.text) }
        let line = p.lineIndex(at: to.table) + (to.row == 0 ? 0 : to.row + 1), l = p.string.substring(with: p.lineRange(line)) as NSString, now = CellSpot(l, to.column)
        let old = body.document.text.substring(with: was.words), new = l.substring(with: now.words), room = NSMaxRange(now.outer) - now.words.location
        func at(_ x: Int) -> Int {
          let d = x - was.words.location
          if same(old, new) || d > was.words.length { return edit.place.selection.location + min(d, room) }
          let words = CellText(new)
          return edit.place.selection.location + words.source(NSRange(location: min(CellText(old).display(d), words.words.utf16.count), length: 0)).location
        }
        let from = at(before.selection.location)
        edit.place.selection = NSRange(location: from, length: max(0, at(NSMaxRange(before.selection)) - from))
      }
    default: break
    }
    clearPick()
    body.document.history.cut()
    body.document.edit(edit, before: before)
  }
  /// The menu's rows, in their groups.
  func operations(_ c: CellPlace) -> [[(String, TableOp)]] {
    var ops: [[(String, TableOp)]] = [[("上面加一行", .rowAbove), ("下面加一行", .rowBelow), ("左边加一列", .columnLeft), ("右边加一列", .columnRight)], [("左对齐", .align(.left)), ("居中", .align(.center)), ("右对齐", .align(.right))]]
    if grids.first(where: { $0.table == c.table })?.shape.columns.contains(where: { $0.width != nil }) == true { ops.append([("自动列宽", .autoWidths)]) }
    ops.append([("删掉表格", .deleteTable)])
    if size(of: c.table).columns > 1 { ops[ops.count - 1].insert(("删掉这一列", .deleteColumn), at: 0) }
    if c.row > 0 { ops[ops.count - 1].insert(("删掉这一行", .deleteRow), at: 0) }
    return ops
  }
  func newline() {
    guard let c = active?.place else { return }
    guard cell.endComposing() else { return }
    clearPick()
    body.document.history.cut()
    let n = size(of: c.table)
    if c.row < n.rows - 1 { go(CellPlace(table: c.table, row: c.row + 1, column: c.column)) }
    else if let edit = leaveEmptyRow(body.document.parsed, c) { body.document.edit(edit, before: cell.place) }
    else { addRow(after: c, columns: n.columns) }
  }
  func horizontal(_ forward: Bool) {
    guard let c = active?.place, cell.endComposing() else { return }
    clearPick()
    body.document.history.cut()
    body.goalX = nil
    let n = size(of: c.table)
    let index = c.row * n.columns + c.column + (forward ? 1 : -1)
    if index < 0 || index >= n.rows * n.columns {
      guard let q = body.map.table(c.table) else { return }
      out(forward ? NSMaxRange(q.source) : q.source.location)
      return
    }
    enterEdge(CellPlace(table: c.table, row: index / n.columns, column: index % n.columns), forward: forward)
  }
  func enterEdge(_ c: CellPlace, forward: Bool) {
    guard let s = spot(c) else { return }
    enter(Place(selection: NSRange(location: forward ? s.words.location : NSMaxRange(s.words), length: 0), cell: c))
  }
  func enterTable(_ table: Int, forward: Bool) {
    let n = size(of: table)
    enterEdge(CellPlace(table: table, row: forward ? 0 : n.rows - 1, column: forward ? 0 : n.columns - 1), forward: forward)
  }
  func verticalInto(_ table: Int, row: Int, x: CGFloat, down: Bool) {
    guard let g = grids.first(where: { $0.table == table }) else { return }
    let local = body.convert(NSPoint(x: x + body.textContainerOrigin.x, y: 0), to: g).x
    guard let c = g.cell(at: NSPoint(x: local, y: g.rect(row, 0)!.midY)) else { return }
    go(c, all: false)
    cell.placeVertically(x: x, down: down)
    body.goalX = x
  }
  func vertical(_ down: Bool, x: CGFloat) {
    guard cell.endComposing(), let c = active?.place, let q = body.map.table(c.table) else { return }
    let row = c.row + (down ? 1 : -1)
    body.document.history.cut()
    if row >= 0 && row < size(of: c.table).rows { verticalInto(c.table, row: row, x: x, down: down); return }
    let edge = down ? NSMaxRange(q.source) : q.source.location
    if down && edge == body.document.text.length {
      body.document.edit(TextEdit(range: NSRange(location: edge, length: 0), text: "\n", selection: NSRange(location: edge + 1, length: 0)), .other, before: cell.place)
    } else {
      out(edge)
      body.goalX = x
      if down || edge > 0 { body.moveVerticalFromTable(down) }
    }
    body.goalX = x
  }
  func pick(from: CellPlace, to: CellPlace) {
    guard cell.endComposing() else { return }
    guard from.table == to.table, from != to else { clearPick(); return }
    picked = CellPick(start: from, end: to)
    cell.showPick(true)
    active?.grid.needsDisplay = true
  }
  func clearPick() {
    guard picked != nil else { return }
    picked = nil
    cell.showPick(false)
    active?.grid.needsDisplay = true
  }
  func replacePick() {
    guard picked != nil else { return }
    clearPick()
    cell.selectCell()
    body.document.history.cut()
  }
  func erasePick() {
    guard cell.endComposing(), let pick = picked else { return }
    if let edit = clearCells(body.document.parsed, pick.start.table, rows: pick.rows, columns: pick.columns, caret: pick.start) {
      body.document.edit(edit, before: cell.place)
      picked = pick
      cell.showPick(true)
      active?.grid.needsDisplay = true
    }
  }
  @discardableResult func copyPick() -> Bool {
    guard let pick = picked else { return false }
    let copy = copiedCells(body.document.parsed, pick.start.table, rows: pick.rows, columns: pick.columns)
    let item = NSPasteboardItem()
    item.setString(copy.markdown, forType: .string)
    item.setString(copy.html, forType: .html)
    cell.board.clearContents()
    return cell.board.writeObjects([item])
  }
  func selectBody(_ table: Int, down: Bool, point: NSPoint) {
    guard let q = body.map.table(table) else { return }
    let edge = body.map.display(down ? q.source.location : NSMaxRange(q.source))
    let target = body.place(at: point).0
    guard leave() else { return }
    body.selectAcrossTable(edge, target)
  }
}

struct CellPick: Equatable {
  let start: CellPlace
  let end: CellPlace
  var rows: ClosedRange<Int> { min(start.row, end.row)...max(start.row, end.row) }
  var columns: ClosedRange<Int> { min(start.column, end.column)...max(start.column, end.column) }
  func contains(_ table: Int, _ row: Int, _ column: Int) -> Bool { start.table == table && rows.contains(row) && columns.contains(column) }
}
