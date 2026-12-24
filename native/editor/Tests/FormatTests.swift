// Every format on nothing selected, on words, on several lines, on what is so already, in a cell; read only, while composing; and
// a lot of them at random. ‹ › are the ends of the selection, ¦ the caret.
import AppKit

private func place(_ s: String) -> (text: String, r: NSRange) {
  let n = s as NSString, caret = n.range(of: "¦")
  if caret.length > 0 { return (n.replacingCharacters(in: caret, with: ""), NSRange(location: caret.location, length: 0)) }
  let a = n.range(of: "‹"), b = n.range(of: "›")
  return (s.replacingOccurrences(of: "‹", with: "").replacingOccurrences(of: "›", with: ""), NSRange(location: a.location, length: b.location - a.location - 1))
}
private func shown(_ d: EditorDocument, _ p: Place) -> String {
  let t = NSMutableString(string: d.string), r = p.selection
  if r.length > 0 { t.insert("›", at: NSMaxRange(r)) }
  t.insert(r.length > 0 ? "‹" : "¦", at: r.location)
  return t as String
}
/// The cell `r` is in, if it is in one.
private func cellAt(_ p: ParsedText, _ r: NSRange) -> CellPlace? {
  let i = p.lineIndex(at: r.location), at = r.location - p.starts[i]
  guard case .tableRow = p.lines[i].kind, let b = p.lines[i].block else { return nil }
  let first = p.blocks[b].lines.lowerBound, all = cells(p.string.substring(with: p.lineRange(i)) as NSString)
  guard let c = all.firstIndex(where: { at >= $0.location && at <= NSMaxRange($0) }) else { return nil }
  return CellPlace(table: p.starts[first], row: i == first ? 0 : i - first - 1, column: c)
}
private func rig(_ s: String) -> Rig {
  let (text, at) = place(s), r = Rig(text, at: 0)
  r.t.go(Place(selection: at, cell: cellAt(r.d.parsed, at)))
  r.d.history.cut()
  return r
}
private func press(_ r: Rig, _ c: String, _ f: NSEvent.ModifierFlags, _ code: UInt16 = 0) {
  let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: f, timestamp: 0, windowNumber: r.window.windowNumber, context: nil, characters: c, charactersIgnoringModifiers: c, isARepeat: false, keyCode: code)!
  r.window.firstResponder!.keyDown(with: e)
}
/// Done, looked at, taken back, done again. `want` nil: nothing happens.
private func run(_ was: String, _ f: Format, _ want: String?) throws {
  let r = rig(was), text = r.d.string, before = r.t.caret, input = r.window.firstResponder, what = "\(f) on \(was.debugDescription)", revision = r.d.revision
  try equal(shown(r.d, before), was, "\(what): where it starts")
  r.editor.format(f)
  try equal(shown(r.d, r.t.caret), want ?? was, what)
  try r.check(what)
  if r.d.revision == revision { return }
  if r.t.caret.cell != nil || before.cell == nil && r.t.caret.cell == nil { try expect(r.window.firstResponder === input || before.cell == nil && r.t.caret.cell != nil, "\(what): the keyboard went away") }
  let now = r.d.string, there = r.t.caret
  r.undo()
  try equal(r.d.string, text, "\(what): taken back")
  try equal(r.t.caret, before, "\(what): the selection is back")
  try r.check("\(what): taken back")
  r.redo()
  try equal(r.d.string, now, "\(what): again")
  try equal(r.t.caret.selection, there.selection, "\(what): the selection, again")
  try r.check("\(what): again")
}

func registerFormatTests() {
  check("format: marks round words, and off again") {
    for (was, f, want) in [
      ("甲‹乙›丙", .bold, "甲**‹乙›**丙"), ("甲**‹乙›**丙", .bold, "甲‹乙›丙"), ("甲‹**乙**›丙", .bold, "甲‹乙›丙"), ("甲‹乙›丙", .italic, "甲*‹乙›*丙"), ("甲*‹乙›*丙", .italic, "甲‹乙›丙"),
      ("甲‹乙›丙", .underline, "甲~‹乙›~丙"), ("甲‹~乙~›丙", .underline, "甲‹乙›丙"), ("甲‹乙›丙", .strike, "甲~~‹乙›~~丙"), ("甲~~‹乙›~~丙", .strike, "甲‹乙›丙"),
      ("甲‹乙›丙", .code, "甲`‹乙›`丙"), ("甲`‹乙›`丙", .code, "甲‹乙›丙"), ("甲‹乙`丙›丁", .code, "甲``‹乙`丙›``丁"), ("甲‹乙›丙", .highlight(""), "甲==‹乙›==丙"), ("甲==‹乙›==丙", .highlight(""), "甲‹乙›丙"),
      ("甲‹乙›丙", .highlight("🟢"), "甲==🟢‹乙›==丙"), ("甲==🟢‹乙›==丙", .highlight("🟢"), "甲‹乙›丙"), ("甲==🟢‹乙›==丙", .highlight("🔴"), "甲==🔴‹乙›==丙"), ("甲==🟢乙‹丙›==丁", .highlight(""), "甲==🟢乙====‹丙›==丁"),
      ("甲‹乙›丙", .link, "甲[‹乙›](https://)丙"), ("甲[‹乙›](https://)丙", .link, "甲‹乙›丙"), ("甲‹[乙]›丙", .link, "甲[‹\\[乙\\]›](https://)丙"), ("甲‹乙›丙", .wiki, "甲[[‹乙›]]丙"), ("甲[[‹乙›]]丙", .wiki, "甲‹乙›丙"),
      // the spaces at its ends stay outside
      ("甲‹ 乙 ›丙", .bold, "甲 **‹乙›** 丙"),
      // `*` is no half of `**`, `~` none of `~~`
      ("**‹乙›**", .italic, "**_‹乙›_**"), ("**_‹乙›_**", .italic, "**‹乙›**"), ("**_‹乙›_**", .bold, "_‹乙›_"), ("**‹甲乙›**", .strike, "**~~‹甲乙›~~**"), ("~~甲‹乙›丙~~", .underline, "~~甲~‹乙›~丙~~"),
      // some of what is so: the rest stays so
      ("**甲‹乙›丙**", .bold, "**甲**‹乙›**丙**"), ("**甲‹乙›**", .bold, "**甲**‹乙›"), ("**甲 ‹乙› 丙**", .bold, "**甲** ‹乙› **丙**"),
      // more than what is so: all of it, in one
      ("甲 **乙‹丙** 丁›戊", .bold, "甲 **乙‹丙 丁›**戊"), ("‹甲 **乙** 丙›", .bold, "**‹甲 乙 丙›**"), ("**甲**‹乙›", .bold, "**甲‹乙›**"),
      // half of something else
      ("**甲 ‹乙** 丙›丁", .italic, "**甲 _‹乙_** *丙›*丁"), ("**甲‹乙** 丙›", .italic, nil), ("**甲‹乙** 丙›", .underline, "**甲~‹乙~** ~丙›~"), ("甲 ‹乙 **丙**›", .italic, "甲 _‹乙 **丙**›_"), ("‹甲 `乙`› 丙", .bold, "**‹甲 `乙`›** 丙"), ("甲‹乙 `丙›丁`", .bold, "甲**‹乙 `丙›丁`**"),
      ("`甲‹乙›丙`", .bold, nil), ("‹ ›甲", .bold, nil), ("$x‹y›z$", .bold, nil),
    ] as [(String, Format, String?)] { try run(was, f, want) }
  }
  check("format: the caret alone") {
    for (was, f, want) in [
      ("甲¦", .bold, "甲**¦**"), ("甲**¦**", .bold, "甲¦"), ("**¦**", .bold, "¦"), ("**¦**", .italic, "**_¦_**"), ("**_¦_**", .bold, "_¦_"), ("甲**_¦_**", .italic, "甲**¦**"), ("**==¦==**", .bold, "==¦=="),
      ("甲¦", .italic, "甲*¦*"), ("甲¦", .underline, "甲~¦~"), ("甲¦", .strike, "甲~~¦~~"), ("甲¦", .code, "甲`¦`"), ("甲`¦`", .code, "甲¦"), ("甲¦", .highlight("🟢"), "甲==🟢¦=="), ("甲==🟢¦==", .highlight("🟢"), "甲¦"),
      ("甲¦", .link, "甲[¦](https://)"), ("甲¦", .wiki, "甲[[¦]]"), ("- ¦", .bold, "- **¦**"), ("## ¦", .bold, "## **¦**"), ("甲\n\n乙¦", .highlight(""), "甲\n\n乙==¦=="),
      // out of it at its ends, two of it in the middle
      ("**甲¦** 乙", .bold, "**甲**¦ 乙"), ("**¦甲** 乙", .bold, "¦**甲** 乙"), ("**甲¦乙**", .bold, "**甲**¦**乙**"), ("**甲**¦**乙**", .bold, "**甲¦乙**"), ("**甲 ¦乙**", .bold, "**甲** ¦**乙**"),
      ("`甲¦乙`", .bold, nil), ("```\n甲¦\n```", .bold, nil),
    ] as [(String, Format, String?)] { try run(was, f, want) }
    let r = rig("**甲¦** 乙")
    try expect(r.editor.isOn(.bold), "in it")
    r.editor.format(.bold)
    try expect(!r.editor.isOn(.bold), "out of it")
    r.type("字")
    try equal(r.d.string, "**甲**字 乙")
    let s = rig("¦")
    for f in [Format.bold, .italic] { s.editor.format(f); try expect(s.editor.isOn(f), "\(f)") }
    s.type("字")
    try equal(s.d.string, "**_字_**")
    s.editor.format(.bold)
    s.type("后")
    try equal(s.d.string, "**_字_**后")
  }
  check("format: an empty pair leaves its line what it was") {
    let x = "\u{A0}"
    for (was, f, want) in [
      // `~~~~` is a fence, all under it code; `****`, `* **`, `* ****` are rules
      ("¦", .strike, "~~‹\(x)›~~"), ("¦\n甲", .strike, "~~‹\(x)›~~\n甲"), ("甲\n¦", .strike, "甲\n~~‹\(x)›~~"), ("¦", .bold, "**‹\(x)›**"), ("甲\n¦\n乙", .bold, "甲\n**‹\(x)›**\n乙"), ("* ¦", .bold, "* __¦__"), ("* ¦", .italic, "* _¦_"), ("> ¦", .bold, "> **‹\(x)›**"), ("> ¦", .strike, "> ~~¦~~"),
      ("**_¦_**", .italic, "**‹\(x)›**"), ("~¦~", .underline, "¦"),
      // pressed again: gone; another: round it
      ("~~‹\(x)›~~", .strike, "¦"), ("**‹\(x)›**", .bold, "¦"), ("甲\n~~‹\(x)›~~\n乙", .strike, "甲\n¦\n乙"), ("**‹\(x)›**", .italic, "**_¦_**"),
      // (written so before, or its words deleted)
      ("~~¦~~", .strike, "¦"), ("~~¦~~\n甲", .strike, "¦\n甲"),
      // these are nothing else
      ("¦", .highlight(""), "==¦=="), ("¦", .underline, "~¦~"), ("¦", .italic, "*¦*"), ("¦", .code, "`¦`"), ("¦", .wiki, "[[¦]]"), ("¦", .link, "[¦](https://)"), ("- ¦", .strike, "- ~~¦~~"),
    ] as [(String, Format, String?)] { try run(was, f, want) }
    for was in ["¦", "¦\n甲", "甲\n¦", "- ¦", "* ¦", "+ ¦", "1. ¦", "- [ ] ¦", "> ¦", "> * ¦", "# ¦", "  ¦", "[^1]: ¦", "> [!NOTE]\n> ¦"] {
      for f in [Format.bold, .italic, .underline, .strike, .code, .highlight(""), .highlight("🟢"), .link, .wiki] {
        let r = rig(was), i = r.d.parsed.lineIndex(at: r.t.caret.selection.location), what = "\(f) at \(was.debugDescription)"
        func kinds(_ p: ParsedText) -> [Line.Kind] { p.lines.map { $0.kind == .blank ? .paragraph : $0.kind } }
        let kind = kinds(r.d.parsed)
        r.editor.format(f)
        try equal(kinds(r.d.parsed), kind, "\(what): \(r.d.string.debugDescription)")
        try expect(r.editor.isOn(f), "\(what) isn't on: \(shown(r.d, r.t.caret).debugDescription)")
        r.type("字")
        try expect(!r.d.string.contains(x) && r.d.string.contains("字") && kinds(r.d.parsed)[i] == kind[i] && r.editor.isOn(f), "\(what), written in: \(r.d.string.debugDescription)")
        r.undo()
        r.undo()
        try equal(shown(r.d, r.t.caret), was, "\(what), taken back")
        // deleting it, the marks don't stay to be a fence
        r.editor.format(f)
        if r.t.caret.selection.length > 0 {
          r.t.deleteBackward(nil)
          try equal(shown(r.d, r.t.caret), was, "\(what), deleted")
          r.editor.format(f)
        }
        r.compose("zi")
        try expect(r.t.hasMarkedText(), "\(what): not composing")
        r.t.endComposing()
        try expect(!r.d.string.contains(x) && kinds(r.d.parsed)[i] == kind[i], "\(what), composed in: \(r.d.string.debugDescription)")
        try r.check(what)
      }
    }
    // a bracket typed there is only that
    let r = rig("¦")
    r.editor.format(.strike)
    r.type("（")
    try equal(r.d.string, "~~（~~")
  }
  check("format: what stands between an empty pair goes with it, by whatever takes it out") {
    let x = "\u{A0}"
    let ways: [(String, (Rig) -> Void)] = [
      ("⌫", { $0.key(#selector(NSResponder.deleteBackward(_:))) }), ("⌦", { $0.key(#selector(NSResponder.deleteForward(_:))) }), ("⌥⌫", { $0.key(#selector(NSResponder.deleteWordBackward(_:))) }), ("⌥⌦", { $0.key(#selector(NSResponder.deleteWordForward(_:))) }),
      ("⌘⌫", { $0.key(#selector(NSResponder.deleteToBeginningOfLine(_:))) }), ("⌃K", { $0.key(#selector(NSResponder.deleteToEndOfParagraph(_:))) }), ("删除", { $0.t.delete(nil) }), ("⌘X", { $0.t.cut(nil) }), ("the system", { $0.t.insertText("", replacementRange: $0.none) }),
      ("the system, by its place", { let r = $0.t.selectedRange(); $0.t.insertText("", replacementRange: r) }), ("⌫ from behind it", { r in r.go(NSMaxRange(r.t.caret.selection)); r.key(#selector(NSResponder.deleteBackward(_:))) }), ("⌦ before it", { r in r.go(r.t.caret.selection.location); r.key(#selector(NSResponder.deleteForward(_:))) }),
    ]
    for (was, f) in [("¦\n后\n\n# 题", Format.strike), ("前\n¦\n后", .bold), ("> ¦\n后", .bold)] {
      for (name, act) in ways {
        let r = rig(was), what = "\(name), \(f) at \(was.debugDescription)"
        r.board("别的")
        r.editor.format(f)
        try equal(r.d.text.substring(with: r.t.caret.selection), x, what)
        let full = r.d.string
        act(r)
        try equal(shown(r.d, r.t.caret), was, what)
        if name == "⌘X" { try equal(r.t.board.string(forType: .string), "别的", "\(what): the clipboard") }
        try r.check(what)
        r.undo()
        try equal(r.d.string, full, "\(what), taken back")
        r.redo()
        try equal(shown(r.d, r.t.caret), was, "\(what), again")
        try r.check("\(what), again")
      }
      // dragged off
      do {
        let r = rig(was + "\n末"), what = "dragged, \(f) at \(was.debugDescription)"
        r.editor.format(f)
        try expect(r.t.move(r.t.caret.selection, cell: nil, to: Landing(at: r.d.text.length), copy: false), what)
        try expect(r.d.string.hasPrefix(was.replacingOccurrences(of: "¦", with: "") + "\n末"), "\(what): \(r.d.string.debugDescription)")
        try r.check(what)
      }
      // looked for and replaced by nothing
      for all in [false, true] {
        let r = rig(was), what = "replaced, \(f) at \(was.debugDescription)"
        r.editor.format(f)
        let kinds = r.d.parsed.lines.map(\.kind)
        r.editor.find(replace: true)
        r.editor.findChanged(x)
        if all { r.editor.findReplaceAll("") } else { r.editor.findReplace("") }
        try expect(r.d.parsed.lines.map(\.kind) == kinds || !r.d.string.contains("~~~~") && !r.d.string.contains("****"), "\(what): \(r.d.string.debugDescription)")
        try r.check(what)
      }
    }
  }
  check("format: a no-break space somebody wrote is only that") {
    let x = "\u{A0}"
    for was in ["```\n~~‹\(x)›~~\n```", "```\n**‹\(x)›**\n```\n后", "`~~‹\(x)›~~`", "甲 `**‹\(x)›**` 乙", "$$\n~~‹\(x)›~~\n$$", "$**‹\(x)›**$", "| ~~‹\(x)›~~ | 乙 |\n| --- | --- |", "`‹\(x)›`"] {
      let at = place(was)
      for key in [#selector(NSResponder.deleteBackward(_:)), #selector(NSResponder.deleteForward(_:)), #selector(NSText.cut(_:))] {
        let r = rig(was)
        r.key(key)
        try equal(r.d.string, (at.text as NSString).replacingCharacters(in: at.r, with: ""), "\(key) in \(was.debugDescription)")
        try r.check(was)
      }
      let r = rig(was)
      if r.t.caret.cell == nil {
        r.type("（")
        try expect(r.d.string.contains("（\(x)）"), "a bracket round it: \(r.d.string.debugDescription)")
      }
    }
  }
  check("format: a cell of hundreds of lines doesn't hold up the bar") {
    for (what, word) in [("one can be", "甲乙"), ("none can be", "[甲](b)"), ("so already", "[[甲]]")] {
      let words = Array(repeating: word, count: 500).joined(separator: "<br>"), p = ParsedText("| \(words) |\n| --- |"), at = Place(selection: NSRange(location: 2, length: words.utf16.count), cell: CellPlace(table: 0, row: 0, column: 0))
      let from = Date()
      for _ in 0..<5 { _ = formattable(p, at, .wiki) }
      let each = Date().timeIntervalSince(from) / 5
      if ProcessInfo.processInfo.environment["PM_TIMES"] != nil { print("\(what): \((each * 10000).rounded() / 10) ms") }
      try expect(each < 0.1, "\(what): \(each * 1000) ms")
    }
  }
  check("format: a cell of hundreds of lines made so at once") {
    // (as the keys do it: the text, the view, taken back, done again)
    for (what, word) in [("words", "甲乙"), ("links", "[甲](b)"), ("柚子链接", "[[甲]]"), ("bold", "**甲**"), ("all sorts", "甲 `x` *乙* \\| 丙"), ("lone marks", "甲_乙 [1] 3 * 4 = 5 $ ~ 丙")] {
      let text = "| \(Array(repeating: word, count: 500).joined(separator: "<br>")) | 乙 |\n| --- | --- |\n| 1 | 2 |"
      for f in [Format.bold, .wiki, .code, .highlight("")] {
        let r = Rig(text)
        r.editor.tables.go(CellPlace(table: 0, row: 0, column: 0))
        // (this thread's own: other programs have the machine too)
        func time(_ run: () -> Void) -> Double { let from = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID); run(); return Double(clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) - from) / 1e9 }
        let made = time { r.editor.format(f) }, now = r.d.string, back = time { r.undo() }, again = time { r.redo() }
        try expect((now == text) == (what == "links" && f == .wiki) && same(r.d.string, now), "\(what), \(f)")
        if ProcessInfo.processInfo.environment["PM_TIMES"] != nil { print("\(what), \(f): " + [made, back, again].map { "\(Int($0 * 1000)) ms" }.joined(separator: ", ")) }
        // (these are built without the optimizer, the app takes a third of it)
        try expect(made < 1.5, "\(what), \(f): \(made) s")
      }
    }
  }
  check("format: a cell's lines at once are what one after the other gives") {
    let bits = ["甲", "乙丙", " ", "a", "_", "*", "**", "~", "~~", "==", "=", "$", "`", "``", "[", "]", "[[", "]]", "(", ")", "](b)", "\\", "\\|", "\\`", "#", "#签", "🟢", "<", "https://a.b", "5", "!", "[^1]", "\""]
    let whole = ["**甲**", "*甲*", "~~甲~~", "~甲~", "==甲==", "==🟢甲==", "`甲`", "$x$", "[甲](b)", "[甲](b(c))", "[甲](b \"c\")", "![](a.png)", "[[甲]]", "[[甲\\|乙]]", "<https://a.b>", ":pm-star:", "**甲*乙*丙**", "\\*", "甲_乙", "[1]"]
    let breaks = ["<br>", "<br>", "<br>", "<br/>", "<BR >"], formats = [Format.bold, .italic, .underline, .strike, .code, .highlight(""), .highlight("🟢"), .link, .wiki]
    var g = Seeded(7), at = (once: 0, all: 0)
    func one<T>(_ a: [T]) -> T { a[Int.random(in: 0..<a.count, using: &g)] }
    for turn in 0..<6000 {
      // (half of them with nothing that waits for anything)
      let tame = turn % 2 == 0
      func line() -> String { (0..<Int.random(in: 0...3, using: &g)).map { _ in tame || one([true, false]) ? one(whole + ["甲", "乙 丙", " "]) : one(bits) }.joined() }
      func cell(_ n: Int) -> String { var s = line(); for _ in 1..<max(2, n) { s += one(breaks) + line() }; return s }
      let row = "| " + (one([true, false, false]) ? line() : "前") + " | " + cell(Int.random(in: 2...5, using: &g)) + " | " + (one([true, false, false]) ? line() : "后") + one([" |", " |", ""])
      let p = ParsedText(row + "\n| --- | --- | --- |\n| 1 | 2 | 3 |")
      guard p.lines[0].block != nil, case let all = cells(row as NSString), all.count == 3 else { continue }
      let words = CellSpot(row as NSString, 1).words, n = CellText((row as NSString).substring(with: words))
      if words.length == 0 { continue }
      var (a, b) = (0, n.at.count - 1)
      if one([true, false]) { a = Int.random(in: 0...b, using: &g); b = Int.random(in: a...b, using: &g) }
      let place = Place(selection: NSRange(location: words.location + n.at[a], length: n.at[b] - n.at[a]), cell: CellPlace(table: 0, row: 0, column: 1)), f = one(formats)
      let once = markingCell(p, place, f), slow = markingCell(p, place, f, slow: true)
      at.all += 1
      if slow != nil { at.once += 1 }
      try expect(once == slow, "turn \(turn), \(f) on \(row.debugDescription), \(place.selection):\n    \(String(describing: once))\n    \(String(describing: slow))")
    }
    try expect(at.once > 2000, "only \(at) did anything")
  }
  check("format: a link names the words it is made of, or isn't made") {
    for (was, want) in [("‹甲|乙›", "[[‹甲\\|乙›]]"), ("‹甲]]乙›", "[[‹甲\\]\\]乙›]]"), ("‹甲[1]›", "[[‹甲\\[1\\]›]]"), ("‹甲\n乙›", "[[‹甲]]\n[[乙›]]")] {
      let r = rig(was), names = shown(r.d, r.t.caret).filter { $0 != "‹" && $0 != "›" }.components(separatedBy: "\n"), can = r.editor.canFormat(.wiki), text = r.d.string
      r.editor.format(.wiki)
      try expect(can == (r.d.string != text), "\(was): can \(can), \(r.d.string)")
      let got = r.d.parsed.lines.flatMap(\.inlines).compactMap { i -> String? in if case .wiki(let t, nil) = i.kind { return t }; return nil }
      try expect(can, "\(was) can't be one")
      if can { try equal(got, names, was); try equal(shown(r.d, r.t.caret), want) }
      try r.check(was)
    }
    try expect(rig("‹甲|乙›").editor.canFormat(.wiki), "a bar in it")
    for was in ["| ‹甲\\|乙› |\n| --- |", "| ‹甲[1]› |\n| --- |"] {
      let r = rig(was), can = r.editor.canFormat(.wiki), text = r.d.string
      r.editor.format(.wiki)
      try expect(can == (r.d.string != text), "\(was): can \(can), \(r.d.string)")
      let got = r.d.parsed.lines.flatMap(\.inlines).compactMap { i -> String? in if case .wiki(let t, nil) = i.kind { return t }; return nil }
      try expect(can, "\(was) can't be one")
      if can { try equal(got, [was.contains("[1]") ? "甲[1]" : "甲|乙"], r.d.string) }
      try r.check(was)
    }
  }
  check("format: marks on several lines") {
    for (was, f, want) in [
      ("‹甲\n\n- 乙\n# 丙\n> 丁 ›", .bold, "**‹甲**\n\n- **乙**\n# **丙**\n> **丁›** "), ("‹**甲**\n- 乙›", .bold, "‹**甲**\n- **乙›**"), ("**‹甲**\n- **乙›**", .bold, "‹甲\n- 乙›"),
      ("甲‹乙\n```\n码\n```\n丙›丁", .italic, "甲*‹乙*\n```\n码\n```\n*丙›*丁"), ("- [ ] ‹甲\n1. 乙›", .highlight("🟢"), "- [ ] ==🟢‹甲==\n1. ==🟢乙›=="), ("‹甲\n›乙", .strike, "~~‹甲›~~\n乙"),
      ("‹甲\n| a | b |\n| --- | --- |\n| c | d |\n乙›", .bold, "**‹甲**\n| a | b |\n| --- | --- |\n| c | d |\n**乙›**"),
    ] as [(String, Format, String?)] { try run(was, f, want) }
  }
  check("format: headings, lists, quotes") {
    for (was, f, want) in [
      ("甲¦乙", .heading(2), "## 甲¦乙"), ("## 甲¦乙", .heading(2), "甲¦乙"), ("## 甲¦乙", .heading(3), "### 甲¦乙"), ("## 甲¦", .heading(0), "甲¦"), ("甲¦", .heading(0), nil), ("¦", .heading(1), "# ¦"), ("- 甲¦", .heading(0), nil),
      ("- 甲¦", .heading(1), "# 甲¦"), ("  - [x] 甲¦", .heading(1), "# 甲¦"), ("3. 甲¦", .heading(1), "# 甲¦"), ("> 甲¦", .heading(1), "# 甲¦"), ("# 甲¦", .list, "- 甲¦"), ("# 甲¦", .quote, "> 甲¦"), ("- 甲¦", .quote, "> 甲¦"), ("> 甲¦", .list, "- 甲¦"),
      ("甲¦", .list, "- 甲¦"), ("- 甲¦", .list, "甲¦"), ("甲¦", .task, "- [ ] 甲¦"), ("- 甲¦", .task, "- [ ] 甲¦"), ("- [x] 甲¦", .task, "甲¦"), ("- [ ] 甲¦", .list, "- 甲¦"), ("甲¦", .quote, "> 甲¦"), ("> 甲¦", .quote, "甲¦"), ("¦", .list, "- ¦"),
      ("‹甲\n\n乙›", .ordered, "1. ‹甲\n\n2. 乙›"), ("1. ‹甲\n2. 乙›", .ordered, "‹甲\n乙›"), ("‹- 甲\n  - 乙\n- 丙›", .ordered, "1. ‹甲\n  1. 乙\n2. 丙›"), ("‹- 甲\n乙›", .list, "‹- 甲\n- 乙›"), ("1. 甲\n乙¦\n5. 丙", .ordered, "1. 甲\n2. 乙¦\n3. 丙"),
      ("‹甲\n›乙", .quote, "> ‹甲\n›乙"), ("> # 甲¦", .heading(2), "> ## 甲¦"), ("> - 甲¦", .list, "> 甲¦"), ("> - 甲¦", .quote, "- 甲¦"), ("> [!NOTE] 甲¦", .quote, "甲¦"),
      ("```\n甲¦\n```", .heading(1), nil), ("$$\n甲¦\n$$", .list, nil), ("‹甲\n```\n码\n```›", .heading(1), "# ‹甲\n```\n码\n```›"), ("[^1]: 甲¦", .heading(1), nil),
    ] as [(String, Format, String?)] { try run(was, f, want) }
  }
  check("format: blocks") {
    for (was, f, want) in [
      ("甲¦\n乙", .math, "甲\n$$\n¦E = mc^2\n$$\n乙"), ("甲\n¦", .math, "甲\n$$\n¦E = mc^2\n$$"), ("甲¦\n乙", .diagram, "甲\n```mermaid\n¦flowchart LR\n  开始 --> 结束\n```\n乙"),
      ("甲¦\n乙", .table, "甲\n| ¦ |  |\n| --- | --- |\n|  |  |\n乙"), ("甲¦\n乙", .rule, "甲\n---\n¦\n乙"), ("甲¦\n乙", .callout("tip"), "甲\n> [!TIP]\n> ¦\n乙"), ("> 甲¦\n乙", .callout("note"), "> 甲\n\n> [!NOTE]\n> ¦\n乙"), ("¦\n> 甲", .callout("note"), "> [!NOTE]\n> ¦\n\n> 甲"),
      ("¦", .codeBlock, "```\n¦\n```"), ("甲¦\n乙", .codeBlock, "```\n甲¦\n```\n乙"), ("‹甲\n乙›\n丙", .codeBlock, "```\n甲\n乙¦\n```\n丙"), ("```\n甲¦\n```", .codeBlock, nil), ("```\n甲¦\n```\n乙", .rule, "```\n甲\n```\n---\n¦\n乙"),
      ("‹甲\n```\n乙\n```›", .codeBlock, "````\n甲\n```\n乙\n```¦\n````"),
      ("甲¦乙\n丙", .footnote, "甲[^1]乙\n丙\n\n[^1]: ¦"), ("甲[^3]¦\n\n[^3]: 乙\n", .footnote, "甲[^3][^4]\n\n[^3]: 乙\n[^4]: ¦"), ("甲¦", .footnote, "甲[^1]\n\n[^1]: ¦"), ("甲\n¦", .footnote, "甲\n[^1]\n\n[^1]: ¦"), ("¦", .footnote, "[^1]\n\n[^1]: ¦"), ("甲¦\n", .footnote, "甲[^1]\n\n[^1]: ¦"), ("> ¦", .footnote, "> [^1]\n\n[^1]: ¦"), ("`甲¦乙`丙", .footnote, "`甲乙`[^1]丙\n\n[^1]: ¦"),
      // an empty line there already, or another note: none more
      ("甲¦\n\n", .footnote, "甲[^1]\n\n[^1]: ¦"), ("甲¦\n  ", .footnote, "甲[^1]\n  \n[^1]: ¦"), ("甲\n¦\n", .footnote, "甲\n[^1]\n\n[^1]: ¦"), ("甲¦\n\n[^1]: 乙", .footnote, "甲[^2]\n\n[^1]: 乙\n[^2]: ¦"), ("[^1]: 甲¦", .footnote, "[^1]: 甲[^2]\n[^2]: ¦"), ("甲¦\n> ", .footnote, "甲[^1]\n> \n\n[^1]: ¦"), ("甲¦\n```\n码\n```", .footnote, "甲[^1]\n```\n码\n```\n\n[^1]: ¦"), ("```\n甲¦\n```", .footnote, nil),
      ("甲‹乙›丙", .insert(":pm-cat:"), "甲:pm-cat:¦丙"), ("甲¦", .insert("[[乙|丙]]"), "甲[[乙|丙]]¦"),
    ] as [(String, Format, String?)] { try run(was, f, want) }
  }
  check("format: a box is made another kind, not one more") {
    for (was, k, want) in [
      ("甲\n> [!NOTE]\n> 乙¦丙\n丁", "tip", "甲\n> [!TIP]\n> 乙¦丙\n丁"), ("> [!tip]- 甲¦\n> - 乙", "important", "> [!IMPORTANT]- 甲¦\n> - 乙"), ("> [!NOTE] ‹甲\n> 乙›\n丙", "caution", "> [!CAUTION] ‹甲\n> 乙›\n丙"), ("> [!IMPORTANT]\n> ‹甲\n›丙", "tip", "> [!TIP]\n> ‹甲\n›丙"),
      ("¦> [!WARNING]\n> 甲", "tip", "¦> [!TIP]\n> 甲"), (">[!NOTE]\n>\n> 甲¦\n\n> [!NOTE]\n> 乙", "tip", ">[!TIP]\n>\n> 甲¦\n\n> [!NOTE]\n> 乙"),
      // with code, a formula, another quote in it
      ("> [!NOTE]\n> ```\n> 甲¦\n> ```", "tip", "> [!TIP]\n> ```\n> 甲¦\n> ```"), ("> [!NOTE]\n> > 甲¦", "tip", "> [!TIP]\n> > 甲¦"),
      // the same one, lower case or not
      ("> [!NOTE]\n> 甲¦", "note", nil), ("> [!note] 甲¦", "note", nil), ("> [!NOTE]\n> ‹甲\n›乙", "note", nil),
      // in none, or only partly in one: a new one
      ("> 甲¦", "tip", "> 甲\n\n> [!TIP]\n> ¦"), ("> [!NOTE]\n> ‹甲\n乙›", "tip", "> [!NOTE]\n> 甲\n乙\n> [!TIP]\n> ¦"),
    ] as [(String, String, String?)] { try run(was, .callout(k), want) }
    // the row of what it is is marked, for all that is selected
    for (was, on) in [("> [!NOTE]\n> 甲¦", "note"), ("> [!note]\n> ‹甲\n›乙", "note"), ("> [!TIP] ¦", "tip"), ("> [!TIP]\n> ‹甲\n乙›", nil), ("‹甲\n> [!TIP]\n> 乙›", nil), ("> 甲¦", nil), ("甲¦", nil)] as [(String, String?)] {
      let r = rig(was)
      for (_, k) in FormatMenus.callouts {
        try equal(r.editor.isOn(.callout(k)), k == on, "\(k) at \(was.debugDescription)")
        try expect(r.editor.canFormat(.callout(k)), "\(k) at \(was.debugDescription)")
      }
    }
    // composed in it: that is written first
    let r = rig("> [!NOTE]\n> 甲¦")
    r.compose("wen")
    r.editor.format(.callout("tip"))
    try equal(shown(r.d, r.t.caret), "> [!TIP]\n> 甲wen¦")
    try r.check("composed")
    r.undo()
    try equal(r.d.string, "> [!NOTE]\n> 甲wen")
  }
  check("format: a new table is empty, its head too, and is written in from there") {
    let r = rig("甲¦")
    press(r, "t", [.command, .option], 17)
    try equal(shown(r.d, r.t.caret), "甲\n| ¦ |  |\n| --- | --- |\n|  |  |")
    try equal(r.t.caret.cell, CellPlace(table: 2, row: 0, column: 0))
    try expect(r.window.firstResponder === r.cell, "the keyboard is in it")
    try equal(r.editor.tables.grids[0].shape.words, [["", ""], ["", ""]])
    r.type("名")
    r.key(#selector(NSResponder.insertTab(_:)))
    r.word("shu", "数")
    try equal(r.d.string, "甲\n| 名 | 数 |\n| --- | --- |\n|  |  |")
    try r.check("written in")
    for _ in 0..<3 { r.undo() }
    try equal(shown(r.d, r.t.caret), "甲¦")
  }
  check("format: in a table") {
    let rest = "\n| --- | --- |\n| 丙 | 丁 |", table = { (s: String) in s + rest }
    for (was, f, want) in [
      ("| ‹甲› | 乙 |", .bold, "| **‹甲›** | 乙 |"), ("| **‹甲›** | 乙 |", .bold, "| ‹甲› | 乙 |"), ("| 甲¦ | 乙 |", .italic, "| 甲*¦* | 乙 |"), ("| 甲*¦* | 乙 |", .italic, "| 甲¦ | 乙 |"), ("| ¦ | 乙 |", .code, "| `¦` | 乙 |"),
      ("| ‹甲\\|乙› | 丙 |", .code, "| `‹甲\\|乙›` | 丙 |"), ("| ‹甲\\|乙› | 丙 |", .bold, "| **‹甲\\|乙›** | 丙 |"), ("| ‹甲<br>乙› | 丙 |", .bold, "| **‹甲**<br>**乙›** | 丙 |"), ("| **‹甲**<br>**乙›** | 丙 |", .bold, "| ‹甲<br>乙› | 丙 |"),
      ("| ‹甲› | 乙 |", .link, "| [‹甲›](https://) | 乙 |"), ("| 甲¦ | 乙 |", .wiki, "| 甲[[¦]] | 乙 |"), ("| 甲 | ‹乙› |", .highlight("🔵"), "| 甲 | ==🔵‹乙›== |"),
      ("| 甲¦ | 乙 |", .insert("[[念念不忘/a|b]]"), "| 甲[[念念不忘/a\\|b]]¦ | 乙 |"), ("| ‹甲› | 乙 |", .insert(":pm-cat:"), "| :pm-cat:¦ | 乙 |"),
      ("| 甲¦ | 乙 |", .heading(1), nil), ("| 甲¦ | 乙 |", .list, nil), ("| 甲¦ | 乙 |", .quote, nil),
    ] as [(String, Format, String?)] { try run(table(was), f, want.map(table)) }
    for (f, block) in [(.math, "$$\n¦E = mc^2\n$$"), (.rule, "---\n¦"), (.callout("note"), "> [!NOTE]\n> ¦"), (.codeBlock, "```\n¦\n```"), (.table, "| ¦ |  |\n| --- | --- |\n|  |  |")] as [(Format, String)] {
      try run(table("| 甲¦ | 乙 |") + "\n后", f, table("| 甲 | 乙 |") + "\n\n" + block + "\n后")
    }
    try run(table("| 甲¦ | 乙 |") + "\n后", .footnote, table("| 甲[^1] | 乙 |") + "\n后\n\n[^1]: ¦")
    try run(table("| 甲¦ | 乙 |"), .footnote, table("| 甲[^1] | 乙 |") + "\n\n[^1]: ¦")
    // right behind one, in the body: on a line of its own
    let b = Rig(table("| 甲 | 乙 |") + "\n后", at: table("| 甲 | 乙 |").utf16.count)
    if b.t.caret.cell == nil {
      try expect(!b.editor.canFormat(.bold) && !b.editor.canFormat(.list), "beside a table")
      b.editor.format(.insert(":pm-cat:"))
      try equal(b.d.string, table("| 甲 | 乙 |") + "\n:pm-cat:\n后")
      try b.check("beside a table")
    }
    // cells picked: nothing
    let r = rig(table("| 甲¦ | 乙 |")), was = r.d.string
    r.editor.tables.pick(from: CellPlace(table: 0, row: 0, column: 0), to: CellPlace(table: 0, row: 1, column: 1))
    for f in everyFormat { r.editor.format(f); try equal(r.d.string, was, "\(f)"); try expect(!r.editor.canFormat(f), "\(f) could be done") }
  }
  check("format: read only, frozen, composing, folded") {
    let text = "甲乙丙\n| 丁 | 戊 |\n| --- | --- |\n| 己 | 庚 |"
    for cell in [false, true] {
      for f in everyFormat {
        let r = Rig(text, at: 1)
        if cell { r.editor.tables.go(CellPlace(table: 4, row: 0, column: 0)) }
        r.editor.readOnly = true
        r.editor.format(f)
        try equal(r.d.string, text, "\(f)")
        try expect(!r.editor.canFormat(f), "\(f)")
        r.editor.readOnly = false
        _ = r.editor.freeze()
        r.editor.format(f)
        try equal(r.d.string, text, "\(f), frozen")
      }
      let r = Rig(text, at: 1)
      if cell { r.editor.tables.go(CellPlace(table: 4, row: 0, column: 0), all: false) }
      r.compose("wen")
      r.editor.format(.bold)
      try expect(!r.editor.pending && r.d.string.contains("wen**"), "composing: \(r.d.string)")
      try r.check("composing")
      r.undo()
      try expect(r.d.string.contains("wen") && !r.d.string.contains("*"), "taken back: \(r.d.string)")
      r.undo()
      try equal(r.d.string, text)
    }
    let r = Rig("# 甲\n乙\n# 丙", at: 0)
    r.editor.foldAll(true)
    r.t.selectAll(nil)
    r.editor.format(.bold)
    try equal(r.d.string, "# **甲**\n**乙**\n# **丙**")
    try equal(r.editor.folds, [], "seen")
    try r.check("folded")
  }
  check("format: keys") {
    let digits: [UInt16] = [29, 18, 19, 20, 21, 23, 22]
    for cell in [false, true] {
      for (c, flags, f) in [("t", [.command, .option], .table), ("b", .command, .bold), ("i", .command, .italic), ("u", .command, .underline), ("E", [.command, .shift], .strike), ("H", [.command, .shift], .highlight("")), ("C", [.command, .shift], .code), ("K", [.command, .shift], .link), ("L", [.command, .shift], .task)] as [(String, NSEvent.ModifierFlags, Format)] {
        let was = cell ? "| ‹甲› |\n| --- |" : "‹甲›", r = rig(was), s = rig(was)
        var page = 0
        r.editor.shortcut = { _ in page += 1 }
        press(r, c, flags)
        s.editor.format(f)
        try equal(shown(r.d, r.t.caret), shown(s.d, s.t.caret), "\(c)")
        r.editor.readOnly = true
        let text = r.d.string
        press(r, c, flags)
        try equal(r.d.string, text, "\(c), read only")
        try equal(page, 0, "\(c) is the page's too")
      }
    }
    for n in 0...6 {
      let r = rig("# 甲¦")
      press(r, "¡", [.command, .option], digits[n])
      try equal(r.d.string, n < 2 ? "甲" : String(repeating: "#", count: n) + " 甲", "⌥⌘\(n)")
    }
    // the bar's box keeps its keys
    let r = rig("‹甲›")
    r.editor.find()
    press(r, "b", .command)
    try equal(r.d.string, "甲")
  }
  check("format: what is on, what can be") {
    for (was, on) in [("**甲¦**", [.bold]), ("**_‹甲›_**", [.bold, .italic]), ("甲¦", [.heading(0)]), ("## 甲¦", [.heading(2)]), ("- [ ] ~甲¦~", [.task, .underline]), ("1. 甲¦", [.ordered]), ("> ==🟢甲¦==", [.quote, .highlight("🟢")]), ("```\n甲¦\n```", [.codeBlock]), ("| `甲¦` |\n| --- |", [.code]), ("[甲¦](b)", [.link]), ("‹- 甲\n- 乙›", [.list]), ("‹- 甲\n乙›", [])] as [(String, [Format])] {
      let r = rig(was)
      for f in everyFormat {
        if f == .heading(0), !on.contains(f), !was.hasPrefix("#") { continue }
        try equal(r.editor.isOn(f), on.contains(f), "\(f) at \(was.debugDescription)")
      }
    }
    // what can't be done says so
    for was in ["甲¦", "```\n甲¦\n```", "$$\n甲¦\n$$", "- 甲¦", "| 甲¦ |\n| --- |", "[^1]: 甲¦", "‹甲\n乙›"] {
      for f in everyFormat {
        let r = rig(was), text = r.d.string, can = r.editor.canFormat(f)
        r.editor.format(f)
        // (a line of the body is one already: the row is marked, not off)
        if f == .heading(0), can { try equal(r.d.string, text); continue }
        try expect(can == (r.d.string != text), "\(f) at \(was.debugDescription): can \(can), \(r.d.string.debugDescription)")
      }
    }
  }
  check("format: the bar's lights are cheap") {
    let text = Array(repeating: "甲乙 **丙** 丁 ==戊== [己](https://a.com) 庚", count: 5000).joined(separator: "\n"), p = ParsedText(text), n = text.utf16.count
    for r in [NSRange(location: n / 2, length: 0), NSRange(location: 0, length: n)] {
      let from = Date()
      for _ in 0..<20 { for f in everyFormat { _ = formatted(p, Place(selection: r), f); _ = formattable(p, Place(selection: r), f) } }
      let each = Date().timeIntervalSince(from) / 20
      try expect(each < 0.02, "\(each * 1000) ms at \(r)")
    }
  }
  check("format: the link the caret is in is asked about") {
    for was in ["甲 [乙¦丙](https://a.com)", "| 甲 [乙¦丙](https://a.com) |\n| --- |"] {
      let r = rig(was), text = r.d.string
      r.editor.format(.link)
      try expect(r.editor.linkBox != nil && r.d.string == text, was)
      r.editor.linkBox?.dismiss()
      try equal(shown(r.d, r.t.caret), was)
      try r.check(was)
    }
  }
  check("format: a table put before the one written in, again") {
    let r = Rig("甲\n\n| 列 1 | 列 2 |\n| --- | --- |\n| a | b |", at: 1), at = r.d.text.range(of: "列 2").location
    r.editor.format(.table)
    let by = r.d.text.length - "甲\n\n| 列 1 | 列 2 |\n| --- | --- |\n| a | b |".utf16.count
    r.t.go(Place(selection: NSRange(location: at + by, length: 1), cell: cellAt(r.d.parsed, NSRange(location: at + by, length: 1))))
    r.editor.format(.bold)
    r.undo()
    r.undo()
    r.t.go(Place(selection: NSRange(location: at, length: 1), cell: cellAt(r.d.parsed, NSRange(location: at, length: 1))))
    r.redo()
    try r.check("its row is as tall as it was")
    r.redo()
    try r.check("and again")
  }
  check("format: at random") {
    let lines = ["甲 **乙** 丙", "*甲*乙~丙~", "# 甲 ==🟢乙== 丙", "- 甲\n  - `乙` 丙\n- 丁", "1. 甲\n2. [乙](https://a.com) 丙\n3. 丁", "- [x] 甲 ~~乙 *丙* 丁~~", "> 甲\n> - 乙", "> [!TIP] 甲\n> 乙", "", "| 甲 | **乙** |\n| --- | --- |\n| 丙\\|丁 | a<br>`b` |", "```\n甲\n乙\n```", "$$\nx\n$$", "[[甲|乙]] #标签 $x$ a\\*b 👨‍👩‍👧", "甲[^1]\n\n[^1]: 乙", "---", "a*b_c`d", "# 甲 <!-- {\"fold\":true} -->\n乙"]
    // MANY_FORMATS=<seed>: more of them, others
    let seed = ProcessInfo.processInfo.environment["MANY_FORMATS"].flatMap(UInt64.init)
    var g = Seeded(seed ?? 20261), did = 0
    for round in 0..<(seed == nil ? 50 : 400) { try autoreleasepool {
      let r = Rig((0..<Int.random(in: 1...5, using: &g)).map { _ in lines.randomElement(using: &g)! }.joined(separator: "\n"), at: 0)
      var trail = [r.d.string.debugDescription], texts = [r.d.string], places: [Place] = []
      for _ in 0..<12 {
        let n = r.d.text.length, a = Int.random(in: 0...n, using: &g), b = Int.random(in: 0..<3, using: &g) == 0 ? a : Int.random(in: a...min(n, a + 14), using: &g)
        let at = r.d.text.whole(NSRange(location: a, length: b - a)), c = cellAt(r.d.parsed, at)
        r.t.go(Place(selection: at, cell: c))
        r.d.history.cut()
        let f = everyFormat.randomElement(using: &g)!, p = r.d.parsed, was = r.t.caret
        trail.append("\(f) at \(shown(r.d, was).debugDescription)")
        let what = "round \(round): " + trail.suffix(2).joined(separator: "; ")
        r.editor.format(f)
        // (a link's box shows its marks)
        r.editor.linkBox?.dismiss()
        try r.check(what)
        if r.d.string == texts.last! { continue }
        did += 1
        // the lines it wasn't asked about are what they were (but for their numbers)
        if was.cell == nil {
          let first = p.lineIndex(at: was.selection.location), last = p.lineIndex(at: NSMaxRange(was.selection)), end = p.lines.count - last - 1
          func words(_ s: ArraySlice<String>) -> [String] { s.map { $0.replacingOccurrences(of: "^([ >]*)[0-9]+", with: "$1", options: .regularExpression) } }
          let old = texts.last!.components(separatedBy: "\n"), new = r.d.string.components(separatedBy: "\n")
          if f != .codeBlock && f != .callout("note") || p.lines[first].block == nil { try equal(words(new[..<first]), words(old[..<first]), what) }
          if f != .footnote, p.lines[last].block == nil { try equal(words(new.suffix(end)), words(old.suffix(end)), what) }
        }
        texts.append(r.d.string)
        places.append(was)
      }
      let all = trail.joined(separator: "\n")
      for k in places.indices.reversed() {
        r.undo()
        try equal(r.d.string, texts[k], "round \(round), taken back: \(all)")
        try equal(r.t.caret.selection, places[k].selection, "round \(round), the selection: \(all)")
      }
      try r.check("round \(round): all taken back")
      for k in places.indices { r.redo(); try equal(r.d.string, texts[k + 1], "round \(round), again: \(all)") }
      try r.check("round \(round): all again")
    } }
    try expect(did > 250, "only \(did) did something")
  }
}
private let everyFormat: [Format] = [.bold, .italic, .underline, .strike, .code, .highlight(""), .highlight("🟢"), .link, .wiki, .heading(0), .heading(1), .heading(2), .list, .ordered, .task, .quote, .codeBlock, .table, .rule, .math, .diagram, .footnote, .callout("note"), .insert(":pm-cat:")]
