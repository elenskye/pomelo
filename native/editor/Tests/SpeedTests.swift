// What is kept from one change to the next (the layout under it, a table's rows and sizes) is what working all of it out
// afresh gives, after every step of anything that can be done, and while composing.
import AppKit

private let sample = "# 一\n甲 **乙** `丙` 一段长到要折行的字，写到第二行、第三行去，这样换一个字下面就会动，再长一点，再长一点，再长一点，再长一点，再长一点。\n![](a.png)\n- 子 [字](https://e.com)\n  - 孙\n  - 孙二\n## 二\n| 甲 | 乙 | 丙 |\n| --- | :---: | ---------- |\n| **A** 甲 `c` | [字](u) $x$ | 👩🏽‍💻 é |\n| 长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长 | a<br>b | |\n\n```mermaid\ngraph TD\nA-->B\n```\n9. 九\n10. 十\n> [!TIP]\n> 提示\n```js\nlet a = 1\n```\n段 $y$ 落 ![](b.png) 尾\n\n| 一 |\n| --- |\n| 二 |\n尾"

extension Rig {
  /// The body's lines and its height as they stand now, nothing asked to be laid out first, against a layout of the same
  /// characters made from nothing, in one go.
  func laidOut(_ what: String, composing: Bool = false) throws {
    let l = t.layout, box = t.textContainer!
    let s = NSTextStorage(attributedString: t.textStorage!), whole = EditorLayout(), room = NSTextContainer(size: box.size)
    whole.theme = l.theme
    room.lineFragmentPadding = 0
    s.addLayoutManager(whole)
    whole.addTextContainer(room)
    whole.ensureLayout(for: room)
    let n = l.numberOfGlyphs
    try equal(n, whole.numberOfGlyphs, "\(what): glyphs")
    let near = { (a: CGFloat, b: CGFloat) in abs(a - b) < 1e-6 }
    // every line's box, from the end (a guess under a hole would be there), and every glyph that is drawn. (Which line hidden
    // ones are of depends on what was laid out before)
    var odd = false
    let lines = { (m: EditorLayout) -> ([NSRect], [Int: NSPoint]) in
      var boxes: [NSRect] = [], drawn: [Int: NSPoint] = [:], g = n - 1
      while g >= 0 {
        var r = NSRange()
        let f = m.lineFragmentRect(forGlyphAt: g, effectiveRange: &r)
        // (hidden characters that end the text get a line to themselves, or not)
        if boxes.isEmpty, NSMaxRange(r) == n, (r.location..<n).allSatisfy({ m.propertyForGlyph(at: $0) == .null }) { odd = true } else { boxes.append(f) }
        for i in r.location..<NSMaxRange(r) where m.propertyForGlyph(at: i).isEmpty { let p = m.location(forGlyphAt: i); drawn[i] = NSPoint(x: f.minX + p.x, y: f.minY + p.y) }
        g = r.location - 1
      }
      return (boxes, drawn)
    }
    let (have, want) = (lines(l), lines(whole))
    try equal(have.0.count, want.0.count, "\(what): lines")
    for (a, b) in zip(have.0, want.0) { try expect(near(a.minX, b.minX) && near(a.minY, b.minY) && near(a.width, b.width) && near(a.height, b.height), "\(what): a line \(a), made afresh \(b)") }
    try equal(have.1.count, want.1.count, "\(what): glyphs drawn")
    for (i, p) in want.1 { try expect(have.1[i].map { near($0.x, p.x) && near($0.y, p.y) } ?? false, "\(what): glyph \(i) of \(n) at \(String(describing: have.1[i])), made afresh \(p)") }
    l.ensureLayout(for: box)
    // (without an empty last line it is left over from whatever was; how high it is goes by what would be typed there)
    let empty = s.length == 0 || s.string.hasSuffix("\n")
    if empty { try expect(near(l.extraLineFragmentRect.minY, whole.extraLineFragmentRect.minY), "\(what): the empty last line: \(l.extraLineFragmentRect), made afresh \(whole.extraLineFragmentRect)") }
    let used = whole.usedRect(for: room)
    try expect(near(whole.reach, used.maxY), "\(what): how far the words reach: \(whole.reach), TextKit \(used)")
    // (after another width TextKit leaves out what is used under the last line's own box)
    let least = max(want.0.first?.maxY ?? 0, empty ? l.extraLineFragmentRect.maxY : 0) + 20
    try expect(least <= t.frame.height + 1 && (odd || t.frame.height <= max(used.maxY + 20, 700) + 1), "\(what): the view's height \(t.frame.height), the words' \(used.maxY)")
    // (composing they follow when it is over)
    if !composing { for (g, q) in zip(editor.tables.grids, t.map.tables) { try equal(g.frame, t.tableFrame(q), "\(what): a table's place") } }
  }
}

/// A table's sizes with nothing kept and nothing taken for granted: every cell laid out in its column.
private func sizes(_ p: ParsedText, _ b: Block, _ s: Styler) -> (widths: [CGFloat], heights: [CGFloat]) {
  let theme = s.theme, pad = TableGrid.pad * 2
  let cells = b.lines.filter { $0 != b.lines.lowerBound + 1 }.map { i -> [Cell] in
    let l = p.string.substring(with: p.lineRange(i)) as NSString
    return cellSpans(l).map { Cell(l, p.lines[i], l.substring(with: $0.outer).allSatisfy(\.isWhitespace) ? NSRange(location: $0.words.location, length: 0) : $0.words) }
  }
  let columns = tableColumns(p.string.substring(with: p.lineRange(b.lines.lowerBound + 1)) as NSString)
  let w = (0..<max(1, columns.count, cells.map(\.count).max()!)).map { i -> CGFloat in
    if i < columns.count, let w = columns[i].width { return CGFloat(w) * theme.size }
    return cells.enumerated().reduce(theme.size * 3) { most, row in row.element.count > i ? max(most, TableMeasure().width(row.element[i], head: row.offset == 0, s)) : most }
  }
  return (w, cells.enumerated().map { r, row in
    ceil(row.enumerated().map { i, c in TableMeasure.Laid(s.cell(c, head: r == 0, width: w[i] - pad), width: w[i] - pad, s).height }.reduce(theme.lineHeight(), max)) + 6
  })
}

func registerSpeedTests() {
  for part in 0..<4 { check("kept layout \(part + 1)/4: after every step the one made from nothing") {
    let keys: [Selector] = ["moveUp:", "moveDown:", "moveRight:", "moveDownAndModifySelection:", "insertNewline:", "insertNewline:", "deleteBackward:", "deleteBackward:", "insertTab:"].map { Selector($0) }
    let bits = ["a", "字", "一段字，长到会多出一行来：一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十", "\n", "# ", "- ", "$$", "```", "> ", "**"]
    for seed in stride(from: part, to: 200, by: 4) {
      var g = Seeded(UInt64(seed + 9100))
      let r = Rig(sample, at: 0)
      r.drawing(["a.png": NSSize(width: 300, height: 120), "b.png": NSSize(width: 60, height: 80)])
      var trail: [String] = []
      for turn in 0..<100 {
        r.now += Double.random(in: 0...1.2, using: &g)
        switch Int.random(in: 0..<100, using: &g) {
        case 0..<20: let b = bits.randomElement(using: &g)!; trail.append("type \(b.debugDescription)"); r.input.insertText(b, replacementRange: r.none)
        case 20..<30:
          trail.append("compose")
          r.compose("yiduanzi")
          try r.laidOut("seed \(seed), \(turn), composing: \(trail.suffix(6))", composing: true)
          if Bool.random(using: &g) { r.input.insertText("一段字", replacementRange: r.none) } else { r.undo() }
        case 30..<50: let k = keys.randomElement(using: &g)!; trail.append("\(k)"); r.key(k)
        case 50..<62: let to = Int.random(in: 0...r.d.text.length, using: &g); trail.append("go \(to)"); r.go(to)
        case 62..<70:
          guard let q = r.t.map.tables.randomElement(using: &g) else { continue }
          let n = r.editor.tables.size(of: q.source.location), c = CellPlace(table: q.source.location, row: Int.random(in: 0..<n.rows, using: &g), column: Int.random(in: 0..<n.columns, using: &g))
          trail.append("cell \(c)"); r.editor.tables.go(c, all: false)
        case 70..<76: let to = Int.random(in: 0...r.d.text.length, using: &g); trail.append("fold \(to)"); r.editor.toggleFold(at: to)
        case 76..<80: let w = [860, 859, 700, 500, 330].randomElement(using: &g)!; trail.append("\(w) wide"); r.editor.setFrameSize(NSSize(width: w, height: 700))
        case 80..<92: trail.append("undo"); r.undo()
        default: trail.append("redo"); r.redo()
        }
        if turn % 25 == 0 { r.settle() }
        try r.laidOut("seed \(seed), \(turn): \(trail.suffix(6))")
        if turn % 10 == 0, !r.cell.pending {
          let p = r.d.parsed
          r.editor.tables.leave()
          for (grid, q) in zip(r.editor.tables.grids, r.t.map.tables) {
            let want = sizes(p, p.blocks[p.lines[q.lines.lowerBound].block!], r.t.styler)
            try equal(grid.shape.widths, want.widths, "seed \(seed), \(turn): columns after \(trail.suffix(6))")
            try equal(grid.shape.heights, want.heights, "seed \(seed), \(turn): rows after \(trail.suffix(6))")
          }
        }
      }
    }
  } }
  check("kept tables: random cells, rows and columns changing: the sizes of one measured afresh") {
    let words = ["", "a", "字字", "**粗** 字", "`x y`", "👩🏽‍💻 🇨🇳", "e\u{301}", "\u{E9}", "a\tb", "一<br>二", "[链接](https://e.com/很长的地址)", "$x^2$", "$y$ 后", "![](p.png)", "W W W W W W W W W W W W W W W W W W W W W W W W W W", "一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十", "**一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十**", "\\|", "==高亮==", "​零宽​", "ﷺ العربية"]
    let rules = ["---", ":---:", "---:", "----------", "------------------------------"]
    for seed in 0..<60 {
      var g = Seeded(UInt64(seed + 400))
      let r = Rig("前")
      r.drawing(["p.png": NSSize(width: 200, height: 90)])
      let kept = TableMeasure(), n = Int.random(in: 1...4, using: &g)
      var rule = (0..<n).map { _ in rules.randomElement(using: &g)! }
      var rows = (0..<Int.random(in: 2...7, using: &g)).map { _ in (0..<n).map { _ in words.randomElement(using: &g)! } }
      for turn in 0..<25 {
        switch Int.random(in: 0..<6, using: &g) {
        case 0: rows.insert((0..<n).map { _ in words.randomElement(using: &g)! }, at: Int.random(in: 0...rows.count, using: &g))
        case 1 where rows.count > 2: rows.remove(at: Int.random(in: 0..<rows.count, using: &g))
        case 2: rule[Int.random(in: 0..<n, using: &g)] = rules.randomElement(using: &g)!
        case 3: rows.swapAt(0, rows.count - 1)
        default: rows[Int.random(in: 0..<rows.count, using: &g)][Int.random(in: 0..<n, using: &g)] += words.randomElement(using: &g)!
        }
        let lines = rows.map { "| " + $0.joined(separator: " | ") + " |" }
        r.d.load("前\n\(lines[0])\n| \(rule.joined(separator: " | ")) |\n\(lines.dropFirst().joined(separator: "\n"))")
        let p = r.d.parsed
        guard let b = p.blocks.firstIndex(where: { $0.kind == .table }) else { throw Failure(what: "no table: \(r.d.string)") }
        for again in 0..<2 {
          let have = kept.measure(p, b, r.t.styler), want = sizes(p, p.blocks[b], r.t.styler), what = "seed \(seed), \(turn), \(again): \(r.d.string)"
          try equal(have.widths, want.widths, what)
          try equal(have.heights, want.heights, what)
          try equal(have.words, TableMeasure().measure(p, b, r.t.styler).words, what)
          // (the formulas are there now)
          if again == 0 { r.settle(); let keys = kept.keys(have.cells); if !keys.isEmpty { kept.forget(Set(keys.map { .render($0) })) } }
        }
      }
    }
  }
}
