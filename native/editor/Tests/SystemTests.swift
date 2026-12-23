// What the system writes by itself (a service, dictation, the accessibility tools, a replacement for a range it names) and
// what comes while a hand is on the article: taken as it was meant or not at all, never guessed; where it isn't, the text,
// what is shown, the selection and the history are as they were before.
import AppKit

private let table = "| 甲 | 乙 |\n| --- | --- |\n| A | B |"
private let mark = "\u{FFFC}"
private func plain(_ s: String) -> NSAttributedString { NSAttributedString(string: s) }
/// As a service does it: asks, writes in one or more places (`at once`: told of in one go), may move the caret, says it is done.
private func system(_ r: Rig, _ edits: [(NSRange, NSAttributedString)], once: Bool = false, caret: Int? = nil) {
  let s = r.t.textStorage!
  r.t.shouldChangeText(in: NSRange(location: 0, length: s.length), replacementString: nil)
  if once { s.beginEditing() }
  for (at, with) in edits { s.replaceCharacters(in: at, with: with) }
  if once { s.endEditing() }
  if let caret { r.t.setSelectedRange(NSRange(location: min(caret, s.length), length: 0)) }
  r.t.didChangeText()
}
private func span(_ a: Int, _ n: Int) -> NSRange { NSRange(location: a, length: n) }
/// The text, the caret and the history are what they were; what is shown is what the text says.
private func untouched(_ r: Rig, _ what: String = "", _ run: () -> Void) throws {
  let text = r.d.string, place = r.input === r.cell ? r.cell.place : r.t.place, steps = (r.d.history.past.count, r.d.history.future.count)
  run()
  try equal(r.d.string, text, what)
  try equal(r.input === r.cell ? r.cell.place : r.t.place, place, what)
  try expect(steps == (r.d.history.past.count, r.d.history.future.count), "\(what): the history")
  try expect(!r.t.pending, "\(what): something is left")
  try r.check(what)
}

func registerSystemTests() {
  check("system: a range it names is the text's, whatever opens or is put in before it") {
    for (at, want) in [(NSRange(location: 3, length: 1), "a\n\(table)\nXbc"), (NSRange(location: 4, length: 1), "a\n\(table)\nXc"), (NSRange(location: 1, length: 1), "aX\n\(table)\nbc"), (NSRange(location: 5, length: 0), "a\n\(table)\nbXc")] {
      for caret in [2, 2 + table.utf16.count, 0] {
        let r = Rig("a\n\(table)\nbc", at: caret)
        r.t.insertText("X", replacementRange: at)
        try equal(r.d.string, want, "\(at), the caret at \(caret)")
        try r.check("\(at)")
        r.undo()
        try equal(r.d.string, "a\n\(table)\nbc")
        try equal(r.t.place.selection, NSRange(location: caret, length: 0))
        r.go(caret)
        r.t.setMarkedText("x", selectedRange: NSRange(location: 1, length: 0), replacementRange: at)
        r.t.insertText("X", replacementRange: r.none)
        try equal(r.d.string, want, "composed over \(at), the caret at \(caret)")
        try r.check("composed over \(at)")
      }
    }
    // the preview opens as the keyboard comes back
    let r = Rig("$$x$$\nabc", at: 2)
    r.window.makeFirstResponder(nil)
    r.t.showMarks()
    try equal(r.t.string, "\(mark)\nabc")
    r.window.makeFirstResponder(r.t)
    r.t.insertText("X", replacementRange: (r.t.string as NSString).range(of: "b"))
    try equal(r.d.string, "$$x$$\naXc")
    try r.check("behind a preview")
    // a range there isn't
    try untouched(r) { r.t.insertText("X", replacementRange: NSRange(location: 90, length: 2)) }
  }
  check("system: what it takes that must stay is put back, and is no step") {
    for (text, at) in [("a\n\(table)\nb", 1), ("a\n\(table)\nb", 3)] {
      let r = Rig(text, at: 0)
      try untouched(r, "the break at \(at)") { system(r, [(NSRange(location: at, length: 1), plain(""))]) }
      try equal(r.t.string, "a\n\(mark)\nb")
      r.type("前")
      try equal(r.d.string, "前" + text)
    }
    // the same over the same: only the caret is where it left it
    let r = Rig("a\n\(table)\nb", at: 0), n = r.t.length
    system(r, [(NSRange(location: 0, length: 1), plain("a")), (NSRange(location: n - 1, length: 1), plain("b"))], caret: 1)
    try equal(r.d.string, "a\n\(table)\nb")
    try expect(!r.d.history.canUndo && !r.t.pending && r.t.place.selection == NSRange(location: 1, length: 0), "\(r.t.place)")
    try r.check("the same")
  }
  check("system: the selection is the one from before it wrote, not taken or taken back") {
    let text = "丁\n\(table)\n乙"
    let r = Rig(text, at: 0)
    r.t.selectAll(nil)
    let n = r.t.length, before = r.t.place
    try untouched(r, "not taken") { system(r, [(NSRange(location: 0, length: n), plain("丁\n\(mark)\n后面"))], caret: 99) }
    system(r, [(NSRange(location: 0, length: n), plain("new"))], caret: 99)
    try equal(r.d.string, "new")
    r.undo()
    try equal(r.t.place, before)
    try r.check("taken back")
    // (a question nothing came of is forgotten)
    r.t.shouldChangeText(in: NSRange(location: 0, length: 1), replacementString: "x")
    r.go(1)
    r.t.textStorage!.replaceCharacters(in: NSRange(location: 0, length: 1), with: "戊")
    r.t.didChangeText()
    r.undo()
    try equal(r.t.place.selection, NSRange(location: 1, length: 0))
  }
  check("system: a block of another article, or an old one, is no block here") {
    for (was, now) in [("a\n\(table)\nb", "a\n$$y$$\nb"), ("a\n$$y$$\nb", "a\n\(table)\nb"), ("a\n\(table)\nb", "a\n\(table)\nb")] {
      let r = Rig(was, at: 0), at = NSRange(location: 2, length: 1)
      let old = r.t.textStorage!.attributedSubstring(from: at)
      r.editor.load(now)
      let q = NSMutableAttributedString(string: "Q")
      q.append(old)
      try untouched(r, "another article's") { system(r, [(at, q)]) }
    }
    // one that was drawn anew since, while another came to stand where it was
    let r = Rig("a\n\(table)\nb", at: 0), at = NSRange(location: 2, length: 1)
    let old = r.t.textStorage!.attributedSubstring(from: at)
    r.t.tableSize = { _ in NSSize(width: 160, height: 180) }
    r.t.resizeTables()
    r.go(2)
    r.d.edit(TextEdit(range: NSRange(location: 2, length: 0), text: "| 1 | 2 |\n| - | - |\n\n", selection: NSRange()), .other, before: r.t.place)
    let text = r.d.string
    system(r, [(NSRange(location: 2, length: 1), old)])
    try equal(r.d.string, text)
    // two of a size, one written over the other, not taken: they are still two
    let two = Rig("a\n\(table)\n\n\(table)\nb", at: 0), s = two.t.textStorage!
    try untouched(two, "twice") { system(two, [(NSRange(location: 4, length: 1), s.attributedSubstring(from: at))]) }
    system(two, [(NSRange(location: 0, length: 5), s.attributedSubstring(from: NSRange(location: 2, length: 3)))])
    try equal(two.d.string, "\(table)\n\n\(table)\nb")
  }
  check("system: all of an article that ends folded: nothing is written, it opens") {
    let text = "# a\nhidden"
    for run in [{ (r: Rig) in r.t.setAccessibilitySelectedText("Z") }, { r in system(r, [(NSRange(location: 0, length: r.t.length), plain("Z"))], caret: 1) }] {
      let r = Rig(text, at: 0)
      r.editor.folds = [0]
      r.t.selectAll(nil)
      try equal(r.t.place.selection.length, text.utf16.count)
      try untouched(r, "all") { run(r) }
      try equal(r.editor.folds, [])
    }
    // only its first word meant, only that changes
    let r = Rig("前\n" + text, at: 0)
    r.editor.folds = [2]
    system(r, [(NSRange(location: 0, length: 1), plain("后"))])
    try equal(r.d.string, "后\n" + text)
    try equal(r.editor.folds, [2])
  }
  check("previews: one in a fold isn't drawn over it when all is selected") {
    let r = Rig("# A\n$$x$$", at: 0)
    r.drawing()
    r.settle()
    r.editor.folds = [0]
    r.t.selectAll(nil)
    try equal(r.t.string, "# A")
    try expect(r.t.previews().isEmpty && r.t.under.isEmpty, "\(r.t.under)")
  }
  check("system: two places at once: what stands between stays to the letter") {
    let text = "a\n\n1. A\n8. B\n\nb"
    for how in 0..<4 {
      let r = Rig(text, at: 0), n = r.t.length
      let ends = [(NSRange(location: n - 1, length: 1), plain("yy")), (NSRange(location: 0, length: 1), plain("x"))]
      switch how {
      case 0: system(r, ends)
      case 1: system(r, ends, once: true)
      case 2: system(r, [(NSRange(location: 0, length: n), plain("x\n\n1. A\n8. B\n\nyy"))])
      default: r.t.insertText("x\n\n1. A\n8. B\n\nyy", replacementRange: NSRange(location: 0, length: n))
      }
      try equal(r.d.string, "x\n\n1. A\n8. B\n\nyy", "\(how)")
      try r.check("\(how)")
      r.undo()
      try equal(r.d.string, text, "one step (\(how))")
      try expect(!r.d.history.canUndo, "one step (\(how))")
      r.redo()
      try equal(r.d.string, "x\n\n1. A\n8. B\n\nyy")
      try r.check("again")
    }
    // a list it did write in is in order again
    let r = Rig("a\n\n1. A\n8. B\n\n段\n\n1. c\n5. d", at: 0), n = r.t.length
    system(r, [(NSRange(location: n - 1, length: 1), plain("dd")), (NSRange(location: 0, length: 1), plain("x"))], once: true)
    try equal(r.d.string, "x\n\n1. A\n8. B\n\n段\n\n1. c\n2. dd")
    try r.check("the list")
    // a table between, over which it wrote the same back
    let q = Rig("a\n\(table)\n1. A\n8. B\nb", at: 0), s = q.t.textStorage!
    let back = NSMutableAttributedString(attributedString: s)
    back.replaceCharacters(in: NSRange(location: 0, length: 1), with: "x")
    system(q, [(NSRange(location: 0, length: s.length), back)])
    try equal(q.d.string, "x\n\(table)\n1. A\n8. B\nb")
    try q.check("the table")
  }
  check("⌥⌫, ⌥⌦, ⌘⌫ and the like stop at a block's edge") {
    let back: [Selector] = ["deleteWordBackward:", "deleteToBeginningOfLine:", "deleteToBeginningOfParagraph:"].map { Selector(($0)) }
    let on: [Selector] = ["deleteWordForward:", "deleteToEndOfLine:", "deleteToEndOfParagraph:"].map { Selector(($0)) }
    let text = "a b\n\(table)\nc d", end = 4 + table.utf16.count
    for k in back {
      let r = Rig(text, at: end)
      try untouched(r, "\(k) right behind the table") { r.key(k) }
    }
    for k in on {
      let r = Rig(text, at: 4)
      try untouched(r, "\(k) right before the table") { r.key(k) }
    }
    // from the next line: to the edge first
    let r = Rig(text, at: end + 1)
    r.key(back[0])
    try equal(r.d.string, text)
    try equal(r.t.place.selection, NSRange(location: end, length: 0))
    r.go(3)
    r.key(on[0])
    try equal(r.d.string, text)
    try equal(r.t.place.selection, NSRange(location: 4, length: 0))
    // blank lines between go, the block's own break stays
    for block in [table, "$$x$$"] {
      let n = block.utf16.count
      let q = Rig("a\n\n\(block)\n\nb", at: 5 + n)
      q.key(back[0])
      try equal(q.d.string, "a\n\n\(block)\nb")
      q.go(1)
      q.key(on[0])
      try equal(q.d.string, "a\n\(block)\nb")
      q.go(3 + n)
      q.key(back[0])
      try equal(q.d.string, "a\n\(block)\nb", "beside it nothing goes")
      try equal(q.t.place.selection, NSRange(location: 2 + n, length: 0))
      try q.check("beside \(block)")
    }
    // a fold shows what would go
    let f = Rig("# A\n里面 字\n# B", at: 0)
    f.editor.folds = [0]
    f.go(9 + 1)
    f.key(back[0])
    try equal(f.d.string, "# A\n里面 字\n# B")
    try equal(f.editor.folds, [])
    try f.check("the fold")
  }
  check("held: nothing is drawn anew while something is composed, picked or dragged; then it is") {
    let shown = { (r: Rig) in (NSAttributedString(attributedString: r.t.textStorage!), r.t.displayVersion) }
    // composing in the body
    let r = Rig("hello\n$$x$$\n![](a.png)", at: 2)
    r.compose("pinyin")
    var was = shown(r)
    r.editor.files = ["a.png": Rig.png(NSSize(width: 300, height: 120))]
    r.editor.renders = Renders(FakeRenderer())
    r.t.drawAnew()
    r.settle(0.05)
    try expect(shown(r).0.isEqual(to: was.0), "the body while composing")
    try equal(r.t.displayVersion, was.1)
    r.t.insertText("拼", replacementRange: r.none)
    r.settle()
    try equal(r.d.string, "he拼llo\n$$x$$\n![](a.png)")
    try r.check("composed")
    // a cell: composing, picking, a column's line
    let text = "top\n$$x$$\n\n![](a.png)\n\n\(table)\nend"
    for how in 0..<3 {
      let r = Rig(text, at: 1)
      let at = r.t.map.tables[0].source.location, c = CellPlace(table: at, row: 1, column: 1)
      r.editor.tables.go(c)
      let g = r.editor.tables.grids[0], b = g.rect(1, 1)!
      switch how {
      case 0: r.compose("yin")
      case 1: g.begin(NSPoint(x: b.midX, y: b.midY)); g.stretch(NSPoint(x: g.rect(1, 0)!.midX, y: b.midY))
      default: g.begin(NSPoint(x: b.maxX, y: b.midY)); g.stretch(NSPoint(x: b.maxX + 40, y: b.midY))
      }
      was = shown(r)
      let y = g.frame.minY
      r.drawing(["a.png": NSSize(width: 300, height: 120)], delay: 0.005)
      r.settle(0.08)
      if how == 0 { r.input.setMarkedText("yinyue", selectedRange: NSRange(location: 6, length: 0), replacementRange: r.none) }
      if how == 2 { g.stretch(NSPoint(x: b.maxX + 80, y: b.midY)) }
      try equal(g.frame.minY, y, "the table moved (\(how))")
      if how == 1 { try expect(shown(r).0.isEqual(to: was.0), "shown anew (\(how))"); try equal(r.t.displayVersion, was.1) }
      if how == 0 { r.input.insertText("音", replacementRange: r.none) } else { g.finish() }
      r.settle()
      try expect(g.frame.minY > y + 50, "never came (\(how)): \(y) \(g.frame.minY)")
      if how == 0 { try equal(r.d.string, text.replacingOccurrences(of: "B", with: "音")) }
      if how != 1 { try r.check("after \(how)") }
    }
  }
  check("scroll: inside a long table the row at the window's top stays there") {
    let r = Rig("top\n$$a$$\n\(table)" + String(repeating: "\n| c | d |", count: 65) + "\n| $y$ | z |" + String(repeating: "\n| c | d |", count: 65), at: 0)
    func pictures(_ block: CGFloat, _ inline: CGFloat) {
      let fake = FakeRenderer(delay: 0.01)
      fake.instead = { k in .picture(Picture(image: NSImage(size: NSSize(width: 100, height: 100)), size: NSSize(width: 100, height: k.kind == .math(display: true) ? block : inline))) }
      r.editor.renders = Renders(fake)
    }
    pictures(240, 90)
    let g = r.editor.tables.grids[0]
    for y in [530, 3400] as [CGFloat] {
      r.t.layout.ensureLayout(for: r.t.textContainer!)
      r.t.scroll(NSPoint(x: 0, y: y))
      let top = r.editor.contentView.bounds.minY
      let p = NSPoint(x: 5, y: top - g.frame.minY), row = g.cell(at: p)!.row, off = p.y - g.rect(row, 0)!.minY
      let before = r.t.place
      if y > 1000 { pictures(120, 60) }
      r.settle()
      let now = r.editor.tables.grids[0]
      try expect(abs(now.frame.minY + now.rect(row, 0)!.minY + off - r.editor.contentView.bounds.minY) <= 1, "row \(row): \(now.frame.minY + now.rect(row, 0)!.minY + off) \(r.editor.contentView.bounds.minY)")
      try equal(r.t.place, before)
      try r.check("row \(row)")
    }
  }
  check("drawings: more than is kept: asked for once, and again only when it comes into the window") {
    let r = Rig("top\n$$a$$\n$$b$$" + String(repeating: "\n字", count: 200) + "\n$$c$$\nend", at: 0)
    let fake = FakeRenderer(delay: 0.001)
    r.editor.renders = Renders(fake, most: (1, 128 << 20))
    func rest(_ s: TimeInterval = 0.15) { RunLoop.main.run(until: Date().addingTimeInterval(s)) }
    rest()
    try equal(Set(fake.asked.map(\.source)), ["a", "b", "c"])
    // (those in the window that fell out once more)
    let all = fake.asked.count
    try expect(all <= 5, "\(fake.asked.map(\.source))")
    r.type("字")
    r.t.drawAnew()
    rest()
    try equal(fake.asked.count, all, "what fell out is asked for again and again: \(fake.asked.map(\.source))")
    // there again
    r.t.scroll(NSPoint(x: 0, y: 100000))
    rest()
    r.t.scroll(NSPoint(x: 0, y: 0))
    rest()
    let n = fake.asked.count
    try expect(n > all && fake.asked.dropFirst(all).contains { $0.source == "a" }, "\(fake.asked.map(\.source))")
    rest()
    try equal(fake.asked.count, n)
  }
  check("folds: a break put in before a folded line and taken back, it is still folded") {
    let r = Rig("# A\nx", at: 0)
    r.editor.folds = [0]
    r.t.insertNewline(nil)
    try equal(r.editor.folds, [1])
    r.undo()
    try equal(r.editor.folds, [0])
    r.redo()
    try equal(r.editor.folds, [1])
    r.go(1)
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, "# A\nx")
    try equal(r.editor.folds, [0])
    try r.check("at the top again")
    // what stood before it goes: it is itself still; joined to the line before it is a part of that
    let q = Rig("# A\n一\n# B\n二", at: 0)
    q.editor.folds = [6]
    q.d.edit(TextEdit(range: NSRange(location: 0, length: 6), text: "", selection: NSRange()), .other, before: q.t.place)
    try equal(q.editor.folds, [0])
    q.undo()
    try equal(q.editor.folds, [6])
    q.d.edit(TextEdit(range: NSRange(location: 5, length: 1), text: "", selection: NSRange()), .other, before: q.t.place)
    try equal(q.editor.folds, [])
  }
  check("folds, pictures, colours: nothing is remembered of what can't come back") {
    let r = Rig("# A\nb", at: 0)
    for _ in 0..<History.limit + 200 {
      r.editor.folds = [0]
      r.d.edit(TextEdit(range: NSRange(location: 0, length: 2), text: "", selection: NSRange()), .other, before: r.t.place)
      r.d.edit(TextEdit(range: NSRange(location: 0, length: 0), text: "# ", selection: NSRange()), .other, before: r.t.place)
    }
    let gone = Mirror(reflecting: Mirror(reflecting: Mirror(reflecting: r.t).descendant("folding")!).descendant("gone")!).children.count
    try expect(gone <= History.limit / 2 + 1, "\(gone)")
    let code = "$$x$$\n\n```js\nlet i = 1\n```\n"
    let q = Rig(String(repeating: code, count: 5) + "end", at: 0)
    q.drawing()
    q.settle()
    func coloured() -> Int { Mirror(reflecting: Mirror(reflecting: q.t).descendant("coloured")!).children.count }
    try expect(q.t.recent.count == 5 && coloured() == 5, "\(q.t.recent.count) \(coloured())")
    for i in (0..<5).reversed() {
      q.d.edit(TextEdit(range: NSRange(location: i * code.utf16.count, length: code.utf16.count - 1), text: "字", selection: NSRange()), .other, before: q.t.place)
      try expect(q.t.recent.count == i && coloured() == i, "\(i): \(q.t.recent.count) \(coloured())")
    }
  }
}
