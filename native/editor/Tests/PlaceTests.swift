// View/Places.swift, View/Attach.swift and their side of the bridge: an article left and opened again, what is put into it
// and comes back later, what Rust is told.
import AppKit

private let long = "# 题\n" + (1...80).map { "## 第 \($0) 节\n" + String(repeating: "这一段够长，要折成好几行才放得下。", count: 9) + "\n- 一\n  - 二\n" }.joined()
private let table = "前\n\n| 甲 | 乙 |\n| --- | --- |\n| 一 | 二\\|三 |\n| 四 | 五 |\n\n后"
/// A view as wide as any, laid out.
private func scrolled(_ r: Rig, to y: CGFloat) {
  r.t.layout.ensureLayout(for: r.t.textContainer!)
  r.t.scroll(NSPoint(x: 0, y: y))
}
/// The same place, but for rounding.
private func near(_ a: Spot, _ b: Spot, _ what: String = "", _ file: StaticString = #fileID, _ line: UInt = #line) throws {
  try expect(abs(a.part - b.part) < 0.05 && abs(a.x - b.x) < 1, "\(what): \(a) / \(b)", file, line)
  var a = a
  (a.part, a.x) = (b.part, b.x)
  try equal(a, b, what, file, line)
}
private func wait(_ s: TimeInterval) { RunLoop.main.run(until: Date().addingTimeInterval(s)) }
/// (however busy the machine is)
private func wait(_ most: TimeInterval, _ done: () -> Bool) { let end = Date().addingTimeInterval(most); while !done(), Date() < end { wait(0.02) } }

/// What the bridge called (a C function can't take anything along).
var said: [String] = []
final class Bridge {
  let parent = NSView(frame: NSRect(x: 0, y: 0, width: 900, height: 700))
  let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 700), styleMask: [.titled], backing: .buffered, defer: true)
  let web = Page(frame: NSRect(x: 0, y: 0, width: 900, height: 700))
  let p: UnsafeMutableRawPointer
  let h: EditorHost
  final class Page: NSView { override var acceptsFirstResponder: Bool { true } }
  init() {
    said = []
    parent.addSubview(web)
    window.contentView = parent
    window.makeFirstResponder(web)
    p = editorAttach(Unmanaged.passUnretained(web).toOpaque(), { said.append("due \($0)") }, { said.append("moved \($0)") },
      { said.append("opened \($0) " + String(decoding: UnsafeBufferPointer(start: $1, count: $2), as: UTF8.self)) },
      { said.append("attach \($0) \($1) \($2) " + String(decoding: UnsafeBufferPointer(start: $3, count: $4), as: UTF8.self)) }, { said.append("active") })!
    h = Unmanaged<EditorHost>.fromOpaque(p).takeRetainedValue()
    h.editor.renders = Renders(nil)
  }
  func load(_ open: UInt64, _ text: String, caret: Int = -1, spot: Spot? = nil, same: Bool = true, files: [String: String] = [:]) -> Bool {
    if h.open != 0 { editorGiveUp(p, h.open); _ = h.editor.freeze() }
    let t = Array(text.utf8), s = spot.map { Array(try! JSONEncoder().encode($0)) } ?? [], f = Array(try! JSONEncoder().encode(files))
    return editorLoad(p, open, h.open, t.isEmpty ? [0] : t, t.count, false, caret, s, s.count, same, f, f.count, 0)
  }
  var spot: Spot {
    var rev: UInt64 = 0
    let s = editorSpot(p, h.open, &rev)!
    defer { editorFree(s) }
    return try! JSONDecoder().decode(Spot.self, from: Data(String(cString: s).utf8))
  }
  func attached(_ ask: UInt64, _ files: [AttachedFile]) {
    let d = Array(try! JSONEncoder().encode(files))
    editorAttached(p, ask, d, d.count)
  }
}

func registerPlaceTests() {
  check("letters: half of one never gets into the text") {
    func half(_ c: unichar) -> String { String(utf16CodeUnits: [c], count: 1) }
    let high = half(0xD83D), low = half(0xDE00), joined = "\u{200D}"
    for (kind, s) in [("body", "甲😀乙"), ("cell", "| 甲😀乙 |\n| --- |")] {
      func rig(_ at: Int) -> Rig {
        let r = Rig(s, at: 0)
        if kind == "cell" { r.t.go(Place(selection: NSRange(location: at + 2, length: 0), cell: CellPlace(table: 0, row: 0, column: 0))) } else { r.go(at) }
        return r
      }
      func says(_ r: Rig, _ want: String, _ what: String) throws {
        try expect(!r.d.text.halved && !(r.input.string as NSString).halved, "\(kind), \(what)")
        try equal(r.d.string, s.replacingOccurrences(of: "甲😀乙", with: want), "\(kind), \(what)")
        try r.check("\(kind), \(what)")
        r.undo()
        try equal(r.d.string, s, "\(kind), \(what)")
      }
      var r = rig(1)
      r.input.insertText(high, replacementRange: r.none); r.input.insertText(low, replacementRange: r.none)
      try says(r, "甲😀😀乙", "one half after the other")
      r = rig(1)
      r.input.insertText(low, replacementRange: r.none)
      try says(r, "甲\u{FFFD}😀乙", "the second alone")
      r = rig(1)
      r.input.insertText(high, replacementRange: r.none); r.input.insertText("新", replacementRange: r.none)
      try says(r, "甲\u{FFFD}新😀乙", "the first alone")
      r = rig(1)
      r.input.insertText("丙\(high)\(joined)\(low)丁", replacementRange: r.none)
      try says(r, "甲丙\u{FFFD}\(joined)\u{FFFD}丁😀乙", "among others")
      r = rig(0)
      r.input.insertText("新", replacementRange: NSRange(location: 2, length: 1))
      try says(r, "甲新乙", "over a half")
      r = rig(0)
      r.input.insertText("新", replacementRange: NSRange(location: 2, length: 0))
      try says(r, "甲新😀乙", "between them")
      r = rig(1)
      r.input.setMarkedText("\(high)", selectedRange: NSRange(location: 1, length: 0), replacementRange: r.none)
      r.input.unmarkText()
      try says(r, "甲\u{FFFD}😀乙", "composed")
      r = rig(0)
      r.editor.find(replace: true)
      r.editor.findChanged("乙")
      r.editor.findReplace("\(high)")
      try says(r, "甲😀\u{FFFD}", "replaced")
      r = rig(1)
      r.board("丙\(high)丁")
      r.input.paste(nil)
      try says(r, "甲丙\u{FFFD}丁😀乙", "pasted")
    }
    // TextKit 1 alone never ends laying out `乙~甲` and half an emoji, 60 points wide; here is where that was first met: words
    // put in between the halves
    let r = Rig("$$~~甲👨‍👩‍👧乙\n\n\n~~甲\n# #~~甲*```1. |$$`甲`# `👨甲乙- \u{200D}# 👨‍👩‍👧", at: 40)
    let at = r.d.text.range(of: "👨甲").location
    for w in [joined, "| --- | --- |乙~~甲"] { r.d.edit(TextEdit(range: NSRange(location: at + 1, length: 0), text: w, selection: NSRange(location: at + 1, length: 0)), .other, before: r.t.place) }
    try expect(!r.d.text.halved, "in between")
    r.t.layout.ensureLayout(for: r.t.textContainer!)
  }
  check("letters: the first half with words before it, or said to go over others") {
    // (a string put together in Swift has no halves)
    func half(_ a: String, _ c: unichar..., then b: String = "") -> String { let u = Array(a.utf16) + c + Array(b.utf16); return String(utf16CodeUnits: u, count: u.count) }
    let high = half("", 0xD83D), low = half("", 0xDE00)
    try expect((half("x", 0xD83D) as NSString).halved, "it was mended already")
    for (kind, s) in [("body", "abc"), ("cell", "| abc | 丙 |\n| --- | --- |")] {
      func says(_ what: String, at: Int, len: Int = 0, _ want: String, _ run: (Rig, NSTextInputClient) -> Void) throws {
        let r = Rig(s, at: 0)
        if kind == "cell" { r.t.go(Place(selection: NSRange(location: at + 2, length: len), cell: CellPlace(table: 0, row: 0, column: 0))) } else { r.go(at, len) }
        run(r, r.input)
        try equal(r.d.string, s.replacingOccurrences(of: "abc", with: want), "\(kind), \(what)")
        try r.check("\(kind), \(what)")
        while r.d.history.canUndo { r.undo() }
        try equal(r.d.string, s, "\(kind), \(what), undone")
      }
      let first = NSRange(location: 0, length: 1), none = NSRange(location: NSNotFound, length: 0)
      try says("a word and the half", at: 1, "ax😀bc") { $1.insertText(half("x", 0xD83D), replacementRange: none); $1.insertText(low, replacementRange: none) }
      try says("and more behind", at: 1, "ax😀ybc") { $1.insertText(half("x", 0xD83D), replacementRange: none); $1.insertText(half("", 0xDE00, then: "y"), replacementRange: none) }
      try says("halves in a row", at: 1, "a😀😀😀bc") { for x in [high, half("", 0xDE00, 0xD83D), half("", 0xDE00, 0xD83D), low] { $1.insertText(x, replacementRange: none) } }
      try says("over the selection", at: 0, len: 2, "x😀c") { $1.insertText(half("x", 0xD83D), replacementRange: none); $1.insertText(low, replacementRange: none) }
      try says("a bracket over it", at: 0, len: 2, "(😀c") { $1.insertText(half("(", 0xD83D), replacementRange: none); $1.insertText(low, replacementRange: none) }
      try says("over a range", at: 3, "😀bc") { $1.insertText(high, replacementRange: first); $1.insertText(low, replacementRange: none) }
      try says("said twice", at: 3, "😀bc") { $1.insertText(high, replacementRange: first); $1.insertText(low, replacementRange: first) }
      try says("a word and the half over a range", at: 3, "x😀bc") { $1.insertText(half("x", 0xD83D), replacementRange: first); $1.insertText(low, replacementRange: none) }
      try says("the other over another range", at: 3, "a\u{FFFD}c") { $1.insertText(high, replacementRange: first); $1.insertText(low, replacementRange: NSRange(location: 1, length: 1)) }
      try says("the other over the caret's", at: 1, "a😀bc") { $1.insertText(high, replacementRange: none); $1.insertText(low, replacementRange: NSRange(location: 1, length: 0)) }
      try says("left alone over a range", at: 3, "\u{FFFD}bc") { r, v in v.insertText(high, replacementRange: first); r.key(#selector(NSResponder.moveLeft(_:))) }
      try says("a word and the half, an arrow key", at: 1, "ax\u{FFFD}bc") { r, v in v.insertText(half("x", 0xD83D), replacementRange: none); r.key(#selector(NSResponder.moveRight(_:))) }
      try says("over what is composed", at: 1, "a拼😀bc") { $1.setMarkedText("pin", selectedRange: NSRange(location: 3, length: 0), replacementRange: none); $1.insertText(half("拼", 0xD83D), replacementRange: none); $1.insertText(low, replacementRange: none) }
    }
  }
  check("place: a line that begins with hidden marks, whichever line they were laid out with") {
    let s = String(repeating: "一行字\n", count: 30) + "\n```js\nlet a = 1\n```\n" + String(repeating: "一行字\n", count: 40), r = Rig(s, at: 0), at = (s as NSString).range(of: "js").location
    // (the marks shown and hidden again: laid out by themselves)
    r.go(at); r.t.showMarks(); _ = r.rows
    r.go(0); r.t.showMarks(); _ = r.rows
    let l = r.t.layout, line = l.lineFragmentRect(forGlyphAt: l.glyphIndexForCharacter(at: at + 2), effectiveRange: nil)
    for y in [line.minY - 20, line.minY + 6, line.maxY + 6] {
      scrolled(r, to: r.t.textContainerOrigin.y + y)
      let was = r.editor.spot(), q = Rig(s, at: 0)
      q.editor.restore(was)
      try near(q.editor.spot(), was)
      try expect(abs(q.editor.contentView.bounds.minY - r.editor.contentView.bounds.minY) < 1, "\(q.editor.contentView.bounds) \(r.editor.contentView.bounds)")
    }
  }
  check("place: the caret left in a mark by an edit is there again; ways to say so") {
    for (s, typed, more, want) in [(" 二", "#", "X", "#X 二"), ("1. 二", "1", "X", "1X1. 二"), ("# 二", "-", " ", "- # 二")] {
      let r = Rig(s, at: 0)
      r.type(typed)
      let was = r.editor.spot(), q = Rig(r.d.string, at: 0)
      try equal(was.at, 1)
      q.window.makeFirstResponder(nil)
      q.editor.restore(was)
      try equal(q.editor.spot().at, 1)
      q.window.makeFirstResponder(q.t)
      q.type(more)
      try equal(q.d.string, want)
      try q.check(want)
    }
  }
  check("place: what the keys do where an edit left the caret in a mark, however it came there") {
    for how in ["typed", "composed", "pasted", "redone"] {
      for (key, want, at) in [("deleteBackward:", " 二\n尾", 0), ("deleteForward:", "#二\n尾", 1), ("insertNewline:", "#\n 二\n尾", 2), ("insertTab:", "#\t 二\n尾", 2), ("moveToEndOfLine:", "# 二\n尾", 3), ("find", "# 二\n尾", 4)] {
        let r = Rig(" 二\n尾", at: 0), what = "\(how), \(key)"
        switch how {
        case "composed": r.word("jing", "#")
        case "pasted": r.board("#"); r.input.pasteAsPlainText(nil)
        default: r.type("#"); if how == "redone" { r.undo(); r.redo() }
        }
        try equal(r.t.place.selection.location, 1, what)
        if key == "find" { r.editor.find(); r.editor.findChanged("尾"); r.editor.closeFind() } else { r.key(Selector(key)) }
        try equal(r.d.string, want, what)
        try equal(r.t.place.selection.location, at, what)
        try r.check(what)
      }
    }
  }
  check("letters: half of one doesn't wait for the other in another place") {
    let high = String(utf16CodeUnits: [0xD83D], count: 1), low = String(utf16CodeUnits: [0xDE00], count: 1)
    for (kind, s) in [("body", "甲😀乙"), ("cell", "| 甲😀乙 | 丙 |\n| --- | --- |")] {
      func at(_ i: Int) -> Place { kind == "body" ? Place(selection: NSRange(location: i, length: 0)) : Place(selection: NSRange(location: i + 2, length: 0), cell: CellPlace(table: 0, row: 0, column: 0)) }
      func half(_ what: String, _ want: String, before: String = "", _ then: (Rig) throws -> Void) throws {
        let r = Rig(s, at: 0)
        r.t.go(at(1))
        if !before.isEmpty { r.type(before) }
        r.input.insertText(high, replacementRange: r.none)
        try then(r)
        r.input.insertText(low, replacementRange: r.none)
        try equal(r.d.string, s.replacingOccurrences(of: "甲😀乙", with: want), "\(kind), \(what)")
        try r.check("\(kind), \(what)")
      }
      try half("a word between", "甲\u{FFFD}新\u{FFFD}😀乙") { $0.input.insertText("新", replacementRange: $0.none) }
      try half("a word composed between", "甲\u{FFFD}拼\u{FFFD}😀乙") { $0.word("pin", "拼") }
      try half("an arrow key", "甲\u{FFFD}😀\u{FFFD}乙") { $0.key(#selector(NSResponder.moveRight(_:))) }
      try half("deleted", "甲\u{FFFD}😀乙") { $0.key(#selector(NSResponder.deleteBackward(_:))) }
      // (going into a cell ends what was being written in one)
      try half("the caret put elsewhere", kind == "body" ? "\u{FFFD}甲😀乙" : "\u{FFFD}甲\u{FFFD}😀乙") { $0.t.go(at(0)) }
      try half("the caret put elsewhere by the system", "\u{FFFD}甲😀乙") { $0.input.setSelectedRange(NSRange(location: 0, length: 0)) }
      try half("the keyboard gone and back", "甲\u{FFFD}\u{FFFD}😀乙") { r in
        let was = r.input, other = NSTextField()
        r.editor.addSubview(other)
        r.window.makeFirstResponder(other)
        try equal(r.d.string, s.replacingOccurrences(of: "甲", with: "甲\u{FFFD}"), "\(kind), the keyboard gone")
        r.window.makeFirstResponder(was)
      }
      try half("undone", "甲\u{FFFD}😀乙", before: "新") { $0.undo() }
      try half("undone and again", "甲新\u{FFFD}😀乙", before: "新") { $0.undo(); $0.redo() }
      // another article, the caret in the same place
      let r = Rig(s, at: 0)
      r.t.go(at(1))
      r.input.insertText(high, replacementRange: r.none)
      r.editor.load(s)
      r.t.go(at(1))
      r.input.insertText(low, replacementRange: r.none)
      try equal(r.d.string, s.replacingOccurrences(of: "甲", with: "甲\u{FFFD}"), "\(kind), another article")
    }
    // from cell to cell, and between the body and a cell
    let s = "甲\n\n| 乙 | 丙 |\n| --- | --- |"
    let body = Place(selection: NSRange(location: 1, length: 0)), one = Place(selection: NSRange(location: 6, length: 0), cell: CellPlace(table: 3, row: 0, column: 0)), two = Place(selection: NSRange(location: 10, length: 0), cell: CellPlace(table: 3, row: 0, column: 1))
    // (the body's own caret had left it already)
    for (from, to, a, b, marks) in [(one, two, "乙", "丙", 2), (two, one, "丙", "乙", 2), (body, one, "甲", "乙", 1), (one, body, "乙", "甲", 2)] {
      let r = Rig(s, at: 0)
      r.t.go(from)
      r.input.insertText(high, replacementRange: r.none)
      if to.cell == nil { r.editor.tables.leave() }
      r.t.go(to)
      r.input.insertText(low, replacementRange: r.none)
      try expect(!r.d.text.halved && !r.d.string.contains("😀"), "\(a) to \(b): \(r.d.string)")
      try equal(r.d.string.filter { $0 == "\u{FFFD}" }.count, marks, "\(a) to \(b): \(r.d.string)")
      try r.check("\(a) to \(b)")
    }
  }
  check("typed on: what comes next stands behind it, whatever mark it makes with what was there") {
    let there = ["# 标题", "## 标题", " 标题", "- 甲", " 甲", "* 甲", "+ 甲", "1. 甲", "9) 甲", ". 甲", "    1. 甲", "- [ ] 甲", "- [x] 甲", " [ ] 甲", "[ ] 甲", "] 甲", "> 引", "> - 引", "> # 引", "> [!note] 题\n> 里", "[!note] 题", "```\n码\n```", "``", "$$\nx\n$$", "---", "--", "***", "![](p.png)", "[^1]: 注", "| 甲 |\n| --- |", "字"]
    let typed = ["#x", "# 一", "- ", "-x", "* 一", "1. ", "1", "- [ ] ", "> ", "```", "---", " x", "**粗**"]
    var bad: [String] = []
    for (i, old) in there.enumerated() { for (j, new) in typed.enumerated() { autoreleasepool {
      // (a table is no line to write on: one of its own is made)
      let lead = i % 2 == 0 ? "" : "头\n"
      let rest = (old.hasPrefix("|") ? "\n" : "") + old, want = lead + new + rest, at = lead.utf16.count
      func rig() -> Rig { let r = Rig(lead + old, at: 0); r.t.setSelectedRange(NSRange(location: at, length: 0)); return r }
      func says(_ r: Rig, _ what: String) {
        if r.d.string != want { bad.append("\(what) \(new.debugDescription) before \(old.debugDescription): \(r.d.string.debugDescription)") }
      }
      let r = rig()
      r.type(new)
      says(r, "typed")
      r.undo(); r.redo(); r.type("乙")
      if r.d.string != lead + new + "乙" + rest { bad.append("undone and again, \(new.debugDescription) before \(old.debugDescription): \(r.d.string.debugDescription)") }
      if (i + j) % 3 == 0, new.count > 1 {
        let cut = max(1, new.count - 2)
        let a = String(new.prefix(cut)), b = String(new.dropFirst(cut)), p = rig()
        p.board(a); p.t.pasteAsPlainText(nil); p.type(b)
        says(p, "\(cut) pasted")
        let c = rig()
        c.word("pin", a); c.word("pin", b)
        says(c, "\(cut) composed")
        let g = rig()
        g.type(a); g.compose("pin"); g.undo(); g.type(b)
        says(g, "\(cut), a word given up")
        let f = rig()
        f.type(a); f.window.makeFirstResponder(nil); f.settle(0.001); f.window.makeFirstResponder(f.t); f.settle(0.001); f.type(b)
        says(f, "\(cut), the keyboard gone and back")
        let k = rig()
        k.type(a + "乙"); k.key(#selector(NSResponder.deleteBackward(_:))); k.type(b)
        says(k, "\(cut), a letter taken back")
      }
    } } }
    try expect(bad.isEmpty, "\(bad.count)\n    " + bad.prefix(60).joined(separator: "\n    "))
  }
  check("typed on: before a folded heading; the caret inside a mark, and out of it again") {
    let r = Rig("头\n# 一\n里\n# 二", at: 2)
    r.editor.folds = [2]
    r.go(2)
    r.type("#x")
    try equal(r.d.string, "头\n#x# 一\n里\n# 二")
    try r.check("before a folded heading")
    r.undo()
    try equal(r.d.string, "头\n# 一\n里\n# 二")
    r.type("##")
    try equal(r.editor.folds, [2], "still a heading, still folded")
    r.type(" x")
    try equal(r.d.string, "头\n## x# 一\n里\n# 二")
    try r.check("folded")
    // drawn right behind the mark; a key goes to its ends, as does a click there
    func rest() throws -> Rig {
      let q = Rig(" 二\n尾", at: 0)
      q.type("#")
      try equal(q.t.place.selection, NSRange(location: 1, length: 0))
      try equal(q.t.resting, 1)
      return q
    }
    func x(_ q: Rig) -> CGFloat { q.t.firstRect(forCharacterRange: q.t.selectedRange(), actualRange: nil).minX }
    for (way, to) in [("moveLeft:", 0), ("moveRight:", 2), ("moveToEndOfLine:", 3), ("moveDown:", 4)] {
      let q = try rest(), before = x(q)
      q.key(Selector(way))
      try equal(q.t.place.selection, NSRange(location: to, length: 0), way)
      try equal(q.t.resting, nil, way)
      if to == 2 { try expect(abs(before - x(q)) < 0.01, "drawn at \(before), behind the mark \(x(q))") }
    }
    for (way, want) in [("deleteBackward:", " 二\n尾"), ("deleteForward:", "#二\n尾"), ("insertNewline:", "#\n 二\n尾")] {
      let q = try rest()
      q.key(Selector(way))
      try equal(q.d.string, want, way)
      try q.check(way)
      q.type("x")
      try q.check(way)
      try expect(q.d.string.contains(way == "deleteBackward:" ? "x 二" : way == "deleteForward:" ? "#x二" : "\nx 二"), "\(way): \(q.d.string.debugDescription)")
    }
    // what makes a table of the line under it: behind that
    for (under, typed, want) in [("---", "|x", "头\n|\n---\nx\n尾"), ("| - |\n| 乙 |", "|x", "头\n|\n| - |\n| 乙 |\nx\n尾"), ("| --- | --- |", "甲|x", "头\n甲|x\n| --- | --- |\n尾")] {
      let b = Rig("头\n\n\(under)\n尾", at: 2)
      b.type(typed)
      try equal(b.d.string, want, under)
      try b.check(under)
    }
    let q = try rest()
    q.t.setSelectedRange(NSRange(location: 1, length: 0))
    try equal(q.t.place.selection, NSRange(location: 2, length: 0), "put there by hand: the nearer end")
    // a picture that arrives, another light: it isn't moved
    let p = try rest()
    p.t.drawAnew(); p.settle(0.01)
    try equal(p.t.place.selection.location, 1)
    p.type("x")
    try equal(p.d.string, "#x 二\n尾")
  }
  check("letters: a change that would cut one takes it whole, the caret with it") {
    // (the caret as whoever cut it counts)
    for (text, pieces, caret, want, at) in [
      ("a😀b", [(2, 1, "X")], 3, "aXb", 2), ("a😀b", [(2, 1, "X")], 4, "aXb", 3), ("a😀b", [(2, 1, "X")], 0, "aXb", 0), ("a😀b", [(2, 1, "X")], 1, "aXb", 1),
      ("a😀b", [(1, 1, "X")], 2, "aXb", 2), ("a😀b", [(1, 1, "X")], 4, "aXb", 3), ("a😀b", [(2, 0, "X")], 3, "aX😀b", 2), ("a😀b", [(2, 0, "X")], 5, "aX😀b", 5),
      ("a😀b😀c", [(2, 1, "X"), (4, 1, "YY")], 3, "aXbYYc", 2), ("a😀b😀c", [(2, 1, "X"), (4, 1, "YY")], 6, "aXbYYc", 5), ("a😀b😀c", [(2, 1, "X"), (4, 1, "YY")], 4, "aXbYYc", 3),
      ("a😀b", [(1, 1, "X"), (2, 1, "Y")], 2, "aXYb", 2), ("a😀b", [(1, 1, "X"), (2, 1, "Y")], 4, "aXYb", 4), ("a😀b", [(0, 1, "")], 0, "😀b", 0),
    ] as [(String, [(Int, Int, String)], Int, String, Int)] {
      let sel = NSRange(location: caret, length: 0), all = pieces.map { TableChange.Piece(range: NSRange(location: $0.0, length: $0.1), text: $0.2) }
      for way in all.count == 1 ? ["one", "several", "a table's"] : ["several", "a table's"] {
        let r = Rig(text, at: 0), what = "\(way) \(pieces) \(caret)"
        switch way {
        case "one": r.d.edit(TextEdit(range: all[0].range, text: all[0].text, selection: sel), .other, before: r.t.place)
        case "several": r.d.edit(all, selection: sel, before: r.t.place)
        default: r.d.edit(TableChange(pieces: all, place: Place(selection: sel)), before: r.t.place)
        }
        try equal(r.d.string, want, what)
        try equal(r.d.history.past.last?.after.selection, NSRange(location: at, length: 0), what)
        try equal(r.t.place.selection, NSRange(location: at, length: 0), what)
        try r.once(text, what)
        try equal(r.t.place.selection, NSRange(location: at, length: 0), "\(what), again")
      }
    }
    // a cell's table starts elsewhere then
    let s = "a😀b\n\n| 甲 |\n| --- |", r = Rig(s, at: 0)
    r.d.edit(TableChange(pieces: [.init(range: NSRange(location: 2, length: 1), text: "")], place: Place(selection: NSRange(location: 8, length: 0), cell: CellPlace(table: 5, row: 0, column: 0))), before: r.t.place)
    try equal(r.d.string, "ab\n\n| 甲 |\n| --- |")
    try expect(r.input === r.cell && r.cell.place == Place(selection: NSRange(location: 7, length: 0), cell: CellPlace(table: 4, row: 0, column: 0)), "\(r.cell.place)")
    try r.once(s)
  }
  check("places: the line at the top was a mark a hit held open: hidden now, the window stays") {
    let text = (0..<30).map { "第 \($0) 段" }.joined(separator: "\n\n") + "\n\n```js\nlet a = 1\nlet b = 2\n```\n\n" + (0..<60).map { "尾 \($0)" }.joined(separator: "\n\n")
    let r = Rig(text, at: 0), clip = r.editor.contentView, fence = (text as NSString).range(of: "```js").location
    r.editor.setFrameSize(NSSize(width: 700, height: 500))
    r.settle()
    r.drawing()
    r.window.makeFirstResponder(nil)
    r.t.look((text as NSString).range(of: "let b"))
    r.settle()
    r.t.scroll(NSPoint(x: 0, y: clip.bounds.minY + r.y(fence) + 24))
    let y = clip.bounds.minY, spot = r.editor.spot()
    try equal(spot.top, fence, "the mark shows")
    r.t.look(nil)
    r.settle()
    r.editor.load("别的")
    r.editor.load(text)
    r.editor.restore(spot)
    try expect(abs(clip.bounds.minY - y) <= 1, "at \(clip.bounds.minY), was at \(y)")
  }
  check("places: left at the end, opened before its pictures are drawn: the window goes on down as they come") {
    let text = (0..<40).map { "第 \($0) 段，写几个字。" }.joined(separator: "\n\n") + (0..<4).map { "\n\n```mermaid\ngraph TD\nA-->B\($0)\n```\n\n图 \($0)" }.joined()
    func open(_ delay: TimeInterval) -> Rig {
      let r = Rig(text, at: 0)
      r.drawing(delay: delay)
      r.editor.setFrameSize(NSSize(width: 700, height: 500))
      return r
    }
    let r = open(0)
    r.settle()
    r.t.scroll(NSPoint(x: 0, y: 1e6)); r.settle(); r.t.scroll(NSPoint(x: 0, y: 1e6)); r.settle()
    let y = r.editor.contentView.bounds.minY, spot = r.editor.spot()
    for how in ["left alone", "scrolled", "the caret moved", "written in"] {
      let q = open(0.05), clip = q.editor.contentView
      q.editor.restore(spot)
      let first = clip.bounds.minY
      try expect(first < y - 20, "it can't get there yet: \(first) of \(y)")
      if how != "written in" { try expect(q.editor.spot().top == spot.top, "asked meanwhile it is the line it goes to") }
      if how == "scrolled" { q.t.scroll(NSPoint(x: 0, y: first - 60)) }
      if how == "the caret moved" { q.t.go(Place(selection: NSRange(location: 3, length: 0))); q.t.scroll(NSPoint(x: 0, y: first)) }
      if how == "written in" { q.type("字"); q.t.scroll(NSPoint(x: 0, y: first)) }
      let top = q.editor.spot()
      q.settle()
      if how == "left alone" {
        try expect(abs(clip.bounds.minY - y) <= 1, "\(how): \(clip.bounds.minY), was at \(y)")
      } else {
        try equal(q.editor.spot().top, top.top, "\(how): the line at the top stays")
      }
      try q.check(how)
    }
  }
  check("lists: what is typed, pasted or dropped into a number stays, the list goes on from it") {
    let text = "1. 甲\n2. 乙\n3. 字\n4. 尾"
    func at(_ i: Int) -> Rig { let r = Rig(text, at: 0); r.go(i); return r }
    for (typed, want) in [("1", "13. 字"), ("1. ", "3. 3. 字"), ("12", "123. 字"), ("1.", "1.3. 字"), ("7) ", "3) 3. 字"), ("a", "a3. 字")] {
      let r = at(10)
      r.type(typed)
      let line = r.d.string.components(separatedBy: "\n")[2]
      try equal(line, want, "\(typed.debugDescription) before the third")
      try r.check(typed)
      if typed == "1" { try equal(r.d.string, "1. 甲\n2. 乙\n13. 字\n4. 尾", "the others are as they were") }
      while r.d.string != text, !r.d.history.past.isEmpty { r.undo() }
      try equal(r.d.string, text, "\(typed.debugDescription) undone")
    }
    // the last line, nothing behind it: the system names the whole line for one letter
    for text in ["8. 甲\n9. 乙", "写\n\n8. 甲\n9. 乙", "8. 甲\n9. 👩🏽‍💻"] {
      for (typed, want) in [("1", "19. "), ("1.", "1.9. "), ("1. ", "9. 9. "), ("👩🏽‍💻", "👩🏽‍💻9. ")] {
        let r = Rig(text, at: 0), start = (text as NSString).range(of: "9.").location
        r.go(start)
        r.type(typed)
        try expect(r.d.string.components(separatedBy: "\n").last!.hasPrefix(want), "\(typed.debugDescription) before the last of \(text.debugDescription): \(r.d.string.debugDescription)")
        try expect(r.d.string.hasSuffix(String(text.last!)), r.d.string)
        try r.check(typed)
        while r.d.string != text, !r.d.history.past.isEmpty { r.undo() }
        try equal(r.d.string, text, "\(typed.debugDescription) undone")
      }
    }
    // composed, pasted
    var r = at(10)
    r.word("yi", "1")
    try equal(r.d.string.components(separatedBy: "\n")[2], "13. 字", "composed")
    r = at(10)
    r.board("1"); r.t.paste(nil)
    try equal(r.d.string.components(separatedBy: "\n")[2], "13. 字", "pasted")
    // the next edit of the list, the caret elsewhere: a number like the others again
    r.go(3); r.type("x")
    try equal(r.d.string, "1. x甲\n2. 乙\n3. 字\n4. 尾", "written elsewhere")
    // taken out of a number, or put between two of them
    r = Rig("1. 甲\n1x2. 字", at: 0)
    r.go(7); r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, "1. 甲\n12. 字", "a letter between two numbers gone")
    // whole numbers are the list's as ever
    r = at(9)
    r.key(#selector(NSResponder.insertNewline(_:)))
    try equal(r.d.string, "1. 甲\n2. 乙\n3. \n4. 字\n5. 尾")
    r = at(14)
    r.type("\n"); r.type("9"); r.type("."); r.type(" ")
    try r.check("a number by hand")
  }
  check("lists: the last item written in, its number shorter then") {
    let r = Rig("1. 甲\n100. 乙", at: 11)
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, "1. 甲\n2. ")
    r.undo()
    try equal(r.d.string, "1. 甲\n100. 乙")
  }
  check("place: the body, folds, half a line scrolled away") {
    let r = Rig(long)
    let s = long as NSString, second = s.range(of: "## 第 2 节").location, at = s.range(of: "第 40 节").location
    r.editor.folds = [second]
    r.t.go(Place(selection: NSRange(location: at, length: 4), backward: true))
    scrolled(r, to: 3007)
    let was = r.editor.spot()
    try equal(was.folds, [second])
    try expect(was.at == at && was.len == 4 && was.back && was.cell == nil && was.chars == s.length, "\(was)")
    try expect(was.top > 0 && was.part > 0 && was.part < 1, "\(was)")
    let q = Rig(long)
    q.editor.restore(was)
    try near(q.editor.spot(), was)
    try expect(abs(q.editor.contentView.bounds.minY - 3007) < 1, "\(q.editor.contentView.bounds)")
    // the top is the top, not the first line
    scrolled(r, to: 0)
    try equal(r.editor.spot().top, 0); try equal(r.editor.spot().part, 0)
    q.editor.restore(r.editor.spot())
    try equal(q.editor.contentView.bounds.minY, 0)
    // nothing folded any more is a place too
    let f = Rig("# 甲 <!-- {\"fold\":true} -->\n乙")
    try equal(f.editor.folds, [0])
    f.editor.restore(Spot(chars: f.d.text.length))
    try equal(f.editor.folds, [])
  }
  check("place: a narrower view has the same first line") {
    let r = Rig(long)
    scrolled(r, to: 5000)
    let was = r.editor.spot(), q = Rig(long)
    q.window.setContentSize(NSSize(width: 420, height: 700))
    q.editor.restore(was)
    let now = q.editor.spot(), first = q.d.parsed.lineRange(q.d.parsed.lineIndex(at: was.top))
    try expect(NSLocationInRange(now.top, NSRange(location: first.location, length: first.length + 1)), "\(was) \(now)")
  }
  check("place: a cell, without the keyboard") {
    let r = Rig(table), c = CellPlace(table: 3, row: 1, column: 1)
    r.editor.tables.go(c)
    r.cell.setSelectedRange(NSRange(location: 1, length: 2))
    let was = r.editor.spot()
    try equal(was.cell, Spot.Cell(table: 3, row: 1, column: 1))
    try equal(r.d.text.substring(with: NSRange(location: was.at, length: was.len)), "\\|三")
    let q = Rig(table), other = NSTextField()
    q.editor.addSubview(other)
    let w = q.window
    let box = NSView(frame: q.editor.frame), side = Bridge.Page(frame: .zero)
    w.contentView = box
    box.addSubview(q.editor); box.addSubview(side)
    w.makeFirstResponder(side)
    q.editor.restore(was)
    try expect(w.firstResponder === side, "took the keyboard: \(String(describing: w.firstResponder))")
    try equal(q.editor.tables.active?.place, c)
    try expect(q.cell.window === w && q.t.window === w && q.editor.documentView === q.t, "the cell isn't in the window")
    try near(q.editor.spot(), was)
    // and with it when it is there: the cell can be written in at once
    w.makeFirstResponder(q.cell)
    q.type("字")
    try equal(q.d.string, table.replacingOccurrences(of: "二\\|三", with: "二字"))
    try q.check("in the cell")
  }
  check("place: a wide table scrolled sideways") {
    let wide = "| " + (1...30).map { "第\($0)列的字很多很多很多" }.joined(separator: " | ") + " |\n|" + String(repeating: " --- |", count: 30) + "\n|" + String(repeating: " 字 |", count: 30)
    let r = Rig(wide)
    r.editor.tables.go(CellPlace(table: 0, row: 1, column: 20))
    r.editor.tables.grids[0].scroll(to: r.editor.tables.grids[0].offset - 30)
    let was = r.editor.spot()
    try expect(was.x > 100, "\(was.x)")
    let q = Rig(wide)
    q.editor.restore(was)
    try near(q.editor.spot(), was)
  }
  check("place: in a text changed outside only the caret and the line are tried") {
    let r = Rig("# 甲\n乙👨‍👩‍👧丙\n" + long)
    let was = Spot(at: 6, len: 40, back: true, cell: .init(table: 3, row: 0, column: 0), top: 7, part: 0.5, folds: [0], chars: r.d.text.length)
    r.editor.restore(was, same: false)
    try equal(r.t.place, Place(selection: NSRange(location: 5, length: 0)))
    try equal(r.editor.folds, [])
    // as long as before is not enough of a likeness, not as long is none
    r.editor.restore(Spot(at: 2, len: 1, folds: [0], chars: 3))
    try equal(r.t.place, Place(selection: NSRange(location: 2, length: 0)))
    try equal(r.editor.folds, [])
    for s in [Spot(at: .max, len: .max, top: .max, part: 9, chars: r.d.text.length), Spot(at: -4, len: -4, back: true, cell: .init(table: -1, row: -1, column: 99), x: -1, top: -9, part: -1, folds: [-5, 1, .max], chars: r.d.text.length)] {
      r.editor.restore(s)
      let at = r.t.place.selection
      try expect(at.length == 0 && (at.location == 0 || at.location == r.d.text.length), "\(at)")
      try equal(r.editor.folds, [])
    }
    try r.check("after places out of range")
  }
  check("place: asked for while composing, nothing changes") {
    let r = Rig("甲乙", at: 1)
    r.compose("zhong")
    let rev = r.d.revision
    try equal(r.editor.spot().at, 1)
    try expect(r.t.hasMarkedText() && r.editor.pending && r.d.revision == rev, "composing was ended")
    r.input.insertText("中", replacementRange: r.none)
    try equal(r.d.string, "甲中乙")
  }
  check("place: random ones come back") {
    var g = Seeded(5)
    let text = long + "\n" + table + "\n" + long
    let r = Rig(text), n = r.d.text.length
    for i in 0..<25 {
      let y = CGFloat.random(in: 0...(r.t.frame.height - 700), using: &g)
      if i % 5 == 0 { r.editor.tables.go(CellPlace(table: (text as NSString).range(of: "| 甲").location, row: i % 3, column: i % 2), all: false) }
      else { r.go(r.d.text.rangeOfComposedCharacterSequence(at: Int.random(in: 0..<n, using: &g)).location) }
      scrolled(r, to: y)
      let was = r.editor.spot(), q = Rig(text)
      q.editor.restore(was)
      try near(q.editor.spot(), was, "round \(i)")
      try expect(abs(q.editor.contentView.bounds.minY - y) < 2, "round \(i): \(y) → \(q.editor.contentView.bounds.minY)")
    }
  }

  check("bridge: a box of the page's takes the keyboard, and gives it back to where it was") {
    let text = "甲乙丙\n\n| 一二 | 三 |\n| --- | --- |\n| 四 | 五 |"
    for place in [Place(selection: NSRange(location: 1, length: 2)), Place(selection: NSRange(location: 7, length: 2), cell: CellPlace(table: 5, row: 0, column: 0))] {
      for order in ["up, then away", "away, then up", "back before it is down", "back before it is up"] {
        let b = Bridge()
        try expect(b.load(1, text), "load")
        editorFrame(b.p, 1, 0, 0, 800, 600)
        b.h.editor.text.go(place)
        let input: NSView = place.cell == nil ? b.h.editor.text : b.h.editor.tables.cell
        b.window.makeFirstResponder(input)
        try equal(b.h.editor.text.caret, place)
        func cover(_ on: Bool) { if let s = editorCover(b.p, 1, on) { editorFree(s) } }
        switch order {
        case "up, then away":
          cover(true); editorHide(b.p, 1); _ = editorFocus(b.p, 1, false)
          cover(false); _ = editorFocus(b.p, 1, true)
        case "away, then up":
          _ = editorFocus(b.p, 1, false); cover(true); editorHide(b.p, 1)
          cover(false); _ = editorFocus(b.p, 1, true)
        case "back before it is down":
          cover(true); editorHide(b.p, 1); _ = editorFocus(b.p, 1, false)
          _ = editorFocus(b.p, 1, true)
          try expect(b.window.firstResponder === b.web, "\(order): the keyboard is under it")
          cover(false)
        default:
          cover(true); _ = editorFocus(b.p, 1, false)
          _ = editorFocus(b.p, 1, true)
          try expect(b.window.firstResponder === b.web, "\(order): the keyboard is under it")
          editorHide(b.p, 1); cover(false)
        }
        // (its page goes and comes back: 专心写, another tab)
        for first in [true, false] {
          editorFrame(b.p, 1, 0, 0, 0, 0)
          try expect(b.window.firstResponder === b.web, "\(order): kept while it is away")
          if first { _ = editorFocus(b.p, 1, true) }
          editorFrame(b.p, 1, 0, 0, 700, 500)
          if !first { _ = editorFocus(b.p, 1, true) }
          try expect(b.window.firstResponder === input && b.h.editor.text.caret == place, "\(order), away and back: \(b.h.editor.text.caret)")
        }
        try expect(b.window.firstResponder === input, "\(order), \(place): \(String(describing: b.window.firstResponder))")
        try equal(b.h.editor.text.caret, place, order)
      }
    }
  }
  check("bridge: laid out again before the box is up, the keyboard waits all the same") {
    let b = Bridge()
    try expect(b.load(1, "甲\n\n| 一 |\n| --- |"), "load")
    editorFrame(b.p, 1, 0, 0, 800, 600)
    let place = Place(selection: NSRange(location: 6, length: 0), cell: CellPlace(table: 3, row: 0, column: 0))
    b.h.editor.text.go(place)
    if let s = editorCover(b.p, 1, true) { editorFree(s) }
    _ = editorFocus(b.p, 1, false)
    _ = editorFocus(b.p, 1, true)
    editorFrame(b.p, 1, 0, 0, 700, 500)
    try expect(b.window.firstResponder === b.web, "under what comes up")
    editorHide(b.p, 1)
    editorFrame(b.p, 1, 0, 0, 720, 500)
    try expect(b.window.firstResponder === b.web, "under it")
    _ = editorCover(b.p, 1, false)
    try expect(b.window.firstResponder === b.h.editor.tables.cell && b.h.editor.text.caret == place, "it doesn't come back")
  }
  check("bridge: given up with words that can't be written, what was kept is in it") {
    let b = Bridge(), e = b.h.editor
    try expect(b.load(1, "甲\n\n|[^abc]|B|\n|---|---|"), "load")
    editorFrame(b.p, 1, 0, 0, 800, 600)
    func add(_ n: String) -> UInt64 {
      e.add(.files([URL(fileURLWithPath: "/tmp/\(n)")]))
      return UInt64(said.last!.split(separator: " ")[2])!
    }
    e.text.go(Place(selection: NSRange(location: 1, length: 0)))
    let one = add("a.png"), two = add("b.png")
    e.tables.go(CellPlace(table: 3, row: 0, column: 0), all: false)
    e.tables.cell.setSelectedRange(NSRange(location: 3, length: 0))
    e.tables.cell.doCommand(by: #selector(NSResponder.insertLineBreak(_:)))
    try expect(e.pending, "it could be written")
    b.attached(one, [AttachedFile(name: "a.png", image: true)])
    try equal(editorWaiting(b.p, 1), 3)
    func snap(_ how: Int32) -> String? {
      var rev: UInt64 = 0, n = 0, out: UnsafeMutableRawPointer?
      guard editorSnap(b.p, 1, how, &rev, &n, &out) == 1, let out else { return nil }
      defer { editorFree(out) }
      return String(decoding: UnsafeRawBufferPointer(start: out, count: n), as: UTF8.self)
    }
    try expect(snap(1) == nil, "left all the same")
    let got = snap(2)!
    try expect(got.contains("![](a.png)") && got.contains("|[^abc]|B|") && !got.contains("b.png"), got.debugDescription)
    // (nothing gets in after that)
    b.attached(two, [AttachedFile(name: "b.png", image: true)])
    try equal(snap(0), got)
    try equal(editorWaiting(b.p, 1), 0)
  }
  check("places: near the end, still on its way down, the bar comes and goes") {
    let text = "# 题\n" + (1...30).map { "段 \($0)，再写几个字\n" }.joined() + (1...6).map { _ in "\n$$\n" + String(repeating: "x\n", count: 12) + "$$\n" }.joined() + "尾"
    for start in [CGFloat(0), 80] {
      let was = Rig(text, at: 0)
      was.drawing()
      was.settle()
      was.t.layout.ensureLayout(for: was.t.textContainer!)
      was.editor.barRoom = start
      was.t.scroll(NSPoint(x: 0, y: was.t.frame.height))
      let spot = was.editor.spot()
      let r = Rig(text, at: 0)
      r.drawing(delay: 0.05)
      r.editor.barRoom = start
      r.editor.restore(spot)
      try expect(r.editor.stillShort != nil, "it is there at once")
      // (the bar's room, the chips' too)
      for h in [80 - start, start, 80 - start] {
        r.editor.barRoom = h
        try expect(r.editor.stillShort != nil, "room \(start), then \(h): given up")
      }
      r.editor.barRoom = start
      r.settle()
      let now = r.editor.spot()
      try expect(now.top == spot.top && abs(now.part - spot.part) < 0.05, "room \(start): \(now) / \(spot)")
    }
  }
  check("bridge: opened where it was left, the keyboard stays with the page") {
    let b = Bridge()
    try expect(b.load(1, long), "load")
    editorFrame(b.p, 1, 0, 0, 800, 600)
    try expect(b.window.firstResponder === b.web, "an article there is took the keyboard")
    try equal(b.spot.top, 0)
    b.h.editor.text.scroll(NSPoint(x: 0, y: 4000))
    let was = b.spot
    try expect(was.top > 0, "\(was)")
    // another one, and back; its size comes later, asked meanwhile it is where it will be
    try expect(b.load(2, "乙"), "second")
    editorFrame(b.p, 2, 0, 0, 800, 600)
    try equal(b.spot, Spot(chars: 1))
    try expect(b.load(3, long, spot: was), "back")
    try equal(b.spot, was)
    editorFrame(b.p, 3, 0, 0, 800, 600)
    try near(b.spot, was)
    try expect(abs(b.h.editor.contentView.bounds.minY - 4000) < 1, "\(b.h.editor.contentView.bounds)")
    try expect(b.window.firstResponder === b.web, "the keyboard moved")
    // a new one is written in at once
    try expect(b.load(4, "# 新", caret: 3), "new")
    editorFrame(b.p, 4, 0, 0, 800, 600)
    try expect(b.window.firstResponder === b.h.editor.text, "a new one has no keyboard")
    try equal(b.spot.at, 3)
    // written in: the next one has it too
    try expect(b.load(5, table, spot: Spot(at: 6, cell: .init(table: 3, row: 0, column: 0), chars: (table as NSString).length)), "next")
    editorFrame(b.p, 5, 0, 0, 800, 600)
    try expect(b.window.firstResponder === b.h.editor.tables.cell, "\(String(describing: b.window.firstResponder))")
    // handed over by the page: to the cell too
    b.window.makeFirstResponder(b.web)
    try expect(editorFocus(b.p, 5, true) && b.window.firstResponder === b.h.editor.tables.cell, "focus")
    editorForget(b.p, 5)
    var rev: UInt64 = 0
    try expect(editorSpot(b.p, 5, &rev) == nil, "a place of what is gone")
  }
  check("bridge: another text of the same article stays where it was") {
    let b = Bridge()
    try expect(b.load(1, long), "load")
    editorFrame(b.p, 1, 0, 0, 800, 600)
    b.h.editor.text.scroll(NSPoint(x: 0, y: 4000))
    let was = b.spot, more = Array((long + "尾").utf8)
    try expect(editorReplace(b.p, 1, UInt64(b.h.editor.document.revision), more, more.count), "replace")
    try equal(b.spot.top, was.top)
  }
  check("bridge: said once it stands still after scrolling") {
    let b = Bridge()
    b.h.editor.places.pause = 0.15
    try expect(b.load(21, long), "load")
    editorFrame(b.p, 21, 0, 0, 800, 600)
    wait(0.3)
    said = []
    // (the hosts of the checks before may still say something)
    var mine: [String] { said.filter { $0.hasSuffix(" 21") } }
    for y in 1...4 { b.h.editor.text.scroll(NSPoint(x: 0, y: CGFloat(y) * 100)); wait(0.05) }
    try equal(mine, [])
    wait(0.4)
    try equal(mine, ["moved 21"])
    b.h.editor.text.scroll(NSPoint(x: 0, y: 900))
    editorForget(b.p, 21)
    wait(0.3)
    try equal(mine, ["moved 21"])
  }
  check("bridge: what a click opens") {
    let b = Bridge()
    try expect(b.load(7, "甲"), "load")
    for t in [LinkTarget.url("www.a.com/\"x"), .wiki("题/节"), .file("一 二.pdf"), .tag("a/b"), .note(12)] { b.h.editor.opened?(t) }
    let want: [[String: Any]] = [["kind": "web", "to": "www.a.com/\"x"], ["kind": "link", "to": "题/节"], ["kind": "file", "to": "一 二.pdf"], ["kind": "tag", "to": "a/b"], ["kind": "note", "id": 12]]
    try equal(said.count, want.count)
    for (s, w) in zip(said, want) {
      try expect(s.hasPrefix("opened 7 "), s)
      let got = try JSONSerialization.jsonObject(with: Data(s.dropFirst(9).utf8)) as! [String: Any]
      try expect((got as NSDictionary).isEqual(to: w), "\(got) / \(w)")
    }
  }
  check("bridge: files there are, files put in") {
    let b = Bridge()
    try expect(b.load(1, "甲", files: ["一 二.png": "/t/1.png"]), "load")
    editorFrame(b.p, 1, 0, 0, 800, 600)
    try equal(b.h.editor.files, ["一 二.png": URL(fileURLWithPath: "/t/1.png")])
    let more = Array("{\"b.pdf\":\"/t/b.pdf\"}".utf8)
    editorFiles(b.p, 9, more, more.count)
    try equal(b.h.editor.files.count, 1)
    editorFiles(b.p, 1, more, more.count)
    try equal(b.h.editor.files, ["b.pdf": URL(fileURLWithPath: "/t/b.pdf")])
    b.h.editor.text.go(Place(selection: NSRange(location: 1, length: 0)))
    b.h.editor.add(.files([URL(fileURLWithPath: "/t/b c.pdf")]))
    b.h.editor.add(.image(Data("PNG".utf8)))
    try equal(said, ["attach 1 1 false [\"\\/t\\/b c.pdf\"]", "attach 1 2 true PNG"])
    b.attached(2, [AttachedFile(name: "截图.png", image: true)])
    try equal(b.h.editor.document.string, "甲\n\n![](截图.png)\n")
    b.attached(2, [AttachedFile(name: "截图.png", image: true)])
    b.attached(9, [AttachedFile(name: "x.png", image: true)])
    try equal(b.h.editor.document.string, "甲\n\n![](截图.png)\n")
    // the other one comes back to another article
    try expect(b.load(2, "乙"), "second")
    b.attached(1, [AttachedFile(name: "b c.pdf", image: false)])
    wait(0.3)
    try equal(b.h.editor.document.string, "乙")
  }

  check("attach: how a file is written") {
    try equal(attachedMarkdown(AttachedFile(name: "截图 2026-12-23 10.00.00.png", image: true)), "![](截图%202026-12-23%2010.00.00.png)")
    try equal(attachedMarkdown(AttachedFile(name: "a[1] (50%)#?<x>.pdf", image: false)), "[a［1］ (50%)#?<x>.pdf](a[1]%20%2850%25%29%23%3F%3Cx%3E.pdf)")
    try equal(attachedMarkdown(AttachedFile(name: "a\u{A0}b\u{3000}c.png", image: true)), "![](a%C2%A0b%E3%80%80c.png)")
    try equal(attachedMarkdown(AttachedFile(name: "a|b\\c`d.png", image: true)), "![](a%7Cb%5Cc%60d.png)")
    try equal(AttachWhat(.text("甲")), nil)
    try equal(AttachWhat(.image(Data([1]), .png)), .image(Data([1])))
    let tiff = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 2, pixelsHigh: 2, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!.tiffRepresentation!
    guard case .image(let png)? = AttachWhat(.image(tiff, .tiff)) else { throw Failure(what: "tiff") }
    try equal(Array(png.prefix(4)), [0x89, 0x50, 0x4E, 0x47])
  }
  /// One view whose files are answered by hand.
  func waiting(_ text: String, _ at: Int, _ len: Int = 0) -> (Rig, () -> ((String...) -> Void)) {
    let r = Rig(text)
    r.go(at, len)
    var asked: [([AttachedFile]) -> Void] = []
    r.editor.attach = { asked.append($1) }
    return (r, { let done = asked.removeFirst(); return { (names: String...) in done(names.map { AttachedFile(name: $0, image: true) }) } })
  }
  check("attach: on lines of its own, the caret behind it") {
    for (text, at, len, want, caret) in [
      ("", 0, 0, "![](a)\n", 6), ("甲", 1, 0, "甲\n\n![](a)\n", 9), ("甲乙", 1, 0, "甲\n\n![](a)\n\n乙", 9), ("甲\n乙", 2, 0, "甲\n\n![](a)\n\n乙", 9),
      ("甲\n\n\n\n乙", 3, 0, "甲\n\n![](a)\n\n乙", 9), ("甲乙丙", 1, 1, "甲\n\n![](a)\n\n丙", 9),
    ] {
      let (r, next) = waiting(text, at, len)
      r.editor.add(.files([]))
      next()("a")
      try equal(r.d.string, want)
      try equal(r.t.place, Place(selection: NSRange(location: caret, length: 0)))
      r.undo()
      try equal(r.d.string, text)
      try r.check(text)
    }
    let (r, next) = waiting("甲", 1)
    r.editor.add(.files([])); next()("a", "b")
    try equal(r.d.string, "甲\n\n![](a)\n\n![](b)\n")
    r.editor.add(.files([])); next()()
    try expect(r.editor.arrivals.isEmpty, "a refused one is waited for")
  }
  check("attach: written on meanwhile") {
    var (r, next) = waiting("甲乙", 1)
    r.editor.add(.files([]))
    r.type("丙丁")
    next()("a")
    try equal(r.d.string, "甲\n\n![](a)\n\n丙丁乙")
    try equal(r.t.place.selection.location, (r.d.string as NSString).range(of: "乙").location)
    // in front of it, the same letter as is there
    (r, next) = waiting("甲甲\n乙", 4)
    r.editor.add(.files([]))
    r.go(0); r.type("甲甲"); r.key(#selector(NSResponder.insertNewline(_:)))
    next()("a")
    try equal(r.d.string, "甲甲\n甲甲\n乙\n\n![](a)\n")
    // where the line break went in is not to be seen from the text
    (r, next) = waiting("a\n", 2)
    r.editor.add(.files([]))
    r.go(1); r.key(#selector(NSResponder.insertNewline(_:)))
    next()("a")
    try equal(r.d.string, "a\n\n![](a)\n")
    // the selection it was to replace is written over
    (r, next) = waiting("甲乙丙", 1, 1)
    r.editor.add(.files([]))
    r.type("丁")
    next()("a")
    try equal(r.d.string, "甲\n\n![](a)\n\n丁丙")
    // two, the later one first
    (r, next) = waiting("甲", 1)
    r.editor.add(.files([])); r.editor.add(.files([]))
    let one = next(), two = next()
    one("a"); two("b")
    try equal(r.d.string, "甲\n\n![](a)\n\n![](b)\n\n")
    try r.check("two")
    (r, next) = waiting("甲", 1)
    r.editor.add(.files([])); r.editor.add(.files([]))
    let first = next(), then = next()
    then("b"); first("a")
    try expect(r.d.string.range(of: "](a)")!.lowerBound < r.d.string.range(of: "](b)")!.lowerBound, r.d.string)
  }
  check("attach: waits for what is composed and for a save, not for another article") {
    var (r, next) = waiting("甲乙", 1)
    r.editor.add(.files([]))
    r.compose("zhong")
    next()("a")
    try equal(r.d.string, "甲乙")
    try expect(r.t.hasMarkedText(), "composing was ended")
    r.input.insertText("中", replacementRange: r.none)
    wait(10) { r.editor.arrivals.isEmpty }
    try equal(r.d.string, "甲\n\n![](a)\n\n中乙")
    (r, next) = waiting("甲", 1)
    r.editor.add(.files([]))
    r.editor.frozen = true
    next()("a")
    wait(0.3)
    try equal(r.d.string, "甲")
    r.editor.frozen = false
    wait(10) { r.editor.arrivals.isEmpty }
    try equal(r.d.string, "甲\n\n![](a)\n")
    (r, next) = waiting("甲", 1)
    r.editor.add(.files([]))
    r.editor.arrivals.clear()
    r.editor.load("乙丙")
    next()("a")
    wait(0.3)
    try equal(r.d.string, "乙丙")
  }
  check("attach: a name is written as everywhere else (corpus/names.json)") {
    struct Names: Decodable { struct One: Decodable { let name: String, now: String }; let names: [One] }
    let all = try JSONDecoder().decode(Names.self, from: Data(contentsOf: URL(fileURLWithPath: "native/editor/corpus/names.json"))).names
    try expect(all.count > 10, "no names")
    for n in all { try equal(attachedMarkdown(AttachedFile(name: n.name, image: true)), "![](\(n.now))") }
  }
  check("attach: into a cell") {
    var (r, next) = waiting(table, 0)
    let c = CellPlace(table: 3, row: 1, column: 1)
    r.editor.tables.go(c, all: false)
    r.cell.setSelectedRange(NSRange(location: 2, length: 0))
    r.editor.add(.files([]))
    next()("a|b", "c")
    try equal(r.d.string, table.replacingOccurrences(of: "二\\|三", with: "二\\|![](a%7Cb) ![](c)三"))
    try equal(r.cell.at, c)
    r.type("字")
    try equal(r.d.string, table.replacingOccurrences(of: "二\\|三", with: "二\\|![](a%7Cb) ![](c)字三"))
    try r.check("cell")
    // gone on to another cell and the body
    (r, next) = waiting(table, 0)
    r.editor.tables.go(c, all: false)
    r.editor.add(.files([]))
    r.editor.tables.go(CellPlace(table: 3, row: 0, column: 0), all: false)
    r.type("新")
    next()("a")
    try equal(r.d.string, table.replacingOccurrences(of: "甲", with: "新甲").replacingOccurrences(of: "二\\|三", with: "![](a)二\\|三"))
    try equal(r.cell.at, CellPlace(table: 3, row: 0, column: 0))
    r.editor.tables.go(c, all: false)
    r.editor.add(.files([]))
    r.go(0); r.type("头")
    next()("b")
    try expect(r.d.string.hasPrefix("头前\n") && r.d.string.contains("| ![](b)![](a)二\\|三 |"), r.d.string)
    try equal(r.editor.tables.active?.place, nil)
    try equal(r.t.place.selection.location, 1)
    // a cell the row hasn't got
    (r, next) = waiting("|H|I|\n|---|---|\n|a", 0)
    r.editor.tables.go(CellPlace(table: 0, row: 1, column: 1))
    r.editor.add(.files([])); next()("a")
    try equal(cells("|a| ![](a) |" as NSString).count, 2)
    try expect(r.d.string.hasSuffix("|a| ![](a) |"), r.d.string)
    try r.check("virtual")
  }
  check("attach: whatever is in the cell, the table stays one") {
    var g = Seeded(3), under = 0
    for round in 0..<400 {
      func words() -> String { (0..<Int.random(in: 0...4, using: &g)).map { _ in ["a", "`", "``", "\\", "\\|", "<br>", "[^1", "]", " ", "甲"].randomElement(using: &g)! }.joined() }
      let text = "|H|I|\n|---|---|\n|\(words())|\(words())" + (Bool.random(using: &g) ? "|" : "") + "\n|c|d|"
      let (r, next) = waiting(text, 0)
      guard case .table? = r.d.parsed.blocks.first?.kind, r.editor.tables.size(of: 0).columns == 2 else { continue }
      r.editor.tables.go(CellPlace(table: 0, row: 1, column: Int.random(in: 0...1, using: &g)), all: false)
      r.cell.setSelectedRange(NSRange(location: Int.random(in: 0...r.cell.string.utf16.count, using: &g), length: 0))
      let before = r.cell.string
      r.editor.add(.files([]))
      next()("x")
      let p = r.d.parsed
      try expect(p.blocks.first?.kind == .table && p.blocks[0].lines == 0..<4 && r.editor.tables.size(of: 0).columns == 2, "\(text) → \(r.d.string)")
      try expect(r.d.string.contains("![](x)"), r.d.string)
      if p.lines.count > 4 { under += 1; try expect(r.d.string.hasPrefix(text), "\(text) → \(r.d.string)") } else { try equal(r.cell.string.replacingOccurrences(of: "![](x)", with: ""), before, "round \(round) \(text)") }
    }
    print("attach: \(under) of 400 went under the table")
  }
  check("attach: many places changed at once meanwhile") {
    let r = Rig("甲\n中间\n甲", at: 3)
    var done: [([AttachedFile]) -> Void] = []
    r.editor.attach = { done.append($1) }
    let put = { () in
      r.editor.add(.files([]))
      return { done.removeFirst()([AttachedFile(name: "x.png", image: true)]) }
    }
    var land = put()
    func all(_ s: String, _ t: String) {
      r.editor.find(replace: true)
      r.editor.bar!.query.editor.selectAll(nil)
      r.editor.bar!.query.editor.insertText(s, replacementRange: r.none)
      r.editor.findReplaceAll(t)
    }
    all("甲", "甲甲")
    land()
    try equal(r.d.string, "甲甲\n中\n\n![](x.png)\n\n间\n甲甲")
    // back and forth again
    r.editor.load("甲\n中间\n甲")
    r.go(3)
    land = put()
    all("甲", "甲甲")
    r.undo()
    r.redo()
    r.undo()
    land()
    try equal(r.d.string, "甲\n中\n\n![](x.png)\n\n间\n甲")
    // the words around it are gone: where they were
    r.editor.load("甲\n中间\n甲")
    r.go(3)
    land = put()
    r.window.makeFirstResponder(r.t)
    r.go(2, 3)
    r.t.deleteBackward(nil)
    try equal(r.d.string, "甲\n甲")
    land()
    try equal(r.d.string, "甲\n\n![](x.png)\n\n甲")
  }
  check("attach: random typing meanwhile") {
    // the place is right when what was on both sides of it still is: marks stand there
    var g = Seeded(9)
    for round in 0..<120 {
      let half = (0..<Int.random(in: 1...12, using: &g)).map { _ in ["甲", "a", "a", "\n", "👨‍👩‍👧", "- "].randomElement(using: &g)! }
      let left = half.joined() + "«", right = "»" + half.reversed().joined()
      let (r, next) = waiting(left + right, left.utf16.count)
      r.editor.add(.files([]))
      for _ in 0..<Int.random(in: 1...8, using: &g) {
        let s = r.d.text, mark = s.range(of: "«»").location
        var at = Int.random(in: 0...s.length, using: &g)
        if at == mark + 1 { at = mark }
        r.go(at == s.length ? at : s.rangeOfComposedCharacterSequence(at: at).location)
        let to = r.t.place.selection.location
        switch Int.random(in: 0..<4, using: &g) {
        case 0 where to > 0 && to != mark + 1 && to != mark + 2: r.key(#selector(NSResponder.deleteBackward(_:)))
        case 1 where to != mark + 1: r.key(#selector(NSResponder.insertNewline(_:)))
        case 2: r.undo()
        default: r.type(["甲", "a", "👨‍👩‍👧"].randomElement(using: &g)!)
        }
        if r.d.text.range(of: "«»").location == NSNotFound { r.undo() }
      }
      guard r.d.text.range(of: "«»").location != NSNotFound else { continue }
      let want = r.d.string.replacingOccurrences(of: "«»", with: "«\n\n![](x)\n\n»")
      next()("x")
      try equal(r.d.string, want, "round \(round)")
      try r.check("round \(round)")
    }
  }
  check("attach: not left while something is being kept") {
    let b = Bridge()
    try expect(b.load(1, "甲"), "load")
    var finish: (([AttachedFile]) -> Void)?
    b.h.editor.attach = { _, done in finish = done }
    b.h.editor.add(.files([URL(fileURLWithPath: "/tmp/big.png")]))
    let froze = b.h.editor.freeze()
    try expect(!froze, "it was left")
    try expect(b.h.editor.text.isEditable, "nothing can be written meanwhile")
    finish?([AttachedFile(name: "big.png", image: true)])
    try expect(b.h.editor.freeze(), "it can't be left now")
    try equal(b.h.editor.document.string, "![](big.png)\n\n甲", "text")
  }
  check("bridge: what is still being kept, and giving it up") {
    let b = Bridge()
    try expect(b.load(1, "甲"), "load")
    said = []
    let add = { (n: String) -> UInt64 in
      b.h.editor.add(.files([URL(fileURLWithPath: "/tmp/\(n)")]))
      return UInt64(said.last!.split(separator: " ")[2])!
    }
    try equal(editorWaiting(b.p, 1), 0, "at first")
    let one = add("a.png")
    try equal(editorWaiting(b.p, 1), 1, "one")
    try equal(editorWaiting(b.p, 2), 0, "for another article")
    try expect(editorWants(b.p, one) && !editorWants(b.p, one + 1), "wanted")
    b.attached(one, [AttachedFile(name: "a.png", image: true)])
    try equal(editorWaiting(b.p, 1), 0, "written")
    try expect(!editorWants(b.p, one), "asked twice")
    let two = add("b.png")
    editorGiveUp(b.p, 2)
    try equal(editorWaiting(b.p, 1), 1, "given up for another article")
    editorGiveUp(b.p, 1)
    try equal(editorWaiting(b.p, 1), 0, "given up")
    try expect(!editorWants(b.p, two), "wanted after that")
    b.attached(two, [AttachedFile(name: "b.png", image: true)])
    try equal(b.h.editor.document.string, "![](a.png)\n\n甲", "text")
    try expect(b.h.editor.freeze(), "it can't be left")
  }
  check("bridge: attachments that aren't on this Mac") {
    let b = Bridge()
    try expect(b.load(1, "[r.pdf](r.pdf)"), "load")
    let given = Data(#"{"a.png":"/t/a.png","r.pdf":null}"#.utf8)
    given.withUnsafeBytes { editorFiles(b.p, 1, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
    try equal(b.h.editor.files, ["a.png": URL(fileURLWithPath: "/t/a.png")], "here")
    try equal(b.h.editor.missing, ["r.pdf"], "not here")
  }
  check("attach: a name's own marks, in a cell") {
    for name in ["a|b.png", "a\\b.png", "a`b`.png"] {
      let (r, next) = waiting("| H |\n| --- |\n| x |", 0)
      r.editor.tables.go(CellPlace(table: 0, row: 1, column: 0))
      r.editor.add(.files([]))
      next()(name)
      let names = r.d.parsed.lines[2].inlines.compactMap { i -> String? in if case .image(let n) = i.kind { n } else { nil } }
      try equal(names, [name], r.d.string)
    }
  }
  check("files: one that isn't on this Mac is an attachment all the same") {
    let r = Rig("见 [report.pdf](report.pdf) ![](a.png)\n\n![](a.png)")
    func runs(_ line: Int) -> [[NSAttributedString.Key: Any]] { r.t.styler.runs(r.d.parsed, line, Reveal()).0.map(\.attributes) }
    func red(_ line: Int) -> Bool { runs(line).contains { ($0[.foregroundColor] as? NSColor) == r.t.styler.theme.destructive } }
    r.editor.files = [:]
    try expect(red(0) && red(2), "a name nobody knows")
    // (as the web: its source)
    r.editor.missing = ["report.pdf", "a.png"]
    try equal(runs(0).compactMap { ($0[.pmLink] as? LinkMark)?.target }.first, .file("report.pdf"), "link")
    try expect(!red(0) && !red(2) && r.t.preview(2..<3) == nil, "a picture that is an attachment")
  }
  check("attach: several in place of one selection") {
    for first in [0,1] {
      let r = Rig("甲乙丙")
      r.go(1,1)
      var done: [([AttachedFile]) -> Void] = []
      r.editor.attach = { done.append($1) }
      r.editor.add(.files([])); r.editor.add(.files([]))
      for i in [first,1-first] { done[i]([AttachedFile(name: "\(i).png", image: true)]) }
      let s = r.d.text
      try equal(s as String, "甲\n\n![](0.png)\n\n![](1.png)\n\n丙", "first \(first)")
    }
  }
  check("bridge: the page's notes are seen through the article, and only while they are there") {
    let r = Rig("甲"), parent = NSView(frame: NSRect(x: 0, y: 0, width: 400, height: 300)), web = NSView(frame: parent.bounds)
    parent.addSubview(web)
    let h = EditorHost(web, r.editor)
    h.lay(NSRect(x: 100, y: 0, width: 300, height: 300))
    func shown(_ x: CGFloat, _ y: CGFloat) -> Bool { (h.layer?.mask as? CAShapeLayer)?.path?.contains(CGPoint(x: x, y: y), using: .evenOdd) ?? true }
    // (two that lie over each other, one of them partly beside the article)
    h.holes = [NSRect(x: 200, y: 200, width: 150, height: 60), NSRect(x: 190, y: 190, width: 40, height: 40)]
    try expect(!shown(210, 210) && !shown(195, 195) && !shown(290, 250) && shown(100, 100) && shown(210, 270), "the wrong place")
    h.lay(NSRect(x: 100, y: 0, width: 300, height: 400))
    try expect(shown(100, 390) && !shown(210, 210), "after another size")
    h.holes = []
    try expect(h.layer?.mask == nil && shown(210, 210), "still there")
  }
  check("bridge: only what is still being kept is given up") {
    let r = Rig("甲", at: 1), parent = NSView(), web = NSView()
    parent.addSubview(web)
    let h = EditorHost(web, r.editor)
    h.open = 1
    let p = Unmanaged.passUnretained(h).toOpaque()
    r.editor.add(.files([])); r.editor.add(.files([]))
    r.compose("ni")
    h.attached(1, [AttachedFile(name: "fast.png", image: true)])
    try equal(editorWaiting(p,1), 3)
    editorGiveUp(p,1)
    h.attached(2, [AttachedFile(name: "late.png", image: true)])
    try expect(r.editor.freeze(), "freeze after timeout")
    try expect(r.d.string.contains("fast.png") && !r.d.string.contains("late.png"), r.d.string)
  }
  check("files: whatever its case and however an accent is written") {
    let r = Rig("见 [a](e\u{301}.pdf) [b](p.pdf) [c](q.pdf) [d](R.pdf)")
    r.editor.files = ["é.pdf": URL(fileURLWithPath: "/t/a"), "P.pdf": URL(fileURLWithPath: "/t/b")]
    r.editor.missing = ["r.pdf"]
    func links() -> [LinkTarget] { r.t.styler.runs(r.d.parsed, 0, Reveal()).0.compactMap { ($0.attributes[.pmLink] as? LinkMark)?.target } }
    try equal(links(), [.file("e\u{301}.pdf"), .file("p.pdf"), .url("q.pdf"), .file("R.pdf")])
    // (asked again when there are others)
    r.editor.files = ["Q.pdf": URL(fileURLWithPath: "/t/c")]
    try equal(links(), [.url("e\u{301}.pdf"), .url("p.pdf"), .file("q.pdf"), .file("R.pdf")])
    r.editor.missing = []
    try equal(links().last, .url("R.pdf"))
  }
  check("files: a name means the same one everywhere (corpus/names.json)") {
    struct Table: Decodable { let asked: [[String?]] }
    let data = try Data(contentsOf: URL(fileURLWithPath: "native/editor/corpus/names.json"))
    let table = try JSONDecoder().decode(Table.self, from: data), names = (try JSONSerialization.jsonObject(with: data) as! NSDictionary)["files"] as! [NSString]
    // (each a picture of its own size, given as Rust does)
    let b = Bridge(), sizes = Dictionary(uniqueKeysWithValues: names.enumerated().map { ($1, NSSize(width: 10 + $0, height: 10)) })
    try expect(b.load(1, "甲"), "load")
    let given = try JSONSerialization.data(withJSONObject: Dictionary(uniqueKeysWithValues: names.map { ($0, Rig.png(sizes[$0]!).path) }) as NSDictionary)
    given.withUnsafeBytes { editorFiles(b.p, 1, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
    try equal(b.h.editor.files.count, names.count)
    for ask in table.asked { try equal(b.h.editor.text.drawings.size(ask[0]!), ask[1].map { sizes[$0 as NSString]! }, ask[0]!) }
  }
  check("files: one picture under two names") {
    let r = Rig("甲\n\n![](p.png)\n\n![](P.png)")
    r.editor.files = ["P.png": Rig.png(NSSize(width: 40, height: 30))]
    let d = r.t.drawings, told = d.arrived
    var came = Set<Drawings.Come>()
    d.arrived = { came.insert($0) }
    defer { d.arrived = told }
    try expect(d.image("p.png", width: 40) == nil && d.image("P.png", width: 40) == nil, "at once")
    wait(10) { came.count > 1 }
    try equal(came, [.file("p.png"), .file("P.png")])
    try expect(d.image("p.png", width: 40) != nil, "there")
  }
  check("attach: undone past the one that came after") {
    let r = Rig("A",at:1)
    r.editor.attach = { _,done in done([AttachedFile(name:"b.pdf",image:false)]) }
    r.editor.add(.files([]))
    let old = r.d.string
    try equal(old,"A\n\n[b.pdf](b.pdf)\n")
    r.go(1,r.d.text.length-1)
    r.t.insertText("",replacementRange:r.none)
    try equal(r.d.string,"A")
    r.editor.add(.files([]))
    try equal(r.d.string,old)
    r.undo()
    try equal(r.d.string,"A")
    r.undo()
    try equal(r.d.string,old)
  }
}
