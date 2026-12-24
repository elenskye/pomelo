// The find bar over a view: what is lit and gone to, where the keyboard and the caret are, folds, previews, tables, replacing.
// And the box a link's pencil opens. (The bar's own keys: BarTests; what is a hit: FindTests.)
import AppKit

private func at(_ r: Rig, _ s: String, _ by: Int = 0) -> Int { r.d.text.range(of: s).location + by }
private extension Rig {
  var bar: FindBar { editor.bar! }
  var search: Search { editor.search }
  var inBar: Bool { editor.finding && bar.holdsKeys }
  func ask(_ s: String) {
    bar.query.focus()
    bar.query.editor.selectAll(nil)
    if s.isEmpty { bar.query.editor.deleteBackward(nil) } else { bar.query.editor.insertText(s, replacementRange: none) }
  }
  /// Is any of the hits' colour in this box of the view?
  func lit(_ box: NSRect, _ v: NSView? = nil) -> Bool {
    let v = v ?? t
    guard let rep = v.bitmapImageRepForCachingDisplay(in: box) else { return false }
    v.cacheDisplay(in: box, to: rep)
    let want = (editor.theme.callouts["warning"]?.bar ?? .systemOrange).usingColorSpace(.deviceRGB)!
    for x in 0..<rep.pixelsWide { for y in 0..<rep.pixelsHigh {
      guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.deviceRGB), c.alphaComponent > 0.1 else { continue }
      if abs(c.redComponent - want.redComponent) < 0.12, abs(c.greenComponent - want.greenComponent) < 0.16, abs(c.blueComponent - want.blueComponent) < 0.2 { return true }
    } }
    return false
  }
  func box(_ from: Int, _ len: Int) -> NSRect {
    let d = t.map.display(NSRange(location: from, length: len)), g = t.layout.glyphRange(forCharacterRange: d, actualCharacterRange: nil)
    return t.layout.boundingRect(forGlyphRange: g, in: t.textContainer!).offsetBy(dx: t.textContainerOrigin.x, dy: t.textContainerOrigin.y)
  }
}
private func press(_ r: Rig, _ c: String, _ f: NSEvent.ModifierFlags) {
  let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: f, timestamp: 0, windowNumber: r.window.windowNumber, context: nil, characters: c, charactersIgnoringModifiers: c, isARepeat: false, keyCode: 3)!
  r.window.firstResponder!.keyDown(with: e)
}

func registerFindingTests() {
  check("finding: closed without a hit, the keyboard is back in the cell it came from") {
    let text = "前\n\n| 甲乙丙 | 丁 |\n| --- | --- |\n| 一二三 | 四 |\n\n后", at = (text as NSString).range(of: "一二三").location
    for sel in [NSRange(location: at + 1, length: 0), NSRange(location: at + 1, length: 1)] {
      for query in ["没有", "", "甲→没有"] {
        let r = Rig(text, at: 0), place = Place(selection: sel, cell: CellPlace(table: 3, row: 1, column: 0)), what = "\(sel), \(query)"
        r.t.go(place)
        r.editor.find()
        try expect(r.window.firstResponder !== r.cell, "\(what): the bar has no keyboard")
        for q in query.components(separatedBy: "→") { r.editor.findChanged(q) }
        r.editor.closeFind()
        try expect(r.window.firstResponder === r.cell, "\(what): \(String(describing: r.window.firstResponder))")
        try equal(r.t.caret, place, what)
        r.type("字")
        try equal(r.d.string, (text as NSString).replacingCharacters(in: sel, with: "字"), what)
        try r.check(what)
      }
    }
    // there is one: it is selected, as ever, in its cell or out of it
    for (q, cell) in [("丁", CellPlace(table: 3, row: 0, column: 1)), ("后", nil)] as [(String, CellPlace?)] {
      let r = Rig(text, at: 0)
      r.t.go(Place(selection: NSRange(location: at + 1, length: 0), cell: CellPlace(table: 3, row: 1, column: 0)))
      r.editor.find()
      r.editor.findChanged(q)
      r.editor.closeFind()
      try equal(r.t.caret, Place(selection: (text as NSString).range(of: q), cell: cell), q)
      try expect(r.window.firstResponder === (cell == nil ? r.t : r.cell), q)
    }
  }
  check("finding: the bar, its hits, next and previous, closing") {
    let r = Rig("甲乙甲\n丙**甲**丁\n乙", at: 1)
    r.editor.find()
    try expect(r.inBar, "the bar has the keyboard")
    try expect(r.bar.superview === r.editor && r.bar.frame.maxX < r.editor.bounds.width - 10, "\(r.bar.frame)")
    r.ask("甲")
    try equal(r.search.hits.map(\.range.location), [0, 2, 7])
    try equal(r.search.current, 1, "from the caret on")
    try expect(r.inBar, "still")
    r.settle(0.01)
    try expect(r.lit(r.box(0, 1)) && r.lit(r.box(7, 1)) && !r.lit(r.box(1, 1)), "what is lit")
    r.editor.findStep(true)
    try equal(r.t.reveal.ends.isEmpty, false, "the marks around it show")
    try r.check("at a bold one")
    r.editor.findStep(true)
    try equal(r.search.current, 0, "round")
    r.editor.findStep(false)
    try equal(r.search.current, 2)
    try equal(r.t.textStorage!.string, r.d.string)
    r.bar.query.editor.doCommand(by: #selector(NSResponder.cancelOperation(_:)))
    r.editor.closeFind()
    try expect(!r.editor.finding && r.window.firstResponder === r.t, "closed, the text's keyboard")
    try equal(r.t.place.selection, NSRange(location: 7, length: 1))
    r.settle(0.01)
    try expect(!r.lit(r.box(0, 1)), "nothing lit")
    try expect(!r.d.history.canUndo && r.d.revision == 0, "nothing written")
    // ⌘G without it, ⇧⌘G, round
    press(r, "g", .command)
    try equal(r.t.place.selection, NSRange(location: 0, length: 1))
    press(r, "g", .command)
    try equal(r.t.place.selection, NSRange(location: 2, length: 1))
    press(r, "g", [.command, .shift])
    try equal(r.t.place.selection, NSRange(location: 0, length: 1))
    try expect(!r.editor.finding, "still closed")
  }
  check("finding: what is selected goes in, one line's words as they read") {
    let r = Rig("甲**乙丙**丁\n戊\\*己", at: 0)
    for (from, len, want) in [(0, 8, "甲乙丙丁"), (3, 1, "乙"), (0, 11, nil), (9, 4, "戊*己")] as [(Int, Int, String?)] {
      r.go(from, len)
      try equal(r.editor.selectedWords, want, "\(from)")
    }
    press(r, "f", .command)
    try equal(r.bar.query.value, "戊*己")
    try equal(r.search.hits.count, 1)
    try expect(!r.bar.expanded, "only finding")
    r.editor.closeFind()
    r.go(0)
    press(r, "ƒ", .init())
    r.undo()
    press(r, "f", [.command, .option])
    try expect(r.bar.expanded, "with replacing")
    try equal(r.bar.query.value, "戊*己", "the last one's words")
    r.editor.load("戊*己 戊")
    try expect(!r.editor.finding && r.window.firstResponder === r.t, "another article: closed")
  }
  check("finding: in a fold, a preview, an address") {
    let text = "# 一\n甲\n# 二\n甲\n# 三\n尾\n\n$$\nx甲\n$$\n\n[字](https://e.com/甲)\n末"
    let r = Rig(text, at: 0)
    r.drawing()
    r.settle()
    r.editor.folds = [0, at(r, "# 二")]
    r.editor.find()
    r.ask("甲")
    try equal(r.search.hits.count, 4)
    try equal(r.editor.folds, [at(r, "# 二")], "the first one's opens")
    r.editor.findStep(true)
    try equal(r.editor.folds, [], "and the second's")
    try r.check("in folds")
    r.editor.findStep(true)
    try expect(r.t.string.contains("x甲"), "the formula's source")
    try r.check("in a formula")
    r.editor.findStep(true)
    try expect(!r.t.string.contains("x甲"), "drawn again")
    let a = r.t.map.display(at(r, "https"))
    try expect(r.t.textStorage!.attribute(.pmAtom, at: a, effectiveRange: nil) != nil, "the pencil")
    try expect(r.inBar, "the keyboard never left")
    r.editor.closeFind()
    try equal(r.editor.folds, [0, at(r, "# 二")], "folded again")
    try equal(r.d.text.substring(with: r.t.place.selection), "https://e.com/甲")
    // closed on one in a fold: it stays open
    r.editor.find()
    r.ask("甲")
    r.editor.findStep(true)
    try equal(r.search.current, 0)
    r.editor.closeFind()
    try equal(r.editor.folds, [at(r, "# 二")])
    try equal(r.t.place.selection, NSRange(location: at(r, "甲"), length: 1))
  }
  check("finding: in tables, far down, under the bar") {
    let wide = "| 甲 | " + (0..<12).map { "列\($0)列列列列列列" }.joined(separator: " | ") + " | 找 |\n| " + [String](repeating: "---", count: 14).joined(separator: " | ") + " |"
    let r = Rig("找\n" + (0..<120).map { "行\($0)\n" }.joined() + "\n\(wide)\n尾", at: 0)
    r.editor.find()
    r.ask("找")
    try equal(r.search.hits.count, 2)
    r.editor.findStep(true)
    let g = r.editor.tables.grids[0], c = CellPlace(table: g.table, row: 0, column: 13)
    let there = g.glyph(0, 13, at: 0, len: 1)!
    try expect(there.minX >= 0 && there.maxX <= g.bounds.width, "scrolled sideways: \(there)")
    let seen = r.t.convert(there, from: g), view = r.editor.contentView.bounds
    try expect(view.contains(seen), "\(seen) in \(view)")
    try expect(r.inBar && r.editor.tables.active == nil, "no cell is entered")
    r.settle(0.01)
    try expect(r.lit(there, g), "lit in the cell")
    // in the cell being written it is lit too
    r.editor.closeFind()
    try expect(r.input === r.cell && r.cell.at == c, "closing goes into the cell")
    try equal(r.cell.selectedRange(), NSRange(location: 0, length: 1))
    r.editor.find()
    let l = r.cell.layout.temporaryAttribute(.backgroundColor, atCharacterIndex: 0, effectiveRange: nil)
    try expect(l != nil, "in the cell's own layout")
    r.editor.findStep(true)
    try equal(r.editor.contentView.bounds.minY, 0, "back up")
    // not behind the bar
    let q = Rig((0..<100).map { "行\($0)" }.joined(separator: "\n"), at: 0)
    q.editor.find()
    q.ask("行50")
    let y = q.y(at(q, "行50"))
    try expect(y > q.bar.frame.height + 10 && y < q.editor.contentSize.height - 30, "\(y)")
    q.editor.setFrameSize(NSSize(width: 240, height: 300))
    try expect(q.bar.frame.minX >= 0 && q.bar.frame.maxX < 240, "in a narrow window: \(q.bar.frame)")
  }
  check("finding: replacing, one and all, in the text and in cells") {
    let text = "甲一 **甲**二\n\n| 甲 | 丙 |\n| --- | --- |\n| 甲\\|甲 | 丁 |\n甲"
    let r = Rig(text, at: 0)
    r.editor.find(replace: true)
    r.ask("甲")
    r.editor.findReplace("a|b")
    try equal(r.d.string, text.replacingOccurrences(of: "甲一", with: "a|b一"))
    try equal(r.search.hits.count, 5)
    try equal(r.search.hits[r.search.current!].range.location, at(r, "甲"), "on to the next")
    try expect(r.inBar, "the keyboard stays")
    r.editor.findReplace("甲甲")
    try equal(r.search.hits[r.search.current!].range.location, at(r, "| 甲", 2), "not what was just put in")
    r.editor.findReplace("x|y")
    try expect(r.d.string.contains("| x\\|y | 丙 |"), r.d.string)
    try r.check("after a cell")
    r.t.undo(nil); r.t.undo(nil); r.t.undo(nil)
    try equal(r.d.string, text, "a step each")
    r.editor.findReplaceAll("乙")
    try equal(r.d.string, text.replacingOccurrences(of: "甲", with: "乙"))
    try equal(r.search.hits.count, 0)
    r.t.undo(nil)
    try equal(r.d.string, text, "one step")
    try equal(r.search.hits.count, 6, "found again")
    try r.check("undone")
    // from the cell that is written
    r.editor.closeFind()
    r.go(CellPlace(table: at(r, "| 甲"), row: 1, column: 1), at(r, "丁"), 0)
    r.type("新")
    r.editor.find(replace: true)
    r.ask("甲")
    r.editor.findReplaceAll("乙")
    try equal(r.d.string, text.replacingOccurrences(of: "甲", with: "乙").replacingOccurrences(of: "丁", with: "新丁"))
    r.t.undo(nil)
    try expect(r.inBar, "undoing leaves the keyboard in the bar")
    try equal(r.d.string, text.replacingOccurrences(of: "丁", with: "新丁"))
    // what can't be: nothing happens
    r.editor.readOnly = true
    let was = r.d.string
    r.editor.findReplaceAll("乙")
    r.editor.findReplace("乙")
    try equal(r.d.string, was)
    try expect(!r.editor.canFind(item(12)) && r.editor.canFind(item(1)), "read only: no replacing")
  }
  check("finding: replacing in an address; what can't be is only said") {
    let r = Rig("[字](https://e.com/abc) abc", at: 0)
    r.editor.find(replace: true)
    r.ask("abc")
    try equal(r.search.hits.count, 2)
    r.editor.findReplace("x y")
    try equal(r.d.string, "[字](https://e.com/x%20y) abc")
    try equal(r.search.hits[r.search.current!].range.location, 25, "on to the next")
    let q = Rig("甲 ![图](a.png)", at: 0)
    q.editor.find(replace: true)
    q.ask(".png")
    q.editor.findReplace(" b.png")
    q.editor.findReplaceAll(" b.png")
    try equal(q.d.revision, 0, "refused")
    try expect(q.inBar && q.search.hits.count == 1, "still there")
  }
  check("finding: with the text's keyboard; what is typed is looked through") {
    let r = Rig("甲\n乙\n甲", at: 0)
    r.editor.find()
    r.ask("甲")
    r.window.makeFirstResponder(r.t)
    r.go(3)
    r.type("甲")
    try equal(r.search.hits.count, 3)
    try equal(r.t.place.selection, NSRange(location: 4, length: 0))
    press(r, "g", .command)
    try equal(r.t.place.selection.length, 1)
    try expect(r.window.firstResponder === r.t, "the keyboard stays in the text")
    r.t.cancelOperation(nil)
    try expect(!r.editor.finding, "Esc there closes it too")
    // folds while typing: nothing opens by itself
    let f = Rig("头\n# 一\n甲", at: 0)
    f.editor.find()
    f.ask("甲")
    f.window.makeFirstResponder(f.t)
    f.editor.folds = [2]
    f.go(0)
    f.type("甲")
    try equal(f.editor.folds, [3])
    try equal(f.search.hits.count, 2)
    try f.check("typing beside a fold")
    // composing: only words that are written count
    f.compose("jia")
    f.input.insertText("甲", replacementRange: f.none)
    try equal(f.search.hits.count, 3)
  }
  check("finding: what is being composed is written before anything is replaced or gone to") {
    for (all, want) in [(false, "pAB新Z甲"), (true, "pAB新Z新")] {
      let r = Rig("AB甲Z甲", at: 0)
      r.editor.find(replace: true)
      r.ask("甲")
      r.window.makeFirstResponder(r.t)
      r.go(0)
      r.compose("p")
      r.bar.replacement.set("新")
      (all ? r.bar.all : r.bar.one).performClick(nil)
      try equal(r.d.string, want)
      r.undo()
      try equal(r.d.string, "pAB甲Z甲", "a step of its own")
    }
    let r = Rig("AB甲Z甲", at: 0)
    r.editor.find()
    r.ask("甲")
    r.window.makeFirstResponder(r.t)
    r.go(0)
    r.compose("p")
    r.bar.next.performClick(nil)
    try expect(!r.t.hasMarkedText(), "written")
    try equal(r.search.hits.map(\.range.location), [3, 5])
    try equal(r.search.current, 1)
  }
  check("finding: 「use the selection」 changes the bar's words, or is kept for ⌘G") {
    let r = Rig("甲乙甲", at: 0)
    r.editor.find(replace: true)
    r.ask("甲")
    r.window.makeFirstResponder(r.t)
    r.go(1, 1)
    r.t.performFindPanelAction(item(7))
    try equal(r.bar.query.value, "乙")
    try equal(r.search.hits.map(\.range.location), [1])
    try expect(r.window.firstResponder === r.t, "the keyboard stays")
    r.editor.findReplaceAll("x")
    try equal(r.d.string, "甲x甲")
    r.ask("甲")
    try equal(r.search.hits.count, 2, "the words from before can be asked again")
    r.editor.closeFind()
    r.go(1, 1)
    r.t.performFindPanelAction(item(7))
    try expect(!r.editor.finding, "no bar comes")
    r.go(0)
    press(r, "g", .command)
    try equal(r.t.place.selection, NSRange(location: 1, length: 1))
    r.go(0)
    press(r, "f", .command)
    try equal(r.bar.query.value, "x")
  }
  check("finding: after replacing it goes on right behind the new words") {
    func next(_ text: String, _ q: String, _ w: String, from: Int = 0, all: Bool = false) throws -> (String, [Int], Int?) {
      let r = Rig(text, at: from)
      r.editor.find(replace: true)
      r.ask(q)
      if all { r.editor.findReplaceAll(w) } else { r.editor.findReplace(w) }
      return (r.d.string, r.search.hits.map(\.range.location), r.search.current)
    }
    var n = try next("[甲](aa-aa.pdf) aa", "aa", "b")
    try equal(n.0, "[甲](b-aa.pdf) aa")
    try equal(n.2, 0, "the second one in the address")
    n = try next("aaa aa", "aa", "a")
    try equal(n.0, "aa aa")
    try equal(n.2, 1, "not what the new words are part of")
    n = try next("甲**乙**甲乙", "甲乙", "甲乙甲乙")
    try equal(n.0, "甲乙甲乙甲乙")
    try equal(n.2, 2)
    n = try next("甲甲 甲甲 甲甲", "甲甲", "长长甲甲", from: 6, all: true)
    try equal(n.1, [2, 7, 12])
    try equal(n.2, 2, "all: where the one it was at is now")
    n = try next("甲甲甲 甲", "甲甲", "甲", from: 0, all: true)
    try equal(n.0, "甲甲 甲")
  }
  check("finding: folds opened by ⌘G from the text are folded again too") {
    let r = Rig("甲\n# 一\n甲\n# 二\n甲\n# 三\n尾", at: 0)
    r.editor.folds = [2, 8]
    r.editor.find()
    r.ask("甲")
    r.window.makeFirstResponder(r.t)
    r.editor.findNext(true)
    r.editor.findNext(true)
    try equal(r.t.place.selection.location, 6)
    r.editor.findNext(true)
    try equal(r.t.place.selection.location, 12)
    try equal(r.editor.folds, [])
    r.editor.closeFind()
    try equal(r.editor.folds, [2], "not the one the caret is in")
    try equal(r.t.place.selection, NSRange(location: 12, length: 1))
  }
  check("finding: an address in a cell lights its pencil while that shows") {
    let r = Rig("| [甲](abc.pdf) 乙 |\n| --- |", at: 0), c = CellPlace(table: 0, row: 0, column: 0)
    r.go(c, 3, 0)
    r.editor.find()
    r.ask("abc")
    func lit(_ i: Int) -> Bool { r.cell.layout.temporaryAttribute(.backgroundColor, atCharacterIndex: i, effectiveRange: nil) != nil }
    func pencil() -> Bool { r.cell.textStorage!.attribute(.pmAtom, at: 4, effectiveRange: nil) != nil }
    r.window.makeFirstResponder(r.cell)
    r.go(c, 3, 0)
    try expect(pencil() && lit(4) && !lit(1), "the pencil: \(pencil()) \(lit(4)) \(lit(1))")
    r.go(c, 15, 0)
    try expect(!pencil() && lit(1), "hidden: the link's words")
    r.go(c, 3, 0)
    try expect(pencil() && lit(4) && !lit(1), "and back")
  }
  check("link box, find bar: nothing of them stays behind") {
    weak var box: LinkBox?, bar: FindBar?
    weak var a: BarField?, b: BarField?, c: BarField?, d: BarField?
    autoreleasepool {
      let x = LinkBox(theme: Theme()), y = FindBar(theme: Theme(), target: EditorView(EditorDocument("")))
      (box, bar, a, b, c, d) = (x, y, x.title, x.address, y.query, y.replacement)
    }
    try expect(box == nil && bar == nil, "the cards")
    try expect(a == nil && b == nil, "the box's fields")
    try expect(c == nil && d == nil, "the bar's fields")
  }
  check("find: a view let go in the middle of it leaves no timer behind") {
    weak var view: EditorView?
    var timer: Timer?
    autoreleasepool {
      let v = EditorView(EditorDocument("甲"))
      view = v
      v.find()
      v.findChanged("甲")
      v.document.edit(TextEdit(range: NSRange(), text: "字", selection: NSRange(location: 1, length: 0)), .other, before: v.text.place)
      timer = v.search.later
    }
    try expect(timer != nil && view == nil, "\(String(describing: timer)) \(String(describing: view))")
    try expect(!timer!.isValid, "it still runs")
  }
  check("link box: the pencil in a cell stays while its box is open") {
    let r = Rig("| [甲](abc.pdf) 乙 |\n| --- |", at: 0)
    r.go(CellPlace(table: 0, row: 0, column: 0), 3, 0)
    let link = linkRange(r.d.parsed, 6)!
    r.editor.askLink(link)
    r.settle(0.02)
    try expect(r.editor.linkBox!.holdsKeys && r.editor.pencilRect(link) != nil, "open")
    r.editor.linkBox!.dismiss()
    r.settle(0.02)
    try expect(r.window.firstResponder === r.cell && r.editor.pencilRect(link) != nil, "closed: the cell's caret is at it")
    r.go(CellPlace(table: 0, row: 0, column: 0), 15, 0)
    try expect(r.editor.pencilRect(link) == nil, "gone with the caret")
  }
  check("finding: the hits follow every change as if looked for again") {
    let bits = ["甲", "乙", "甲乙", "**甲**", "`甲`", "[甲](https://甲.com/甲)", "[[甲|乙]]", "~~甲", "**", "`", "$$", "```", "|", "| 甲 | 乙甲 |", "| --- | --- |", "\n", "\n", "\n\n", "# ", "- ", "1. ", "9. 甲\n", "> ", "\\", "👨‍👩‍👧", " "]
    var g = Seeded(2026), changes = 0, corrected = 0
    for round in 0..<120 {
      func some(_ n: ClosedRange<Int>) -> String { (0..<Int.random(in: n, using: &g)).map { _ in bits.randomElement(using: &g)! }.joined() }
      var blocks: [String] = []
      for _ in 0..<Int.random(in: 1...6, using: &g) {
        switch Int.random(in: 0..<5, using: &g) {
        case 0: blocks.append("| 甲 | a乙 |\n| --- | --- |\n| [乙](甲.pdf) | 甲甲 |\n| 乙 | **甲** |")
        case 1: blocks.append("1. 甲\n2. 乙甲\n3. 丙\n10. 甲")
        case 2: blocks.append("```\n甲\n乙甲\n```")
        default: blocks.append(some(1...8))
        }
      }
      let r = Rig(blocks.joined(separator: ["\n", "\n\n"].randomElement(using: &g)!), at: 0)
      r.editor.find()
      r.ask(["甲", "乙甲", "乙", "a"].randomElement(using: &g)!)
      for turn in 0..<25 {
        let n = r.d.text.length
        switch Int.random(in: 0..<12, using: &g) {
        case 0, 1: r.d.undo()
        case 2: r.d.redo()
        case 3:
          // several places in one step
          var at = 0, pieces: [TableChange.Piece] = []
          while at <= n, pieces.count < 4 {
            let a = Int.random(in: at...n, using: &g), l = min(n - a, Int.random(in: 0...3, using: &g))
            pieces.append(TableChange.Piece(range: NSRange(location: a, length: l), text: some(0...2)))
            at = a + l + 1
          }
          r.d.edit(TableChange(pieces: pieces, place: Place(selection: NSRange(location: 0, length: 0))), before: r.t.place)
        default:
          let a = Int.random(in: 0...n, using: &g), l = Int.random(in: 0..<3, using: &g) == 0 ? min(n - a, Int.random(in: 0...12, using: &g)) : 0, w = l > 0 && Bool.random(using: &g) ? "" : some(1...3)
          r.d.edit(TextEdit(range: NSRange(location: a, length: l), text: w, selection: NSRange(location: a + w.utf16.count, length: 0)), .other, before: r.t.place)
        }
        changes += 1
        try expect(!r.d.text.halved, "half a letter: \(round) \(turn)")
        let want = find(r.search.query, in: r.d.parsed)
        try equal(r.search.hits, want, "\(round) \(turn) \(r.search.query): \(r.d.string.debugDescription)")
        try equal(r.search.current, want.isEmpty ? nil : want.firstIndex { $0.range.location >= r.search.from } ?? 0, "\(round) \(turn)")
        if turn == 24, r.search.later != nil {
          corrected += 1
          if round < 3 {
            let end = Date().addingTimeInterval(5)
            while r.search.later != nil, Date() < end { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) }
            try expect(r.search.later == nil, "the whole text once more")
            try equal(r.search.hits, find(r.search.query, in: r.d.parsed))
          }
        }
      }
    }
    try expect(corrected > 100 && changes == 3000, "\(changes) \(corrected)")
  }
  check("finding: what a change moves is lit where it is, a moment later all of it is looked through") {
    let r = Rig("甲乙\n丙\n| 乙 |\n| --- |\n| 甲甲甲 |\n尾甲", at: 0)
    r.editor.find()
    r.ask("甲")
    r.window.makeFirstResponder(r.t)
    r.go(3)
    r.type("字字甲")
    let g = r.editor.tables.grids[0], marks = [r.lit(r.box(0, 1)), r.lit(r.box(3, 1)), r.lit(r.box(5, 1)), r.lit(g.bounds, g), r.lit(r.box(r.d.text.length - 1, 1))]
    try equal(marks, [true, false, true, true, true], r.d.string)
    try expect(r.search.later != nil, "only followed")
    r.search.later?.fire()
    try expect(r.search.later == nil && r.search.hits.count == 6, "looked through")
    r.type("甲")
    r.editor.closeFind()
    try expect(r.search.later == nil, "nothing is left to come")
  }
  check("finding: the system's own actions") {
    let r = Rig("甲乙甲", at: 0)
    r.go(0, 1)
    r.t.performFindPanelAction(item(7))
    r.t.performFindPanelAction(item(2))
    try equal(r.t.place.selection, NSRange(location: 2, length: 1))
    r.t.performTextFinderAction(item(3))
    try equal(r.t.place.selection, NSRange(location: 0, length: 1))
    r.t.performTextFinderAction(item(1))
    try expect(r.inBar, "⌘F")
    let menu = item(11)
    menu.action = #selector(NSTextView.performFindPanelAction(_:))
    try expect(r.bar.query.editor.validateUserInterfaceItem(menu), "can be closed")
    r.bar.query.editor.performFindPanelAction(menu)
    try expect(!r.editor.finding && !r.t.validateUserInterfaceItem(menu), "closed")
    try expect(!r.t.usesFindBar && !r.t.usesFindPanel, "none of the system's")
  }
  check("link box: asked beside the pencil, one step, as it was when nothing changed") {
    let text = "甲 [字](https://e.com/a%20b) 丙"
    func open(_ text: String, _ cell: CellPlace? = nil) throws -> Rig {
      let r = Rig(text, at: 0)
      if let cell { r.go(cell, at(r, "[", 1), 0) } else { r.go(at(r, "[", 1)) }
      let all = linkRange(r.d.parsed, at(r, "](", 3))!
      r.editor.editLink!(all)
      try expect(r.editor.linkBox?.superview === r.t && r.editor.linkBox!.holdsKeys, "the box: \(text)")
      try expect(r.t.visibleRect.contains(r.editor.linkBox!.frame), "in the window")
      r.settle(0.01)
      if cell == nil { try expect(r.editor.pencilRect(all) != nil, "its pencil still shows") }
      return r
    }
    func answer(_ r: Rig, _ title: String, _ address: String) {
      let b = r.editor.linkBox!
      for (f, s) in [(b.title, title), (b.address, address)] {
        f.focus()
        f.editor.selectAll(nil)
        if s.isEmpty { f.editor.deleteBackward(nil) } else { f.editor.insertText(s, replacementRange: r.none) }
      }
      f(b)
    }
    func f(_ b: LinkBox) {
      let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: b.window!.windowNumber, context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36)!
      b.address.editor.keyDown(with: e)
    }
    for (title, address, want) in [
      ("新字", "https://e.com/a%20b", "甲 [新字](https://e.com/a%20b) 丙"), ("字", "www.x.com/(1)", "甲 [字](https://www.x.com/%281%29) 丙"),
      ("a]b", "https://x.com", "甲 [a\\]b](https://x.com) 丙"), ("**粗**", "报告 1.pdf", "甲 [**粗**](报告%201.pdf) 丙"), ("字", "", "甲 字 丙"),
      ("", "https://x.com", "甲 [字](https://x.com) 丙"), ("字", "javascript:alert(1)", text), ("字", "https://e.com/a%20b", text),
    ] {
      let r = try open(text)
      try equal(r.editor.linkBox!.title.value, "字")
      try equal(r.editor.linkBox!.address.value, "https://e.com/a%20b")
      answer(r, title, address)
      try equal(r.d.string, want, "\(title) \(address)")
      try expect(r.editor.linkBox == nil && r.window.firstResponder === r.t, "gone, the keyboard is the text's")
      try equal(r.t.place.selection.length, 0)
      try expect(r.t.place.selection.location == 3, "the caret stays: \(r.t.place.selection)")
      if want == text { try equal(r.d.revision, 0) } else { try r.once(text, want) }
    }
    // left alone
    let r = try open(text)
    r.editor.linkBox!.dismiss()
    try expect(r.editor.linkBox == nil && r.d.revision == 0 && r.window.firstResponder === r.t, "dismissed")
    // in a cell
    let table = "| 甲 [a\\|b](x.pdf) | 乙 |\n| --- | --- |"
    let c = try open(table, CellPlace(table: 0, row: 0, column: 0))
    try equal(c.editor.linkBox!.title.value, "a|b")
    answer(c, "c|d", "https://x.com/1|2")
    try equal(c.d.string, "| 甲 [c\\|d](https://x.com/1%7C2) | 乙 |\n| --- | --- |")
    try expect(c.window.firstResponder === c.cell, "back in the cell")
    try c.once(table, "in a cell")
    // the text goes away under it
    let g = try open(text)
    g.editor.load("别的")
    try expect(g.editor.linkBox == nil && g.d.string == "别的", "another article")
  }
}
private func item(_ tag: Int) -> NSMenuItem {
  let i = NSMenuItem(title: "", action: #selector(NSTextView.performFindPanelAction(_:)), keyEquivalent: "")
  i.tag = tag
  return i
}
