// The caret (View/Caret.swift): the system's own view, as tall as the letters beside it, in the pen's colour, never left behind.
import AppKit

private extension NSTextView {
  var indicator: NSTextInsertionIndicator? { subviews.lazy.compactMap { $0 as? NSTextInsertionIndicator }.first }
}
private func turn(_ s: TimeInterval = 0.01) { RunLoop.main.run(until: Date().addingTimeInterval(s)) }
private func box(_ r: Rig) throws -> NSRect {
  turn()
  guard let i = r.input.indicator else { throw Failure(what: "no caret in \(r.input)") }
  try expect(!i.isHidden && i.displayMode != .hidden, "it is hidden: \(i.isHidden) \(i.displayMode.rawValue)")
  return i.frame
}
/// The middle of a capital or a Chinese character of this size on the caret's line, from the letters as they are drawn.
private func middle(_ r: Rig, _ s: String, _ size: CGFloat) -> CGFloat {
  let v = r.input, l = v.layoutManager as! EditorLayout, at = (v.string as NSString).range(of: s).location, g = l.glyphIndexForCharacter(at: at)
  return v.textContainerOrigin.y + l.lineFragmentRect(forGlyphAt: g, effectiveRange: nil).minY + l.location(forGlyphAt: g).y - size * 0.36
}

func registerCaretTests() {
  check("caret: as tall as the letters of its line, in their middle") {
    let theme = Theme(), code = theme.size * Theme.block
    let sizes: [(String, String, CGFloat)] = [
      ("正文字", "正文字", 17), ("a **粗** b", "a ", 17), ("字 `code` 字", "code", 17), ("> 引用", "引用", 17), ("> [!TIP]\n> 提示", "提示", 17), ("- 圆点\n  - 子项", "子项", 17), ("- [ ] 任务", "任务", 17), ("12. 十二", "十二", 17),
      ("[^1]: 脚注", "脚注", 17 * 0.86), ("字[^1] 字", "字[", 17), ("```swift\nlet a = 1\n```", "let a", code), ("```swift\nlet a = 1\n```", "swift", code), ("$$\nx\n$$", "x", code),
      ("字 $x$ 高", "高", 17), ("字 ![](p.png) 图边", "图边", 17), ("---\n线下", "线下", 17),
    ] + (1...6).map { (String(repeating: "#", count: $0) + " 标题", "标题", theme.heading($0).pointSize) }
    for (text, word, size) in sizes { for lead in ["", "头\n"] {
      let r = Rig(lead + text + "\n\n尾", at: 0)
      r.drawing(["p.png": NSSize(width: 200, height: 120)])
      r.settle()
      r.go((r.d.string as NSString).range(of: word).location + 1)
      r.settle()
      let f = try box(r), line = r.t.row(r.t.selectedRange().location)!, what = "\((lead + text).debugDescription): \(f) in \(line)"
      try equal(f.height, (size * 1.25).rounded(), what)
      try expect(abs(f.midY - middle(r, word, size)) <= 0.5, "\(what), the letters' middle is at \(middle(r, word, size))")
      try expect(f.minY >= line.minY && f.maxY <= line.maxY, what)
      // the IME is told of the whole line, as ever
      let told = r.t.firstRect(forCharacterRange: r.t.selectedRange(), actualRange: nil)
      try expect(told.height >= 23 && told.height <= line.height, "\(what): the candidates' place, \(told)")
      try expect(abs(told.minX - r.window.convertToScreen(r.t.convert(f, to: nil)).minX) < 1, "\(what): \(told)")
    } }
  }
  check("caret: an empty line, the empty last one, no text at all, behind an open block") {
    for (text, at, size) in [("", 0, 17), ("字\n\n尾", 2, 17), ("字\n", 2, 17), ("# 题\n", 4, 17), ("```\n\n```", 4, 17 * Theme.block), ("```\na\n", 6, 17 * Theme.block), ("- 甲\n", 4, 17)] as [(String, Int, CGFloat)] {
      let r = Rig(text, at: at), f = try box(r)
      try equal(f.height, (size * 1.25).rounded(), text.debugDescription)
      // where a letter typed there stands
      r.type("字")
      try expect(abs(f.midY - middle(r, "字", size)) <= 0.5 || text.hasPrefix("字"), "\(text.debugDescription): \(f), a letter \(middle(r, "字", size))")
      let g = try box(r)
      try expect(g.minY == f.minY && g.height == f.height && g.minX > f.minX, "\(text.debugDescription): \(f) → \(g)")
    }
  }
  check("caret: beside a table as tall as that") {
    let r = Rig("头\n\n| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁 |\n尾", at: 3), g = r.editor.tables.grids[0]
    let before = try box(r)
    try expect(abs(before.height - g.frame.height) < 2, "\(before) beside \(g.frame)")
    r.go(NSMaxRange(r.t.map.tables[0].source))
    let behind = try box(r)
    try expect(abs(behind.height - g.frame.height) < 2, "behind it: \(behind)")
  }
  check("caret: from beside a table to a line over a heading") {
    for text in ["```js\nlet a = 1\n```\n#### 四级标题\n\n| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁 |", "正文\n#### 四级标题\n正文二\n\n| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁 |\n尾"] { for leading in [1.3, 1.75] {
      let r = Rig(text, at: 0)
      var t = r.editor.theme
      t.leading = leading
      r.editor.wear(t, dark: false)
      let table = r.t.map.tables[0].source, s = r.d.string as NSString
      for from in [table.location, NSMaxRange(table)] { for to in 0..<table.location where s.character(at: to) != 0x60 {
        r.go(from); _ = try box(r)
        r.go(to); _ = try box(r)
        if let bad = r.strayCaret() { throw Failure(what: "\(from) → \(to), \(leading): \(bad)") }
        // the same with its place told first, as tall as the table still, then its size
        let i = r.t.indicator!, line = r.t.convert(r.window.convertFromScreen(r.t.firstRect(forCharacterRange: NSRange(location: r.t.selectedRange().location, length: 0), actualRange: nil)), from: nil)
        i.frame = NSRect(x: 0, y: r.editor.tables.grids[0].frame.minY, width: 0, height: 73)
        i.setFrameOrigin(line.origin); i.setFrameSize(line.size)
        if let bad = r.strayCaret() { throw Failure(what: "\(from) → \(to), \(leading), in two: \(bad)") }
      } }
    } }
  }
  check("caret: in a cell it goes along with marks that show, what is drawn, another size") {
    let r = Rig("| **粗体** 乙 | $x$ 丙 |  |\n| --- | --- | --- |\n| 1 | 一格很长很长的字，$x$ 比上面的宽得多 | 3 |", at: 0)
    func into(_ column: Int) { let c = CellPlace(table: 0, row: 0, column: column); r.t.go(Place(selection: NSRange(location: NSMaxRange(r.editor.tables.spot(c)!.words), length: 0), cell: c)) }
    func right(_ what: String) throws { _ = try box(r); if let bad = r.strayCaret() { throw Failure(what: "\(what): \(bad)") } }
    into(0); try right("behind it")
    for i in 0..<6 { r.key(#selector(NSResponder.moveLeft(_:))); try right("\(i + 1) to the left") }
    into(1); try right("beside a formula")
    r.drawing(); r.settle(); try right("it is drawn")
    for column in 0..<3 { for (size, leading) in [(24, 1.75), (24, 2.2), (13, 1.4), (17, 1.75)] as [(CGFloat, CGFloat)] {
      into(column)
      var t = r.editor.theme
      (t.size, t.leading) = (size, leading)
      r.editor.wear(t, dark: false)
      try expect(r.input === r.cell, "out of the cell")
      try right("column \(column), \(size), \(leading)")
      try equal(try box(r).height, (size * 1.25).rounded(), "column \(column), \(size)")
    } }
  }
  check("caret: with no text at all, another size and other leading") {
    let r = Rig("", at: 0)
    for (size, leading) in [(24, 1.75), (24, 2.2), (13, 1.4), (17, 1.75)] as [(CGFloat, CGFloat)] {
      var t = r.editor.theme
      (t.size, t.leading, t.width) = (size, leading, 100_000)
      r.editor.wear(t, dark: false)
      let f = try box(r), told = r.t.firstRect(forCharacterRange: NSRange(), actualRange: nil), new = Rig("", at: 0)
      new.editor.wear(t, dark: false); new.type("字"); new.key(#selector(NSResponder.moveToBeginningOfLine(_:)))
      let g = try box(new), want = new.t.firstRect(forCharacterRange: NSRange(), actualRange: nil), what = "\(size), \(leading)"
      try expect(abs(f.minX - g.minX) < 0.6 && abs(f.minY - g.minY) < 0.6 && f.height == g.height, "\(what): \(f), before a letter \(g)")
      try expect(abs(told.minX - want.minX) < 0.6 && abs(told.height - want.height) < 1, "\(what): the IME \(told), before a letter \(want)")
    }
  }
  check("caret: in a cell, none while cells are picked") {
    let r = Rig("| 甲 | 乙 |\n| --- | --- |\n| 丙$x$ | 一<br>二 |", at: 0), theme = r.editor.theme
    for (row, column) in [(0, 0), (1, 0), (1, 1)] {
      let c = CellPlace(table: 0, row: row, column: column)
      r.t.go(Place(selection: NSRange(location: NSMaxRange(r.editor.tables.spot(c)!.words), length: 0), cell: c))
      try expect(r.input === r.cell, "not in the cell")
      let f = try box(r), last = r.cell.string.last.map(String.init)!
      try equal(f.height, 21, "\(c)")
      try expect(abs(f.midY - middle(r, last, 17)) <= 0.5, "\(c): \(f)")
      try equal(r.cell.indicator!.color, theme.pen)
    }
    try expect(r.t.indicator?.isHidden != false, "another one in the body")
    r.editor.tables.pick(from: CellPlace(table: 0, row: 1, column: 1), to: CellPlace(table: 0, row: 0, column: 0))
    turn()
    try expect(r.cell.indicator.map { $0.isHidden || $0.color == .clear } != false, "it shows over the picked cells")
    r.editor.tables.clearPick()
    try equal(try box(r).height, 21)
    try equal(r.cell.indicator!.color, theme.pen)
  }
  check("caret: goes along with whatever moves its line") {
    let r = Rig("# 题\n甲\n\n乙丙\n尾", at: 7)
    func right(_ what: String, _ size: CGFloat = 17) throws {
      let f = try box(r), i = r.input
      try equal(f.height, (size * 1.25).rounded(), what)
      let at = i.firstRect(forCharacterRange: i.selectedRange(), actualRange: nil), line = i.convert(r.window.convertFromScreen(at), from: nil)
      try expect(f.minY >= line.minY - 1 && f.maxY <= line.maxY + 1 && abs(f.minX - line.minX) < 1, "\(what): \(f), its line \(line)")
      try equal(i.subviews.filter { $0 is NSTextInsertionIndicator }.count, 1, what)
    }
    try right("to begin with")
    r.compose("ni"); try right("composing")
    r.input.insertText("你", replacementRange: r.none); try right("composed")
    r.undo(); try right("undone")
    // its line becomes a heading, a footnote (as high as before), code
    r.key(#selector(NSResponder.moveToBeginningOfLine(_:)))
    r.type("## "); try right("a heading", r.editor.theme.heading(2).pointSize)
    for _ in 0..<3 { r.undo() }
    r.go(6); r.type("[^1]: "); try right("a footnote", 17 * 0.86)
    r.go(6); r.type("字"); try right("none any more")
    // another width, another size, scrolled
    r.editor.setFrameSize(NSSize(width: 500, height: 400)); try right("narrower")
    var t = r.editor.theme
    (t.size, t.pen) = (24, .systemPink)
    r.editor.wear(t, dark: false); try right("larger", 24)
    try equal(r.t.indicator!.color, .systemPink)
    r.editor.wear(Theme(), dark: false); try right("as it was")
    r.t.scroll(NSPoint(x: 0, y: 20)); try right("scrolled")
    // another article, the caret where it was to the point
    r.editor.load("乙")
    try right("another one")
    r.editor.load("## 题\n甲\n\n乙丙")
    try right("a heading first", r.editor.theme.heading(2).pointSize)
    r.go(r.d.text.length)
    // the lines over it grow without it
    r.d.edit(TextEdit(range: NSRange(location: 0, length: 0), text: "一\n二\n", selection: NSRange(location: r.t.place.selection.location + 4, length: 0)), .other, before: r.t.place)
    try right("lines over it")
  }
  check("caret: drawn two points wide, in the pen's colour") {
    let r = Rig("甲乙\n尾", at: 1)
    var t = r.editor.theme
    t.pen = NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1)
    r.editor.wear(t, dark: false)
    let f = try box(r), rep = r.t.bitmapImageRepForCachingDisplay(in: r.t.bounds)!
    let k = CGFloat(rep.pixelsWide) / r.t.bounds.width
    var xs = Set<Int>(), ys = Set<Int>()
    // (with much else running it may not be drawn at once)
    for _ in 0..<40 where xs.isEmpty {
      turn(0.05)
      r.t.cacheDisplay(in: r.t.bounds, to: rep)
      for y in 0..<Int(80 * k) { for x in Int((f.minX - 20) * k)..<Int((f.minX + 20) * k) { if let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB), c.alphaComponent > 0.6, c.redComponent > 0.8, c.greenComponent < 0.3 { xs.insert(x); ys.insert(y) } } }
    }
    try expect(abs(CGFloat(ys.count) / k - f.height) <= 1 && abs(CGFloat(xs.count) / k - 2) <= 0.5, "\(xs.count) × \(ys.count) px at \(k), \(f)")
    try equal(CGFloat(ys.min() ?? -1) / k, f.minY, "its top, \(f) line \(r.t.row(1)!) \(r.t.bounds) \(r.t.subviews)")
  }
  check("caret: the find bar's and the link box's in the pen's colour") {
    let r = Rig("[甲](https://e.com) 乙", at: 0)
    r.editor.find()
    try equal(r.editor.bar!.subviews.lazy.compactMap { $0 as? BarField }.first!.editor.insertionPointColor, r.editor.theme.pen)
    var t = r.editor.theme
    t.pen = .systemPink
    r.editor.wear(t, dark: false)
    try equal((r.window.firstResponder as? BarEditor)?.insertionPointColor, .systemPink)
    r.editor.closeFind()
    r.editor.askLink(linkRange(r.d.parsed, 5)!)
    try equal((r.window.firstResponder as? BarEditor)?.insertionPointColor, .systemPink)
  }
}
