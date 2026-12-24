// Tables driven through the same text views and layout as the editor.
import AppKit

/// Who gets a key nobody wanted.
private final class Next: NSResponder {
  var keys = 0
  override func keyDown(with e: NSEvent) { keys += 1 }
}

func registerTableViewTests() {
  check("review4 5: write virtual cell after escape") {
    let r = Rig("|H|I|\n|---|---|\n|a\\")
    let t = r.editor.tables
    t.go(CellPlace(table: 0, row: 1, column: 1))
    r.type("字")
    r.key(#selector(NSResponder.insertTab(_:)))
    try expect(r.d.string.contains("|a\\ | 字 |"), r.d.string)
    try expect(!r.editor.pending, "settled")
  }
  check("review4 6: hit before composition settles") {
    let r = Rig("|A|B|C|\n|---|---|---|")
    let t = r.editor.tables, g = t.grids[0]
    t.go(CellPlace(table: 0, row: 0, column: 0))
    r.compose("zhongguorenmin")
    let b = g.rect(0, 1)!
    g.begin(NSPoint(x: b.midX, y: b.midY)); g.finish()
    r.type("字")
    try equal(r.cell.at?.column, 1)
    try expect(g.shape.words[0][1].contains("字"), r.d.string)
  }
  check("review4 7: stale width drag") {
    let r = Rig("|A|B|\n|---|---|"), g = r.editor.tables.grids[0]
    let x = g.rect(0, 0)!.maxX
    g.begin(NSPoint(x: x, y: 10)); g.stretch(NSPoint(x: x + 60, y: 10))
    let next = "|C|D|\n|---|---|"
    r.editor.load(next)
    g.finish()
    try equal(r.d.string, next)
    try equal(g.preview?.column, nil)
  }
  check("review4 8: unframed separator") {
    let r = Rig("|A|B|\n:-----|---:")
    let t = r.editor.tables, a = CellPlace(table: 0, row: 0, column: 0)
    t.change(a, .width(5))
    try equal(r.d.string, "|A|B|\n:----------|---:")
    t.change(a, .align(.center))
    try equal(r.d.string, "|A|B|\n:----------:|---:")
    t.change(a, .columnLeft)
    try equal(t.size(of: 0).columns, 3)
    t.change(a, .deleteColumn)
    try equal(t.size(of: 0).columns, 2)
  }
  check("review4 9: delete the only long row") {
    let r = Rig("|A|\n|-|\n|1|2|3|")
    let t = r.editor.tables, c = CellPlace(table: 0, row: 1, column: 2)
    t.go(c); t.change(c, .deleteRow)
    r.type("X")
    try equal(r.cell.at?.column, 0)
    try equal(r.d.string, "|XA|\n|-|")
  }
  check("review4 9: a virtual column still reachable after row deletion") {
    let r = Rig("|A|\n|---|---|---|\n|1|2|3|")
    let t = r.editor.tables, c = CellPlace(table: 0, row: 1, column: 2)
    t.go(c); t.change(c, .deleteRow)
    try equal(r.cell.at, CellPlace(table: 0, row: 0, column: 2))
    r.type("X")
    try equal(r.d.string, "|A|  | X |\n|---|---|---|")
  }
  check("review4 11: only the edited break is rewritten") {
    let r = Rig("|x<BR /><br>y|B|\n|---|---|")
    r.editor.tables.go(CellPlace(table: 0, row: 0, column: 0), all: false)
    r.cell.setSelectedRange(NSRange(location: 2, length: 0))
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, "|x<br>y|B|\n|---|---|")
    let q = Rig("|`<br>`<BR />abc|B|\n|---|---|")
    q.editor.tables.go(CellPlace(table: 0, row: 0, column: 0), all: false)
    q.cell.setSelectedRange(NSRange(location: q.cell.string.utf16.count, length: 0))
    q.type("d")
    try equal(q.d.string, "|`<br>`<BR />abcd|B|\n|---|---|")
  }
  check("review4 11: escape at the end preserves the original break") {
    let r = Rig("|x<BR />y|B|\n|---|---|")
    r.editor.tables.go(CellPlace(table: 0, row: 0, column: 0), all: false)
    r.cell.setSelectedRange(NSRange(location: r.cell.string.utf16.count, length: 0))
    r.type("\\")
    try equal(r.d.string, "|x<BR />y\\ |B|\n|---|---|")
    try expect(!r.editor.pending, "written")
  }
  check("review4 11: escaped insertion keeps untouched code and break spelling") {
    let r = Rig("|`a|b`<BR />x\\ |other|\n|---|---|")
    r.editor.tables.go(CellPlace(table: 0, row: 0, column: 0), all: false)
    r.cell.setSelectedRange(NSRange(location: r.cell.string.utf16.count, length: 0))
    r.type("|")
    let source = "|`a|b`<BR />x" + String(repeating: "\\", count: 3) + "| |other|\n|---|---|"
    try equal(r.d.string, source)
    try expect(!r.editor.pending, "written")
  }
  check("review4 12: code, combining marks and footnotes") {
    try equal(CellText("``x<br>y``").words, "``x<br>y``")
    try equal(CellText("a<br>\u{301}b").words, "a\n\u{301}b")
    try equal(CellText("[^a<br>b]").words, "[^a<br>b]")
    try equal(CellText("`a<br>b").words, "`a\nb")
    try equal(CellText("a<br >b").words, "a\nb")
  }
  check("review4 5: pending words block navigation and freezing") {
    let r = Rig("before\n|H|I|\n|---|---|\n|a\\")
    let t = r.editor.tables, a = CellPlace(table: 7, row: 1, column: 1), b = CellPlace(table: 7, row: 0, column: 0)
    t.go(a)
    // Refuse the write while leaving the input view editable, to exercise the failure path.
    r.d.locked = true
    r.type("字")
    let source = r.d.string
    try expect(!r.cell.endComposing(), "write refused")
    t.tab(false); t.newline(); t.horizontal(false); t.vertical(false, x: 10)
    t.go(b); t.pick(from: a, to: b); t.out(0); r.go(0)
    for (_, op) in t.operations(a).flatMap({ $0 }) { t.change(a, op) }
    try expect(!r.editor.freeze(), "cannot freeze")
    try equal(r.d.string, source)
    try equal(r.cell.at, a)
    try equal(r.cell.string, "字")
    try expect(r.editor.pending && t.picked == nil, "unwritten words retained")
    r.d.locked = false
    try expect(r.editor.freeze(), "retry settles")
    try expect(r.d.string.hasSuffix("|a\\ | 字 |"), r.d.string)
  }
  check("review4 5: break that cannot be represented stays visible") {
    let r = Rig("|[^abc]|B|\n|---|---|")
    let t = r.editor.tables, a = CellPlace(table: 0, row: 0, column: 0)
    t.go(a, all: false)
    r.cell.setSelectedRange(NSRange(location: 3, length: 0))
    r.key(#selector(NSResponder.insertLineBreak(_:)))
    try expect(r.editor.pending && r.cell.string.contains("\n"), "pending word")
    t.tab(false); t.out(0)
    try equal(r.cell.at, a)
    try expect(!r.editor.freeze(), "freeze refused")
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try expect(!r.editor.pending, "deleting the unwritable break settles")
    try equal(r.d.string, "|[^abc]|B|\n|---|---|")
  }
  check("review4 6: body composition, column line and body hit") {
    let r = Rig("a\n|A|B|C|\n|---|---|---|\nend")
    let t = r.editor.tables, g = t.grids[0]
    r.go(1); r.compose("ni")
    let b = g.rect(0, 1)!
    g.begin(NSPoint(x: b.midX, y: b.midY)); g.finish()
    try equal(r.cell.at, CellPlace(table: 4, row: 0, column: 1))
    try expect(r.d.string.hasPrefix("ani\n"), r.d.string)
    t.go(CellPlace(table: 4, row: 0, column: 0))
    r.compose("zhongguorenmin")
    let x = g.rect(0, 1)!.maxX
    g.begin(NSPoint(x: x, y: 10))
    g.stretch(NSPoint(x: x + 60, y: 10)); g.finish()
    try expect(g.shape.columns[1].width != nil, "second column line")
    try equal(g.shape.columns[0].width, nil)
    t.go(CellPlace(table: 4, row: 0, column: 0))
    r.compose("long")
    let body = r.t, last = body.length - 1
    let glyph = body.layout.glyphRange(forCharacterRange: NSRange(location: last, length: 1), actualCharacterRange: nil)
    let rect = body.layout.boundingRect(forGlyphRange: glyph, in: body.textContainer!).offsetBy(dx: body.textContainerOrigin.x, dy: body.textContainerOrigin.y)
    let hit = body.place(at: NSPoint(x: rect.maxX, y: rect.midY)).0
    let offset = body.length - hit
    let settled = body.settledHit(at: NSPoint(x: rect.maxX, y: rect.midY))
    try equal(settled?.0, body.length - offset)
    try expect(!r.editor.pending, "settled cell")
  }
  check("review4 6 and 7: right click records its cell and stale menu is inert") {
    let r = Rig("|A|BCD|C|\n|---|---|---|"), t = r.editor.tables, g = t.grids[0]
    t.go(CellPlace(table: 0, row: 0, column: 0))
    r.compose("zhongguorenmin")
    let b = g.rect(0, 1)!
    let menu = g.menu(at: NSPoint(x: b.midX, y: b.midY))!
    let item = menu.items.first { $0.title == "右对齐" }!
    _ = g.perform(item.action!, with: item)
    try equal(g.shape.columns[1].align, .right)
    try equal(g.shape.columns[0].align, nil)
    let fresh = g.rect(0, 1)!
    let stale = g.menu(at: NSPoint(x: fresh.midX, y: fresh.midY))!
    let delete = stale.items.first { $0.title == "删掉这一列" }!
    let next = "|D|E|F|\n|---|---|---|"
    r.editor.load(next)
    _ = g.perform(delete.action!, with: delete)
    try equal(r.d.string, next)
  }
  check("review4 7: stale rectangle, width, scroll and freeze") {
    let source = "|A|B|\n|---|" + String(repeating: "-", count: 100) + "|"
    let r = Rig(source), t = r.editor.tables, g = t.grids[0]
    let x = g.rect(0, 0)!.maxX
    g.begin(NSPoint(x: x, y: 10)); g.stretch(NSPoint(x: x + 50, y: 10))
    try expect(r.editor.freeze(), "freeze")
    g.finish()
    r.editor.frozen = false
    try equal(r.d.string, source)
    try equal(g.preview?.column, nil)
    g.begin(NSPoint(x: 15, y: 10))
    g.stretch(NSPoint(x: x + 15, y: 10))
    try expect(t.picked != nil, "picked")
    g.scroll(to: 50)
    r.editor.load(source)
    g.stretch(NSPoint(x: x + 15, y: 10)); g.finish()
    try equal(t.picked, nil)
    try equal(g.offset, 0)
    t.change(CellPlace(table: 0, row: 0, column: 0), .width(6))
    let line = g.rect(0, 0)!.maxX
    g.begin(NSPoint(x: line, y: 10)); g.stretch(NSPoint(x: line + 60, y: 10))
    r.undo(); g.finish()
    try equal(r.d.string, source)
    try equal(g.preview?.column, nil)
  }
  check("table view: manual width and rule-only columns") {
    let r = Rig("| A |\n| ----- | :---: | ----- |")
    let g = r.t.subviews.compactMap { $0 as? TableGrid }.first!
    try equal(g.rect(0, 0)?.width, 2.5 * r.editor.theme.size)
    try expect(g.rect(0, 2) != nil, "rule-only column")
  }
  let table = "| A | B |\n| --- | --- |\n| C | D |"
  check("table view: arrows across table edges") {
    let r = Rig(table, at: 0)
    r.key(#selector(NSResponder.moveRight(_:)))
    try equal(r.cell.at, CellPlace(table: 0, row: 0, column: 0))
    try equal(r.cell.selectedRange(), NSRange(location: 0, length: 0))
    r.key(#selector(NSResponder.moveLeft(_:)))
    try equal(r.t.place.selection.location, 0)
    r.go(table.utf16.count)
    r.key(#selector(NSResponder.moveLeft(_:)))
    try equal(r.cell.at, CellPlace(table: 0, row: 1, column: 1))
    try equal(r.cell.selectedRange().location, 1)
    r.key(#selector(NSResponder.moveRight(_:)))
    try equal(r.t.place.selection.location, table.utf16.count)
    r.go(0)
    r.key(#selector(NSResponder.moveRightAndModifySelection(_:)))
    try equal(r.t.place.selection.length, table.utf16.count)
  }
  check("table view: enter and leave a last row, tab, line breaks") {
    let r = Rig(table)
    let t = r.editor.tables
    t.go(CellPlace(table: 0, row: 0, column: 0))
    r.key(#selector(NSResponder.insertBacktab(_:)))
    try equal(r.cell.at?.column, 0)
    r.key(#selector(NSResponder.insertTab(_:)))
    try equal(r.cell.at?.column, 1)
    r.key(#selector(NSResponder.insertNewline(_:)))
    try equal(r.cell.at?.row, 1)
    r.key(#selector(NSResponder.insertLineBreak(_:)))
    try expect(r.d.string.contains("<br>"), "line break")
    r.key(#selector(NSResponder.insertNewline(_:)))
    try equal(r.cell.at, CellPlace(table: 0, row: 2, column: 0))
    r.key(#selector(NSResponder.insertNewline(_:)))
    try expect(r.cell.at == nil && r.d.string.hasSuffix("\n"), "left empty last row")
    r.undo()
    try equal(r.cell.at?.row, 2)
  }
  check("table view: edge deletion, tab extension and vertical exit at document ends") {
    let r = Rig(table, at: 0), t = r.editor.tables
    r.key(#selector(NSResponder.deleteForward(_:)))
    try equal(r.d.string, "")
    r.undo()
    try equal(r.d.string, table)
    try equal(r.t.place.selection.location, 0)
    r.go(table.utf16.count)
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, "")
    r.undo()
    try equal(r.t.place.selection.location, table.utf16.count)
    let first = CellPlace(table: 0, row: 0, column: 0)
    t.go(first, all: false)
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, table)
    r.key(#selector(NSResponder.moveUp(_:)))
    try equal(r.cell.at, nil)
    try equal(r.t.place.selection.location, 0)
    let last = CellPlace(table: 0, row: 1, column: 1)
    t.enterEdge(last, forward: false)
    r.key(#selector(NSResponder.deleteForward(_:)))
    try equal(r.d.string, table)
    r.key(#selector(NSResponder.moveDown(_:)))
    try equal(r.d.string, table + "\n")
    try equal(r.cell.at, nil)
    r.undo()
    try equal(r.cell.at, last)
    r.key(#selector(NSResponder.insertTab(_:)))
    try equal(r.cell.at, CellPlace(table: 0, row: 2, column: 0))
    r.undo()
    try equal(r.d.string, table)
    r.cell.selectAll(nil)
    try equal(r.cell.selectedRange().length, 1)
  }
  check("table view: menu availability, alignment and resize on reopening") {
    let r = Rig("| A | B |\n| -----: | :---: |\n| C<br>D | E |")
    let t = r.editor.tables, g = t.grids[0]
    let first = CellPlace(table: 0, row: 0, column: 0), next = CellPlace(table: 0, row: 1, column: 1)
    try equal(t.operations(first).flatMap { $0 }.map(\.0), ["上面加一行", "下面加一行", "左边加一列", "右边加一列", "左对齐", "居中", "右对齐", "自动列宽", "删掉这一列", "删掉表格"])
    try expect(t.operations(next).flatMap { $0 }.contains(where: { $0.1 == .deleteRow }), "body row deletion")
    t.go(first)
    try equal((r.cell.typingAttributes[.paragraphStyle] as? NSParagraphStyle)?.alignment, .right)
    try expect(g.shape.heights[1] > g.shape.heights[0], "hard break measures two lines")
    t.change(first, .align(.left))
    try equal((r.cell.typingAttributes[.paragraphStyle] as? NSParagraphStyle)?.alignment, .left)
    let fresh = Rig(r.d.string)
    try equal(fresh.editor.tables.grids[0].shape, g.shape)
    let old = r.d.revision
    t.change(first, .deleteRow)
    try equal(r.d.revision, old)
    let single = Rig("| A |\n| --- |")
    try expect(!single.editor.tables.operations(first).flatMap { $0 }.contains(where: { $0.1 == .deleteColumn }), "last column menu")
  }
  check("table view: a column's width moves no caret, no selection, no keyboard") {
    let one = "| A | B |\n| --- | --- |\n| C | D |", text = "前文\n" + one + "\n中间\n" + one + "\n后文"
    let second = 3 + one.utf16.count + 4, end = text.utf16.count
    /// The first table's first column by hand, back to automatic, the menu's row, one after the other.
    func widths(_ r: Rig, _ grid: Int, _ look: (String) throws -> Void) throws {
      let g = r.editor.tables.grids[grid]
      func line() -> NSPoint { NSPoint(x: g.rect(0, 0)!.maxX, y: 10) }
      for how in ["dragged", "double click", "dragged again", "automatic"] {
        let was = r.d.string, steps = r.d.history.past.count
        switch how {
        case "double click": g.begin(line(), clicks: 2); g.finish()
        case "automatic": r.editor.tables.change(CellPlace(table: g.table, row: 0, column: 0), .autoWidths)
        default: g.begin(line()); g.stretch(NSPoint(x: line().x + 60, y: 10)); g.finish()
        }
        try expect(r.d.string != was && r.d.history.past.count == steps + 1, how)
        try look(how)
        try r.check(how)
      }
    }
    // in the text, before and behind, words selected, all across the table
    for (at, n) in [(1, 0), (end, 0), (end - 2, 1), (1, end - 2)] {
      let r = Rig(text)
      r.t.go(Place(selection: NSRange(location: at, length: n), backward: n > 1))
      try widths(r, 0) { how in
        let by = r.d.text.length - end, s = r.t.place
        try equal(s.selection, NSRange(location: at > 3 ? at + by : at, length: n > 1 ? n + by : n), how)
        try equal(s.backward, n > 1, how)
        try expect(r.cell.at == nil && r.window.firstResponder === r.t, "\(how): the keyboard")
      }
    }
    // in the other table, the one before it and the one behind
    for (cell, grid) in [(CellPlace(table: second, row: 1, column: 1), 0), (CellPlace(table: 3, row: 1, column: 1), 1), (CellPlace(table: 3, row: 1, column: 1), 0)] {
      let r = Rig(text), t = r.editor.tables
      t.go(cell)
      try widths(r, grid) { how in
        let by = r.d.text.length - end, moves = grid == 0
        try equal(r.cell.at, CellPlace(table: cell.table + (moves && cell.table == second ? by : 0), row: 1, column: 1), how)
        try equal(r.d.text.substring(with: r.cell.place.selection), "D", how)
        try expect(r.window.firstResponder === r.cell, "\(how): the keyboard")
      }
      r.type("字")
      try expect(r.d.string.components(separatedBy: "字").count == 2 && r.d.string.contains("| 字 |"), r.d.string)
    }
    // cells picked stay picked
    let r = Rig(text), t = r.editor.tables
    t.go(CellPlace(table: second, row: 0, column: 1))
    t.pick(from: CellPlace(table: second, row: 0, column: 1), to: CellPlace(table: second, row: 1, column: 0))
    try widths(r, 0) { how in
      let at = second + r.d.text.length - end
      try equal(t.picked, CellPick(start: CellPlace(table: at, row: 0, column: 1), end: CellPlace(table: at, row: 1, column: 0)), how)
    }
    // the keyboard is somewhere else, the caret in a cell or not
    for cell in [true, false] {
      let r = Rig(text), t = r.editor.tables, field = NSTextField(frame: NSRect(x: 0, y: 0, width: 50, height: 20))
      r.window.contentView!.addSubview(field)
      if cell { t.go(CellPlace(table: second, row: 1, column: 1)) } else { r.go(end) }
      r.window.makeFirstResponder(field)
      let had = r.window.firstResponder
      try widths(r, 0) { how in try expect(r.window.firstResponder === had && (r.cell.at != nil) == cell, "\(how): the keyboard isn't ours") }
    }
  }
  check("table view: a column's width scrolls nowhere") {
    let r = Rig(table + "\n" + (0..<200).map { "第 \($0) 行" }.joined(separator: "\n")), g = r.editor.tables.grids[0]
    r.go(r.d.text.length)
    r.t.scroll(.zero)
    let x = g.rect(0, 0)!.maxX
    g.begin(NSPoint(x: x, y: 10)); g.stretch(NSPoint(x: x + 60, y: 10)); g.finish()
    try equal(r.editor.contentView.bounds.minY, 0)
    try equal(r.t.place.selection.location, r.d.text.length)
  }
  check("table view: ⌥⌘ and an arrow move the row, the column") {
    func press(_ r: Rig, _ code: UInt16, _ more: NSEvent.ModifierFlags = []) {
      r.input.keyDown(with: NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [.option, .command, .function, .numericPad, more], timestamp: 0, windowNumber: r.window.windowNumber, context: nil, characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: code)!)
    }
    let (left, right, down, up) = (UInt16(123), UInt16(124), UInt16(125), UInt16(126))
    let s = "前\n|h|i|j|\n|---|:--------:|---|\n|a|  bcd|e|\n|k|l|m|", r = Rig(s), t = r.editor.tables
    t.go(CellPlace(table: 2, row: 1, column: 1), all: false)
    r.cell.setSelectedRange(NSRange(location: 1, length: 1))
    func at(_ row: Int, _ column: Int, _ what: String) throws {
      try equal(r.cell.at, CellPlace(table: 2, row: row, column: column), what)
      try equal(r.d.text.substring(with: r.cell.place.selection), "c", what)
      try expect(r.window.firstResponder === r.cell, what)
      try r.check(what)
    }
    press(r, down)
    try equal(r.d.string, "前\n|h|i|j|\n|---|:--------:|---|\n|k|l|m|\n|a|  bcd|e|"); try at(2, 1, "down")
    press(r, left)
    try equal(r.d.string, "前\n|i|h|j|\n|:--------:|---|---|\n|l|k|m|\n|  bcd|a|e|"); try at(2, 0, "left")
    try equal(t.grids[0].shape.columns[0], TableColumn(align: .center, width: 4))
    try equal(r.d.history.past.count, 2)
    // no further: nothing, and nobody else gets the key
    let steps = r.d.revision, said = Next()
    r.cell.nextResponder?.nextResponder = said
    press(r, down); press(r, left)
    try equal(r.d.revision, steps); try equal(said.keys, 0); try at(2, 0, "at the end")
    press(r, up); try at(1, 0, "up")
    press(r, up); try at(1, 0, "not over the head")
    press(r, right); press(r, right); try at(1, 2, "right")
    press(r, right); try at(1, 2, "right, at the end")
    while r.d.history.canUndo { r.undo() }
    try equal(r.d.string, s)
    // the head goes nowhere, its columns do
    t.go(CellPlace(table: 2, row: 0, column: 0))
    press(r, down); try equal(r.d.string, s)
    press(r, right); try equal(r.d.string, "前\n|i|h|j|\n|:--------:|---|---|\n|  bcd|a|e|\n|l|k|m|")
    r.undo()
    // cells picked, only read: nothing; ⇧ or ⌃ with it is another key
    t.go(CellPlace(table: 2, row: 1, column: 1))
    t.pick(from: CellPlace(table: 2, row: 1, column: 1), to: CellPlace(table: 2, row: 2, column: 1))
    press(r, down); try equal(r.d.string, s); try expect(t.picked != nil, "still picked")
    t.clearPick()
    press(r, down, .shift); try equal(r.d.string, s)
    r.editor.frozen = true
    press(r, down); try equal(r.d.string, s)
    r.editor.frozen = false
    // what is being composed goes in first
    t.go(CellPlace(table: 2, row: 1, column: 0))
    r.compose("zi")
    press(r, down)
    try equal(r.d.string, "前\n|h|i|j|\n|---|:--------:|---|\n|k|l|m|\n|zi|  bcd|e|")
    try expect(!r.editor.pending, "written")
  }
  check("table view: the menu's rows in their groups") {
    func titles(_ s: String, _ c: CellPlace) -> [String] {
      let r = Rig(s), g = r.editor.tables.grids[0], b = g.rect(c.row, c.column)!
      return g.menu(at: NSPoint(x: b.midX, y: b.midY))!.items.map { $0.isSeparatorItem ? "-" : $0.title }
    }
    let add = ["上面加一行", "下面加一行", "左边加一列", "右边加一列", "-", "左对齐", "居中", "右对齐", "-"]
    try equal(titles(table, CellPlace(table: 0, row: 1, column: 1)), add + ["删掉这一行", "删掉这一列", "删掉表格"])
    try equal(titles("|a|b|\n|-----|---|", CellPlace(table: 0, row: 0, column: 1)), add + ["自动列宽", "-", "删掉这一列", "删掉表格"])
    try equal(titles("|a|\n|---|", CellPlace(table: 0, row: 0, column: 0)), add + ["删掉表格"])
  }
  check("table view: structural keyboard shortcuts") {
    let r = Rig(table), t = r.editor.tables
    t.go(CellPlace(table: 0, row: 1, column: 0))
    for (code, flags, rows, cols) in [(UInt16(126), NSEvent.ModifierFlags([.control, .command]), 3, 2), (125, [.control, .command], 4, 2), (123, [.control, .command], 4, 3), (124, [.control, .command], 4, 4), (51, [.control, .command, .shift], 4, 3), (51, [.control, .command], 3, 3)] {
      let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: r.window.windowNumber, context: nil, characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: code)!
      r.cell.keyDown(with: e)
      try equal(t.size(of: 0).rows, rows)
      try equal(t.size(of: 0).columns, cols)
      try equal(r.window.firstResponder === r.cell, true)
    }
    while r.d.history.canUndo { r.undo() }
    try equal(r.d.string, table)
  }
  check("table view: shift pick, escape and directional keys") {
    let r = Rig(table), t = r.editor.tables, g = t.grids[0]
    let first = CellPlace(table: 0, row: 0, column: 0)
    t.go(first, all: false)
    let b = g.rect(1, 1)!
    g.begin(NSPoint(x: b.midX, y: b.midY), shift: true)
    g.finish()
    try equal(t.picked?.start, first)
    try equal(t.picked?.end, CellPlace(table: 0, row: 1, column: 1))
    try expect(r.window.firstResponder === r.cell && r.t.place.selection.length == 0, "one selection and first responder")
    r.key(#selector(NSResponder.cancelOperation(_:)))
    try equal(t.picked, nil)
    try equal(r.cell.at, first)
    t.pick(from: first, to: CellPlace(table: 0, row: 1, column: 1))
    r.key(#selector(NSResponder.insertTab(_:)))
    try equal(t.picked, nil)
    try equal(r.cell.at?.column, 1)
  }
  check("table view: vertical movement and body goal") {
    let r = Rig("前一行\n" + table + "\n后")
    let t = r.editor.tables
    r.go(1)
    r.key(#selector(NSResponder.moveDown(_:)))
    try equal(r.cell.at?.row, 0)
    let goal = r.t.goalX
    r.key(#selector(NSResponder.moveDown(_:)))
    try equal(r.cell.at?.row, 1)
    try equal(r.t.goalX, goal)
    r.key(#selector(NSResponder.moveDown(_:)))
    try equal(r.cell.at, nil)
    try equal(r.t.goalX, goal)
    r.key(#selector(NSResponder.moveUp(_:)))
    try equal(r.cell.at?.row, 1)
    t.out(4)
  }
  check("table view: rectangle clipboard") {
    let r = Rig(table)
    let t = r.editor.tables, a = CellPlace(table: 0, row: 0, column: 0), b = CellPlace(table: 0, row: 1, column: 1)
    t.go(a)
    t.pick(from: a, to: b)
    try expect(t.copyPick(), "private pasteboard write")
    try expect(r.cell.board.string(forType: .string)?.contains("| C | D |") == true, "Markdown")
    try expect(r.cell.board.string(forType: .html)?.contains("<td>") == true || r.cell.board.string(forType: .html)?.contains("<td ") == true, "HTML")
    r.cell.cut(nil)
    try equal(t.grids[0].shape.words, [["", ""], ["", ""]])
    r.undo()
    try equal(r.d.string, table)
    t.pick(from: a, to: b)
    r.cell.board.clearContents()
    try expect(r.cell.board.setString("粘贴", forType: .string), "private pasteboard seed")
    r.cell.paste(nil)
    try equal(t.grids[0].shape.words, [["粘贴", "B"], ["C", "D"]])
    r.undo()
    try equal(r.d.string, table)
  }
  check("table view: rectangle clear, replace and undo") {
    let r = Rig(table)
    let t = r.editor.tables, a = CellPlace(table: 0, row: 0, column: 0), b = CellPlace(table: 0, row: 1, column: 1)
    t.go(a)
    t.pick(from: a, to: b)
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try expect(t.picked != nil, "selection retained")
    try equal(t.grids[0].shape.words, [["", ""], ["", ""]])
    r.undo()
    try equal(r.d.string, table)
    try equal(t.picked, nil)
    t.pick(from: a, to: b)
    r.type("新")
    try equal(t.grids[0].shape.words, [["新", "B"], ["C", "D"]])
    try equal(t.picked, nil)
    r.undo()
    try equal(r.d.string, table)
    t.pick(from: a, to: b)
    r.word("zi", "字")
    try equal(t.grids[0].shape.words, [["字", "B"], ["C", "D"]])
    r.undo()
    try equal(r.d.string, table)
  }
  check("table view: mouse rectangle and body selection") {
    let r = Rig("前\n" + table + "\n后")
    let t = r.editor.tables, g = t.grids[0]
    let a = g.rect(0, 0)!, b = g.rect(1, 1)!
    g.begin(NSPoint(x: a.midX, y: a.midY))
    g.stretch(NSPoint(x: b.midX, y: b.midY))
    try equal(t.picked?.rows, 0...1)
    try equal(t.picked?.columns, 0...1)
    g.stretch(NSPoint(x: a.midX, y: a.midY))
    try equal(t.picked, nil)
    g.stretch(NSPoint(x: b.midX, y: g.bounds.maxY + 20))
    try equal(t.picked, nil)
    try expect(r.t.place.selection.length >= table.utf16.count, "body selection")
    g.stretch(NSPoint(x: b.midX, y: b.midY))
    try equal(t.picked?.rows, 0...1)
    g.finish()
  }
  check("table view: width drag, quantization, automatic and scrolling") {
    let r = Rig("| A | B |\n| ----- | " + String(repeating: "-", count: 100) + " |\n| C | D |")
    let t = r.editor.tables, g = t.grids[0], start = r.d.string, rev = r.d.revision
    let line = g.rect(0, 0)!.maxX
    g.begin(NSPoint(x: line, y: 10))
    g.stretch(NSPoint(x: line + 47, y: 10))
    try equal(r.d.revision, rev)
    try equal(r.d.string, start)
    let width = g.rect(0, 0)!.width
    g.finish()
    try equal(r.d.revision, rev + 1)
    try expect(abs(g.rect(0, 0)!.width - width) <= 1, "width retained")
    try expect(g.maxOffset > 0, "horizontal scroll")
    g.scroll(to: 20)
    try equal(g.offset, 20)
    t.go(CellPlace(table: 0, row: 0, column: 0))
    try equal(g.offset, 0)
    r.undo()
    try equal(r.d.string, start)
    g.begin(NSPoint(x: g.rect(0, 0)!.maxX, y: 10), clicks: 2)
    try equal(g.shape.columns[0].width, nil)
  }
  check("table view: geometry of inactive and active glyphs and narrower viewport") {
    let r = Rig("| abc | def |\n| :---------: | " + String(repeating: "-", count: 100) + ": |")
    let t = r.editor.tables, g = t.grids[0]
    let a = g.glyph(0, 0, at: 0, len: 1)!
    t.go(CellPlace(table: 0, row: 0, column: 0), all: false)
    let b = g.glyph(0, 0, at: 0, len: 1)!
    try expect(abs(a.minX-b.minX) <= 1 && abs(a.minY-b.minY) <= 1, "active and drawn glyph position: \(a) vs \(b)")
    let width = g.bounds.width
    r.editor.setFrameSize(NSSize(width: 480, height: 700))
    try expect(g.bounds.width < width, "narrower body")
    g.scroll(to: 25)
    let before = g.rect(0, 0)!
    try equal(r.cell.frame.minX, before.minX + TableGrid.pad)
    r.editor.setFrameSize(NSSize(width: 860, height: 700))
    try expect(g.bounds.width >= width, "restored body")
  }
  check("table view: frozen, nothing changes the table; thawed, it does") {
    let r = Rig(table), t = r.editor.tables, was = r.d.string, rev = r.d.revision
    let last = CellPlace(table: 0, row: t.size(of: 0).rows - 1, column: t.size(of: 0).columns - 1)
    t.go(last, all: false)
    try expect(r.editor.freeze(), "nothing pending")
    for (_, op) in t.operations(CellPlace(table: 0, row: 1, column: 1)).flatMap({ $0 }) { t.change(CellPlace(table: 0, row: 1, column: 1), op) }
    t.pick(from: CellPlace(table: 0, row: 0, column: 0), to: last)
    t.erasePick()
    t.clearPick()
    for k in [#selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertNewline(_:)), #selector(NSResponder.insertLineBreak(_:)), #selector(NSResponder.deleteBackward(_:))] { r.cell.doCommand(by: k) }
    t.newline()
    t.tab(false)
    t.vertical(true, x: 10)
    let g = t.grids[0], x = g.rect(0, 0)!.maxX
    g.begin(NSPoint(x: x, y: 10)); g.stretch(NSPoint(x: x + 60, y: 10)); g.finish()
    r.undo()
    try equal(r.d.string, was)
    try equal(r.d.revision, rev)
    r.editor.frozen = false
    t.go(last, all: false)
    t.change(last, .rowBelow)
    try expect(r.d.string != was, "thawed")
  }
  check("table view: a cell being written has the rows it has set in one go") {
    func rows(_ l: NSLayoutManager, _ box: NSTextContainer) -> [String] {
      var out: [String] = []
      l.enumerateLineFragments(forGlyphRange: l.glyphRange(for: box)) { r, u, _, g, _ in
        // (which of the two rows a hidden character between them is in is nobody's business)
        let seen = (g.location..<NSMaxRange(g)).filter { l.propertyForGlyph(at: $0) != .null }.map { l.characterIndexForGlyph(at: $0) }
        out.append("\(r.minY) \(r.height) \(seen)")
      }
      return out
    }
    func stands(_ r: Rig, _ what: @autoclosure () -> String) throws {
      let box = r.cell.textContainer!, once = TableMeasure.Laid(r.cell.textStorage!, width: box.size.width, r.t.styler)
      let mine = rows(r.cell.layoutManager!, box), want = rows(once.layout, once.container)
      try expect(mine == want, "\(what()): \(r.cell.string.debugDescription), \(box.size.width) wide\n    \(mine.joined(separator: "\n    "))\n    in one go\n    \(want.joined(separator: "\n    "))")
      // (or as high as the row is when nothing in it shows its marks)
      guard let a = r.editor.tables.active, let q = r.t.map.tables.first else { return }
      let p = r.d.parsed, idle = TableMeasure().measure(p, p.lines[q.lines.lowerBound].block!, r.t.styler).heights[a.place.row]
      try equal(a.grid.shape.heights[a.place.row], max(idle, ceil(max(r.editor.theme.lineHeight(), once.height) + 6)), "\(what()): the row")
    }
    // a formula over three lines of a cell, and a letter behind it
    let r = Rig("| 甲 |\n| --- |\n| $$<br>z^2<br>$$ |", at: 0)
    r.drawing()
    r.editor.tables.go(CellPlace(table: 0, row: 1, column: 0), all: false)
    r.cell.setSelectedRange(NSRange(location: r.cell.string.utf16.count, length: 0))
    r.settle()
    r.cell.insertText("乙", replacementRange: r.none)
    r.settle()
    try stands(r, "a letter behind a formula")
    // no line is behind one that ends the cell; an empty last line is as high as any, whatever it would be typed in
    for size in [14, 17, 20] as [CGFloat] {
      let r = Rig("| 甲 |\n| --- |\n| $甲<br>乙$ |\n| 甲<br>**乙** |", at: 0, theme: Theme(size: size)), line = r.editor.theme.lineHeight()
      r.drawing()
      r.settle()
      try equal(r.editor.tables.grids[0].shape.heights, [line + 6, line + 6, line * 2 + 6], "at \(size)")
      r.editor.tables.go(CellPlace(table: 0, row: 2, column: 0), all: false)
      r.cell.setSelectedRange(NSRange(location: r.cell.string.utf16.count, length: 0))
      r.cell.insertLineBreak(nil)
      r.settle()
      try stands(r, "a break behind bold")
      try equal(r.editor.tables.grids[0].shape.heights[2], line * 3 + 6, "at \(size), a break behind bold")
    }
    let bits = ["字", "月色一直通向雨声", "，", "a", " ", "The words", "\\*", "**粗**", "~~小路~~", "`code`", "`一`", "[字](https://e.com)", "$x$", "$$\nz^2\n$$", "#标签", "👩🏽‍💻", "\n", "\n", "$", "`"]
    var bad: [String] = []
    for seed in 0..<60 {
      var g = Seeded(UInt64(seed + 700))
      // (columns of 6 to 30 letters, and one as wide as its words)
      let r = Rig("| 甲 |\n| \(seed % 3 == 0 ? "---" : String(repeating: "-", count: Int.random(in: 6...30, using: &g))) |\n|  |", at: 0)
      r.drawing()
      r.editor.tables.go(CellPlace(table: 0, row: 1, column: 0), all: false)
      var trail: [String] = []
      do {
        for turn in 0..<40 {
          let n = r.cell.string.utf16.count, b = bits.randomElement(using: &g)!
          switch Int.random(in: 0..<10, using: &g) {
          case 0..<3: let to = Int.random(in: 0...n, using: &g); trail.append("go \(to)"); r.cell.setSelectedRange(NSRange(location: to, length: 0))
          case 3..<8: trail.append("type \(b.debugDescription)"); r.now += 0.7; r.cell.insertText(b, replacementRange: r.none)
          case 8: trail.append("⌫"); r.cell.deleteBackward(nil)
          default: trail.append("undo"); r.undo()
          }
          r.settle()
          guard r.editor.tables.active != nil else { break }
          try stands(r, "seed \(seed), \(turn): \(trail.suffix(3))")
        }
      } catch { bad.append((error as? Failure)?.what ?? "\(error)") }
    }
    try expect(bad.isEmpty, "\(bad.count) of 60:\n\(bad.prefix(12).joined(separator: "\n"))")
  }
  check("table view: `<br>` typed out is a break, and the keys go on") {
    let r = Rig("|a|b|\n|---|---|\n|c|d|")
    let c = CellPlace(table: 0, row: 1, column: 0)
    r.editor.tables.go(c, all: false)
    r.cell.setSelectedRange(NSRange(location: 1, length: 0))
    for ch in "<br>x" { r.cell.insertText(String(ch), replacementRange: NSRange(location: NSNotFound, length: 0)) }
    try equal(r.cell.string, "c\nx")
    try expect(!r.editor.pending, "all of it written")
    r.editor.tables.tab(false)
    try equal(r.editor.tables.active!.place.column, 1)
    try equal(r.d.string, "|a|b|\n|---|---|\n|c<br>x|d|")
  }
  check("table view: the column makes room for what is being composed, as it will once it is there") {
    let r = Rig("|a|b|\n|---|---|\n|c|d|"), c = CellPlace(table: 0, row: 1, column: 0)
    r.editor.tables.go(c, all: false)
    r.cell.setSelectedRange(NSRange(location: 1, length: 0))
    r.cell.setMarkedText("zhongguoren", selectedRange: NSRange(location: 11, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0))
    let g = r.editor.tables.grids[0], during = g.rect(1, 0)!, next = g.rect(1, 1)!
    try expect(during.height < 40, "one line: \(during.height)")
    r.cell.insertText("zhongguoren", replacementRange: NSRange(location: NSNotFound, length: 0))
    try equal(r.editor.tables.grids[0].rect(1, 0)!, during)
    try equal(r.editor.tables.grids[0].rect(1, 1)!, next)
    try equal(r.cell.frame, during.insetBy(dx: TableGrid.pad, dy: 0))
  }
  check("table view: another article takes the place of one that can't be finished") {
    let r = Rig("|[^ab]|b|\n|---|---|\n|c|d|")
    r.editor.tables.go(CellPlace(table: 0, row: 0, column: 0), all: false)
    r.cell.setSelectedRange(NSRange(location: 3, length: 0))
    r.cell.insertText("\n", replacementRange: NSRange(location: NSNotFound, length: 0))
    r.editor.load("other")
    try equal(r.d.string, "other")
    try expect(!r.editor.pending && r.editor.tables.active == nil, "nothing left of it")
    try expect(r.editor.freeze(), "frozen")
    r.editor.load("third")
    try equal(r.d.string, "third")
  }
  check("table view: scroll gesture ownership") {
    var still = TableWheel()
    _ = still.handles(x: 0, y: 0, phase: .began, momentum: [], offset: 0, limit: 100)
    try expect(still.handles(x: -5, y: 1, phase: .changed, momentum: [], offset: 0, limit: 100), "begun without moving, then sideways: the table's")
    var w = TableWheel()
    try expect(w.handles(x: -10, y: 1, phase: .began, momentum: [], offset: 0, limit: 100), "horizontal")
    try expect(w.handles(x: -10, y: 1, phase: .changed, momentum: [], offset: 100, limit: 100), "owned at end")
    try expect(w.handles(x: -10, y: 1, phase: [], momentum: .ended, offset: 100, limit: 100), "momentum")
    try expect(!w.handles(x: -1, y: 10, phase: .began, momentum: [], offset: 0, limit: 100), "vertical")
    try expect(!w.handles(x: -10, y: 0, phase: .changed, momentum: [], offset: 0, limit: 100), "still vertical")
  }
  check("table view: marked text only grows its row temporarily") {
    let r = Rig("| A | B |\n| ----- | --- |\n| C | D |")
    let t = r.editor.tables, g = t.grids[0], rev = r.d.revision, h = g.shape.heights
    t.go(CellPlace(table: 0, row: 0, column: 0))
    r.compose(String(repeating: "a", count: 30))
    try equal(r.d.revision, rev)
    try expect(g.shape.heights[0] > h[0], "composition height")
    try equal(g.shape.heights[1], h[1])
    r.undo()
    try equal(g.shape.heights, h)
    try equal(r.d.revision, rev)
  }
  check("table view: 600 by 6 typing latency") {
    let head = "| A | B | C | D | E | F |"
    let rule = "| --- | --- | --- | --- | --- | --- |"
    let rows = (1..<600).map { "| \($0) | B | C | D | E | F |" }
    let r = Rig(([head, rule] + rows).joined(separator: "\n"))
    r.editor.tables.go(CellPlace(table: 0, row: 300, column: 2))
    var times: [Double] = []
    for _ in 0..<100 {
      let start = ProcessInfo.processInfo.systemUptime
      r.type("字")
      times.append((ProcessInfo.processInfo.systemUptime - start) * 1000)
    }
    times.sort()
    print("600 × 6, 100 keystrokes: median \(times[50]) ms, worst \(times.last!) ms")
    try expect(times[50] <= 25, "median typing time")
  }
  check("table view: random structural steps and body edits undo and redo") {
    for seed in 0..<20 {
      let r = Rig("前\n" + table + "\n后")
      let t = r.editor.tables, original = r.d.string
      var random = Seeded(UInt64(seed + 800))
      for _ in 0..<30 {
        let n = t.size(of: 2)
        let c = CellPlace(table: 2, row: Int.random(in: 0..<n.rows, using: &random), column: Int.random(in: 0..<n.columns, using: &random))
        t.go(c)
        switch Int.random(in: 0..<12, using: &random) {
        case 10: t.change(c, .moveRow(Bool.random(using: &random) ? 1 : -1))
        case 11: t.change(c, .moveColumn(Bool.random(using: &random) ? 1 : -1))
        case 0: t.tab(false)
        case 1: t.change(c, .rowBelow)
        case 2: t.change(c, .columnRight)
        case 3: t.change(c, .deleteRow)
        case 4: t.change(c, .deleteColumn)
        case 5: t.change(c, .width(6))
        case 6: t.change(c, .align(.right))
        case 7:
          let end = CellPlace(table: 2, row: n.rows - 1, column: n.columns - 1)
          t.pick(from: c, to: end)
          t.erasePick()
        case 8: r.go(r.d.text.length); r.type("尾")
        default: r.type("字")
        }
        try r.check("table seed \(seed)")
      }
      let end = r.d.string
      while r.d.history.canUndo { r.undo() }
      try equal(r.d.string, original)
      while r.d.history.canRedo { r.redo() }
      try equal(r.d.string, end)
      try r.check("redone table seed \(seed)")
    }
  }
  check("review4 random: empty an unclosed cell with trailing spaces") {
    let r = Rig("|a|b|\n|---|---|\n|x|  b  ")
    r.editor.tables.go(CellPlace(table: 0, row: 1, column: 1))
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, "|a|b|\n|---|---|\n|x|    |")
    try expect(!r.editor.pending, "last cell closed without losing spaces")
  }
  check("review4 random: ragged tables, input, gestures and history") {
    for seed in 0..<40 {
      var rng = Seeded(UInt64(4100 + seed))
      let words = ["a", "  b  ", "", "a<BR />b", "x<br ><br>y", "``x<br>y``", "`a|b`", "🥝", "e\u{301}", "a<br>\u{301}b", "[^a<br>b]", "\\|"]
      let count = { (n: Int) in Int.random(in: 1...n, using: &rng) }
      // Separate rule syntax from rows: only the rule may omit its opening pipe.
      var lines: [String] = []
      for row in 0..<4 {
        if row == 1 {
          let parts = (0..<count(4)).map { _ in ["---", ":-----", "---:", ":---:"].randomElement(using: &rng)! }
          lines.append((seed % 2 == 0 ? "|" : "") + parts.joined(separator: "|") + (seed % 3 == 0 ? "|" : ""))
        } else {
          var parts = (0..<count(5)).map { _ in words.randomElement(using: &rng)! }
          if seed % 4 == 0 && row == 3 { parts[parts.count - 1] = "a\\" }
          let close = parts.last!.isEmpty || (!parts.last!.hasSuffix("\\") && count(2) == 1)
          lines.append("|" + parts.joined(separator: "|") + (close ? "|" : ""))
        }
      }
      let original = "前\n" + lines.joined(separator: "\n") + "\n后"
      let r = Rig(original), t = r.editor.tables
      func snapshot() -> [[String]] {
        let p = r.d.parsed, b = p.blocks.first(where: { $0.kind == .table })!
        return b.lines.enumerated().map { i, line in
          let s = p.string.substring(with: p.lineRange(line)) as NSString
          return cellSpans(s, rule: i == 1).map { s.substring(with: $0.outer) }
        }
      }
      var trace: [String] = []
      do {
        for step in 0..<40 {
          let n = t.size(of: 2), c = CellPlace(table: 2, row: count(n.rows) - 1, column: count(n.columns) - 1)
          let old = snapshot(), before = r.d.string
          t.go(c)
          let op = count(16), row = c.row == 0 ? 0 : c.row + 1
          trace.append("\(step): op \(op) row \(c.row) col \(c.column) \(before.debugDescription)")
          var rowMap = old.indices.map(Optional.some), columnMap = (0..<n.columns).map(Optional.some)
          var changedCell = false, changedRule: Int?
          switch op {
          case 1: r.type(["字", "🥝", "e\u{301}", "x", "\\", "|"].randomElement(using: &rng)!); changedCell = true
          case 2: r.key(#selector(NSResponder.deleteBackward(_:))); changedCell = true
          case 3: r.key(#selector(NSResponder.insertLineBreak(_:))); changedCell = true
          case 4:
            r.compose("zhongguorenmin")
            let g = t.grids[0], target = g.rect(c.row, (c.column + 1) % n.columns)!
            g.begin(NSPoint(x: target.midX, y: target.midY)); g.finish()
            changedCell = true
          case 5:
            let g = t.grids[0]; g.reveal(c)
            let box = g.rect(c.row, c.column)!.intersection(g.bounds)
            g.begin(NSPoint(x: box.midX, y: box.midY)); g.finish()
          case 6: t.change(c, .width(Double(count(6)) + 2.5)); changedRule = c.column
          case 7: t.change(c, .rowBelow)
            if r.d.string != before { rowMap.insert(nil, at: max(1, row) + 1) }
          case 8: t.change(c, .deleteRow)
            if r.d.string != before { rowMap.remove(at: row) }
          case 9: t.change(c, .columnRight)
            if r.d.string != before { columnMap.insert(nil, at: c.column + 1) }
          case 10: t.change(c, .deleteColumn)
            if r.d.string != before { columnMap.remove(at: c.column); changedRule = c.column }
          case 11:
            if let last = r.d.history.past.last {
              let expected = NSMutableString(string: before)
              for change in last.changes.reversed() {
                expected.replaceCharacters(in: NSRange(location: change.at, length: change.new.utf16.count), with: change.old)
              }
              r.undo()
              try expect(same(r.d.string, expected as String), "undo must restore the prior source")
              try r.check("seed \(seed) step \(step)")
              r.redo()
              try expect(same(r.d.string, before), "redo must restore the source")
            }
          case 12:
            t.tab(true)
          case 13:
            t.change(c, .rowAbove)
            if r.d.string != before {
              if row == 0 { rowMap = [nil, 1, 0] + rowMap.dropFirst(2) }
              else { rowMap.insert(nil, at: row) }
            }
          case 14:
            t.change(c, .columnLeft)
            if r.d.string != before { columnMap.insert(nil, at: c.column) }
          case 15:
            r.key(#selector(NSResponder.moveRight(_:)))
          default: t.change(c, .align(.center)); changedRule = c.column
          }
          let now = snapshot()
          for (j, oldRow) in rowMap.enumerated() {
            guard let i = oldRow else { continue }
            for (k, oldColumn) in columnMap.enumerated() {
              guard let col = oldColumn, col < old[i].count, !(changedCell && i == row && col == c.column),
                !(i == 1 && changedRule == col) else { continue }
              let was = old[i][col]
              try expect(j < now.count && k < now[j].count, "untouched cell disappeared: \(i),\(col)")
              let fresh = now[j][k]
              try expect(same(was, fresh) || (endsInEscape(was as NSString) && same(was + " ", fresh)) ||
                (i == 1 && (col == 0 || k == 0) && same(was.trimmingCharacters(in: .whitespaces), fresh.trimmingCharacters(in: .whitespaces))), "untouched cell changed: \(was.debugDescription) → \(fresh.debugDescription)")
            }
          }
          if !r.editor.pending, r.cell.at != nil {
            try expect(same(r.cell.string, CellText(r.d.text.substring(with: r.cell.span)).words), "active words differ from source")
          }
          try r.check("seed \(seed) step \(step)")
          try expect(!r.editor.pending, "pending after ordinary operation")
        }
        while r.d.history.canUndo {
          let revision = r.d.revision
          r.undo()
          try expect(r.d.revision > revision, "undo must advance")
        }
        try expect(same(r.d.string, original), "undo must restore the initial source")
      } catch {
        print("random seed \(4100 + seed):\n" + trace.joined(separator: "\n"))
        throw error
      }
    }
  }

}
