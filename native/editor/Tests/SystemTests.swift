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
  // (AppKit holds a text view a while longer than whoever had it)
  check("let go: a text view that outlives its editor, a turn later and in another light") {
    let text = "甲\n\n\(table)\n\n$$x$$\n乙"
    for (what, step) in [
      ("the body", { r in r.go(0) }), ("in a cell", { r in r.t.go(Place(selection: NSRange(location: 5, length: 0), cell: CellPlace(table: 3, row: 0, column: 0))) }),
      ("composing", { r in r.go(1); r.compose("zi") }), ("the storage written in", { r in r.t.textStorage!.replaceCharacters(in: NSRange(location: 0, length: 0), with: "丙") }),
    ] as [(String, (Rig) -> Void)] {
      var kept: EditorTextView?, cell: CellTextView?
      weak var view: EditorView?
      autoreleasepool {
        let r = Rig(text, at: 0)
        step(r)
        r.window.makeFirstResponder(nil)
        r.window.makeFirstResponder(r.t)
        (kept, cell, view) = (r.t, r.cell, r.editor)
      }
      // (what AppKit still holds of it, a turn or two later)
      for _ in 0..<20 where view != nil { autoreleasepool { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) } }
      try expect(view == nil, "\(what): the editor stays")
      let t = kept!
      t.showMarks()
      t.drawAnew()
      t.go(Place(selection: NSRange(location: t.document.text.length - 3, length: 0)))
      t.go(Place(selection: NSRange(location: 5, length: 0), cell: CellPlace(table: 3, row: 0, column: 0)))
      cell!.dress()
      _ = t.becomeFirstResponder()
      _ = t.resignFirstResponder()
      RunLoop.main.run(until: Date().addingTimeInterval(0.02))
      // half taken apart: its storage is the first to go
      t.textStorage!.removeLayoutManager(t.layout)
      cell!.textStorage!.removeLayoutManager(cell!.layout)
      t.showMarks()
      t.drawAnew()
      t.came(.file("p.png"))
      cell!.dress()
      RunLoop.main.run(until: Date().addingTimeInterval(0.02))
    }
  }
  check("let go: an article or a window goes while a link's box is open") {
    let text = "[甲](abc.pdf) 乙\n\n| [丙](d.pdf) |\n| --- |"
    for cell in [false, true] {
      func open() throws -> Rig {
        let r = Rig(text, at: 0)
        if cell { r.t.go(Place(selection: NSRange(location: 22, length: 0), cell: CellPlace(table: 16, row: 0, column: 0))) } else { r.go(3) }
        r.editor.askLink(linkRange(r.d.parsed, cell ? 22 : 6)!)
        try expect(r.editor.linkBox?.holdsKeys == true, "the box has the keyboard")
        return r
      }
      let r = try open()
      weak let old = r.editor.linkBox
      r.editor.load("新")
      try expect(r.editor.linkBox == nil && r.d.string == "新", "another article")
      r.settle(0.02)
      try expect(old?.superview == nil && r.window.firstResponder === r.t, "the keyboard is the article's")
      for out in [false, true] {
        weak var view: EditorView?, box: LinkBox?, window: NSWindow?, body: EditorTextView?, tables: Tables?
        try autoreleasepool {
          let r = try open()
          (view, box, window, body, tables) = (r.editor, r.editor.linkBox, r.window, r.t, r.editor.tables)
          if out { r.window.contentView = nil }
        }
        for _ in 0..<50 where view != nil || box != nil || window != nil || body != nil || tables != nil { autoreleasepool { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) } }
        try expect(view == nil && box == nil && window == nil, "cell \(cell), out \(out): \(view == nil) \(box == nil) \(window == nil)")
        try expect(body == nil && tables == nil, "cell \(cell), out \(out): the text \(body == nil), its tables \(tables == nil)")
      }
    }
  }
  check("system: a letter written with its whole line's looks, right before what is folded") {
    // (AppKit may name the whole line as changed for one letter: the fold at its end isn't written over)
    for (at, len, put, want, caret) in [(2, 0, "#", "头\n## 一\n里\n# 尾", 3), (5, 0, "一", "头\n# 一一\n里\n# 尾", 6), (4, 0, "一", "头\n# 一一\n里\n# 尾", 5), (4, 1, "二", "头\n# 二\n里\n# 尾", 5), (4, 1, "", "头\n# \n里\n# 尾", 4)] {
      let text = "头\n# 一\n里\n# 尾", r = Rig(text, at: 0), s = r.t.textStorage!, over = NSRange(location: at, length: len), what = "\(put.debugDescription) over \(over)"
      r.editor.folds = [2]
      r.go(at, len)
      _ = r.t.shouldChangeText(in: over, replacementString: put)
      s.beginEditing()
      s.replaceCharacters(in: over, with: put)
      s.addAttribute(.foregroundColor, value: NSColor.red, range: NSRange(location: 2, length: 4 + put.utf16.count - len))
      s.endEditing()
      r.t.setSelectedRange(NSRange(location: at + put.utf16.count, length: 0))
      r.t.didChangeText()
      try equal(r.d.string, want, what)
      try equal(r.t.place.selection, NSRange(location: caret, length: 0), what)
      try r.check(what)
      try r.once(text, what)
    }
  }
  check("system: all of it written anew for one letter, folds before and behind") {
    for n in 1...12 { for (folded, typed) in [(0, 0), (0, n + 6), (n + 6, 0)] {
      // (the same letters on both sides of what is folded: where one was put in can't be told from the letters alone)
      let title = "# " + String(repeating: "a", count: n), text = title + "\n密密\n" + title + "\n尾", r = Rig(text, at: 0), what = "\(n) letters, folded \(folded), typed \(typed)"
      r.editor.folds = [folded]
      r.go(typed + 2)
      let s = r.t.textStorage!, d = r.t.map.display(typed + 2), over = NSRange(location: 0, length: s.length), now = (s.string as NSString).replacingCharacters(in: NSRange(location: d, length: 0), with: "a")
      s.replaceCharacters(in: over, with: NSAttributedString(string: now, attributes: [.foregroundColor: NSColor.red]))
      r.t.setSelectedRange(NSRange(location: d + 1, length: 0))
      r.t.didChangeText()
      try equal(r.d.string, (text as NSString).replacingCharacters(in: NSRange(location: typed + 2, length: 0), with: "a"), what)
      try equal(r.editor.folds, [folded > typed ? folded + 1 : folded], what)
      try r.check(what)
      try r.once(text, what)
    } }
    let text = "# a\n密\n# a\n秘\n# a\n尾"
    for folds in [[0], [6], [0, 6], [0, 6, 12]] { for (n, at) in [2, 3, 8, 9, 14, 15].enumerated() { for (put, len) in [("a", 0), ("字", 0), ("", 1), ("b", 1)] where len == 0 || n % 2 == 0 {
      let r = Rig(text, at: 0), s = r.t.textStorage!, what = "\(put.debugDescription) over \(at), \(len), folded \(folds)"
      r.editor.folds = folds
      r.go(at, len)
      let d = r.t.map.display(at), over = NSRange(location: 0, length: s.length), now = (s.string as NSString).replacingCharacters(in: NSRange(location: d, length: len), with: put)
      _ = r.t.shouldChangeText(in: over, replacementString: now)
      s.replaceCharacters(in: over, with: NSAttributedString(string: now, attributes: [.foregroundColor: NSColor.red]))
      r.t.setSelectedRange(NSRange(location: d + put.utf16.count, length: 0))
      r.t.didChangeText()
      try equal(r.d.string, (text as NSString).replacingCharacters(in: NSRange(location: at, length: len), with: put), what)
      try equal(r.editor.folds, folds.map { $0 > at ? $0 + put.utf16.count - len : $0 }, what)
      try r.check(what)
      try r.once(text, what)
    } } }
  }
  check("system: words written straight into the storage, the keyboard gone and back") {
    let text = "甲 **乙**\n\n| 丙 |\n| --- |\n\n$$x$$\n丁"
    // (told of it, or not a word: a service, dictation, an accessibility client that knows no better)
    for cell in [false, true] { for told in [false, true] {
      let r = Rig(text, at: 0), what = "cell \(cell), told \(told)"
      r.settle(0.01)
      if cell { r.t.go(Place(selection: NSRange(location: 11, length: 0), cell: CellPlace(table: 9, row: 0, column: 0))) }
      let v = r.input
      if told { _ = v.shouldChangeText(in: NSRange(location: 0, length: 0), replacementString: "新") }
      v.textStorage!.replaceCharacters(in: NSRange(location: 0, length: 0), with: "新")
      if told { v.didChangeText() }
      for _ in 0..<2 {
        r.window.makeFirstResponder(nil)
        r.window.makeFirstResponder(v)
      }
      r.settle(0.05)
      let want = text.replacingOccurrences(of: cell ? "丙" : "甲", with: cell ? "新丙" : "新甲")
      try equal(r.d.string, want, what)
      try r.check(what)
      // the turn comes while it isn't in the text yet
      r.window.makeFirstResponder(nil)
      r.window.makeFirstResponder(v)
      v.textStorage!.replaceCharacters(in: NSRange(location: 0, length: 0), with: "又")
      r.settle(0.05)
      r.window.makeFirstResponder(nil)
      r.settle(0.05)
      try equal(r.d.string, want.replacingOccurrences(of: "新", with: "又新"), "\(what), the turn first")
      try r.check("\(what), the turn first")
    } }
  }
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
  check("system: composing over a selection and leaving: one change, the list behind it keeps its number") {
    let text = "1. 甲\n2. 乙\n\n3. 丙\n4. 丁\n", from = 10, to = 16
    for how in 0..<3 {
      let r = Rig(text, at: 0)
      r.go(from, to - from)
      r.compose("pin")
      switch how {
      case 0: r.input.unmarkText()
      case 1: r.t.endComposing()
      default: r.input.insertText("pin", replacementRange: r.none)
      }
      try equal(r.d.string, "1. 甲\n2. 乙\npin4. 丁\n", "\(how)")
      try equal(r.d.history.past.count, 1, "\(how): steps")
      r.undo()
      try equal(r.d.string, text, "\(how)")
      try equal(r.t.place.selection, NSRange(location: from, length: to - from), "\(how)")
    }
  }
  check("light, dark: a view knows from the start (nobody says so when it is as the system is)") {
    let app = NSApplication.shared, was = app.appearance
    defer { app.appearance = was }
    for (look, dark) in [(NSAppearance.Name.darkAqua, true), (.aqua, false), (.darkAqua, true)] {
      app.appearance = NSAppearance(named: look)
      let r = Rig("$$x$$\n\na")
      try equal(r.t.drawings.dark, dark, "\(look.rawValue)")
    }
  }
  check("tables: from a cell its marks make taller straight into another table: the first one's room goes down again") {
    let one = "| 甲 |\n| ---------- |\n| **一**[二](https://e.com) |"
    let r = Rig("\(one)\n\n\(one)\n尾")
    let second = r.t.map.tables[1].source.location, low = r.t.roomSize(r.t.map.tables[0])!.height
    r.editor.tables.go(CellPlace(table: 0, row: 1, column: 0))
    try expect(r.t.roomSize(r.t.map.tables[0])!.height > low, "the marks take no room")
    r.editor.tables.go(CellPlace(table: second, row: 0, column: 0))
    try equal(r.t.roomSize(r.t.map.tables[0])!.height, low, "the first one's room")
    try r.check("in the other one")
  }
  check("cell: ⇧← and ⇧→ take whole letters") {
    for word in ["😀", "👩🏽‍💻", "e\u{301}", "🇨🇳"] {
      let r = Rig("| 甲 |\n| --- |\n|  |")
      r.editor.tables.go(CellPlace(table: 0, row: 1, column: 0))
      r.type("字")
      r.word("biaoqing", word)
      r.key(Selector(("moveLeftAndModifySelection:")))
      try equal(r.d.text.substring(with: r.cell.place.selection), word, "⇧← over \(word)")
      r.key(Selector(("moveLeft:")))
      r.key(Selector(("moveRightAndModifySelection:")))
      try equal(r.d.text.substring(with: r.cell.place.selection), word, "⇧→ over \(word)")
    }
  }
  check("cell: spaces typed before the words have room, the row stays as high as it was") {
    for words in [["　", "*", "hello", "文", "hello"], [" ", "hello"], [" ", " ", "**", "粗", "**", "hello"], ["　", "`", "a", "`", "文"]] { for size in [14, 17, 20] as [CGFloat] {
      let r = Rig("头\n| 甲 | 乙 |\n| --- | --- |\n|  |  |\n\n尾", at: 0, theme: Theme(size: size))
      r.editor.tables.go(CellPlace(table: 2, row: 1, column: 0))
      let tall = r.editor.tables.grids[0].shape.heights
      for w in words {
        if w == "hello" { r.word("hello", w) } else { r.type(w) }
        // (marks that show may take a line more)
        if !words.contains(where: { ["**", "`"].contains($0) }) { try equal(r.editor.tables.grids[0].shape.heights, tall, "\(words) at \(size), \(w) typed") }
        try r.check("\(words) at \(size), \(w) typed")
      }
      r.t.go(Place(selection: NSRange(location: 0, length: 0)))
      try r.check("\(words) at \(size), left")
    } }
  }
  check("typed at the start of a folded heading with another one folded over it: every letter goes in") {
    for key in ["x", "[", "字"] {
      let text = "头\n# 一\n甲\n# 二\n乙\n# 三\n尾"
      let r = Rig(text, at: 0)
      r.editor.folds = [2, 8]
      r.go(8)
      r.type(key)
      try equal(r.d.string, "头\n# 一\n甲\n\(key)# 二\n乙\n# 三\n尾", "typed \(key)")
      try equal(r.t.place.selection, NSRange(location: 9, length: 0), "the caret after \(key)")
      try r.check("typed \(key)")
      r.undo()
      try equal(r.d.string, text, "undone")
      r.editor.folds = [2, 8]
      r.go(8)
      r.word("pin", "拼")
      try equal(r.d.string, "头\n# 一\n甲\n拼# 二\n乙\n# 三\n尾", "composed")
      try r.check("composed")
    }
  }
  check("typed where a mark closes round the caret: the next letter comes after the last one") {
    for (text, at, typed) in [("# 二", 0, "#x"), ("    1. 一", 0, "- "), ("1. 一", 0, "1. "), ("- 一", 0, "- "), ("> 引", 0, ">x"), ("- [ ] 做", 3, "] x"), ("[链](https://e.com) 尾", 3, "](u)"), ("[链](https://e.com) 尾", 4, "ab)")] {
      let r = Rig("头\n\(text)\n尾", at: 0)
      r.go(2 + at)
      let start = r.t.place.selection.location
      r.type(typed)
      let want = ("头\n\(text)\n尾" as NSString).replacingCharacters(in: NSRange(location: start, length: 0), with: typed)
      try equal(r.d.string, want, "\(typed) in \(text)")
      try equal(r.t.place.selection, NSRange(location: start + typed.utf16.count, length: 0), "the caret, \(typed) in \(text)")
      try r.check("\(typed) in \(text)")
      r.go(0)
      try r.check("left, \(typed) in \(text)")
    }
    let r = Rig("头\n# 二\n尾", at: 0)
    r.go(2)
    r.type("#")
    r.key(Selector(("deleteBackward:")))
    try equal(r.d.string, "头\n# 二\n尾", "⌫ takes what was typed")
    try r.check("⌫")
    // composing there, and a click somewhere else (AppKit empties what is composed, then types it)
    for (text, typed) in [("# 二", "#"), (" 雾气", "- "), ("1. 雾", "1")] {
      let r = Rig("头\n\(text)\n\n尾", at: 0)
      r.go(2)
      r.type(typed)
      r.compose("pin")
      r.t.click(NSPoint(x: 500, y: 5))
      try equal(r.d.string, "头\n\(typed)pin\(text)\n\n尾", "composed after \(typed)")
      try r.check("composed after \(typed)")
    }
    for at in [3, 4] {
      let r = Rig("| 甲 |\n| --- |\n| [链](https://e.com) 尾 |")
      r.editor.tables.go(CellPlace(table: 0, row: 1, column: 0))
      r.cell.setSelectedRange(NSRange(location: at, length: 0))
      let start = r.cell.place.selection.location, was = r.d.text
      r.type("](u)")
      try equal(r.d.string, was.replacingCharacters(in: NSRange(location: start, length: 0), with: "](u)"), "in a cell")
      try r.check("in a cell")
      r.key(Selector(("moveLeft:")))
      try r.check("in a cell, moved")
    }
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
    // (all that was asked for has come, and a while after that)
    func rest() { r.settle(20); RunLoop.main.run(until: Date().addingTimeInterval(0.15)); r.settle(20) }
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
  for part in 0..<4 { check("random system \(part + 1)/4: storage written in places, ranges named, accessibility, deletes, undo") {
    let start = "# 一\n甲 **乙** `丙` 丁\n$$x$$\n- 子\n  - 孙\n\n守甲\n8. 八\n3. 三\n守乙\n## 二\n\(table)\n中间 的 字\n| 1 | 2 |\n| - | - |\n![](a.png)\n1. 某\n2. 某\n# 三\n> [!TIP]\n> 提示\n```js\nlet a = 1\n```\n\(table)\n尾"
    let guarded = "\n守甲\n8. 八\n3. 三\n守乙\n"
    let bits = ["", "x", "字", "\n", "一\n二", "\n\n", "# T\n", "$$", "\(mark)", "1. 项\n", "**", "👩🏽‍💻", "e\u{301}"]
    let deletes = ["deleteWordBackward:", "deleteWordForward:", "deleteToBeginningOfLine:", "deleteToEndOfLine:", "deleteToBeginningOfParagraph:", "deleteToEndOfParagraph:"].map { Selector(($0)) }
    let moves = ["moveLeft:", "moveRight:", "moveUp:", "moveDown:", "moveRightAndModifySelection:", "moveDownAndModifySelection:"].map { Selector(($0)) }
    /// A character of the view, a block of it, what a fold hides right before the next character, a block that isn't here.
    enum Part { case char(unichar), block(Room, String, Bool), hidden(String), stranger }
    let numbers = try! NSRegularExpression(pattern: "^([ \\t>]*)\\d+(?=[.)])", options: .anchorsMatchLines)
    func plainly(_ s: String) -> String { numbers.stringByReplacingMatches(in: s, range: NSRange(location: 0, length: s.utf16.count), withTemplate: "$11") }
    func parts(_ r: Rig) -> [[Part]] {
      let s = r.t.textStorage!, map = r.t.map
      var out = (0..<s.length).map { d -> [Part] in
        if let q = map.piece(at: d), let a = s.attribute(.attachment, at: d, effectiveRange: nil) as? Room { return [.block(a, r.d.text.substring(with: q.source), q.kind == .table)] }
        return [.char((s.string as NSString).character(at: d))]
      } + [[]]
      for q in map.pieces where q.kind == .fold { out[map.display(q.source.location)].insert(.hidden(r.d.text.substring(with: q.source)), at: 0) }
      return out
    }
    func text(_ p: [Part]) -> String {
      var out: [unichar] = [], after = false
      for x in p {
        var s: [unichar], table = false
        switch x {
        case .char(let c): s = [c]
        case .block(_, let m, let t): (s, table) = (Array(m.utf16), t)
        case .hidden(let h): s = Array(h.utf16)
        case .stranger: s = []
        }
        if after && s.first != 10 && !s.isEmpty || table && !out.isEmpty && out.last != 10 { out.append(10) }
        out += s
        if !s.isEmpty { after = table }
      }
      return String(utf16CodeUnits: out, count: out.count)
    }
    var taken = 0, refused = 0, between = 0, others = 0
    for seed in stride(from: part, to: 40, by: 4) {
      var g = Seeded(UInt64(seed + 9000)), trail: [String] = [], kept: [NSAttributedString] = []
      let r = Rig(start, at: 0), s = r.t.textStorage!
      r.drawing(["a.png": NSSize(width: 300, height: 120)])
      r.settle()
      for turn in 0..<100 {
        r.now += Double.random(in: 0...1.2, using: &g)
        let n = s.length, was = r.d.string, steps = (r.d.history.past.count, r.d.history.future.count)
        // (whole characters: what a font has for half of one is the system's business)
        func some() -> NSRange {
          let a = Int.random(in: 0...n, using: &g), r = NSRange(location: a, length: Bool.random(using: &g) ? min(n - a, Int.random(in: 0...3, using: &g)) : Int.random(in: 0...min(n - a, 60), using: &g))
          let c = (s.string as NSString).rangeOfComposedCharacterSequences(for: r)
          return r.length == 0 ? NSRange(location: c.location, length: 0) : c
        }
        func what() -> String { "seed \(seed), \(turn): \(trail.suffix(4))\n    of \(was.debugDescription)" }
        /// The text is what these edits of the view make of it, or (`must`: only where something is unsure) untouched.
        func judge(_ edits: [(NSRange, [Part])], _ now: [[Part]], _ place: Place, unsure: Bool) throws {
          var p = now
          for (at, new) in edits { p.replaceSubrange(at.location..<NSMaxRange(at), with: at.length == 0 ? [] : []); if p.count > at.location { p[at.location] = new + p[at.location] } }
          let want = text(p.flatMap { $0 })
          if same(r.d.string, was) {
            if !same(plainly(want), plainly(was)) {
              refused += 1
              try expect(unsure, "refused: \(what())")
              try expect((r.t.window?.firstResponder === r.cell ? r.cell.place : r.t.place) == place, "the selection \(r.t.place) \(place): \(what())")
            }
            try expect(steps == (r.d.history.past.count, r.d.history.future.count), "the history: \(what())")
          } else {
            taken += 1
            try equal(plainly(r.d.string), plainly(want), what())
            // (a delete right after a delete is one step with it: that goes back further)
            let end = r.d.string, own = r.d.history.past.count == steps.0 + 1
            r.undo()
            try expect(!own || same(r.d.string, was), "taken back: \(what())")
            if own, r.t.window?.firstResponder === r.t { try equal(r.t.place, place, "the selection taken back: \(what())") }
            r.redo()
            try expect(same(r.d.string, end), "done again: \(what())")
          }
        }
        // (where the character a block stands as is one of the text itself, which is which can be unsure)
        let odd = was.contains(mark)
        let now = parts(r), place = r.input === r.cell ? r.cell.place : r.t.place
        switch Int.random(in: 0..<100, using: &g) {
        case 0..<34:
          var ranges: [NSRange] = []
          for _ in 0..<Int.random(in: 1...3, using: &g) { let x = some(); if ranges.allSatisfy({ NSMaxRange(x) < $0.location || NSMaxRange($0) < x.location }) { ranges.append(x) } }
          // (a list nobody touches between two of them; a block of another article that says it is the one here)
          let list = r.t.map.display((was as NSString).range(of: guarded)), blocks = r.t.map.pieces.filter { $0.width == 1 }
          if turn < 30, was.contains(guarded), list.location > 2, NSMaxRange(list) + 3 < n, Int.random(in: 0..<4, using: &g) > 0 {
            ranges = [span(Int.random(in: 0..<list.location - 1, using: &g), 1), span(Int.random(in: NSMaxRange(list) + 1..<n - 1, using: &g), 1)].map { (s.string as NSString).rangeOfComposedCharacterSequences(for: $0) }
          }
          let other = Int.random(in: 0..<6, using: &g) == 0 ? blocks.randomElement(using: &g) : nil
          if let q = other { ranges = [span(r.t.map.display(q.source.location), 1)] }
          ranges.sort { $0.location > $1.location }
          let rooms = now.flatMap { $0 }.compactMap { x -> Room? in if case .block(let a, _, _) = x { return a }; return nil }
          var edits: [(NSRange, NSAttributedString)] = [], meant: [(NSRange, [Part])] = [], bare = false, stranger = false
          for x in ranges {
            var put = plain(bits.randomElement(using: &g)!)
            if put.string == mark, turn % 5 != 0 { put = plain("y") }
            switch Int.random(in: 0..<6, using: &g) {
            case 0: put = s.attributedSubstring(from: x)
            case 1: let m = NSMutableAttributedString(attributedString: s.attributedSubstring(from: x)); m.insert(plain("新"), at: Bool.random(using: &g) ? 0 : m.length); put = m
            case 2: put = plain(s.attributedSubstring(from: x).string)
            case 3: if let k = kept.randomElement(using: &g) { put = k }
            default: break
            }
            if let q = other {
              let foreign = NSMutableAttributedString(attributedString: s.attributedSubstring(from: x))
              foreign.addAttribute(.attachment, value: Room(q.kind, q.source.location, NSSize(width: 90, height: 50)), range: span(0, 1))
              put = foreign
              others += 1
            }
            var list: [Part] = []
            for i in 0..<put.length {
              let c = (put.string as NSString).character(at: i), a = c == 0xFFFC ? put.attribute(.attachment, at: i, effectiveRange: nil) as? NSTextAttachment : nil
              if let a {
                if let b = rooms.first(where: { $0 === a }) { list.append(now[Int(r.t.map.display(b.at))].last!) } else { stranger = true; list.append(.stranger) }
              } else { bare = bare || c == 0xFFFC; list.append(.char(c)) }
            }
            edits.append((x, put)); meant.append((x, list))
          }
          if Bool.random(using: &g) { kept.append(s.attributedSubstring(from: some())) }
          trail.append("system \(edits.map { "\($0.0) \($0.1.string.debugDescription)" })")
          let from = ranges.last!.location, to = NSMaxRange(ranges[0]), all = r.t.selectedRange()
          let safe = r.t.map.display((was as NSString).range(of: guarded))
          // (twice: a block that is still where it was, or in two of these)
          var there: [ObjectIdentifier: Int] = [:]
          for (d, p) in now.enumerated() where !ranges.contains(where: { NSLocationInRange(d, $0) }) { for case .block(let a, _, _) in p { there[ObjectIdentifier(a), default: 0] += 1 } }
          for (_, p) in meant { for case .block(let a, _, _) in p { there[ObjectIdentifier(a), default: 0] += 1 } }
          let folded = r.t.map.pieces.filter { $0.kind == .fold }.map { r.t.map.display($0.source.location) }.filter { (from..<to).contains($0) }, folds = !folded.isEmpty
          // (one among letters that are only said again, before the first change or behind the last, may be left alone)
          let said = NSMutableString(string: (s.string as NSString).substring(with: span(from, to - from)))
          let old = Array((said as String).utf16)
          for (x, put) in edits { said.replaceCharacters(in: span(x.location - from, x.length), with: put.string) }
          let new = Array((said as String).utf16), ahead = zip(old, new).prefix { $0 == $1 }.count, behind = zip(old.reversed(), new.reversed()).prefix { $0 == $1 }.count
          let over = folded.contains { $0 >= from + ahead && $0 < to - behind }
          // (two edits are told as one range, and that may reach on to the end of the line, where a fold is)
          let end = NSMaxRange((s.string as NSString).paragraphRange(for: span(to, 0))), beside = ranges.count > 1 && r.t.map.pieces.contains { $0.kind == .fold && (to..<end).contains(r.t.map.display($0.source.location)) }
          let short = r.t.map.source(all) != r.t.place.selection && from <= NSMaxRange(all) && to >= all.location
          system(r, edits, once: Bool.random(using: &g), caret: Bool.random(using: &g) ? Int.random(in: 0...n, using: &g) : nil)
          if stranger || over || short || there.values.contains(where: { $0 > 1 }) { try expect(same(r.d.string, was), "taken: \(what())") }
          try judge(meant, now, place, unsure: odd || bare || beside || stranger || folds || short || there.values.contains { $0 > 1 })
          if safe.location != NSNotFound, was.contains(guarded), ranges.allSatisfy({ NSMaxRange($0) < safe.location || $0.location > NSMaxRange(safe) }) {
            try expect(r.d.string.contains(guarded), "the list nobody touched: \(what())")
            if !same(r.d.string, was), ranges.contains(where: { $0.location < safe.location }), ranges.contains(where: { $0.location > safe.location }) { between += 1 }
          }
        case 34..<48:
          let x = some(), new = bits.randomElement(using: &g)!
          trail.append("insert \(new.debugDescription) over \(x)")
          if Bool.random(using: &g), !new.isEmpty { r.t.setMarkedText("p", selectedRange: NSRange(location: 1, length: 0), replacementRange: x); r.t.insertText(new, replacementRange: r.none) } else { r.t.insertText(new, replacementRange: x) }
          if new.isEmpty, x.length == 0 { break }
          var p = now
          // (what a fold there hides opens and goes with it)
          try judge([(x, new.utf16.map { .char($0) })], { for d in x.location..<NSMaxRange(x) { p[d] = p[d].filter { if case .hidden = $0 { return false }; return true } }; return p }(), place, unsure: odd || new.contains(mark))
        case 48..<56:
          r.window.makeFirstResponder(r.t)
          let x = some(), new = bits.randomElement(using: &g)!
          r.t.setAccessibilitySelectedTextRange(x)
          trail.append("accessibility \(x) \(r.t.selectedRange()) \(new.debugDescription)")
          let all = r.t.selectedRange(), now = parts(r), place = r.t.place
          let folds = r.t.map.pieces.contains { $0.kind == .fold && r.t.map.display($0.source.location) >= all.location && r.t.map.display($0.source.location) < NSMaxRange(all) }
          r.t.setAccessibilitySelectedText(new)
          try judge([(all, new.utf16.map { .char($0) })], now, place, unsure: folds || r.t.map.source(all) != place.selection || odd || new.contains(mark))
        case 56..<68:
          let k = deletes.randomElement(using: &g)!, empty = r.input.selectedRange().length == 0, blocks = r.t.map.tables.map { r.d.text.substring(with: $0.source) }
          trail.append("\(k) at \(r.t.place)")
          let body = r.input === r.t
          r.key(k)
          if empty, body { for b in blocks { try expect(r.d.string.contains(b), "a table went: \(what())") } }
        case 68..<74: let k = moves.randomElement(using: &g)!; trail.append("\(k)"); r.key(k)
        case 74..<80: let x = some(); trail.append("select \(x)"); r.window.makeFirstResponder(r.t); r.t.setSelectedRange(x)
        case 80..<82: trail.append("all"); r.window.makeFirstResponder(r.t); r.t.selectAll(nil)
        case 82..<87: let at = r.d.parsed.starts.randomElement(using: &g)!; trail.append("fold \(at)"); r.editor.toggleFold(at: at)
        case 87..<89: trail.append("keyboard away"); r.window.makeFirstResponder(nil); r.t.showMarks()
        case 89..<92: if let q = r.t.map.tables.randomElement(using: &g) { trail.append("cell"); r.editor.tables.go(CellPlace(table: q.source.location, row: 0, column: 0)) }
        case 92..<97: trail.append("undo"); r.undo()
        default: trail.append("redo"); r.redo()
        }
        try expect(!r.t.pending, "something is left: \(what())")
        r.settle()
        do { try r.check("seed \(seed), \(turn)") } catch let f as Failure { throw Failure(what: f.what + "\n    after \(what())") }
      }
      while r.d.history.canUndo { r.undo() }
      try equal(r.d.string, start, "seed \(seed): all undone")
      r.settle()
      try r.check("seed \(seed), undone")
    }
    try expect(taken > 100 && refused > 5 && between > 10 && others > 10, "\(taken) taken, \(refused) refused, \(between) round the list, \(others) of another article")
  } }
}
