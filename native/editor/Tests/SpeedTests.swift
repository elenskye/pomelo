// What is kept from one change to the next (the layout under it, a table's rows and sizes) is what working all of it out
// afresh gives, after every step of anything that can be done, and while composing.
import AppKit

private let sample = "# 一\n甲 **乙** `丙` 一段长到要折行的字，写到第二行、第三行去，这样换一个字下面就会动，再长一点，再长一点，再长一点，再长一点，再长一点。\n![](a.png)\n- 子 [字](https://e.com)\n  - 孙\n  - 孙二\n## 二\n| 甲 | 乙 | 丙 |\n| --- | :---: | ---------- |\n| **A** 甲 `c` | [字](u) $x$ | 👩🏽‍💻 é |\n| 长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长长 | a<br>b | |\n\n```mermaid\ngraph TD\nA-->B\n```\n9. 九\n10. 十\n> [!TIP]\n> 提示\n```js\nlet a = 1\n```\n段 $y$ 落 ![](b.png) 尾\n\n| 一 |\n| --- |\n| 二 |\n尾"

/// `MANY_ROWS=20`: so many times the seeds of the one that needs many.
private let many = ProcessInfo.processInfo.environment["MANY_ROWS"].flatMap(Int.init) ?? 1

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
    if have.1.count != want.1.count, let g = Set(have.1.keys).symmetricDifference(want.1.keys).min() {
      let c = whole.characterIndexForGlyph(at: g), near = (s.string as NSString).substring(with: NSRange(location: max(0, c - 8), length: min(s.length, c + 8) - max(0, c - 8)))
      throw Failure(what: "\(what): glyph \(g) of \(n) is only drawn \(have.1[g] == nil ? "afresh" : "here"), character \(c) of \(s.length), in \(near.debugDescription), \(l.propertyForGlyph(at: g).rawValue) here, \(whole.propertyForGlyph(at: g).rawValue) afresh; \(have.1.count) here, \(want.1.count) afresh")
    }
    for (i, p) in want.1 { try expect(have.1[i].map { near($0.x, p.x) && near($0.y, p.y) } ?? false, "\(what): glyph \(i) of \(n) at \(String(describing: have.1[i])), made afresh \(p)") }
    l.ensureLayout(for: box)
    // (without an empty last line it is left over from whatever was)
    let empty = s.length == 0 || s.string.hasSuffix("\n")
    if empty { try expect(near(l.extraLineFragmentRect.minY, whole.extraLineFragmentRect.minY), "\(what): the empty last line: \(l.extraLineFragmentRect), made afresh \(whole.extraLineFragmentRect)") }
    // (it is as the line it is in the text)
    if empty, !composing {
      let last = t.styler.baseAttributes(d.parsed, d.parsed.lines.count - 1, own: true)[.paragraphStyle] as! NSParagraphStyle, high = last.paragraphSpacingBefore + last.maximumLineHeight + last.paragraphSpacing
      try equal([l.extraLineFragmentRect.height, l.extraLineFragmentUsedRect.height, l.extraLineFragmentUsedRect.minX], [high, high, last.firstLineHeadIndent], "\(what): the empty last line")
    }
    let used = whole.usedRect(for: room)
    try expect(near(whole.reach, used.maxY), "\(what): how far the words reach: \(whole.reach), TextKit \(used)")
    // (after another width TextKit leaves out what is used under the last line's own box)
    // (the empty last line is ours: the one made afresh has no view, and TextKit's height)
    // (so is one of nothing but hidden marks that ends the text, a shut ```: the room it has when it shows)
    let unseen = !empty && l.extraLineFragmentRect.height > 0 && l.propertyForGlyph(at: n - 1) == .null
    if unseen, let last = have.0.first { try expect(near(l.extraLineFragmentRect.minY, last.maxY), "\(what): the hidden last line \(l.extraLineFragmentRect), over it \(last)") }
    let most = empty || unseen ? l.extraLineFragmentRect.maxY : used.maxY
    let least = max(want.0.first?.maxY ?? 0, empty ? l.extraLineFragmentRect.maxY : 0) + 20
    try expect(least <= t.frame.height + 1 && (odd || t.frame.height <= max(most + 20, 700) + 2), "\(what): the view's height \(t.frame.height), the words' \(most)")
    // (composing they follow when it is over)
    if !composing { for (g, q) in zip(editor.tables.grids, t.map.tables) { let a = g.frame, b = t.tableFrame(q); try expect(near(a.minX, b.minX) && near(a.minY, b.minY) && a.size == b.size, "\(what): a table's place \(a), drawn at \(b)") } }
  }
}

/// Everything NSLayoutManager answers about glyphs and where they are (its header, all of it): asked about the glyph `g`, as numbers.
private let questions: [(String, (NSLayoutManager, NSTextContainer, Int) -> [CGFloat])] = {
  func n(_ r: NSRect) -> [CGFloat] { [r.minX, r.minY, r.width, r.height] }
  func n(_ r: NSRange) -> [CGFloat] { [CGFloat(r.location), CGFloat(r.length)] }
  func ranged(_ f: (NSRangePointer) -> [CGFloat]) -> [CGFloat] { var r = NSRange(); let a = f(&r); return a + n(r) }
  let none = NSRange(location: NSNotFound, length: 0)
  func some(_ g: Int, _ l: NSLayoutManager) -> NSRange { NSRange(location: g, length: min(3, l.textStorage!.length - g)) }
  // (a place that is the same for both: from the bottom of a layout made for it)
  func spot(_ l: NSLayoutManager, _ g: Int) -> NSPoint { NSPoint(x: 50, y: CGFloat(g) * 0.8) }
  func strip(_ l: NSLayoutManager, _ g: Int) -> NSRect { NSRect(x: 0, y: spot(l, g).y, width: 400, height: 90) }
  return [
    ("lineFragmentRect", { l, _, g in ranged { n(l.lineFragmentRect(forGlyphAt: g, effectiveRange: $0)) } }),
    ("lineFragmentRect without layout", { l, _, g in ranged { n(l.lineFragmentRect(forGlyphAt: g, effectiveRange: $0, withoutAdditionalLayout: true)) } }),
    ("lineFragmentUsedRect", { l, _, g in ranged { n(l.lineFragmentUsedRect(forGlyphAt: g, effectiveRange: $0)) } }),
    ("lineFragmentUsedRect without layout", { l, _, g in ranged { n(l.lineFragmentUsedRect(forGlyphAt: g, effectiveRange: $0, withoutAdditionalLayout: true)) } }),
    // (TextKit's, after holes, begins at the edge: nobody asks how wide the body is)
    ("usedRect", { l, box, _ in let u = l.usedRect(for: box); return [u.minY, u.height] }),
    // (no height: there is no empty last line, and where it is not is left over from whatever was)
    ("extraLineFragmentRect", { l, _, _ in let r = l.extraLineFragmentRect; return r.height > 0 ? n(r) : [] }),
    ("extraLineFragmentUsedRect", { l, _, _ in let r = l.extraLineFragmentUsedRect; return r.height > 0 ? n(r) : [] }),
    ("extraLineFragmentTextContainer", { l, box, _ in [l.extraLineFragmentTextContainer === box ? 1 : 0] }),
    ("location", { l, _, g in let p = l.location(forGlyphAt: g); return [p.x, p.y] }),
    ("textContainer", { l, box, g in ranged { [l.textContainer(forGlyphAt: g, effectiveRange: $0) === box ? 1 : 0] } }),
    ("textContainer without layout", { l, box, g in ranged { [l.textContainer(forGlyphAt: g, effectiveRange: $0, withoutAdditionalLayout: true) === box ? 1 : 0] } }),
    ("glyphRange of all", { l, box, _ in n(l.glyphRange(for: box)) }),
    ("boundingRect", { l, box, g in n(l.boundingRect(forGlyphRange: some(g, l), in: box)) }),
    ("glyphRange in a strip", { l, box, g in n(l.glyphRange(forBoundingRect: strip(l, g), in: box)) }),
    ("glyphRange in a strip without layout", { l, box, g in n(l.glyphRange(forBoundingRectWithoutAdditionalLayout: strip(l, g), in: box)) }),
    ("glyphIndex at a point", { l, box, g in [CGFloat(l.glyphIndex(for: spot(l, g), in: box))] }),
    ("glyphIndex at a point, fraction", { l, box, g in var f: CGFloat = 0; let i = l.glyphIndex(for: spot(l, g), in: box, fractionOfDistanceThroughGlyph: &f); return [CGFloat(i), f] }),
    ("fraction at a point", { l, box, g in [l.fractionOfDistanceThroughGlyph(for: spot(l, g), in: box)] }),
    ("characterIndex at a point", { l, box, g in var f: CGFloat = 0; let i = l.characterIndex(for: spot(l, g), in: box, fractionOfDistanceBetweenInsertionPoints: &f); return [CGFloat(i), f] }),
    ("insertion points", { l, _, g in
      let c = l.getLineFragmentInsertionPoints(forCharacterAt: g, alternatePositions: false, inDisplayOrder: true, positions: nil, characterIndexes: nil)
      var x = [CGFloat](repeating: 0, count: c), i = [Int](repeating: 0, count: c)
      l.getLineFragmentInsertionPoints(forCharacterAt: g, alternatePositions: false, inDisplayOrder: true, positions: &x, characterIndexes: &i)
      return x + i.map { CGFloat($0) }
    }),
    ("rectArray of characters", { l, box, g in var c = 0; let p = l.rectArray(forCharacterRange: some(g, l), withinSelectedCharacterRange: none, in: box, rectCount: &c); return (0..<c).flatMap { n(p![$0]) } }),
    ("rectArray of glyphs", { l, box, g in var c = 0; let p = l.rectArray(forGlyphRange: some(g, l), withinSelectedGlyphRange: none, in: box, rectCount: &c); return (0..<c).flatMap { n(p![$0]) } }),
    ("enumerateEnclosingRects", { l, box, g in var out: [CGFloat] = []; l.enumerateEnclosingRects(forGlyphRange: some(g, l), withinSelectedGlyphRange: none, in: box) { r, _ in out += n(r) }; return out }),
    ("enumerateLineFragments", { l, _, g in var out: [CGFloat] = []; l.enumerateLineFragments(forGlyphRange: some(g, l)) { r, u, _, q, _ in out += n(r) + n(u) + n(q) }; return out }),
    ("firstUnlaid", { l, _, _ in var c = 0, g = 0; l.getFirstUnlaidCharacterIndex(&c, glyphIndex: &g); return [CGFloat(c), CGFloat(g)] }),
    ("firstUnlaidCharacterIndex", { l, _, _ in [CGFloat(l.firstUnlaidCharacterIndex())] }),
    ("firstUnlaidGlyphIndex", { l, _, _ in [CGFloat(l.firstUnlaidGlyphIndex())] }),
    ("hasNonContiguousLayout", { l, _, _ in [l.hasNonContiguousLayout ? 1 : 0] }),
    ("numberOfGlyphs", { l, _, _ in [CGFloat(l.numberOfGlyphs)] }),
    ("isValidGlyphIndex", { l, _, g in [l.isValidGlyphIndex(g) ? 1 : 0, l.isValidGlyphIndex(l.textStorage!.length) ? 1 : 0] }),
    ("cgGlyph", { l, _, g in [CGFloat(l.cgGlyph(at: g))] }),
    ("cgGlyph, valid", { l, _, g in var ok: ObjCBool = false; let c = l.cgGlyph(at: g, isValidIndex: &ok); return [CGFloat(c), ok.boolValue ? 1 : 0] }),
    ("propertyForGlyph", { l, _, g in [CGFloat(l.propertyForGlyph(at: g).rawValue)] }),
    ("characterIndexForGlyph", { l, _, g in [CGFloat(l.characterIndexForGlyph(at: g))] }),
    ("glyphIndexForCharacter", { l, _, g in [CGFloat(l.glyphIndexForCharacter(at: g))] }),
    ("getGlyphs", { l, _, g in
      let r = some(g, l)
      var x = [CGGlyph](repeating: 0, count: r.length + 1), i = [Int](repeating: 0, count: r.length + 1)
      let c = l.getGlyphs(in: r, glyphs: &x, properties: nil, characterIndexes: &i, bidiLevels: nil)
      return [CGFloat(c)] + x.prefix(c).map { CGFloat($0) } + i.prefix(c).map { CGFloat($0) }
    }),
    ("glyphRange of characters", { l, _, g in ranged { n(l.glyphRange(forCharacterRange: some(g, l), actualCharacterRange: $0)) } }),
    ("glyphRange of the end", { l, _, _ in ranged { n(l.glyphRange(forCharacterRange: NSRange(location: l.textStorage!.length, length: 0), actualCharacterRange: $0)) } }),
    ("characterRange of glyphs", { l, _, g in ranged { n(l.characterRange(forGlyphRange: some(g, l), actualGlyphRange: $0)) } }),
    ("notShownAttribute", { l, _, g in [l.notShownAttribute(forGlyphAt: g) ? 1 : 0] }),
    ("drawsOutsideLineFragment", { l, _, g in [l.drawsOutsideLineFragment(forGlyphAt: g) ? 1 : 0] }),
    ("attachmentSize", { l, _, g in let s = l.attachmentSize(forGlyphAt: g); return [s.width, s.height] }),
    ("truncatedGlyphRange", { l, _, g in let r = l.truncatedGlyphRange(inLineFragmentForGlyphAt: g); return [r.location == NSNotFound ? -1 : CGFloat(r.location)] }),
    ("rangeOfNominallySpacedGlyphs", { l, _, g in n(l.range(ofNominallySpacedGlyphsContaining: g)) }),
  ]
}()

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
  check("layout: an article that ends with a shut code keeps its last line's room") {
    let r = Rig(String(repeating: "甲\n", count: 40) + "\n```js\nlet i = 1\n```", at: 3)
    r.settle(0.01)
    let shut = r.t.frame.height
    try r.laidOut("shut")
    r.go(r.d.text.length)
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    try r.laidOut("open")
    try equal(r.t.frame.height, shut)
  }
  check("kept layout: the window stays where it is while a change is taken in, and the view comes down after") {
    let words = (0..<4).map { _ in sample }.joined(separator: "\n") + "\n## 末"
    let r = Rig(words, at: 0), clip = r.editor.contentView
    let scroll = { (y: CGFloat) in r.t.layout.ensureLayout(for: r.t.textContainer!); clip.scroll(to: NSPoint(x: 0, y: y)); r.editor.reflectScrolledClipView(clip) }
    let stays = { (what: String, f: () -> Void) in
      let y = clip.bounds.minY
      f()
      try equal(clip.bounds.minY, y, "\(what), before all of it is asked for")
      r.t.layout.ensureLayout(for: r.t.textContainer!)
      try equal(clip.bounds.minY, y, what)
    }
    // the window at the very end and in the middle, the caret in its middle
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    for (at, down) in [("9. 九", -9999), ("甲 **乙**", 300)] as [(String, CGFloat)] {
      r.go((r.d.string as NSString).range(of: at, options: .backwards).location)
      scroll(min(r.t.frame.height - clip.bounds.height, clip.bounds.minY + r.y(r.t.place.selection.location) - down))
      let y = clip.bounds.minY, caret = r.y(r.t.place.selection.location)
      try expect(caret > 60 && caret < 600, "the caret is in the window at \(y): \(caret)")
      for k in ["字", "\n", "字", "# ", "\n"] { try stays("typing \(k.debugDescription) at \(y)") { r.input.insertText(k, replacementRange: r.none) } }
      try stays("composing at \(y)") { r.compose("yi") }
      try stays("composed at \(y)") { r.input.insertText("一", replacementRange: r.none) }
    }
    // a cell of the last table: undo closes it and opens it again
    r.editor.tables.go(CellPlace(table: r.t.map.tables.last!.source.location, row: 1, column: 0), all: false)
    for _ in 0..<12 { r.input.insertText("长长长长长长长长长长长长长长长长长长长长长长长长", replacementRange: r.none) }
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    scroll(r.t.frame.height - clip.bounds.height)
    let y = clip.bounds.minY
    r.d.history.cut()
    r.input.insertText("字", replacementRange: r.none)
    r.undo()
    try equal(clip.bounds.minY, y, "undone in a cell")
    r.editor.tables.leave()
    // less of it, and only one line asked for: it comes down when nothing goes on any more
    let high = r.t.frame.height
    r.t.textStorage!.replaceCharacters(in: NSRange(location: 0, length: r.t.textStorage!.length / 2), with: "")
    r.t.layout.lineFragmentRect(forGlyphAt: 0, effectiveRange: nil)
    try equal(r.t.frame.height, high, "not yet")
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
    let low = r.t.frame.height
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    try expect(low < high - 500 && low == r.t.frame.height, "the view came down: \(high) → \(low), all of it asked for \(r.t.frame.height)")
  }
  check("kept layout: the window is always where it is with every line set anew") {
    let keys: [Selector] = ["moveUp:", "moveDown:", "moveRight:", "insertNewline:", "insertNewline:", "deleteBackward:", "deleteBackward:", "insertTab:", "pageDown:", "pageUp:"].map { Selector($0) }
    var widths = 0, off = 0
    for seed in 0..<40 {
      // (without a view the layout never allows holes)
      let kept = Rig(sample, at: 0), anew = Rig(sample, at: 0), both = [kept, anew]
      anew.t.layout.view = nil
      for r in both { r.editor.setFrameSize(NSSize(width: 860, height: 300)); r.drawing(["a.png": NSSize(width: 300, height: 120), "b.png": NSSize(width: 60, height: 80)]); r.settle() }
      var g = Seeded(UInt64(seed + 500)), trail: [String] = []
      for turn in 0..<100 {
        let n = Int.random(in: 0..<100, using: &g), x = Double.random(in: 0..<1, using: &g), b = ["字", "一段字，长到会多出一行来：一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十", "\n", "# ", "- ", "```"].randomElement(using: &g)!, k = keys.randomElement(using: &g)!, w = CGFloat([860, 859, 700, 500, 330].randomElement(using: &g)!)
        trail.append(n < 25 ? "type \(b.debugDescription)" : n < 45 ? "\(k)" : n < 55 ? "go \(x)" : n < 63 ? "cell \(x)" : n < 68 ? "fold \(x)" : n < 78 ? "scroll \(x)" : n < 82 ? "\(w) wide" : n < 94 ? "undo" : "redo")
        for r in both {
          r.now += 0.7
          let at = Int(x * Double(r.d.text.length))
          switch n {
          case 0..<25: r.input.insertText(b, replacementRange: r.none)
          case 25..<45: r.key(k)
          case 45..<55: r.go(at)
          case 55..<63: if let q = r.t.map.tables.last { r.editor.tables.go(CellPlace(table: q.source.location, row: 0, column: 0), all: false) }
          case 63..<68: r.editor.toggleFold(at: at)
          case 68..<78:
            r.t.layout.ensureLayout(for: r.t.textContainer!)
            r.editor.contentView.scroll(to: NSPoint(x: 0, y: (max(0, r.t.frame.height - 300) * x).rounded()))
          case 78..<82: r.editor.setFrameSize(NSSize(width: w, height: 300))
          case 82..<94: r.undo()
          default: r.redo()
          }
          r.t.layout.ensureLayout(for: r.t.textContainer!)
        }
        let (y, want) = (kept.editor.contentView.bounds.minY, anew.editor.contentView.bounds.minY)
        if 78..<82 ~= n { widths += 1 }
        if y == want { continue }
        // (the other's empty last line is TextKit's: as high as what the caret is in)
        if kept.t.layout.extraLineFragmentRect.height != anew.t.layout.extraLineFragmentRect.height { for r in both { r.editor.contentView.scroll(to: NSPoint(x: 0, y: 0)) }; continue }
        // (AppKit keeps the caret in the window its own way when the width changes, and now and then comes out elsewhere)
        try expect(78..<82 ~= n, "seed \(seed), \(turn): the window at \(y), anew \(want), after \(trail.suffix(6))")
        off += 1
        for r in both { r.editor.contentView.scroll(to: NSPoint(x: 0, y: 0)) }
      }
    }
    try expect(off * 40 <= widths, "\(off) of \(widths) other widths leave the window elsewhere")
  }
  check("kept layout: every question, the first one while lines are still to be laid, has the answer of the layout made from nothing") {
    let base = String(repeating: "一段abc\n", count: 60) + "一段字，长到会多出一行来：" + String(repeating: "一二三四五六七八九十", count: 12) + "\n![](a.png)\n" + String(repeating: "一段abc\n", count: 60)
    let long = String(repeating: "中", count: 181)
    let edits: [(String, NSRange, String)] = [
      ("typed at the start", NSRange(location: 0, length: 0), long), ("in the middle", NSRange(location: 301, length: 0), long), ("at the end", NSRange(location: base.utf16.count, length: 0), long),
      ("a line more", NSRange(location: 60, length: 0), "\n"), ("deleted", NSRange(location: 60, length: 120), ""), ("all of it", NSRange(location: 0, length: -1), "字x"), ("all but the end", NSRange(location: 0, length: -3), long + "\n"),
    ]
    var bad: [String: [String]] = [:]
    for (what, at, put) in edits {
      for (name, ask) in questions {
        for part in [0, 0.5, 0.97] {
          let r = Rig(base, at: 0), t = r.t, l = t.layout, box = t.textContainer!, s = t.textStorage!
          r.drawing(["a.png": NSSize(width: 300, height: 120)])
          r.settle()
          l.ensureLayout(for: box)
          s.replaceCharacters(in: at.length < 0 ? NSRange(location: 0, length: s.length + 1 + at.length) : NSRange(location: min(at.location, s.length), length: at.length), with: put)
          let g = Int(Double(s.length) * part), got = ask(l, box, g)
          let fresh = NSTextStorage(attributedString: s), whole = EditorLayout(), room = NSTextContainer(size: box.size)
          whole.theme = l.theme
          room.lineFragmentPadding = 0
          fresh.addLayoutManager(whole)
          whole.addTextContainer(room)
          whole.ensureLayout(for: room)
          let want = ask(whole, room, g)
          if got.count != want.count || zip(got, want).contains(where: { abs($0 - $1) > 1e-6 }) { bad[name, default: []].append("\(what), \(g): \(got.prefix(6)), anew \(want.prefix(6))") }
        }
      }
    }
    // asked in the middle of an edit, with lines still to be laid from the one before
    for (name, ask) in questions {
      let r = Rig(base, at: 0), s = r.t.textStorage!, l = r.t.layout
      l.ensureLayout(for: r.t.textContainer!)
      s.replaceCharacters(in: NSRange(location: 300, length: 0), with: long)
      s.beginEditing()
      s.replaceCharacters(in: NSRange(location: 60, length: 120), with: "字\n")
      _ = ask(l, r.t.textContainer!, 0)
      s.endEditing()
      try r.laidOut("\(name) asked in the middle of an edit", composing: true)
    }
    try expect(bad.isEmpty, bad.sorted { $0.key < $1.key }.map { "\($0.key) (\($0.value.count)): \($0.value[0])" }.joined(separator: "\n    "))
  }
  check("kept layout: set anew from its middle, a paragraph's rows are those set from its start") {
    // a row that begins with a hidden mark; code after a mark that hides at the paragraph's start, after a row's start
    let escaped = "头\n月色，铅笔顺手收好旧书，\\*\\*茶\\*\\*杯轻轻落在纸页。旧书反复提到远山\n尾"
    let r = Rig(escaped, at: 0)
    r.editor.setFrameSize(NSSize(width: 330, height: 700))
    r.go((escaped as NSString).range(of: "提到").location + 1)
    try r.laidOut("nothing typed yet")
    r.type("字")
    try r.laidOut("typed two rows under one that begins with a hidden mark")
    let struck = "头\n~~小路~~ 月色正好对着棋盘。信封反复提到花架，柚子慢慢靠近清晨，`code_79` 月色一直通向雨声。\n尾"
    let q = Rig(struck, at: 0)
    q.go(4)
    try q.laidOut("a mark shown")
    q.go(0)
    try q.laidOut("and hidden again")
    let bits = ["字", "月色一直通向雨声", "，", "a", " ", "The words", "\\*", "\\*\\*茶", "**粗**", "~~小路~~", "`code`", "`一`", "==亮==", "[字](https://e.com)", "$x$", "#标签", "👩🏽‍💻", "\n"]
    for seed in 0..<120 {
      var g = Seeded(UInt64(seed + 12000)), words = ""
      for _ in 0..<60 { words += bits.dropLast().randomElement(using: &g)! }
      // (some of them a block of code)
      let r = Rig(seed % 4 == 3 ? "头\n```\n" + words + "\n```\n尾" : "头\n" + words + "\n尾", at: 0)
      r.editor.setFrameSize(NSSize(width: [330, 500, 860].randomElement(using: &g)!, height: 700))
      var trail: [String] = []
      for turn in 0..<40 {
        let to = Int.random(in: 0...r.d.text.length, using: &g), b = bits.randomElement(using: &g)!
        switch Int.random(in: 0..<10, using: &g) {
        case 0..<4: trail.append("go \(to)"); r.go(to)
        case 4..<7: trail.append("type \(b.debugDescription)"); r.now += 0.7; r.input.insertText(b, replacementRange: r.none)
        case 7: trail.append("⌫"); r.key(#selector(NSResponder.deleteBackward(_:)))
        case 8: trail.append("compose"); r.compose("zi"); r.input.insertText("字", replacementRange: r.none)
        default: trail.append("undo"); r.undo()
        }
        try r.laidOut("seed \(seed), \(turn): \(trail.suffix(4)) in \(r.d.string.debugDescription)")
      }
    }
  }
  check("kept layout: set anew from its middle, in a column of any width, short or long") {
    let bits = ["字", "月色一直通向雨声", "，", "。", "a", " ", "The words", "\\*", "\\*\\*茶", "**粗**", "~~小路~~", "`code`", "`一`", "==亮==", "[字](https://e.com)", "$x$", "#标签", "👩🏽‍💻", "（", "「引」", "——"]
    var bad: [String] = []
    let seeds = 40 * many
    for seed in 0..<seeds {
      // (one in eight longer than is set anew whole)
      var g = Seeded(UInt64(seed + 41000)), words = ""
      let long = seed % 8 == 7
      for _ in 0..<(long ? 900 : Int.random(in: 20...160, using: &g)) { words += bits.randomElement(using: &g)! }
      let head = ["", "", "- ", "> ", "# "].randomElement(using: &g)!, r = Rig("头\n" + head + words + "\n尾", at: 0), width = CGFloat(Int.random(in: 200...700, using: &g))
      r.editor.setFrameSize(NSSize(width: width, height: 700))
      var trail: [String] = []
      for turn in 0..<(long ? 12 : 30) {
        let to = Int.random(in: 0...r.d.text.length, using: &g), b = bits.randomElement(using: &g)!
        switch Int.random(in: 0..<10, using: &g) {
        case 0..<4: trail.append("go \(to)"); r.go(to)
        case 4..<7: trail.append("type \(b.debugDescription)"); r.now += 0.7; r.input.insertText(b, replacementRange: r.none)
        case 7: trail.append("⌫"); r.key(#selector(NSResponder.deleteBackward(_:)))
        case 8: trail.append("compose"); r.compose("zi"); r.input.insertText("字", replacementRange: r.none)
        default: trail.append("undo"); r.undo()
        }
        do { try r.laidOut("seed \(seed), \(width) wide, \(turn): \(trail.suffix(4)) in \(r.d.string.debugDescription)") } catch let e as Failure { bad.append(String(e.what.prefix(700))); break }
      }
    }
    try expect(bad.isEmpty, "\(bad.count) of \(seeds): \(bad.prefix(3).joined(separator: "\n    "))")
  }
  check("kept layout: no character is lost where TextKit stops for breath, between its two halves") {
    // (it makes glyphs some thousand characters at a time)
    var lost: [String] = []
    for word in ["😀", "👋🏽", "🇨🇳", "👨‍👩‍👧‍👦", "𠮷", "𝒙"] {
      for seed in 0..<16 {
        var g = Seeded(UInt64(seed + 500)), words = ""
        while words.utf16.count < 12500 { words += word + String(repeating: "字", count: Int.random(in: 0...2, using: &g)) + (Int.random(in: 0..<20, using: &g) == 0 ? "\n" : "") }
        let r = Rig(words, at: 0), l = r.t.layout
        func look(_ what: String) throws {
          l.ensureLayout(for: r.t.textContainer!)
          let s = r.t.textStorage!.string as NSString
          var at = 0, first: [Int]?
          while true {
            let q = s.range(of: word, options: .literal, range: NSRange(location: at, length: s.length - at))
            if q.location == NSNotFound { break }
            let g = (q.location..<NSMaxRange(q)).flatMap { [Int(l.cgGlyph(at: $0)), l.propertyForGlyph(at: $0).rawValue] }
            if first == nil { first = g; try expect(l.propertyForGlyph(at: q.location).isEmpty, "\(word) isn't drawn at all") }
            if g != first! { lost.append("\(what), \(seed): \(word) at \(q.location) of \(s.length): \(g), not \(first!)") }
            at = NSMaxRange(q)
          }
        }
        try look("opened")
        if seed < 4 {
          for at in [0, r.d.text.length / 3] {
            r.go(at)
            r.type("a")
            // every glyph anew
            r.t.layout.invalidateGlyphs(forCharacterRange: NSRange(location: at, length: r.t.length - at), changeInLength: 0, actualCharacterRange: nil)
            r.t.layout.invalidateLayout(forCharacterRange: NSRange(location: at, length: r.t.length - at), actualCharacterRange: nil)
            try look("made anew from \(at)")
          }
        }
      }
    }
    try expect(lost.isEmpty, "\(lost.count) lost: \(lost.prefix(8).joined(separator: "; "))")
  }
  check("kept layout: the empty last line is as the line it is, wherever the caret is, and so is the caret in it") {
    for end in ["# 一\n字\n## 二\n", "## 二\n", "字\n", "", "# 一\n```js\nlet a\n", "- 子\n"] {
      let words = end == "" ? "" : String(repeating: "字\n", count: 25) + end
      let r = Rig(words, at: 0), t = r.t, l = t.layout
      l.ensureLayout(for: t.textContainer!)
      let line = l.extraLineFragmentRect, high = t.frame.height
      for (at, long) in (words.utf16.count - end.utf16.count...words.utf16.count).map({ ($0, 0) }) + [(0, 0), (0, words.utf16.count)] {
        r.go(at, long)
        l.ensureLayout(for: t.textContainer!)
        try equal(l.extraLineFragmentRect, line, "\(words.debugDescription), the caret at \(at), \(long)")
        try equal(t.frame.height, high, "\(words.debugDescription), the caret at \(at), \(long)")
        try r.laidOut("\(words.debugDescription), the caret at \(at), \(long)")
      }
      // (long enough that the view is higher than the window)
      let q = Rig(words, at: words.utf16.count)
      q.t.layout.ensureLayout(for: q.t.textContainer!)
      // where the caret stands, against where it stands once something is written there
      r.go(words.utf16.count)
      try equal(q.t.frame.height, high, "\(words.debugDescription): opened again")
      let caret = { () -> NSRect in t.firstRect(forCharacterRange: t.selectedRange(), actualRange: nil) }
      t.scrollRangeToVisible(t.selectedRange())
      let empty = caret(), below = l.extraLineFragmentUsedRect.minX
      r.type("字")
      l.ensureLayout(for: t.textContainer!)
      try equal([empty.minY, empty.height, below], [caret().minY, caret().height, l.location(forGlyphAt: l.numberOfGlyphs - 1).x], "\(words.debugDescription): the caret there, and after a letter")
    }
  }
  check("kept layout: the empty last line is as it is in the text from the moment its line break is typed, and the window goes no further") {
    for end in ["字", "# 一", "> 一", "> [!note] 一", "- 一", "---", "![](a.png)", "```\na", "```\na\n```", "```", "``", "$$\nx", "$$\nx\n$$", "| a |\n| - |\n| 1 |", "", "```\na\n"] {
      for typed in ["\n", "\n\n", "x\n", "`\n", "```\n"] {
        for keys in [false, true] {
          let words = String(repeating: "字\n", count: 30) + end
          let r = Rig(words, at: words.utf16.count), t = r.t, clip = r.editor.contentView, what = "\(end.debugDescription) and \(typed.debugDescription), \(keys)"
          if r.window.firstResponder !== t { continue }
          t.layout.ensureLayout(for: t.textContainer!)
          clip.scroll(to: NSPoint(x: 0, y: t.frame.height - clip.bounds.height))
          let high = t.frame.height
          var most = high
          t.postsFrameChangedNotifications = true
          let told = NotificationCenter.default.addObserver(forName: NSView.frameDidChangeNotification, object: t, queue: nil) { _ in most = max(most, t.frame.height) }
          defer { NotificationCenter.default.removeObserver(told) }
          if keys { r.type(typed) } else { r.input.insertText(typed, replacementRange: r.none) }
          RunLoop.main.run(until: Date().addingTimeInterval(0.01))
          let q = Rig(r.d.string, at: r.d.text.length)
          q.t.layout.ensureLayout(for: q.t.textContainer!)
          let have = t.layout.extraLineFragmentRect, want = q.t.layout.extraLineFragmentRect
          if r.d.string.hasSuffix("\n") {
            try equal([have.minY, have.height, t.layout.extraLineFragmentUsedRect.minX], [want.minY, want.height, q.t.layout.extraLineFragmentUsedRect.minX], what)
          }
          try equal(t.frame.height, q.t.frame.height, "\(what): the view's height")
          // (several at once look like the line they come after until the text is read, and the line over new code has the room
          // under the block till then; a formula shuts behind the caret)
          if r.d.string.hasSuffix("\n") { try expect(clip.bounds.maxY >= have.maxY + t.textContainerOrigin.y - 0.5, "\(what): the caret's line \(have) under the window \(clip.bounds)") }
          if keys, !end.hasPrefix("$$") { try expect(most <= max(high, t.frame.height) + 8, "\(what): the view was \(most) high on the way from \(high) to \(t.frame.height)") }
        }
      }
    }
  }
  check("kept layout: typed right after the width changed, no row is cut in two") {
    for text in ["\n\n#\n", "\n字字\n", "字\n\n字字\n# 一\n"] {
      for at in 0...text.utf16.count {
        let r = Rig(text, at: at)
        for (wide, typed) in [(640, "。"), (500, "\n"), (700, "字")] {
          r.editor.setFrameSize(NSSize(width: wide, height: 700))
          r.input.insertText(typed, replacementRange: r.none)
          try r.laidOut("\(text.debugDescription) at \(at), \(wide), \(typed.debugDescription)")
        }
      }
    }
  }
  check("kept layout: all of it written over and undone at the end, then left and opened again: the same line at the top") {
    let r = Rig("# 一\n" + String(repeating: "一行字\n", count: 60), at: 0), clip = r.editor.contentView
    func low() {
      r.t.layout.ensureLayout(for: r.t.textContainer!)
      clip.scroll(to: NSPoint(x: 0, y: r.t.frame.height - clip.bounds.height))
    }
    r.go(0, r.d.text.length)
    r.type("x")
    r.now += 5
    r.undo()
    try equal(r.t.place.selection, NSRange(location: 0, length: r.d.text.length))
    low()
    let left = r.editor.spot(), q = Rig(r.d.string, at: 0)
    q.editor.setFrameSize(r.editor.frame.size)
    q.editor.restore(left)
    try expect(left.top > 0, "nothing is scrolled away")
    try equal(q.editor.contentView.bounds.minY, clip.bounds.minY, "\(left), \(q.editor.spot())")
  }
  check("kept layout: opened again near its end, a folded heading the last line: the view reaches as far as the words") {
    // (made small from an article: TextKit has the height without the room over the heading only for some, laid out in one go)
    let text = "中国hello中国👩🏽‍💻é\n\t\n粗 **字** b|c*b\n远山刚刚离开风铃，信封轻轻落在雨声。\n- 外](u)中- 1. \n  - [ ] 没文\n  - [ ] 做的 #溪水\n#### 一之一之一\n1. 云影一直通向旧书，月色反复提到小路。\n2. pin#好帆布。灯光一直通向\\**茶**杯，果园反复提到钟楼。小路刚刚离开清晨 [[念念不忘/炉火]] 木桌悄悄绕过木桌。\n![](a.png)\n小路反复提到月色，花架顺手收好窗台，帆布悄悄绕过果园。![小图](b.png)钟楼安静地等着渡口，麦田刚刚离开溪水。\n![](晚到.png)\n![](没有.png)\n![](云端.png)\n\n## 二 表👨‍👩‍👧é`[é\n# 题一段字\n```js句子。文[拼好🇨🇳\nfunction next(x) { return x + 甲 }\n```\n$$"
    let n = text as NSString, h = n.range(of: "# 题一段字")
    for size in [14, 17, 20] as [CGFloat] {
      for top in [0, h.location, n.length] {
        let r = Rig(text, at: 0, theme: Theme(size: size))
        r.drawing()
        r.editor.setFrameSize(NSSize(width: 1200, height: 200))
        r.settle()
        r.editor.restore(Spot(at: NSMaxRange(h), top: top, folds: [h.location], chars: n.length))
        r.settle()
        r.t.layout.ensureLayout(for: r.t.textContainer!)
        let high = r.t.layout.reach + r.t.textContainerInset.height * 2
        try expect(abs(r.t.frame.height - high) < 1, "\(size), from \(top): \(r.t.frame.height) for \(high)")
      }
    }
  }
  check("kept layout: written by the system and nothing asked after: the view is as high as it gets by itself") {
    let base = String(repeating: "一段abc\n", count: 240)
    for (what, at, put) in [("more", NSRange(location: 0, length: 0), String(repeating: "中", count: 1810)), ("less", NSRange(location: 0, length: 600), "")] {
      let r = Rig(base, at: 0), t = r.t
      t.layout.ensureLayout(for: t.textContainer!)
      // (the caret that blinks asks, too)
      r.window.makeFirstResponder(nil)
      RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02))
      t.layout.ensureLayout(for: t.textContainer!)
      let was = t.frame.height
      t.textStorage!.replaceCharacters(in: at, with: put)
      RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
      let alone = t.frame.height
      t.layout.ensureLayout(for: t.textContainer!)
      try expect(alone == t.frame.height && alone != was, "\(what): \(was) → \(alone), asked for \(t.frame.height)")
    }
  }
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
