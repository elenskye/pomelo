// What is shown is a function of the text, the folds, the caret and what has been drawn so far: after any row of edits,
// folds, moves, undos and pictures coming late, a view made afresh shows the same.
import AppKit

private let sample = "# 一\n甲 **乙** `丙`\n![](a.png)\n- 子 [字](https://e.com)\n  - 孙\n  $$\n  x^2\n  $$\n  - 孙二\n## 二\n| 甲 | 乙 |\n| --- | --- |\n| **A** 甲 `c` | [字](u) $x$ |\n\n```mermaid\ngraph TD\nA-->B\n```\n# 三\n> [!TIP]\n> 提示\n![[念念不忘/一条]]\n```js\nlet a = 1\n```\n段 $y$ 落 ![](b.png) 尾 :pm-star:\n# 四\n![](没有.png)"

private let pastes: [(String, String?)] = [
  ("新", nil), ("一\n二\n", nil), ("| 子 | 丑 |\n| --- | --- |\n| 1 | 2 |", nil), ("```\nx", nil), ("https://a.com/b|c", nil), ("a|b *c* \\", nil),
  ("粗 一 二", "<p>粗 <b>字</b> a*b</p><ol><li>一</li><li>二</li></ol>"), ("格", "<table><tr><th>甲</th><th>乙</th></tr><tr><td>a|b</td><td><b>c</b></td></tr></table>"),
]

private extension Rig {
  func event(_ t: NSEvent.EventType, _ p: NSPoint, _ clicks: Int = 1, _ flags: NSEvent.ModifierFlags = []) -> NSEvent {
    NSEvent.mouseEvent(with: t, location: self.t.convert(p, to: nil), modifierFlags: flags, timestamp: 0, windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: clicks, pressure: 1)!
  }
  /// Pressed at `a`, let go at `b`.
  func press(_ a: NSPoint, _ b: NSPoint? = nil, clicks: Int = 1, _ flags: NSEvent.ModifierFlags = []) {
    if let b { window.postEvent(event(.leftMouseDragged, b, clicks, flags), atStart: false) }
    window.postEvent(event(.leftMouseUp, b ?? a, clicks, flags), atStart: false)
    t.mouseDown(with: event(.leftMouseDown, a, clicks, flags))
    settle(0.02)
  }
  /// On the bare page, far under the last line.
  var bare: NSPoint { NSPoint(x: t.textContainerOrigin.x + 60, y: t.bounds.maxY - 20) }
}

func registerViewTests() {
  check("under a short text: a click goes to its end") {
    for text in ["甲乙丙丁戊己庚", "甲\n乙丙丁戊己庚", "甲乙\n", "", "# 甲乙丙丁", "> 甲乙丙丁戊", "- 甲乙丙丁", "```\n甲乙丙丁\n```", "甲\n---", "甲乙 [丙丁](https://a.com)", "# 甲乙丙丁 <!-- {\"fold\":true} -->"] {
      for way in ["click", "right"] {
        let r = Rig(text, at: 0), what = "\(way) under \(text.debugDescription)"
        r.editor.bars.open = { _, _, _ in }
        if way == "click" { r.press(r.bare) } else { r.t.rightMouseDown(with: r.event(.rightMouseDown, r.bare)) }
        let end = text.hasSuffix("-->") ? "# 甲乙丙丁".utf16.count : text.utf16.count
        try equal(r.t.place.selection, NSRange(location: end, length: 0), what)
        try expect(!r.d.history.canUndo && r.d.string == text, "\(what): written")
        try r.check(what)
      }
    }
    // from above, and from there up
    let r = Rig("甲乙丙丁戊\n己庚辛壬癸", at: 0), top = r.t.row(0)!, first = NSPoint(x: r.t.textContainerOrigin.x + r.t.caretX(1), y: r.t.textContainerOrigin.y + top.midY)
    r.press(first, r.bare)
    try equal(r.t.place.selection, NSRange(location: 1, length: 10), "selected down to there")
    r.go(0)
    r.press(r.bare, first)
    try equal(r.t.place, Place(selection: NSRange(location: 1, length: 10), backward: true), "and up from there")
    r.go(2)
    r.press(r.bare, clicks: 1, .shift)
    try equal(r.t.place.selection, NSRange(location: 2, length: 9), "with ⇧")
    // what is folded at the end is selected with it
    let f = Rig("甲\n# 乙丙丁戊\n己", at: 0)
    f.editor.folds = [2]
    f.press(NSPoint(x: f.t.textContainerOrigin.x + f.t.caretX(0), y: f.t.textContainerOrigin.y + f.t.row(0)!.midY), f.bare)
    try equal(f.t.place.selection, NSRange(location: 0, length: f.d.text.length), "a fold")
    f.press(f.bare)
    try equal(f.t.place.selection.location, 8, "the folded line's end")
    try equal(f.d.string, "甲\n# 乙丙丁戊\n己")
  }
  check("a press whose release never comes ends by itself, one with ⌃ is only the menu's") {
    let held = Press.held
    defer { Press.held = held }
    Press.held = { false }
    let text = "甲乙丙丁 [戊](https://e.com)\n\n| 子 | 丑 |\n| --- | --- |\n| 寅 | 卯 |", r = Rig(text, at: 0), table = (text as NSString).range(of: "| 子").location
    r.editor.bars.open = { _, _, _ in }
    let word = NSPoint(x: r.t.textContainerOrigin.x + r.t.caretX(2), y: r.t.textContainerOrigin.y + r.t.row(0)!.midY)
    let grid = r.editor.tables.grids[0], box = grid.rect(1, 1)!, inCell = r.t.convert(NSPoint(x: box.minX + 12, y: box.midY), from: grid)
    func alone(_ v: NSView, _ p: NSPoint, _ flags: NSEvent.ModifierFlags = []) throws {
      // (one that waits is let go in the end; not by the clock, the Mac may be busy)
      var over = false, rescued = false
      DispatchQueue.main.asyncAfter(deadline: .now() + 30) {
        if !over { rescued = true; r.window.postEvent(r.event(.leftMouseUp, p), atStart: false) }
      }
      v.mouseDown(with: r.event(.leftMouseDown, p, 1, flags))
      over = true
      try expect(!rescued, "it waited")
      r.settle(0.02)
    }
    try alone(r.t, word)
    try equal(r.t.place, Place(selection: NSRange(location: 2, length: 0)), "in the text the caret is where it was pressed")
    try alone(grid, inCell)
    try equal(r.editor.tables.active?.place, CellPlace(table: table, row: 1, column: 1), "in a table: the cell")
    // what is typed then goes there, and nowhere else
    r.cell.insertText("辰", replacementRange: NSRange(location: NSNotFound, length: 0))
    try expect(["辰卯", "卯辰"].contains { r.d.string == text.replacingOccurrences(of: "卯", with: $0) }, "typed in the cell, the rest stays: \(r.d.string)")
    try expect(!r.editor.tables.busy, "nothing goes on in it")
    r.undo()
    // (⌃: the button may well be down still, the menu took the release)
    Press.held = { true }
    r.go(0)
    let was = r.t.place
    try alone(r.t, word, .control)
    try equal(r.t.place, was, "⌃ in the text: the press does nothing")
    try alone(grid, inCell, .control)
    try expect(r.editor.tables.active == nil, "⌃ on a table: nothing either")
    r.editor.tables.go(CellPlace(table: table, row: 1, column: 0), all: false)
    try alone(r.cell, inCell, .control)
    try equal(r.editor.tables.active?.place, CellPlace(table: table, row: 1, column: 0), "⌃ in the cell being written")
    try equal(r.d.string, text)
    try r.check("after them")
  }
  check("under a table or a preview the article ends with: a line to write on") {
    let table = "| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁 |"
    for (text, open) in [(table, false), ("前\n\(table)", false), ("前\n![](a.png)", false), ("前\n![](a.png)", true), ("$$\nx\n$$", false), ("前\n```mermaid\ngraph TD\n```", false), ("前\n```mermaid\ngraph TD\n```", true), ("前\n![[念念不忘/一条]]", false)] {
      for way in ["click", "right"] {
        let r = Rig(text, at: 0), what = "\(way) under \(text.debugDescription)\(open ? ", open" : "")"
        r.drawing(["a.png": NSSize(width: 200, height: 100)])
        r.settle()
        r.editor.bars.open = { _, _, _ in }
        if open { r.go(text.utf16.count) }
        let was = r.t.caret
        if way == "click" { r.press(r.bare) } else { r.t.rightMouseDown(with: r.event(.rightMouseDown, r.bare)) }
        // (the menu may be shut again: it writes nothing)
        if way == "right" {
          try equal(r.d.string, text, what)
          try equal(r.t.caret, Place(selection: NSRange(location: text.utf16.count, length: 0)), what)
          try expect(r.window.firstResponder === r.t && !r.d.history.canUndo, "\(what): the keyboard, nothing to undo")
          try r.check(what)
          continue
        }
        try equal(r.d.string, text + "\n", what)
        try equal(r.t.caret, Place(selection: NSRange(location: text.utf16.count + 1, length: 0)), what)
        try expect(r.window.firstResponder === r.t, "\(what): the keyboard")
        try r.check(what)
        // again: it is there
        r.press(r.bare)
        try equal(r.d.string, text + "\n", "\(what), again")
        r.undo()
        try equal(r.d.string, text, "\(what), taken back")
        try equal(r.t.caret, was, "\(what), taken back")
        try expect(!r.d.history.canUndo, "\(what): one step")
        try r.check("\(what), taken back")
      }
    }
    // from a cell, a word in it only composed
    let c = Rig("前\n\(table)", at: 0)
    c.editor.tables.go(CellPlace(table: 2, row: 1, column: 1), all: false)
    c.cell.setSelectedRange(NSRange(location: 1, length: 0))
    c.compose("wen")
    c.press(c.bare)
    try equal(c.d.string, "前\n| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁wen |\n")
    try equal(c.t.caret, Place(selection: NSRange(location: c.d.text.length, length: 0)))
    try c.check("from a cell")
    c.undo()
    try equal(c.t.caret.cell, CellPlace(table: 2, row: 1, column: 1), "back in the cell")
    // the menu from a cell: what is composed there goes in, nothing else
    let m = Rig("前\n\(table)", at: 0)
    m.editor.bars.open = { _, _, _ in }
    m.editor.tables.go(CellPlace(table: 2, row: 1, column: 1), all: false)
    m.cell.setSelectedRange(NSRange(location: 1, length: 0))
    m.compose("wen")
    m.t.rightMouseDown(with: m.event(.rightMouseDown, m.bare))
    try equal(m.d.string, "前\n| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁wen |")
    try equal(m.t.caret, Place(selection: NSRange(location: m.d.text.length, length: 0)))
    try m.check("the menu from a cell")
    m.board("新")
    m.t.paste(nil)
    try equal(m.d.string, "前\n| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁wen |\n新", "pasted from it")
    // only read: nothing is written
    for text in [table, "前\n![](a.png)"] {
      let r = Rig(text, at: 0)
      r.drawing(["a.png": NSSize(width: 200, height: 100)])
      r.settle()
      r.editor.readOnly = true
      r.press(r.bare)
      try equal(r.d.string, text, "only read")
      try equal(r.t.place.selection.location, text.utf16.count)
    }
    // selected down to there: with the table, no line
    let r = Rig("前后\n\(table)", at: 0)
    r.press(NSPoint(x: r.t.textContainerOrigin.x + r.t.caretX(1), y: r.t.textContainerOrigin.y + r.t.row(0)!.midY), r.bare)
    try equal(r.t.place.selection, NSRange(location: 1, length: r.d.text.length - 1), "selected")
    try expect(!r.d.history.canUndo, "written")
    // folded away, or not drawn (its source stands there): the end of the last line that shows
    let f = Rig("# 题\n\(table)", at: 0)
    f.editor.folds = [0]
    f.press(f.bare)
    try expect(f.t.place.selection.location == 3 && !f.d.history.canUndo && f.editor.folds == [0], "folded: \(f.t.place)")
    let n = Rig("前\n![](没有.png)", at: 0)
    n.press(n.bare)
    try expect(n.t.place.selection.location == n.d.text.length && !n.d.history.canUndo, "no picture: \(n.t.place)")
  }
  check("⌘A: the code first, then all of it") {
    let text = "甲\n```js\nlet a\nlet b\n```\n乙", code = NSRange(location: 8, length: 11), all = NSRange(location: 0, length: text.utf16.count)
    for (from, to) in [(8, 8), (14, 14), (19, 19), (9, 16), (5, 5), (21, 21), (3, 10)] {
      let r = Rig(text, at: 0)
      r.go(from, to - from)
      r.t.selectAll(nil)
      try equal(r.t.place.selection, code, "from \(from)–\(to)")
      try r.check("the code")
      r.t.selectAll(nil)
      try equal(r.t.place.selection, all, "again")
      r.type("新")
      try equal(r.d.string, "新")
      r.undo()
      try equal(r.t.place.selection, all)
    }
    // elsewhere, over its edges, right before or behind it; in an empty one: all at once
    for (s, from, to) in [(text, 0, 0), (text, 0, 10), (text, 10, 25), (text, 2, 2), (text, 23, 23), ("甲\n```\n\n```", 6, 6), ("甲\n```\n```", 5, 5), ("甲\n`乙丙`", 4, 4), ("甲\n\n乙", 1, 1)] {
      let r = Rig(s, at: 0)
      r.go(from, to - from)
      r.t.selectAll(nil)
      try equal(r.t.place.selection, NSRange(location: 0, length: s.utf16.count), "\(from)–\(to) of \(s.debugDescription)")
    }
    // only read
    let q = Rig(text, at: 14)
    q.editor.readOnly = true
    q.t.selectAll(nil)
    try equal(q.t.place.selection, code, "only read")
    q.t.selectAll(nil)
    try equal(q.t.place.selection, all, "only read, again")
    // one nobody has closed; typed over, one step
    let r = Rig("甲\n```\n乙\n丙", at: 7)
    r.t.selectAll(nil)
    try equal(r.t.place.selection, NSRange(location: 6, length: 3))
    r.type("新")
    try equal(r.d.string, "甲\n```\n新")
    r.undo()
    try equal(r.d.string, "甲\n```\n乙\n丙")
    r.compose("wen")
    r.t.selectAll(nil)
    try equal(r.d.text.substring(with: r.t.place.selection), "wen", "composed first")
  }
  check("⌘A in a cell: the cell first, then all of it") {
    let text = "前\n\n| 甲乙 |  |\n| --- | --- |\n| <br> | 丁 |\n\n后", all = NSRange(location: 0, length: text.utf16.count)
    for (row, column, words) in [(0, 0, "甲乙"), (1, 0, "<br>"), (1, 1, "丁")] {
      let r = Rig(text, at: 0), c = CellPlace(table: 3, row: row, column: column)
      r.editor.tables.go(c, all: false)
      r.cell.setSelectedRange(NSRange(location: 0, length: 0))
      r.cell.selectAll(nil)
      try equal(r.t.caret.cell, c)
      try equal(r.d.text.substring(with: r.t.caret.selection), words)
      r.cell.selectAll(nil)
      try expect(r.window.firstResponder === r.t && r.t.caret == Place(selection: all), "again: \(r.t.caret)")
      try r.check("all")
      r.type("新")
      try equal(r.d.string, "新")
      r.undo()
      try equal(r.d.string, text)
    }
    let r = Rig(text, at: 0)
    r.editor.tables.go(CellPlace(table: 3, row: 0, column: 1))
    r.cell.selectAll(nil)
    try expect(r.window.firstResponder === r.t && r.t.caret == Place(selection: all), "an empty one: \(r.t.caret)")
    // several picked: the one being written, then typing is only over that; typed over the picked ones only that cell goes
    r.editor.tables.go(CellPlace(table: 3, row: 0, column: 0))
    r.editor.tables.pick(from: CellPlace(table: 3, row: 0, column: 0), to: CellPlace(table: 3, row: 1, column: 1))
    r.cell.selectAll(nil)
    try expect(r.editor.tables.picked == nil && r.window.firstResponder === r.cell && r.cell.selectedRange() == NSRange(location: 0, length: 2), "picked")
    r.editor.tables.pick(from: CellPlace(table: 3, row: 0, column: 0), to: CellPlace(table: 3, row: 1, column: 1))
    r.type("新")
    try equal(r.d.string, text.replacingOccurrences(of: "甲乙", with: "新"))
    // composed in: written first
    r.compose("wen")
    r.cell.selectAll(nil)
    try expect(r.window.firstResponder === r.cell && r.d.string.contains("新wen") && r.cell.selectedRange().length == 4, r.d.string)
  }
  for part in 0..<4 { check("random view \(part + 1)/4: edits, folds, blocks opening and closing, undo, pictures late, pasting, dragging, replacing") {
    let keys: [Selector] = ["moveLeft:", "moveRight:", "moveUp:", "moveDown:", "moveRightAndModifySelection:", "moveDownAndModifySelection:", "moveWordRight:", "moveToEndOfLine:", "insertNewline:", "deleteBackward:", "deleteForward:", "insertTab:"].map { Selector($0) }
    let bits = ["a", "字", "\n", "# ", "- ", "$$", "```", "![](a.png)", "> ", "**"]
    for seed in stride(from: part, to: 40, by: 4) {
      var g = Seeded(UInt64(seed + 7000))
      let r = Rig(sample, at: 0)
      let source = r.drawing(["a.png": NSSize(width: 300, height: 120), "b.png": NSSize(width: 60, height: 80)], delay: 0.003)
      source.instead = { k in k.source.contains("文") ? .failed("不行") : nil }
      var trail: [String] = []
      let start = r.d.string
      for turn in 0..<70 {
        r.now += Double.random(in: 0...1.2, using: &g)
        if r.window.firstResponder !== r.t, Bool.random(using: &g) { r.editor.tables.out(0) }
        let text = r.d.string, folds = r.editor.folds
        var still = false
        switch Int.random(in: 0..<120, using: &g) {
        case 0..<22: let b = bits.randomElement(using: &g)!; trail.append("type \(b.debugDescription)"); r.input.insertText(b, replacementRange: r.none)
        case 22..<30: trail.append("word"); r.word("wen", "文")
        case 30..<55: let k = keys.randomElement(using: &g)!; trail.append("\(k)"); r.key(k)
        case 55..<65: let to = Int.random(in: 0...r.d.text.length, using: &g); trail.append("go \(to)"); r.go(to); still = true
        case 65..<70:
          let a = Int.random(in: 0...r.d.text.length, using: &g), b = Int.random(in: a...r.d.text.length, using: &g)
          trail.append("select \(a)..<\(b)"); r.go(a, b - a); still = true
        case 70..<84:
          let at = Int.random(in: 0...r.d.text.length, using: &g)
          trail.append("fold \(at)"); r.editor.toggleFold(at: at); still = true
        case 84..<86: trail.append("fold all"); r.editor.foldAll(r.editor.folds.isEmpty); still = true
        case 86..<95: trail.append("undo"); r.undo()
        case 95..<100: trail.append("redo"); r.redo()
        case 100..<106:
          let (words, html) = pastes.randomElement(using: &g)!, plain = Bool.random(using: &g)
          trail.append("paste \(words.debugDescription)")
          r.board(words, html: html)
          r.input.unmarkText()
          let s = r.t.caret.selection, inBody = r.input === r.t, into = r.d.parsed.into(s)
          if plain { r.input.pasteAsPlainText(nil) } else { r.input.paste(nil) }
          if inBody, plain || !words.hasPrefix("http") {
            let put = pasteText(pasted(from: r.t.board, plain: plain || into.plain)!, into: into)
            if plain || into != .body { try equal(unnumbered(r.d.string), unnumbered((text as NSString).replacingCharacters(in: s, with: put)), "seed \(seed), \(turn): \(trail.suffix(6))") }
            else { try expect(stands(put, in: r.d.string, text, s), "seed \(seed), \(turn): \(put.debugDescription) over \(s) of \(text.debugDescription)\n    → \(r.d.string.debugDescription)") }
          }
        case 106..<116:
          let p = NSPoint(x: .random(in: 60...r.t.bounds.width - 60, using: &g), y: .random(in: 0...r.t.bounds.height, using: &g)), copy = Int.random(in: 0..<4, using: &g) == 0
          let s = r.t.caret.selection, inBody = r.input === r.t, to = r.t.landing(p)!
          guard s.length > 0 else { break }
          trail.append("drag \(s) → \(to) \(copy)")
          let did = r.drag(to: p, copy: copy)
          if !did { try equal(r.d.string, text, "seed \(seed), \(turn): refused, and changed") }
          // the words are all there, whatever stands around them
          else if inBody, to.cell == nil, copied(s, ParsedText(text)) == (text as NSString).substring(with: s) {
            try equal(unnumbered(r.d.string).sorted(), (unnumbered(text) + (copy ? unnumbered((text as NSString).substring(with: s)) : "")).sorted(), "seed \(seed), \(turn): \(trail.suffix(6))")
          }
        default:
          let (q, w) = [("a", "文"), ("文", "a|b"), ("字", ""), ("图", "**x**"), ("a", "aa")].randomElement(using: &g)!
          trail.append("replace \(q) \(w)")
          let want = replaceAll(q, with: w, in: r.d.parsed)
          r.editor.find(replace: true)
          let field = r.editor.bar!.query
          field.focus()
          field.editor.selectAll(nil)
          field.editor.insertText(q, replacementRange: r.none)
          r.editor.findReplaceAll(w)
          var after = text as NSString
          for x in (want?.pieces ?? []).reversed() { after = after.replacingCharacters(in: x.range, with: x.text) as NSString }
          try equal(r.d.string, after as String, "seed \(seed), \(turn): \(trail.suffix(6))")
          if Bool.random(using: &g) { r.editor.closeFind() } else { r.window.makeFirstResponder(r.t); r.t.showMarks() }
        }
        let what = "seed \(seed), \(turn): \(trail.suffix(6)), folds \(folds) → \(r.editor.folds)"
        if still { try equal(r.d.string, text, what) }
        for f in r.editor.folds { try expect(Folding.hidden(r.d.parsed, f) != nil, "\(what): nothing to hide at \(f)") }
        let s = r.t.place.selection
        for q in r.t.map.pieces where r.window.firstResponder === r.t {
          for e in [s.location, NSMaxRange(s)] where !(q.kind == .fold && e == r.d.text.length && s.length > 0) { try expect(e <= q.source.location || e >= NSMaxRange(q.source) + (q.kind == .fold ? 1 : 0), "\(what): \(s) in \(q)") }
        }
        if Int.random(in: 0..<3, using: &g) == 0 { RunLoop.main.run(until: Date().addingTimeInterval(0.004)) }
        if turn % 4 != 0 { continue }
        r.settle()
        do { try r.check("seed \(seed)") } catch let f as Failure { throw Failure(what: f.what + "\n    after \(what)") }
      }
      while r.d.history.canRedo { r.redo() }
      let end = r.d.string
      while r.d.history.canUndo { r.undo() }
      try equal(r.d.string, start, "seed \(seed): all undone")
      r.settle()
      try r.check("seed \(seed), undone")
      while r.d.history.canRedo { r.redo() }
      try equal(r.d.string, end, "seed \(seed): all redone")
      r.settle()
      try r.check("seed \(seed), redone")
    }
  } }
}
