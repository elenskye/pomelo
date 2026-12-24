// Pasting into the view, the clipboard being one of our own: what goes in where, as one step, with the caret behind it.
import AppKit

private func at(_ r: Rig, _ s: String, _ by: Int = 0) -> Int { r.d.text.range(of: s).location + by }
extension Rig {
  /// On the tests' clipboard.
  func board(_ text: String? = nil, html: String? = nil, png: Data? = nil, files: [URL] = []) {
    let b = t.board
    b.clearContents()
    if !files.isEmpty { b.writeObjects(files as [NSURL]) }
    var types: [NSPasteboard.PasteboardType] = []
    if text != nil { types.append(.string) }
    if html != nil { types.append(.html) }
    if png != nil { types.append(.png) }
    if !types.isEmpty { b.addTypes(types, owner: nil) }
    if let text { b.setString(text, forType: .string) }
    if let html { b.setString(html, forType: .html) }
    if let png { b.setData(png, forType: .png) }
  }
  /// The step just made, taken back and made again.
  func once(_ was: String, _ what: String = "") throws {
    let now = d.string
    undo()
    try equal(d.string, was, "\(what): one step back")
    redo()
    try equal(d.string, now, "\(what): and again")
    settle(0.01)
    try check(what)
  }
}

/// Without what is written anew around words that are put in or taken out: lists' numbers, line breaks.
func unnumbered(_ s: String) -> String { s.filter { !$0.isNewline && !$0.isNumber } }
/// A list pasted where an empty item's words would begin.
func goesOn(_ put: String, _ was: String, _ s: NSRange) -> Bool {
  let p = ParsedText(was), a = p.lineIndex(at: s.location), b = p.lineIndex(at: NSMaxRange(s))
  guard case .list(let l) = p.lines[a].kind, case .list = ParsedText(put).lines[0].kind, s.location - p.starts[a] == l.body else { return false }
  return p.string.substring(with: NSRange(location: NSMaxRange(s), length: p.starts[b] + p.lines[b].length - NSMaxRange(s))).allSatisfy(\.isWhitespace)
}
/// `put` pasted over `s` of `was` stands in `now` in one piece, all that wasn't selected around it in its order. (Where a list
/// goes on from an item: that is there, and all of the list's words.)
func stands(_ put: String, in now: String, _ was: String, _ s: NSRange) -> Bool {
  let left = Array(unnumbered((was as NSString).replacingCharacters(in: s, with: ""))), new = Array(unnumbered(put)), all = Array(unnumbered(now))
  if goesOn(put, was, s) {
    func within(_ x: [Character]) -> Bool { var i = x.startIndex; for c in all where i < x.count && x[i] == c { i += 1 }; return i == x.count }
    return within(Array(unnumbered((was as NSString).replacingCharacters(in: s, with: "")))) && within(new.filter { $0.isLetter })
  }
  guard all.count == left.count + new.count else { return false }
  let same = zip(all, left).prefix { $0 == $1 }.count
  return (0...same).contains { all[$0..<$0 + new.count].elementsEqual(new) && all[($0 + new.count)...].elementsEqual(left[$0...]) }
}

func registerPastingTests() {
  let html = "<p>粗 <b>字</b></p><ul><li>一</li><li>二</li></ul>"
  check("pasting: rich text as Markdown, plain when asked, one step, the caret behind it") {
    let r = Rig("甲乙", at: 1)
    r.board("粗 字\n一\n二", html: html)
    r.input.paste(nil)
    try equal(r.d.string, "甲粗 **字**\n\n- 一\n- 二乙")
    try equal(r.t.place.selection, NSRange(location: r.d.text.length - 1, length: 0))
    try r.once("甲乙", "rich")
    r.undo()
    r.input.pasteAsPlainText(nil)
    try equal(r.d.string, "甲粗 字\n一\n二乙")
    try r.once("甲乙", "plain")
    // over a selection
    r.undo()
    r.go(0, 2)
    r.board("丙\r\n丁")
    r.input.paste(nil)
    try equal(r.d.string, "丙\n丁")
  }
  check("pasting: in code, in a formula and in inline code only the words") {
    for (text, spot, want) in [
      ("```js\nab\n```\n尾", "b", "```js\na粗 字\n一\n二b\n```\n尾"), ("$$\nab\n$$", "b", "$$\na粗 字\n一\n二b\n$$"),
      ("x `ab` y", "b", "x `a粗 字 一 二b` y"), ("x **`ab`** y", "b", "x **`a粗 字 一 二b`** y"),
      ("```\nab\n```", "```\nab", "粗 **字**\n\n- 一\n- 二\n```\nab\n```"), ("x `ab` y", " y", "x `ab`粗 **字**\n\n- 一\n- 二 y"),
    ] {
      let r = Rig(text)
      r.go(at(r, spot))
      r.board("粗 字\n一\n二", html: html)
      r.input.paste(nil)
      try equal(r.d.string, want, text)
      try r.once(text, text)
    }
  }
  check("pasting: a web address over words makes them a link; not where it would take marks apart") {
    let url = "https://e.com/a(b)"
    for (text, from, len, want) in [
      ("甲 乙丙 丁", 2, 2, "甲 [乙丙](https://e.com/a%28b%29) 丁"), ("甲 乙丙 丁", 1, 4, "甲 [乙丙](https://e.com/a%28b%29) 丁"),
      ("**乙丙**", 2, 2, "**[乙丙](https://e.com/a%28b%29)**"), ("**乙丙** 丁", 0, 6, "[**乙丙**](https://e.com/a%28b%29) 丁"),
      ("**乙丙** 丁", 3, 5, "**乙\(url)"), ("[乙丙](x.pdf)", 1, 1, "[\(url)丙](x.pdf)"), ("甲\n乙", 0, 3, url), ("甲乙", 1, 0, "甲\(url)乙"),
      ("```\nab\n```", 4, 2, "```\n\(url)\n```"), ("x `ab` y", 3, 2, "x `\(url)` y"),
    ] {
      let r = Rig(text, at: 0)
      r.go(from, len)
      try equal(r.t.place.selection, NSRange(location: from, length: len), text)
      r.board(url)
      r.input.paste(nil)
      try equal(r.d.string, want, text)
      try equal(r.t.place.selection, NSRange(location: want.utf16.count - (text.utf16.count - from - len), length: 0), text)
      try r.once(text, text)
    }
    let r = Rig("甲乙", at: 0)
    r.go(0, 2)
    r.board(url)
    r.input.pasteAsPlainText(nil)
    try equal(r.d.string, url, "only the words, when asked")
  }
  check("pasting: beside a table, in a fold, in a list") {
    let table = "| 甲 |\n| --- |\n| 乙 |"
    let r = Rig("\(table)\n尾", at: 0)
    r.board("丙\n丁")
    r.input.paste(nil)
    try equal(r.d.string, "丙\n丁\n\(table)\n尾")
    try equal(r.t.place.selection.location, 3)
    try r.once("\(table)\n尾", "before a table")
    r.undo()
    r.go(table.utf16.count)
    r.input.paste(nil)
    try equal(r.d.string, "\(table)\n丙\n丁\n尾")
    try r.once("\(table)\n尾", "behind it")
    // over what is folded: it shows, all that was selected goes
    let f = Rig("# 一\n甲\n乙\n# 二\n丙", at: 0)
    f.editor.folds = [0]
    f.go(2, 7)
    f.board("新")
    f.input.paste(nil)
    try equal(f.d.string, "# 新二\n丙")
    try f.once("# 一\n甲\n乙\n# 二\n丙", "over a fold")
    let l = Rig("1. 甲\n2. 乙", at: 4)
    l.board("\n1. 丙\n2. 丁")
    l.input.paste(nil)
    try equal(l.d.string, "1. 甲\n2. 丙\n3. 丁\n4. 乙")
    try l.once("1. 甲\n2. 乙", "in a list")
  }
  check("pasting: a block among words gets lines of its own") {
    for (text, at, html, words, want) in [
      ("甲乙", 1, "<h2>题</h2><p>字</p>", "题\n字", "甲\n## 题\n\n字乙"),
      ("甲乙", 1, "<h2>题</h2>", "题", "甲\n## 题\n乙"),
      ("甲乙", 1, "<ul><li>一</li><li>二</li></ul>", "一\n二", "甲\n- 一\n- 二乙"),
      ("甲乙", 2, "<table><tr><th>A</th></tr><tr><td>B</td></tr></table>", "A\nB", "甲乙\n| A |\n| --- |\n| B |"),
      ("- ", 2, "<ul><li>一</li></ul>", "一", "- 一"),
      ("- 甲", 2, "<ul><li>一</li></ul>", "一", "- 一\n- 甲"),
      ("甲乙", 1, "<p>一</p><h2>题</h2>", "一\n题", "甲一\n\n## 题\n乙"),
      ("甲\n\n乙", 2, "<h2>题</h2>", "题", "甲\n## 题\n乙"),
      ("甲乙", 1, nil, "```\nlet a\n```", "甲\n```\nlet a\n```\n乙"),
      ("甲乙", 1, nil, "# 一", "甲# 一乙"),
    ] as [(String, Int, String?, String, String)] {
      let r = Rig(text, at: at)
      r.board(words, html: html)
      r.input.paste(nil)
      try equal(r.d.string, want, "\(html ?? words)")
      try r.once(text, html ?? words)
    }
    let r = Rig("甲乙", at: 1)
    r.board("```\na\n```")
    r.input.pasteAsPlainText(nil)
    try equal(r.d.string, "甲```\na\n```乙", "plain: as it is")
  }
  check("pasting: in a cell") {
    let table = "| 甲 | 乙 |\n| --- | --- |\n| A `x` | B |"
    func rig(_ s: String, _ by: Int = 0, _ len: Int = 0, _ c: Int = 0) -> Rig {
      let r = Rig(table, at: 0)
      r.t.go(Place(selection: NSRange(location: at(r, s, by), length: len), cell: CellPlace(table: 0, row: 1, column: c)))
      return r
    }
    var r = rig("A", 1)
    r.board("粗 字\n一\n二", html: html)
    r.input.paste(nil)
    try equal(r.d.string, table.replacingOccurrences(of: "A ", with: "A粗 **字**<br>- 一<br>- 二 "))
    try equal(r.cell.place.selection, NSRange(location: at(r, "二 `", 1), length: 0))
    try r.once(table, "rich")
    try expect(r.input === r.cell, "still in the cell")
    r = rig("B", 1, 0, 1)
    r.board("a|b\nc\\|d")
    r.input.pasteAsPlainText(nil)
    try equal(CellText(r.d.text.substring(with: r.editor.tables.spot(CellPlace(table: 0, row: 1, column: 1))!.words)).words, "Ba|b\nc\\|d")
    try r.once(table, "pipes")
    r = rig("B", 0, 1, 1)
    r.board("https://e.com/a|b")
    r.input.paste(nil)
    try equal(r.d.string, table.replacingOccurrences(of: "B", with: "[B](https://e.com/a%7Cb)"))
    try r.once(table, "an address")
    r = rig("x")
    r.board("粗 字\n一\n二", html: html)
    r.input.paste(nil)
    try equal(r.d.string, table.replacingOccurrences(of: "x", with: "粗 字 一 二x"))
    try r.once(table, "in its code")
    // several cells: the first is written over
    r = rig("A")
    r.editor.tables.pick(from: CellPlace(table: 0, row: 1, column: 0), to: CellPlace(table: 0, row: 1, column: 1))
    r.board("新")
    r.input.paste(nil)
    try equal(r.d.string, table.replacingOccurrences(of: "A `x`", with: "新"))
    try r.once(table, "over several")
    // a copy: marks whole, the cell's escapes undone
    let q = Rig("| **甲乙**\\|丙<br>丁 |\n| --- |", at: 0)
    q.t.go(Place(selection: NSRange(location: 5, length: 13), cell: CellPlace(table: 0, row: 0, column: 0)))
    q.input.copy(nil)
    try equal(q.t.board.string(forType: .string), "**乙**|丙\n丁")
  }
  check("pasting: files and pictures go to whoever keeps them; with words the words count") {
    let png = try Data(contentsOf: Rig.png(NSSize(width: 8, height: 8))), file = Rig.png(NSSize(width: 9, height: 9))
    let r = Rig("甲\n\n| 乙 |\n| --- |", at: 1)
    var got: [String] = []
    r.editor.attach = { what, _ in
      switch what {
      case .files(let u): got.append(u.map(\.lastPathComponent).joined(separator: " "))
      case .image(let d): got.append("\(d == png)")
      }
    }
    r.board(png: png); r.input.paste(nil)
    r.board(files: [file]); r.input.paste(nil)
    r.t.go(Place(selection: NSRange(location: at(r, "乙"), length: 0), cell: CellPlace(table: 3, row: 0, column: 0)))
    try expect(r.input === r.cell, "in the cell")
    r.input.paste(nil)
    try equal(got, ["true", "9x9.png", "9x9.png"])
    try equal(r.d.revision, 0, "nothing is written")
    r.board("字", png: png); r.input.paste(nil)
    try expect(got.count == 3 && r.d.string.contains("| 字乙 |"), r.d.string)
    r.editor.frozen = true
    r.board(png: png); r.input.paste(nil); r.t.paste(nil)
    try equal(got.count, 3, "not while it can't be written")
  }
  check("pasting: at a line's marks: they stay with their words, a block goes above") {
    let list = "<ul><li>一</li><li>二</li></ul>", grid = "<table><tr><th>A</th></tr><tr><td>B</td></tr></table>", table = "| A |\n| --- |\n| B |", mark = " <!-- {\"fold\":true} -->"
    for (text, at, len, words, html, want) in [
      ("- [x] 甲", 6, 0, "乙", "<ul><li>乙</li></ul>", "- 乙\n- [x] 甲"), ("- [x] 甲", 6, 0, "- 乙", nil, "- [x] - 乙甲"), ("- [x] 甲", 6, 0, "- 乙\n- 丙", nil, "- 乙\n- 丙\n- [x] 甲"),
      ("# 甲", 2, 0, "A\nB", grid, "\(table)\n# 甲"), ("- 甲", 2, 0, "A\nB", grid, "\(table)\n- 甲"), ("> 甲", 2, 0, "A\nB", grid, "\(table)\n> 甲"), ("3. 甲", 3, 0, "A\nB", grid, "\(table)\n3. 甲"),
      ("  - 甲", 4, 0, "A\nB", grid, "\(table)\n  - 甲"), ("> - [ ] 甲", 8, 0, "A\nB", grid, "\(table)\n> - [ ] 甲"), ("> [!note] 题\n> 里", 10, 0, "A\nB", grid, "\(table)\n> [!note] 题\n> 里"), ("[^1]: 注", 6, 0, "A\nB", grid, "\(table)\n[^1]: 注"),
      ("# 甲乙", 3, 0, "A\nB", grid, "# 甲\n\(table)\n乙"), ("# 甲乙", 2, 1, "A\nB", grid, "\(table)\n# 乙"), ("# 甲\n- 乙丙", 2, 5, "A\nB", grid, "\(table)\n# 丙"), ("# 甲", 2, 1, "A\nB", grid, "# \n\(table)"), ("- ", 2, 0, "A\nB", grid, "- \n\(table)"),
      ("# 甲", 0, 0, "x\ny", nil, "x\ny\n# 甲"), ("- 甲", 0, 0, "一\n二", list, "- 一\n- 二\n- 甲"), ("---", 0, 0, "x\ny", nil, "x\ny\n---"), ("---", 3, 0, "x\ny", nil, "---\nx\ny"), ("甲乙\n# 丙", 1, 2, "x\ny", nil, "甲x\ny\n# 丙"), ("```\nx\n```", 9, 0, "y", nil, "```\nx\n```\ny"), ("```\nx\n```", 0, 0, "y", nil, "y\n```\nx\n```"), ("---", 3, 0, "y", nil, "---y"),
      ("# 甲\(mark)\n里", 3, 0, "A\nB", grid, "# 甲\(mark)\n\(table)\n里"), ("# 甲\(mark)\n里", 3, 0, "x\ny", nil, "# 甲x\(mark)\ny\n里"),
      // an empty item: the list goes on from it
      ("- ", 2, 0, "一\n二", list, "- 一\n- 二"), ("- 甲", 2, 1, "一\n二", list, "- 一\n- 二"), ("- 甲\n  - ", 8, 0, "一\n二", list, "- 甲\n  - 一\n  - 二"), ("> - ", 4, 0, "一\n二", list, "> - 一\n> - 二"),
      ("- [x] ", 6, 0, "一\n二", list, "- [x] 一\n- 二"), ("- ", 2, 0, "- [x] 一", nil, "- [x] 一"),
      // two tables stay two
      ("\(table)\n", table.utf16.count + 1, 0, "A\nB", grid, "\(table)\n\n\(table)"), ("\(table)\n尾", table.utf16.count, 0, "A\nB", grid, "\(table)\n\n\(table)\n尾"),
    ] as [(String, Int, Int, String, String?, String)] {
      let r = Rig(text, at: 0), what = "\(words.debugDescription) over \(at), \(len) of \(text.debugDescription)"
      r.go(at, len)
      try equal(r.t.place.selection, NSRange(location: at, length: len), what)
      r.board(words, html: html)
      r.input.paste(nil)
      try equal(r.d.string, want, what)
      try r.once(text, what)
      if len == 0 {
        r.undo()
        r.window.makeFirstResponder(r.t)
        if r.t.landing(r.point(at))! == Landing(at: at) {
          try expect(r.drop(at: r.point(at)), what)
          try equal(r.d.string, want, "dropped, \(what)")
          try r.once(text, "dropped, \(what)")
        }
      }
    }
    // a folded heading stays folded
    let text = "头\n# 一\n里\n# 二", r = Rig(text, at: 0)
    r.editor.folds = [2]
    r.go(4)
    r.board("A\nB", html: grid)
    r.input.paste(nil)
    try equal(r.d.string, "头\n\(table)\n# 一\n里\n# 二")
    try equal(r.editor.folds, [2 + table.utf16.count + 1])
    r.type("字")
    try equal(r.d.string, "头\n\(table)\n字\n# 一\n里\n# 二")
    try r.check("before a folded heading")
  }
  check("pasting: whatever goes in wherever, all that wasn't selected is there, in its order, its marks still marks") {
    let lines = ["# 甲乙", "### 甲 **乙**", "- 甲乙", "- 甲", "* 甲", "  - 甲乙", "    - 甲", "- ", "  - ", "1. 甲", "2. 乙", "3. ", "- [ ] 甲乙", "- [x] 甲", "- [x] ", "> 甲乙", "> - 甲", "> - ", "> # 甲", "> > 甲", "> [!note] 题", "> 里", "```\nlet a\n```", "$$\nx\n$$", "---", "[^1]: 注", "![](a.png)", "| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁 |", "甲乙", "甲 `乙` [丙](https://e.com)", "", "", "# 甲 <!-- {\"fold\":true} -->"]
    var g = Seeded(5150)
    func marked(_ p: ParsedText, _ i: Int) -> String { "\(p.lines[i].kind)".prefix { $0.isLetter } + (p.lines[i].quote == nil ? "" : " quoted") }
    for round in 0..<900 { try autoreleasepool {
      let text = (0..<Int.random(in: 1...6, using: &g)).map { _ in lines.randomElement(using: &g)! }.joined(separator: "\n"), r = Rig(text, at: 0), was = r.d.parsed
      if Bool.random(using: &g) { r.editor.foldAll(true) }
      let i = was.lines.indices.randomElement(using: &g)!, at = was.starts[i] + (Bool.random(using: &g) ? min(was.head(i), was.lines[i].length) : Int.random(in: 0...was.lines[i].length, using: &g))
      r.go(at, Int.random(in: 0..<3, using: &g) == 0 ? Int.random(in: 0...min(12, text.utf16.count - at), using: &g) : 0)
      guard r.input === r.t, was.into(r.t.place.selection) == .body else { return }
      let (words, html) = clipboards.randomElement(using: &g)!
      // (a fence that isn't closed takes all that follows)
      guard !words.hasPrefix("http"), words != "```\nx" else { return }
      r.board(words, html: html)
      let s = r.t.place.selection, put = pasteText(pasted(from: r.t.board, plain: false)!, into: .body), what = "\(round): \(put.debugDescription) over \(s) of \(text.debugDescription)"
      r.input.paste(nil)
      let now = r.d.parsed, a = was.lineIndex(at: s.location), b = was.lineIndex(at: NSMaxRange(s))
      // (Bear's mark, selected with the end of its line, stays)
      if let t = was.tail(a), s.location > was.starts[a], NSMaxRange(s) > t.location { return try expect(now.lines.contains { $0.fold != nil }, what) }
      let said = "\(what)\n    → \(r.d.string.debugDescription)"
      let before = was.string.substring(with: NSRange(location: was.starts[a], length: min(s.location - was.starts[a], was.head(a)))), rest = was.string.substring(with: NSRange(location: NSMaxRange(s), length: was.starts[b] + was.lines[b].length - NSMaxRange(s)))
      // (a line cut in two: Bear's mark is at the end of the first; one whose beginning and words went: it has gone too)
      func bare(_ x: String) -> String { x.replacingOccurrences(of: " <!-- {\"fold\":true} -->", with: "") }
      let gone = a != b && was.tail(b)?.location == NSMaxRange(s), cut = gone || was.tail(a) != nil && put.contains("\n"), over = cut ? NSRange(location: bare((text as NSString).substring(to: s.location)).utf16.count, length: s.length) : s
      try expect(cut ? stands(put, in: bare(r.d.string), bare(text), over) : stands(put, in: r.d.string, text, s), said)
      try equal(now.lines.filter { $0.fold != nil }.count, was.lines.filter { $0.fold != nil }.count - (gone ? 1 : 0), said)
      // (half a fence selected: what follows is something else)
      guard s.length == 0 || !was.lines[a...b].contains(where: \.bare) else { return }
      // the lines it didn't touch
      var left = (0..<now.lines.count).map { unnumbered(now.string.substring(with: now.lineRange($0))) + marked(now, $0) }[...]
      for j in was.lines.indices where j < a || j > b {
        let want = unnumbered(was.string.substring(with: was.lineRange(j))) + marked(was, j)
        guard let k = left.firstIndex(of: want) else { throw Failure(what: "line \(j) is another: \(said)") }
        left = left[(k + 1)...]
      }
      guard put.contains("\n") || words != put else { return }
      func some(_ i: Int, _ fits: (String) -> Bool) -> Bool { now.lines.indices.contains { marked(now, $0) == marked(was, i) && fits(now.string.substring(with: now.lineRange($0))) } }
      func masked(_ s: String) -> String { s.replacingOccurrences(of: "[0-9]+", with: "0", options: .regularExpression) }
      let blocks = ParsedText(put).lines.contains { $0.quote != nil || !["blank", "paragraph", "image", "embed"].contains("\($0.kind)".prefix { $0.isLetter }) }
      if blocks || put.contains("\n") {
        if s.location - was.starts[a] >= was.head(a), was.head(a) > 0, s.length == 0, !goesOn(put, text, s) { try expect(some(a) { masked($0).hasPrefix(masked(before)) }, "the marks before it: \(said)") }
        if NSMaxRange(s) - was.starts[b] < was.head(b), NSMaxRange(s) == was.starts[b] || s.length == 0 && blocks { try expect(some(b) { masked($0).hasSuffix(masked(rest)) }, "the marks behind it: \(said)") }
      }
      let tables = { (p: ParsedText) in p.blocks.filter { $0.kind == .table }.count }
      if tables(ParsedText(put)) > 0, s.length == 0 { try equal(tables(now), tables(was) + 1, "tables: \(said)") }
      if round % 5 == 0 { try r.once(text, what) }
    } }
  }
  check("pasting: everything selected is replaced, wherever the caret was, folded or not") {
    for text in ["# 一\n甲", "头\n# 一\n甲\n## 二\n乙", "# 一\n| 甲 |\n| --- |"] {
      for folded in [true, false] { for from in [0, 3, 99] { for way in 0..<3 {
        let r = Rig(text, at: 0)
        if folded { r.editor.foldAll(true) }
        r.go(min(from, r.d.text.range(of: "\n").location))
        r.t.selectAll(nil)
        let what = "\(text.debugDescription) \(folded) \(from) \(way)"
        try equal(r.t.place.selection, NSRange(location: 0, length: text.utf16.count), what)
        switch way {
        case 0: r.board("X"); r.t.paste(nil)
        case 1: r.type("X")
        default: r.key(#selector(NSResponder.deleteBackward(_:)))
        }
        try equal(r.d.string, way == 2 ? "" : "X", what)
        try r.once(text, what)
      } } }
    }
  }
  check("pasting: plain in a cell only its breaks and pipes are written another way; behind a formula it is text") {
    let r = Rig("| Z |\n| --- |", at: 0)
    r.go(CellPlace(table: 0, row: 0, column: 0), 2, 0)
    r.board("# 甲\n---\n- a|b\n\n**乙**")
    r.input.pasteAsPlainText(nil)
    try equal(r.d.string, "| # 甲<br>---<br>- a\\|b<br><br>**乙**Z |\n| --- |")
    try r.once("| Z |\n| --- |", "plain")
    for (text, spot, want) in [("$$a$$", 5, "$$a$$**字**"), ("$$a$$", 0, "**字**$$a$$"), ("$$a$$", 3, "$$a字$$"), ("$$\na\n$$", 7, "$$\na\n$$\n**字**"), ("```\na", 5, "```\na字"), ("```\na\n```", 9, "```\na\n```\n**字**")] {
      let r = Rig(text, at: 0)
      r.go(spot)
      r.board("字", html: "<p><b>字</b></p>")
      r.input.paste(nil)
      try equal(r.d.string, want)
    }
  }
  check("pasting: rich text without HTML, at a caret and in code") {
    let bold = NSAttributedString(string: "A", attributes: [.font: NSFont.boldSystemFont(ofSize: 14)])
    for (s, at, want) in [("甲乙", 1, "甲**A**乙"), ("- 甲", 2, "- **A**甲"), ("```\n甲乙\n```", 5, "```\n甲A乙\n```")] {
      let r = Rig(s, at: at)
      r.board("A")
      r.t.board.setData(bold.rtf(from: NSRange(location: 0, length: 1))!, forType: .rtf)
      r.input.paste(nil)
      try equal(r.d.string, want)
      try r.once(s, want)
    }
  }
  check("pasting: as code: the letters as they are, on lines of its own, the caret under it") {
    let code = "```\nif a < b {\n  **c**\n}\n```"
    for (was, want) in [
      ("¦", "\(code)\n¦"), ("甲¦", "甲\n\(code)\n¦"), ("甲¦\n乙", "甲\n\(code)\n¦\n乙"), ("甲¦\n\n乙", "甲\n\(code)\n¦\n乙"), ("甲¦乙", "甲\n\(code)\n¦乙"), ("¦甲", "\(code)\n¦甲"), ("甲\n¦\n乙", "甲\n\(code)\n¦\n乙"),
      ("甲‹乙›丙", "甲\n\(code)\n¦丙"), ("‹甲\n乙›\n丙", "\(code)\n¦\n丙"), ("‹甲\n乙›", "\(code)\n¦"),
      ("- ¦甲", "\(code)\n¦\n- 甲"), ("- 甲¦\n- 乙", "- 甲\n\(code)\n¦\n- 乙"), ("# 甲¦", "# 甲\n\(code)\n¦"), ("¦# 甲", "\(code)\n¦\n# 甲"), ("> 甲¦\n> 乙", "> 甲\n\(code)\n¦\n> 乙"),
      ("| 甲 |\n| --- |¦\n乙", "| 甲 |\n| --- |\n\(code)\n¦\n乙"), ("¦| 甲 |\n| --- |", "\(code)\n¦\n| 甲 |\n| --- |"), ("```\n甲\n```¦", "```\n甲\n```\n\(code)\n¦"),
    ] {
      for ending in ["", "\n"] {
        let n = was as NSString, a = n.range(of: "‹").location, b = n.range(of: "›").location, text = was.filter { !"¦‹›".contains($0) }, r = Rig(text, at: 0), what = was.debugDescription
        if a == NSNotFound { r.go(n.range(of: "¦").location) } else { r.go(a, b - a - 1) }
        r.board("if a < b {\r\n  **c**\r\n}" + ending, html: "<p><b>别的</b></p>")
        r.t.pasteAsCode()
        try equal(r.d.string, want.replacingOccurrences(of: "¦", with: ""), what)
        try equal(r.t.place.selection, NSRange(location: (want as NSString).range(of: "¦").location, length: 0), what)
        try r.once(text, what)
        r.type("字")
        try expect(r.d.parsed.blocks.contains { $0.kind == .fence(lang: "") && $0.lines.count == 5 }, "\(what), written on: \(r.d.string.debugDescription)")
      }
    }
    // fences in it: a longer one round it; empty lines and tabs stay
    let r = Rig("甲", at: 1)
    r.board("\n```js\n\tx\n````\n\n")
    r.t.pasteAsCode()
    try equal(r.d.string, "甲\n`````\n\n```js\n\tx\n````\n\n`````\n")
    try r.once("甲", "fences in it")
    // not where it can't be: in code, a formula, a selection that ends in one; read only; with nothing to paste
    for (text, from, to) in [("```\n甲\n```", 5, 5), ("$$\n甲\n$$", 4, 4), ("`甲乙`", 2, 2), ("甲\n```\n乙丙\n```", 0, 7)] {
      let r = Rig(text, at: 0)
      r.go(from, to - from)
      r.board("x")
      r.t.pasteAsCode()
      try equal(r.d.string, text)
      try expect(!r.t.canPasteAsCode, text)
    }
    let q = Rig("甲", at: 1)
    q.board("x")
    q.editor.readOnly = true
    q.t.pasteAsCode()
    try equal(q.d.string, "甲", "read only")
    q.editor.readOnly = false
    q.compose("wen")
    q.t.pasteAsCode()
    try equal(q.d.string, "甲wen\n```\nx\n```\n", "composed first")
    try q.check("composed first")
  }
  check("pasting: ⇧⌥⌘V and the menu") {
    let r = Rig("甲", at: 1)
    var given = 0
    r.editor.shortcut = { _ in given += 1 }
    r.board("字", html: "<p><b>字</b></p>")
    let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [.command, .option, .shift], timestamp: 0, windowNumber: r.window.windowNumber, context: nil, characters: "V", charactersIgnoringModifiers: "V", isARepeat: false, keyCode: 9)!
    r.input.keyDown(with: e)
    try equal(r.d.string, "甲字")
    try equal(given, 0)
    let item = NSMenuItem(title: "", action: #selector(NSText.paste(_:)), keyEquivalent: ""), plain = NSMenuItem(title: "", action: #selector(NSTextView.pasteAsPlainText(_:)), keyEquivalent: "")
    try expect(r.t.validateUserInterfaceItem(item) && r.t.validateUserInterfaceItem(plain), "on")
    r.board(png: Data([1]))
    try expect(r.t.validateUserInterfaceItem(item), "a picture can be pasted too")
    r.t.board.clearContents()
    try expect(!r.t.validateUserInterfaceItem(item), "nothing to paste")
  }
}
