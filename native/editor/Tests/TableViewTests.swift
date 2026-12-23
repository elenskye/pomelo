// Tables driven through the same text views and layout as the editor.
import AppKit

func registerTableViewTests() {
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
    try equal(t.operations(first).map(\.0), ["上面加一行", "下面加一行", "左边加一列", "右边加一列", "左对齐", "居中", "右对齐", "自动列宽", "删掉这一列", "删掉表格"])
    try expect(t.operations(next).contains(where: { $0.1 == .deleteRow }), "body row deletion")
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
    try expect(!single.editor.tables.operations(first).contains(where: { $0.1 == .deleteColumn }), "last column menu")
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
    for (_, op) in t.operations(CellPlace(table: 0, row: 1, column: 1)) { t.change(CellPlace(table: 0, row: 1, column: 1), op) }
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
        switch Int.random(in: 0..<10, using: &random) {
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
}
