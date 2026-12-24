// View/Wear.swift: the page's looks put on while the article is open; and what is left of an encrypted one (`wipe`).
import AppKit

private let sample = "# 题\n" + (1...30).map { "## 第 \($0) 节\n" + String(repeating: "这一段**够长**，要折成好几行才放得下。", count: 9) + "\n- 一\n  - 二\n" }.joined()
  + "| 甲 | 乙 |\n| --- | --- |\n| 一 | 二 |\n\n> [!tip] 好\n> 甲\n\n```\nlet x\n```\n$$\nx\n$$\n" + (1...20).map { "段 \($0)\n" }.joined()
private func worn(size: Double = 21, width: Double? = 520, dark: Bool = false, text: [Double] = [0.5, 0.1, 0.1, 1]) -> Worn {
  let s = #"{"dark":\#(dark),"size":\#(size),"leading":1.6,"paragraph":0.4,"width":\#(width.map { "\($0)" } ?? "null"),"colours":{"text":\#(text),"tint-mint":[0,1,0,1],"box-tip":[0,0,1,1],"bar-tip":[0,1,1,1],"tone-keyword":[1,0,0,1]}}"#
  return try! JSONDecoder().decode(Worn.self, from: Data(s.utf8))
}

func registerWearTests() {
  check("wear: what the page hands is what it has") {
    let t = Theme(worn())
    try equal([t.size, t.leading, t.paragraph, t.width], [21, 1.6, 0.4, 520])
    try equal(t.text, NSColor(srgbRed: 0.5, green: 0.1, blue: 0.1, alpha: 1))
    try equal(t.callouts["tip"]!.bar, NSColor(srgbRed: 0, green: 1, blue: 1, alpha: 1))
    try equal(t.callouts["tip"]!.icon, "lightbulb")
    try expect(t.link == Theme().link, "a colour that wasn't given")
  }
  check("wear: all of it is as if it had always looked so, the words at the top stay") {
    let r = Rig(sample, at: 3), at = (sample as NSString).range(of: "## 第 14 节").location
    r.drawing()
    r.settle()
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    r.t.scroll(NSPoint(x: 0, y: r.t.row(r.t.map.display(at))!.minY))
    for w in [worn(), worn(size: 14, width: nil), worn(size: 17, dark: true)] {
      r.editor.wear(w)
      r.window.appearance = NSAppearance(named: w.dark ? .darkAqua : .aqua)
      r.settle()
      try expect(abs(r.y(at)) < 1, "size \(w.size): the line at the top is \(r.y(at)) under it")
      try equal(r.editor.theme.size, w.size)
      try r.check("size \(w.size)")
    }
    // in a cell, with the bar open
    r.editor.tables.go(CellPlace(table: (sample as NSString).range(of: "| 甲").location, row: 1, column: 0), all: false)
    r.editor.find()
    r.editor.wear(worn(size: 19, dark: true))
    r.settle()
    try equal(r.editor.bar!.theme.size, 19)
    try equal(r.editor.tables.cell.styler.theme.size, 19)
    try r.check("a cell, 19")
    try equal(r.d.string, sample)
  }
  check("wear: what is composed goes on, it is worn afterwards") {
    let r = Rig("甲乙", at: 1)
    r.compose("zhong")
    r.editor.wear(worn())
    try expect(r.t.hasMarkedText() && r.editor.theme.size == 17, "in the middle of it")
    r.input.insertText("中", replacementRange: r.none)
    try equal(r.d.string, "甲中乙")
    try equal(r.editor.theme.size, 21)
    try r.check("after")
    // given up instead of written
    r.compose("guo")
    r.editor.wear(worn(size: 15))
    r.t.setMarkedText("", selectedRange: NSRange(location: 0, length: 0), replacementRange: r.none)
    r.t.unmarkText()
    try equal(r.editor.theme.size, 15)
    try r.check("after Esc")
  }
  check("wear: another palette draws again what the page drew in the old one's colours") {
    let r = Rig("```mermaid\ngraph\n```\n尾", at: 24), source = r.drawing()
    r.settle()
    let was = source.asked.count
    r.editor.wear(worn(text: [0, 0, 0, 1]))
    r.settle()
    try expect(source.asked.count > was, "\(source.asked.count) of \(was)")
  }
  check("wipe: nothing of an encrypted article stays") {
    let r = Rig("$$\nx\n$$\n密", at: 8), source = r.drawing()
    r.settle()
    r.editor.find()
    r.editor.search.query = "密"
    r.editor.load("")
    r.editor.wipe()
    try equal(r.editor.search.query, "")
    try expect(r.editor.bar == nil && !r.d.history.canUndo, "the bar, the steps")
    let was = source.asked.count
    r.editor.load("$$\nx\n$$\n密")
    r.settle()
    try expect(source.asked.count > was, "a drawing was kept")
  }
  check("wipe: nor what has come and wasn't taken in yet") {
    let r = Rig("$$\n密\n$$\n\n```js\nlet 密 = 1\n```\n尾", at: 0)
    r.drawing(delay: 0.02)
    try expect(r.editor.freeze(), "frozen")
    r.settle()
    RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    try expect("\(r.t.arrivals)".contains("密"), "nothing waits: \(r.t.arrivals)")
    r.editor.load("$$\n新\n$$\n尾")
    r.editor.wipe()
    try expect(!"\(r.t.arrivals)".contains("密") && !"\(r.t.drawings.untaken)".contains("密"), "\(r.t.arrivals)")
    r.editor.frozen = false
    r.settle()
    try expect(r.t.arrivals.isEmpty && r.t.drawings.asked.isEmpty, "the new one's")
    try r.check("the new one")
  }
  check("wipe: nor in the cell, nor what had no room, nor what is being drawn") {
    func words(_ r: Rig) -> String { Mirror(reflecting: r.cell).children.first { $0.label == "text" }.map { "\($0.value)" } ?? "?" }
    let r = Rig("| 密码 | 乙 |\n| --- | --- |\n\n$$\n密一\n$$\n\n$$\n密二\n$$\n\n$$\n密三\n$$", at: 0), source = FakeRenderer(delay: 0.03)
    r.editor.renders = Renders(source, most: (1, 128 << 20))
    r.editor.tables.go(CellPlace(table: 0, row: 0, column: 0), all: false)
    r.type("字")
    r.settle()
    try expect(words(r).contains("密码") && !r.editor.renders.fallen.isEmpty, "nothing to wipe: \(words(r))")
    r.editor.wear(worn())
    try expect(!r.t.drawings.asked.isEmpty, "nothing being drawn")
    // the next one is in already
    let next = "$$\n新\n$$\n\n| 新格 | 乙 |\n| --- | --- |"
    r.editor.load(next)
    r.editor.tables.go(CellPlace(table: 9, row: 0, column: 0), all: false)
    r.editor.wipe()
    try expect(!words(r).contains("密") && r.cell.string == "新格", "the new one's cell: \(words(r)), \(r.cell.string)")
    try expect(!r.editor.renders.fallen.contains { $0.source.contains("密") } && !r.t.drawings.asked.contains { $0.source.contains("密") }, "keys of it stay")
    r.settle()
    RunLoop.main.run(until: Date().addingTimeInterval(0.1))
    for k in source.asked where k.source.contains("密") { try expect(r.editor.renders.kept(k) == nil, "a late one was taken in: \(k.source)") }
    try expect(source.asked.contains { $0.source.contains("新") && r.editor.renders.kept($0) != nil }, "the new one's isn't drawn")
    try r.check("the new one")
    // none after it
    r.editor.load("| 密码 | 乙 |\n| --- | --- |")
    r.editor.tables.go(CellPlace(table: 0, row: 0, column: 0), all: false)
    r.editor.load("")
    r.editor.wipe()
    try expect(!words(r).contains("密") && r.cell.string == "" && r.cell.textStorage!.length == 0, "the cell: \(words(r)), \(r.cell.string)")
    try r.check("empty")
  }
}

func registerSwipeTests() {
  check("swipes: whose it is, once") {
    func run(_ moves: [(CGFloat, CGFloat)], room: Bool = false, then momentum: [CGFloat] = []) -> (Swipes, [Int]) {
      var s = Swipes(), out: [Int] = []
      for (i, m) in moves.enumerated() { if let f = s.feed(x: m.0, y: m.1, phase: i == 0 ? .began : .changed, momentum: [], room: { _ in room }) { out.append(f) } }
      _ = s.feed(x: 0, y: 0, phase: .ended, momentum: [], room: { _ in room })
      for (i, m) in momentum.enumerated() { if let f = s.feed(x: m, y: 0, phase: [], momentum: i == 0 ? .began : .changed, room: { _ in room }) { out.append(f) } }
      return (s, out)
    }
    let left: [(CGFloat, CGFloat)] = [(0, 0), (-2, 0)] + Array(repeating: (-10, 3), count: 20)
    try equal(run(left).1, [1], "one swipe, one column")
    try equal(run(left.map { (-$0.0, $0.1) }, then: Array(repeating: 40, count: 30)).1, [-1], "nor does its glide fold another")
    try equal(run([(-3, 0), (-20, 0), (-20, 0)], then: Array(repeating: -40, count: 30)).1, [], "a glide folds nothing")
    try equal(run(left + left.map { (-$0.0, $0.1) }).1, [1, -1], "back again in one go")
    try equal(run([(0, 0), (1, 6)] + left).0.whose, .text, "up and down it stays")
    try equal(run([(0, 0), (1, 6)] + left).1, [])
    try equal(run(left, room: true).0.whose, .text, "a table that can go on")
    try equal(run([(0, 0)]).0.whose, .text, "nothing at all")
    var wheel = Swipes()
    try expect(wheel.feed(x: -90, y: 0, phase: [], momentum: [], room: { _ in false }) == nil && wheel.whose == .text, "a mouse's wheel")
  }
}

func registerFootTests() {
  let links = (1...9).map { Backlink(module: $0 % 2 == 0 ? "notes" : "articles", id: $0, title: String(repeating: "题", count: $0 * 3), date: "12-\($0)") }
  func turn() { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
  /// Where the words end, in the clip view.
  func end(_ r: Rig) -> CGFloat { r.t.layout.ensureLayout(for: r.t.textContainer!); return r.t.textContainerOrigin.y + r.t.layout.reach }
  check("foot: under the last line, whatever becomes of the text") {
    for text in ["短", sample] {
      let r = Rig(text, at: 0)
      r.drawing()
      r.editor.linked(from: links)
      for step in ["there", "longer", "undone", "worn"] {
        switch step {
        case "longer": r.go(r.d.text.length); r.t.insertText("\n一\n二\n三", replacementRange: r.none)
        case "undone": r.undo()
        case "worn": r.editor.wear(worn(size: 20))
        default: break
        }
        turn(); r.settle(); turn()
        let f = r.editor.foot!
        try expect(abs(f.frame.minY - end(r)) < 1.5, "\(step): \(f.frame.minY), the words end at \(end(r))")
        try equal(f.chips.count, 9)
        try expect(f.chips.allSatisfy { $0.frame.maxX <= f.frame.width + 0.5 && $0.frame.maxY <= f.frame.height + 0.5 }, "\(step): a chip outside")
        try expect(f.frame.width == r.t.column, "\(step): as wide as the words")
        // all the way down the last chip shows
        r.editor.contentView.scroll(to: NSPoint(x: 0, y: 1e6))
        r.editor.contentView.scroll(to: r.editor.contentView.constrainBoundsRect(r.editor.contentView.bounds).origin)
        try expect(r.editor.contentView.bounds.maxY >= f.frame.maxY || f.frame.maxY < r.editor.contentSize.height, "\(step): \(r.editor.contentView.bounds) ends over \(f.frame)")
      }
      try equal(r.d.string, text)
      try r.check("with a foot")
    }
  }
  check("foot: clicked, given another list, gone with the article") {
    let r = Rig("短", at: 1)
    var got: [Int] = []
    r.editor.linked(from: links) { got.append($0.id) }
    turn()
    let f = r.editor.foot!, chip = f.chips[1], at = chip.convert(NSPoint(x: 9, y: 9), to: r.editor.contentView.superview)
    try expect(r.editor.contentView.hitTest(at) === chip, "\(String(describing: r.editor.contentView.hitTest(at)))")
    try expect(chip.accessibilityPerformPress(), "press")
    try equal(got, [2])
    let air = f.convert(NSPoint(x: 9, y: 4), to: r.editor.contentView.superview)
    try expect(r.editor.contentView.hitTest(air) !== f, "the air over it is the text's")
    r.editor.linked(from: [links[0]])
    try equal(r.editor.foot!.chips.count, 1)
    r.editor.barRoom = 80
    try expect(r.editor.contentInsets.bottom >= 80, "\(r.editor.contentInsets)")
    r.editor.load("乙")
    try expect(r.editor.foot == nil && r.editor.contentInsets.bottom == 80, "still there")
  }
}

func registerCarryTests() {
  check("shelf: the line falls between paragraphs, never into a block") {
    for text in ["", "一", "一\n", "一\n二\n\n三", "# 题\n## 甲\n正文\n\n| 甲 | 乙 |\n| --- | --- |\n| 一 | 二 |\n后\n```\nlet x\nlet y\n```\n> 引\n> 用\n\n$$\nx\n$$\n末\n"] {
      let r = Rig(text, at: 0)
      r.drawing(); r.settle()
      let o = r.t.textContainerOrigin.y, p = r.d.parsed
      var seen: [Int] = [], last = -CGFloat.infinity
      for y in stride(from: CGFloat(0), through: o + r.t.layout.reach + 60, by: 3) {
        let g = r.t.gap(y), after = g.after ?? -1
        try expect(after >= (seen.last ?? -1), "\(text.debugDescription) at \(y): back to \(after)")
        try expect(g.y >= last - 0.5, "the bar goes up at \(y)")
        last = g.y
        if after >= 0, let b = p.lines[after].block { try expect(p.blocks[b].lines.upperBound - 1 == after, "\(text.debugDescription): inside a block, after line \(after)") }
        if seen.last != after { seen.append(after) }
      }
      try equal(seen.last!, text.isEmpty ? -1 : p.lines.count - 1)
      if !text.isEmpty { try equal(seen.first!, -1) }
    }
  }
  check("shelf: let go over the text it is a paragraph of its own, one step to undo") {
    let text = "一\n二\n\n三"
    for (y, want) in [(CGFloat(0), "![[念]]\n\n一\n二\n\n三"), (660, "一\n二\n\n三\n\n![[念]]")] {
      let r = Rig(text, at: 1)
      try expect(r.editor.showGap(NSPoint(x: 300, y: y + 1)) && r.editor.gapMark?.superview === r.t, "no line shown")
      try expect(r.editor.put("![[念]]", at: NSPoint(x: 300, y: y + 1)), "refused")
      try expect(r.editor.gapMark == nil, "the line stays")
      try equal(r.d.string, want)
      try r.check("put")
      r.undo()
      try equal(r.d.string, text)
      try equal(r.t.source.location, 1)
    }
    let r = Rig(text, at: 1)
    r.editor.readOnly = true
    try expect(!r.editor.put("x", at: NSPoint(x: 300, y: 20)) && !r.editor.showGap(NSPoint(x: 300, y: 20)), "written into one that can't be")
    r.editor.readOnly = false
    try expect(!r.editor.put("x", at: NSPoint(x: -5, y: 20)), "beside it")
    // out of a cell
    let c = Rig("| 甲 |\n| --- |\n| 一 |\n\n尾")
    c.editor.tables.go(CellPlace(table: 0, row: 1, column: 0), all: false)
    try expect(c.editor.put("新", at: NSPoint(x: 300, y: 660)), "from a cell")
    try equal(c.d.string, "| 甲 |\n| --- |\n| 一 |\n\n尾\n\n新")
    try expect(c.editor.tables.active == nil && c.window.firstResponder === c.t, "still in the cell")
    try c.check("from a cell")
  }
  check("shelf: folded away, it goes after all of it") {
    let r = Rig("## 甲\n一\n二\n## 乙\n三", at: 0)
    r.t.toggleFold(at: 0)
    let head = r.t.row(0)!
    try equal(r.t.gap(head.maxY - 1).after, 2)
    try equal(r.t.gap(head.minY + 1).after, nil)
  }
}

func registerReadingTests() {
  check("reading: what shows is said, once, every place where it was") {
    let text = "# 题\n甲**粗**乙 [[念念不忘/丙]]\n\n| 一 | **二** |\n| --- | --- |\n| 三 | 四 |\n\n$$\nx+1\n$$\n尾 $a^2$"
    let r = Rig(text, at: text.utf16.count)
    r.drawing(["a.png": NSSize(width: 40, height: 30)]); r.settle()
    let said = r.t.accessibilityValue()!, plain = said.replacingOccurrences(of: "\u{200B}", with: "")
    try equal(said.utf16.count, r.t.textStorage!.length)
    try expect(!plain.contains("**") && !plain.contains("---") && !plain.contains("| 三"), "the marks, or the table's source: \(plain.debugDescription)")
    try expect(plain.contains("甲粗乙"), plain.debugDescription)
    let all = NSRange(location: 0, length: r.t.textStorage!.length), a = r.t.accessibilityAttributedString(for: all)!
    try equal(a.string, said)
    var there: [Any] = []
    a.enumerateAttribute(.accessibilityAttachment, in: all) { v, _, _ in if let v { there.append(v) } }
    try expect(there.contains { $0 is TableGrid }, "no table among \(there)")
    try expect(there.contains { ($0 as? NSAccessibilityElement)?.accessibilityLabel()?.contains("x+1") == true }, "no formula")
    try equal(r.t.accessibilityString(for: NSRange(location: 0, length: 99999)), said)
  }
  check("reading: a table is rows of cells, the one written in is its editor") {
    let r = Rig("| 一 | **二** |\n| --- | --- |\n| 三 | 四 |\n尾")
    r.settle()
    let g = r.editor.tables.grids[0], rows = g.accessibilityRows() as! [SpokenRow]
    try equal(rows.map { $0.cells.map { $0.accessibilityLabel()! } }, [["一", "二"], ["三", "四"]])
    try expect((r.t.accessibilityChildren() ?? []).contains { $0 as AnyObject === g }, "not among the text's")
    let c = rows[1].cells[1]
    try expect(c.accessibilityFrame().width > 10 && rows[1].accessibilityFrame().contains(c.accessibilityFrame()), "\(c.accessibilityFrame())")
    try expect(c.accessibilityPerformPress() && r.editor.tables.active?.place == CellPlace(table: 0, row: 1, column: 1), "press")
    try expect(c.accessibilityChildren()?.first as AnyObject? === r.cell && r.cell.accessibilityParent() as AnyObject? === c, "its editor")
    try expect((g.accessibilityRows() as! [SpokenRow])[1] === rows[1], "made anew")
    r.input.insertText("五", replacementRange: r.none)
    try expect((g.accessibilityRows() as! [SpokenRow])[1] === rows[1], "made anew by typing")
  }
}
