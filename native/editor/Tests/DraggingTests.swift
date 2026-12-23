// Selected words dragged within the article, out of a cell and into one, and what falls in from elsewhere. No drag session:
// what is selected is taken as one would take it, the drop told as the system tells it.
import AppKit

private func at(_ r: Rig, _ s: String, _ by: Int = 0) -> Int { r.d.text.range(of: s).location + by }
extension Rig {
  /// Where the caret stands at a place in the text, in the view.
  func point(_ at: Int) -> NSPoint {
    let d = t.map.display(at), l = t.visualLine(d, upstream: false).rect
    return NSPoint(x: t.caretX(d) + t.textContainerOrigin.x, y: l.maxY - 6 + t.textContainerOrigin.y)
  }
  /// At a place in a cell's words.
  func point(_ c: CellPlace, _ at: Int) -> NSPoint {
    let g = editor.tables.grids.first { $0.table == c.table }!, box = g.rect(c.row, c.column)!
    guard let n = g.glyph(c.row, c.column, at: at, len: 1), n.width > 0 else {
      let before = at > 0 ? g.glyph(c.row, c.column, at: at - 1, len: 1)! : NSRect(x: box.minX + 11, y: box.minY, width: 0, height: box.height)
      return t.convert(NSPoint(x: before.maxX, y: before.midY), from: g)
    }
    return t.convert(NSPoint(x: n.minX + 0.5, y: n.midY), from: g)
  }
  /// What is selected now, dropped at `p`.
  @discardableResult func drag(to p: NSPoint, copy: Bool = false) -> Bool {
    let inCell = window.firstResponder === cell
    t.dragged = inCell ? Dragged(range: cell.place.selection, cell: cell.at, revision: d.revision) : Dragged(range: t.source, cell: nil, revision: d.revision)
    defer { t.dragged = nil }
    return t.performDragOperation(Drop(t.board, at: t.convert(p, to: nil), from: input, copy ? .copy : [.copy, .move]))
  }
  func drop(at p: NSPoint) -> Bool { t.performDragOperation(Drop(t.board, at: t.convert(p, to: nil))) }
  func go(_ c: CellPlace, _ at: Int, _ len: Int) { t.go(Place(selection: NSRange(location: at, length: len), cell: c)); d.history.cut() }
  var picked: String { d.text.substring(with: (window.firstResponder === cell ? cell.place : t.place).selection) }
}

func registerDraggingTests() {
  check("dragging: selected words move, ⌥ copies; one step; selected where they are") {
    for (text, from, len, to, move, copy, words) in [
      ("甲乙丙丁", 1, 2, 4, "甲丁乙丙", "甲乙丙丁乙丙", "乙丙"), ("甲乙丙丁", 1, 2, 0, "乙丙甲丁", "乙丙甲乙丙丁", "乙丙"),
      ("甲乙丙丁", 1, 2, 1, "甲乙丙丁", "甲乙丙乙丙丁", "乙丙"), ("甲乙丙丁", 1, 2, 3, "甲乙丙丁", "甲乙丙乙丙丁", "乙丙"),
      ("**乙丙** 丁\n尾", 3, 5, 10, "**乙\n尾**丙** 丁", "**乙丙** 丁\n尾**丙** 丁", "**丙** 丁"),
      ("```\nab\n```\n甲乙", 11, 2, 5, "```\na甲乙b\n```\n", "```\na甲乙b\n```\n甲乙", "甲乙"),
      ("1. 甲\n2. 乙\n3. 丙\n尾", 5, 5, 0, "2. 乙\n3. 甲\n4. 丙\n尾", nil, "2. 乙\n"),
      ("1. 甲\n2. 乙\n3. 丙\n尾", 0, 5, 15, "2. 乙\n3. 丙\n4. 甲\n尾", nil, nil),
    ] as [(String, Int, Int, Int, String, String?, String?)] {
      for (isCopy, want) in [(false, move), (true, copy)] {
        guard let want else { continue }
        let r = Rig(text, at: 0)
        r.go(from, len)
        let p = r.point(to)
        try expect(r.drag(to: p, copy: isCopy), text)
        try equal(r.d.string, want, "\(text) \(from)+\(len) → \(to) \(isCopy)")
        if want == text { try equal(r.d.revision, 0); try expect(!r.d.history.canUndo, "nothing happened"); continue }
        if let words { try equal(r.picked, words, text) }
        try r.once(text, text)
        r.undo()
        try equal(r.t.place.selection, NSRange(location: from, length: len), "what was selected is again")
      }
    }
  }
  check("dragging: to a table's edge, a closed preview's, a folded line's") {
    let table = "| 甲 |\n| --- |\n| 乙 |"
    for (text, from, len, spot, by, want) in [
      ("头尾\n\(table)\n后", 0, 1, "| 甲", 0, "尾\n头\n\(table)\n后"), ("头尾\n\(table)\n后", 0, 1, "| 乙 |", 5, "尾\n\(table)\n头\n后"),
      ("头尾\n![](a.png)\n后", 0, 1, "![", 0, "尾\n头\n![](a.png)\n后"), ("头尾\n![](a.png)\n后", 0, 1, "png)", 4, "尾\n![](a.png)\n头\n后"),
      ("头尾\n```mermaid\nA\n```\n后", 0, 1, "A\n```", 5, "尾\n```mermaid\nA\n```\n头\n后"),
      // blocks that go themselves
      ("头\n\(table)\n后面", 2, table.utf16.count, "后面", 1, "头\n\n后\n\(table)\n面"), ("头\n![](a.png)\n后面", 1, 11, "后面", 1, "头\n后\n![](a.png)面"),
      ("# 一\n甲\n# 二\n丙丁", 8, 1, "# 一", 3, "# 一二\n甲\n# \n丙丁"),
    ] {
      let r = Rig(text, at: 0)
      r.drawing(["a.png": NSSize(width: 60, height: 40)])
      r.settle()
      if text.hasPrefix("# 一") { r.editor.folds = [0] }
      r.go(from, len)
      let to = at(r, spot, by), d = r.t.map.display(to, after: r.t.room(r.t.map.display(to, after: true) - 1) != nil && by > 0)
      let l = r.t.visualLine(d, upstream: false).rect, p = NSPoint(x: r.t.caretX(d) + r.t.textContainerOrigin.x + (by == 0 ? -2 : 2), y: l.midY + r.t.textContainerOrigin.y)
      try equal(r.t.landing(p)?.at, to, "\(text) \(spot)")
      try expect(r.drag(to: p), text)
      try equal(r.d.string, want, text)
      try equal(r.picked, (text as NSString).substring(with: NSRange(location: from, length: len)), text)
      try r.once(text, text)
    }
    // out of a fold: all that was selected goes, hidden words with it
    let r = Rig("头\n# 一\n甲\n# 二\n丙", at: 0)
    r.editor.folds = [2]
    r.go(2, 6)
    try expect(r.drag(to: r.point(0)), "from a fold")
    try equal(r.d.string, "# 一\n甲\n头\n# 二\n丙")
    try r.once("头\n# 一\n甲\n# 二\n丙", "from a fold")
  }
  check("dragging: in the text it goes where pasting would put it, one step") {
    let table = "| A |\n| --- |\n| B |", mark = " <!-- {\"fold\":true} -->"
    // (what is moved, in the text before or behind the rest)
    for (words, rest, at, want) in [
      ("- 一\n- 二", "# 甲", 2, "- 一\n- 二\n# 甲"), ("- 一\n- 二", "- [x] 甲", 6, "- 一\n- 二\n- [x] 甲"), ("- 一", "- [x] 甲", 6, "- 一\n- [x] 甲"), ("- 一\n- 二", "> 甲", 2, "- 一\n- 二\n> 甲"), (table, "# 甲乙", 3, "# 甲\n\(table)\n乙"), (table, "3. 甲", 3, "\(table)\n3. 甲"),
      (table, "甲乙", 1, "甲\n\(table)\n乙"), ("# 一", "甲乙", 1, "甲\n# 一\n乙"), ("# 一", "甲乙", 2, "甲乙\n# 一"), ("# 一", "- 甲", 0, "# 一\n- 甲"), ("```\nx\n```", "甲乙", 1, "甲\n```\nx\n```\n乙"), ("> 引", "# 甲", 2, "> 引\n# 甲"),
      ("- 一\n- 二", "- ", 2, "- 一\n- 二"), ("- 一\n- 二", "- [x] ", 6, "- [x] 一\n- 二"), ("- 一\n- 二", "  - ", 4, "  - 一\n  - 二"), ("- 一", "```\nab\n```", 5, "```\na- 一b\n```"), ("字", "# 甲", 2, "# 字甲"), ("一\n二", "甲乙", 1, "甲一\n二乙"), ("一\n二", "# 甲", 2, nil),
      ("- 一\n- 二", "# 甲\(mark)\n里", 2, "- 一\n- 二\n# 甲\(mark)\n里"), ("- 一\n- 二", "# 甲\(mark)\n里", 3, "# 甲\(mark)\n- 一\n- 二\n里"), ("字", "# 甲\(mark)\n里", 3, "# 甲字\(mark)\n里"),
    ] as [(String, String, Int, String?)] { for before in [true, false] { for copy in [false, true] {
      let text = before ? "\(words)\n\n\n\(rest)" : "\(rest)\n\n\n\(words)", n = words.utf16.count, r = Rig(text, at: 0), what = "\(words.debugDescription) → \(at) of \(rest.debugDescription), \(before ? "from before" : "from behind")\(copy ? ", a copy" : "")"
      r.editor.folds = []
      r.go(before ? 0 : text.utf16.count - n, n)
      let from = r.t.place.selection, source = copy ? words : ""
      try equal(from, NSRange(location: before ? 0 : text.utf16.count - n, length: n), what)
      try expect(r.t.move(from, cell: nil, to: Landing(at: at + (before ? n + 3 : 0)), copy: copy), what)
      if let want { try equal(r.d.string, before ? "\(source)\n\n\n\(want)" : "\(want)\n\n\n\(source)", what) }
      else { try expect(r.d.string.contains("甲") && r.d.string.contains("一\n二"), "\(what): \(r.d.string.debugDescription)") }
      if !rest.contains("[x] ") || at != 6 || rest.count > 6, !rest.hasPrefix("  ") { try equal(r.picked, words, what) }
      try r.once(text, what)
      r.undo()
      try equal(r.t.place.selection, from, "\(what): selected again")
    } } }
    // within its own lines
    for (text, from, len, to, want) in [
      ("- 一\n- 二\n- 三", 0, 4, 10, "- 二\n- 一\n- 三"), ("- 一\n- 二", 0, 3, 7, "\n- 二\n- 一"), ("- 一\n- 二", 4, 3, 2, "- 二\n- 一\n"), ("1. 一\n2. 二\n3. 三", 5, 4, 3, "2. 二\n3. 一\n\n4. 三"), ("# 一二三", 2, 1, 5, "# 二三一"), ("# 一二三", 4, 1, 2, "# 三一二"),
      ("# 一二\(mark)\n里", 2, 1, 4, "# 二一\(mark)\n里"), ("# 一二\(mark)\n里\n尾", 3, 1 + mark.utf16.count + 2, 6 + mark.utf16.count + 2, "# 一\(mark)\n尾二\n里"), ("\(table)\n甲\n\(table)\n尾", 20, 2, 2 * table.utf16.count + 4, nil),
    ] as [(String, Int, Int, Int, String?)] {
      let r = Rig(text, at: 0), what = "\(from), \(len) → \(to) of \(text.debugDescription)"
      r.editor.folds = []
      r.go(from, len)
      try expect(r.t.move(r.t.place.selection, cell: nil, to: Landing(at: to), copy: false), what)
      if let want { try equal(r.d.string, want, what) } else { try equal(r.t.map.tables.count, 2, "\(what): \(r.d.string.debugDescription)") }
      try r.once(text, what)
    }
  }
  check("dragging: whatever is moved wherever in the text, no letter comes or goes, no table joins another, one step") {
    let mark = " <!-- {\"fold\":true} -->", lines = ["# 甲乙", "### 丙 **丁**", "- 戊己", "- ", "  - 庚", "2. 辛", "- [x] 壬", "> 癸", "> - 子", "> [!note] 题", "```\nlet a\n```", "$$\nx\n$$", "---", "[^1]: 注", "| 丑 | 寅 |\n| --- | --- |\n| 卯 | 辰 |", "巳午未", "", "", "# 申\(mark)"]
    var g = Seeded(9021), moves = 0
    func letters(_ s: String) -> [Character] { s.filter { $0.isLetter }.sorted() }
    func tables(_ r: Rig) -> Int { r.d.parsed.blocks.filter { $0.kind == .table }.count }
    for round in 0..<700 { try autoreleasepool {
      let text = (0..<Int.random(in: 2...6, using: &g)).map { _ in lines.randomElement(using: &g)! }.joined(separator: "\n"), r = Rig(text, at: 0), p = r.d.parsed
      r.editor.folds = []
      // whole lines, or any part
      let i = p.lines.indices.randomElement(using: &g)!, j = min(p.lines.count - 1, i + Int.random(in: 0...3, using: &g)), any = Bool.random(using: &g)
      let from = any ? Int.random(in: 0...text.utf16.count, using: &g) : p.starts[i], to = any ? Int.random(in: from...min(text.utf16.count, from + 15), using: &g) : p.starts[j] + p.lines[j].length
      r.go(from, to - from)
      let s = r.t.place.selection, k = p.lines.indices.randomElement(using: &g)!, copy = Int.random(in: 0..<4, using: &g) == 0
      guard s.length > 0, r.input === r.t else { return }
      let d = r.t.step(r.t.map.display(p.starts[k] + (Bool.random(using: &g) ? min(p.head(k), p.lines[k].length) : Int.random(in: 0...p.lines[k].length, using: &g))), false), at = r.t.map.source(r.t.step(d, true))
      guard r.t.map.pieces.allSatisfy({ at <= $0.source.location || at >= NSMaxRange($0.source) }), at < s.location || at > NSMaxRange(s) else { return }
      let near = r.t.map.display(at), landing = Landing(at: at, behind: r.t.room(near - 1) != nil, ahead: r.t.room(near) != nil), words = copied(s, p)
      let what = "\(round): \(s) → \(at)\(copy ? ", a copy," : "") of \(text.debugDescription)"
      // (a fence, a formula cut in two: what follows is something else)
      func cut(_ b: Block) -> Bool { let a = p.starts[b.lines.lowerBound], z = NSMaxRange(p.lineRange(b.lines.upperBound - 1)); return NSIntersectionRange(s, NSRange(location: a, length: z - a)).length > 0 && !(s.location <= a && NSMaxRange(s) >= z) }
      guard !p.blocks.contains(where: cut), !words.isEmpty else { return }
      let had = tables(r)
      moves += 1
      try expect(r.t.move(s, cell: nil, to: landing, copy: copy), what)
      let said = "\(what)\n    → \(r.d.string.debugDescription)"
      try equal(letters(r.d.string.replacingOccurrences(of: mark, with: "")), letters((copy ? text + words : text).replacingOccurrences(of: mark, with: "")), said)
      if p.into(NSRange(location: at, length: 0)) == .body {
        try equal(tables(r), had + (copy ? ParsedText(words).blocks.filter { $0.kind == .table }.count : 0), said)
        try equal(r.d.parsed.lines.filter { $0.fold != nil }.count, r.d.string.components(separatedBy: "<!--").count - 1, said)
      }
      try r.once(text, what)
      r.undo()
      try equal(r.t.place.selection, s, "\(what): selected again")
    } }
    try expect(moves > 250, "\(moves)")
  }
  check("dragging: into a cell, out of one, from one to another") {
    let table = "| 甲 | 乙\\|b |\n| --- | --- |\n| A **粗** | C<br>D |", text = "头 **重** a|b\n- 项\n\n\(table)\n尾"
    func rig() -> (Rig, Int) { let r = Rig(text, at: 0); return (r, at(r, "| 甲")) }
    func words(_ r: Rig, _ row: Int, _ c: Int) -> String {
      let t = r.d.text.range(of: "| 甲").location == NSNotFound ? r.editor.tables.grids[0].table : r.editor.tables.grids[0].table
      return CellText(r.d.text.substring(with: r.editor.tables.spot(CellPlace(table: t, row: row, column: c))!.words)).words
    }
    var (r, t) = rig()
    // the body's words, as pasting there makes them
    r.go(2, 13)
    try equal(r.picked, "**重** a|b\n- 项")
    try expect(r.drag(to: r.point(CellPlace(table: t, row: 1, column: 1), 1)), "in")
    try expect(r.input === r.cell, "the cell has the keyboard")
    try equal(words(r, 1, 1), "C**重** a|b\n- 项\nD")
    try equal(r.picked, "**重** a\\|b<br>- 项")
    try expect(r.d.string.hasPrefix("头 \n\n| 甲 | 乙\\|b |\n| --- | --- |\n| A **粗** | C"), r.d.string)
    try r.once(text, "in")
    // out: as it reads
    (r, t) = rig()
    var c = CellPlace(table: t, row: 1, column: 1)
    r.go(c, at(r, "C<br>D"), 6)
    try expect(r.drag(to: r.point(r.d.text.length)), "out")
    try expect(r.d.string.hasSuffix("| A **粗** |  |\n尾C\nD"), r.d.string)
    try equal(r.picked, "C\nD")
    try expect(r.input === r.t, "the body has the keyboard")
    try r.once(text, "out")
    r.undo()
    try equal(r.cell.place, Place(selection: NSRange(location: at(r, "C<br>D"), length: 6), cell: c))
    // from one to another, in its row and in another; the same
    for (row, col, k, want) in [(1, 0, 0, "CA **粗**"), (0, 0, 1, "甲C"), (1, 1, 3, "\nDC")] {
      (r, t) = rig()
      c = CellPlace(table: t, row: 1, column: 1)
      r.go(c, at(r, "C<br>"), 1)
      try expect(r.drag(to: r.point(CellPlace(table: t, row: row, column: col), k)), want)
      try equal(words(r, row, col), want)
      if col == 0 { try equal(words(r, 1, 1), "\nD") }
      try equal(r.picked, "C")
      try expect(r.d.string.contains("| 甲\(row == 0 ? "C" : "") | 乙\\|b |\n| --- | --- |\n"), r.d.string)
      try r.once(text, want)
    }
    (r, t) = rig()
    c = CellPlace(table: t, row: 0, column: 1)
    r.go(c, at(r, "\\|b"), 3)
    try expect(r.drag(to: r.point(CellPlace(table: t, row: 1, column: 0), 0), copy: true), "a copy")
    try equal(words(r, 1, 0), "|bA **粗**")
    try equal(words(r, 0, 1), "乙|b")
    // onto itself
    r.undo()
    r.go(c, at(r, "\\|b"), 3)
    let rev = r.d.revision
    try expect(r.drag(to: r.point(c, 2)), "itself")
    try equal(r.d.revision, rev)
    // words with a table in them, dropped in it
    r.go(0, r.d.text.length)
    try expect(r.drag(to: r.point(c, 2)), "itself")
    try equal(r.d.revision, rev)
  }
  check("dragging: a list's number is cut or joined: its digits stay, what moved stays selected") {
    var r = Rig("1. 甲\n2. 乙\n9尾", at: 0)
    r.go(10, 1)
    try expect(r.drag(to: r.point(5)), "into a number")
    try equal(r.d.string, "1. 甲\n92. 乙\n尾")
    try r.once("1. 甲\n2. 乙\n9尾", "into a number")
    let text = "1. 甲\n2Z2. 乙\n\n| 右 |\n| --- |"
    r = Rig(text, at: 0)
    r.go(6, 1)
    try expect(r.drag(to: r.point(CellPlace(table: at(r, "|"), row: 0, column: 0), 0)), "out of one")
    try equal(r.d.string, "1. 甲\n22. 乙\n\n| Z右 |\n| --- |")
    try equal(r.picked, "Z")
    try r.once(text, "out of one")
  }
  check("dragging: into a cell beside an emoji, never into it") {
    let words = "甲👨‍👩‍👧乙😀丙👍🏽é🇨🇳", s = "| \(words) | 乙 |\n| --- | --- |\n尾", c = CellPlace(table: 0, row: 0, column: 0)
    for writing in [true, false] {
      let r = Rig(s, at: 0), g = r.editor.tables.grids[0]
      if writing { r.go(c, 2, 0) } else { r.go(s.utf16.count - 1, 1) }
      var places = Set<Int>()
      for x in 0..<Int(g.rect(0, 0)!.maxX) {
        guard let to = r.t.landing(r.t.convert(NSPoint(x: Double(x), y: g.rect(0, 0)!.midY), from: g)), to.cell == c else { continue }
        places.insert(to.at)
      }
      let letters = words.reduce(into: [2]) { $0.append($0.last! + String($1).utf16.count) }
      try equal(places.sorted(), letters, "a cell \(writing ? "being written" : "at rest")")
      guard !writing else { continue }
      for at in letters {
        try expect(r.t.move(r.t.source, cell: nil, to: Landing(at: at, cell: c), copy: true), "\(at)")
        try r.check("\(at)")
        r.undo()
        try equal(r.d.string, s)
      }
    }
  }
  check("dragging: two tables stay two") {
    let a = "| A |\n| --- |", b = "| B |\n| --- |", n = a.utf16.count
    func two(_ r: Rig, _ was: String, _ want: String, _ what: String) throws {
      try equal(r.d.string, want, what)
      try equal(r.t.map.tables.count, 2, what)
      try r.once(was, what)
    }
    // the line between them goes
    for (from, len, gone) in [(n + 1, 2, "X\n"), (n, 2, "\nX"), (n, 3, "\nX\n"), (n + 1, 1, "X")] {
      let s = "\(a)\nX\n\(b)\n尾", r = Rig(s, at: 0)
      r.go(from, len)
      try expect(r.drag(to: r.point(CellPlace(table: n + 3, row: 0, column: 0), 0)), gone)
      try equal(r.t.map.tables.count, 2, "\(gone.debugDescription): \(r.d.string)")
      try expect(r.d.string.hasPrefix("\(a)\n\n| "), "a blank line: \(r.d.string.debugDescription)")
      try r.once(s, gone)
      r.undo()
      try expect(r.t.move(NSRange(location: from, length: len), cell: nil, to: Landing(at: r.d.text.length), copy: false), "in the text")
      try expect(r.d.string.hasPrefix("\(a)\n\n\(b)\n尾"), "a blank line: \(r.d.string.debugDescription)")
      try r.once(s, gone)
    }
    // one is put beside the other
    let s = "\(a)\n\n\(b)\n尾"
    for (to, want) in [(Landing(at: 0, ahead: true), "\(b)\n\n\(a)\n\n\n尾"), (Landing(at: n, behind: true), "\(a)\n\n\(b)\n\n\n尾"), (Landing(at: n + 1), "\(a)\n\n\(b)\n\n尾")] {
      let r = Rig(s, at: 0)
      r.go(n + 2, b.utf16.count)
      try expect(r.t.move(r.t.source, cell: nil, to: to, copy: false), "\(to)")
      try two(r, s, want, "\(to)")
      try equal(r.picked, b, "\(to)")
    }
  }
  check("dragging: what is written in a cell's code is only letters, dragged or copied") {
    let text = "| `a<br>b` x<br>y `p\\|q` | 右 |\n| --- | --- |\n尾", c = CellPlace(table: 0, row: 0, column: 0)
    for (from, len, words) in [(4, 4, "<br>"), (3, 6, "a<br>b"), (4, 8, "`<br>b` x"), (11, 6, "x\ny"), (19, 4, "p|q")] {
      let r = Rig(text, at: 0)
      r.go(c, from, len)
      try equal(r.cell.picked, words, "copied")
      try expect(r.drag(to: r.point(r.d.text.length), copy: true), words)
      try equal(r.d.string, text + words)
      try r.once(text, words)
    }
    let r = Rig(text, at: 0)
    r.go(c, 4, 4)
    try expect(r.drag(to: r.point(r.d.text.length)), "moved")
    try equal(r.d.string, "| `ab` x<br>y `p\\|q` | 右 |\n| --- | --- |\n尾<br>")
    r.undo()
    r.go(c, 4, 4)
    try expect(r.drag(to: r.point(CellPlace(table: 0, row: 0, column: 1), 1), copy: true), "to another cell")
    // (typed there it is a break too)
    try equal(r.d.string, text.replacingOccurrences(of: "右", with: "右<br>"))
  }
  check("dragging: from elsewhere it is pasted there, files go to whoever keeps them") {
    let r = Rig("甲乙\n\n| 丙 |\n| --- |\n尾", at: 0)
    r.board("粗 字", html: "<p>粗 <b>字</b></p>")
    try expect(r.drop(at: r.point(1)), "words")
    try equal(r.d.string, "甲粗 **字**乙\n\n| 丙 |\n| --- |\n尾")
    try equal(r.t.place.selection, NSRange(location: 8, length: 0), "the caret behind them")
    try r.once("甲乙\n\n| 丙 |\n| --- |\n尾", "words")
    r.undo()
    let c = CellPlace(table: 4, row: 0, column: 0)
    r.board("a|b\nc")
    try expect(r.drop(at: r.point(c, 1)), "in a cell")
    try equal(r.d.string, "甲乙\n\n| 丙a\\|b<br>c |\n| --- |\n尾")
    try equal(r.cell.place.selection, NSRange(location: at(r, "c |", 1), length: 0))
    try r.once("甲乙\n\n| 丙 |\n| --- |\n尾", "in a cell")
    r.undo()
    var got: [Place] = []
    r.editor.attach = { what, _ in if case .files(let u) = what, u.count == 1 { got.append(r.t.caret) } }
    r.board(files: [Rig.png(NSSize(width: 9, height: 9))])
    try expect(r.drop(at: r.point(1)) && r.drop(at: r.point(c, 1)), "files")
    try equal(got, [Place(selection: NSRange(location: 1, length: 0)), Place(selection: NSRange(location: 7, length: 0), cell: c)], "the caret is where they fell")
    // nothing falls where nothing may be written
    let was = r.d.string
    for off in [{ (on: Bool) in r.editor.frozen = on }, { r.editor.readOnly = $0 }] {
      off(true)
      r.board("字")
      let drop = Drop(r.t.board, at: r.t.convert(r.point(1), to: nil))
      try equal(r.t.draggingUpdated(drop), [])
      try expect(!r.t.prepareForDragOperation(drop) && !r.t.performDragOperation(drop), "refused")
      r.t.go(Place(selection: NSRange(location: 0, length: 1)))
      try expect(!r.drag(to: r.point(2)), "nor moved")
      off(false)
    }
    try equal(r.d.string, was)
    try expect(got.count == 2, "\(got)")
  }
  check("dragging: a bar where it falls; words that changed meanwhile are only copied; a click on the selection") {
    let r = Rig("甲乙丙\n\n| 丁 |\n| --- |\n尾", at: 0)
    r.go(0, 1)
    r.board("甲")
    r.t.dragged = Dragged(range: NSRange(location: 0, length: 1), cell: nil, revision: r.d.revision)
    func over(_ p: NSPoint) -> NSDragOperation { r.t.draggingUpdated(Drop(r.t.board, at: r.t.convert(p, to: nil), from: r.t, [.copy, .move])) }
    try equal(over(r.point(2)), .move)
    try expect(abs(r.t.dropMark!.frame.midX - r.point(2).x) < 1, "\(r.t.dropMark!.frame)")
    try equal(over(r.point(CellPlace(table: 5, row: 0, column: 0), 1)), .move)
    try expect(r.editor.tables.grids[0].frame.contains(r.t.dropMark!.frame), "\(r.t.dropMark!.frame)")
    r.t.draggingExited(nil)
    try expect(r.t.dropMark == nil && !r.t.subviews.contains { $0 is DropMark }, "gone")
    r.t.insertText("新", replacementRange: r.none)
    try expect(r.t.performDragOperation(Drop(r.t.board, at: r.t.convert(r.point(3), to: nil), from: r.t, [.copy, .move])), "from before")
    try equal(r.d.string, "新乙丙甲\n\n| 丁 |\n| --- |\n尾")
    // a press on it and no drag: the caret goes there
    r.go(0, 3)
    let p = r.point(1), w = r.t.convert(NSPoint(x: p.x + 2, y: p.y), to: nil)
    func mouse(_ t: NSEvent.EventType) -> NSEvent { NSEvent.mouseEvent(with: t, location: w, modifierFlags: [], timestamp: 0, windowNumber: r.window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)! }
    r.window.postEvent(mouse(.leftMouseUp), atStart: false)
    r.t.mouseDown(with: mouse(.leftMouseDown))
    try equal(r.t.place.selection, NSRange(location: 1, length: 0))
    // what another app gets
    let q = Rig("**乙丙** 丁", at: 0)
    q.go(3, 5)
    try equal(copied(q.t.source, q.d.parsed), "**丙** 丁")
  }
}
