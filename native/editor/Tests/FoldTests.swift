// Folds: what stands in the view for them, how they go with their lines, and every way in, out and across.
import AppKit

private let text = "# 一\n甲\n乙\n## 二\n丙\n\n# 三\n丁"
private func at(_ r: Rig, _ s: String) -> Int { r.d.text.range(of: s).location }

func registerFoldTests() {
  check("folds: what is shown, and there and back") {
    let r = Rig(text, at: 2)
    try expect(r.editor.toggleFold(at: 1), "folds")
    try equal(r.t.string, "# 一\n# 三\n丁")
    try equal(r.editor.folds, [0])
    try r.check("folded")
    try expect(!r.d.history.canUndo && r.d.revision == 0, "nothing is written")
    try expect(!r.editor.toggleFold(at: at(r, "丁")), "a line with nothing to hide")
    r.editor.toggleFold(at: 0)
    try equal(r.t.string, text)
    try r.check("open")
    r.editor.toggleFold(at: at(r, "# 三"))
    try equal(r.t.string, "# 一\n甲\n乙\n## 二\n丙\n\n# 三", "no empty line at the end")
    try r.check("the last one")
  }
  check("folds: one in another stays folded when that opens") {
    let r = Rig(text, at: 0)
    r.editor.folds = [at(r, "## 二"), 0, 3]
    try equal(r.editor.folds, [0, at(r, "## 二")])
    try equal(r.t.string, "# 一\n# 三\n丁")
    r.editor.toggleFold(at: 0)
    try equal(r.t.string, "# 一\n甲\n乙\n## 二\n# 三\n丁")
    try r.check("the inner one")
  }
  check("folds: all of them, headings only") {
    let r = Rig("# 一\n- 甲\n  - 乙\n# 二\n丙\n# 空", at: 0)
    r.editor.toggleFold(at: at(r, "- 甲"))
    r.editor.foldAll(true)
    try equal(r.editor.folds, [0, at(r, "# 二")], "the list's opens")
    try r.check("all")
    r.editor.foldAll(false)
    try equal(r.editor.folds, [])
    try r.check("none")
  }
  check("folds: Bear's marks are read when an article opens") {
    let r = Rig("# 一 <!-- {\"fold\":true} -->\n甲\n# 二\n乙")
    try equal(r.editor.folds, [0])
    try r.check("opened")
    r.editor.toggleFold(at: 0)
    r.go(r.d.text.length)
    r.type("x")
    try equal(r.editor.folds, [], "only then")
    r.editor.load("甲\n# 二 <!-- {\"fold\":true} -->\n乙")
    try equal(r.editor.folds, [2])
    r.editor.load("# 一\n甲")
    try equal(r.editor.folds, [], "another article")
  }
  check("folds: Bear's mark stays behind the words of its line, unseen, whatever is written there") {
    let m = " <!-- {\"fold\":true} -->"
    func seen(_ r: Rig) -> String { (0..<r.t.length).filter { r.t.textStorage!.attribute(.pmHidden, at: $0, effectiveRange: nil) == nil }.map { (r.t.string as NSString).substring(with: NSRange(location: $0, length: 1)) }.joined() }
    typealias Act = (String, (Rig) -> Void)
    let acts: [Act] = [
      ("typed", { $0.type("x") }), ("two words", { $0.type("x y") }), ("a space", { $0.type(" ") }), ("composed", { $0.word("zi", "字") }), ("pasted", { $0.board("x"); $0.input.paste(nil) }), ("plain", { $0.board("x"); $0.input.pasteAsPlainText(nil) }),
      ("bold", { $0.board("字", html: "<p><b>字</b></p>"); $0.input.paste(nil) }), ("lines", { $0.board("x\ny"); $0.input.paste(nil) }), ("deleted", { $0.key(#selector(NSResponder.deleteBackward(_:))) }), ("a word deleted", { $0.key(#selector(NSResponder.deleteWordBackward(_:))) }),
      ("↩", { $0.key(#selector(NSResponder.insertNewline(_:))) }), ("⇧↩", { $0.key(#selector(NSResponder.insertLineBreak(_:))) }),
    ]
    let did = ["typed": "x", "two words": "x y", "a space": " ", "composed": "字", "pasted": "x", "plain": "x", "bold": "**字**"]
    for (line, next) in [("# 甲乙", "\n"), ("- 甲乙", "\n- "), ("12. 甲乙", "\n13. "), ("  - [x] 甲乙", "\n  - [ ] ")] { for folded in [true, false] { for (way, act) in acts { for how in ["end", "there", "clicked", "reopened"] {
      let kid = line.hasPrefix("#") ? "里" : "    - 里", text = "\(line)\(m)\n\(kid)\n# 尾", what = "\(line), \(way), \(folded ? "folded" : "open"), \(how)"
      var r = Rig(text, at: 0)
      try equal(r.editor.folds, [0], what)
      if !folded { r.editor.folds = [] }
      switch how {
      case "end": r.go(line.utf16.count - 1); r.key(#selector(NSResponder.moveToEndOfLine(_:)))
      case "there": r.go(line.utf16.count + m.utf16.count)
      case "clicked": let l = r.t.visualLine(1, upstream: false).rect; r.t.click(NSPoint(x: r.t.textContainerOrigin.x + 400, y: r.t.textContainerOrigin.y + l.midY))
      default:
        r.go(line.utf16.count)
        let q = Rig(text, at: 0)
        var spot = r.editor.spot()
        // (as one kept before could say)
        if folded { spot.at += m.utf16.count }
        q.editor.restore(spot)
        r = q
      }
      try equal(r.t.place.selection, NSRange(location: line.utf16.count, length: 0), what)
      try expect(!seen(r).contains("<!--"), "\(what): it shows")
      act(r)
      if way == "a word deleted" {
        // (what a word is the system says)
        try expect(r.d.string.contains("甲\(m)\n") || r.d.string.hasPrefix(line.dropLast(2) + m), "\(what): \(r.d.string.debugDescription)")
        try r.check(what)
        try r.once(text, what)
        continue
      }
      let want: String, at: Int
      switch way {
      case "lines": (want, at) = ("\(line)x\(m)\ny\n\(kid)\n# 尾", line.utf16.count + 1 + m.utf16.count + 2)
      case "deleted": (want, at) = ("\(line.dropLast())\(m)\n\(kid)\n# 尾", line.utf16.count - 1)
      case "↩": (want, at) = ("\(line)\(m)\(next)\n\(kid)\n# 尾", line.utf16.count + m.utf16.count + next.utf16.count)
      case "⇧↩": (want, at) = ("\(line)\(m)\n\n\(kid)\n# 尾", line.utf16.count + m.utf16.count + 1)
      default: (want, at) = ("\(line)\(did[way]!)\(m)\n\(kid)\n# 尾", line.utf16.count + did[way]!.utf16.count)
      }
      try equal(r.d.string, want, what)
      try equal(r.t.place.selection, NSRange(location: at, length: 0), what)
      try expect(r.d.parsed.lines[0].fold != nil && !seen(r).contains("<!--"), "\(what): \(r.d.string.debugDescription) \(seen(r))")
      if folded, did[way] != nil || way == "deleted" { try equal(r.editor.folds, [0], what) }
      try r.check(what)
      try r.once(text, what)
    } } } }
  }
  check("folds: Bear's mark and the lines around it: split, joined, taken whole") {
    let m = " <!-- {\"fold\":true} -->", n = m.utf16.count
    let back = #selector(NSResponder.deleteBackward(_:)), ahead = #selector(NSResponder.deleteForward(_:)), enter = #selector(NSResponder.insertNewline(_:))
    for (text, at, len, key, want, caret) in [
      ("# 甲乙\(m)\n里", 3, 0, enter, "# 甲\(m)\n乙\n里", 3 + n + 1), ("- 甲乙\(m)\n  - 里", 3, 0, enter, "- 甲\(m)\n- 乙\n  - 里", 3 + n + 3), ("# 甲\(m)\n里", 0, 0, enter, "\n# 甲\(m)\n里", 1),
      ("# 甲\(m)\n里", 3 + n + 1, 0, back, "# 甲里\(m)", 3), ("# 甲\(m)\n里", 3, 0, ahead, "# 甲里\(m)", 3), ("# 甲\(m)\n里", 2, 3 + n, back, "# \(m)", 2), ("头\n# 甲\(m)\n里", 2, 0, back, "头# 甲\(m)\n里", 1),
      ("# 甲\(m)\n# 乙\(m)\n里", 3 + n + 1, 0, back, "# 甲# 乙\(m)\n里", 3), ("# 甲乙\(m)\n里外", 3, 3 + n, back, "# 甲外\(m)", 3), ("# 甲\(m)\n里", 0, 3, back, "\n里", 0), ("# 甲\(m)\n里", 0, 3 + n, back, "\n里", 0), ("头\n# 甲\(m)\n里", 1, 4, back, "头\n里", 1),
      ("# \(m.dropFirst())\n里", 2, 0, back, "#\(m.dropFirst())\n里", 1), ("#\(m.dropFirst())\n里", 1, 0, back, "\n里", 0), ("- \(m.dropFirst())\n  - 里", 2, 0, back, "\n  - 里", 0), ("甲\(m)", 1, 0, back, "", 0), ("甲\(m)", 1, 0, ahead, "甲\(m)", 1),
    ] as [(String, Int, Int, Selector, String, Int)] {
      let r = Rig(text, at: 0), what = "\(key) at \(at), \(len) of \(text.debugDescription)"
      r.editor.folds = []
      r.go(at, len)
      r.key(key)
      try equal(r.d.string, want, what)
      try equal(r.t.place.selection, NSRange(location: caret, length: 0), what)
      try r.check(what)
      if want != text { try r.once(text, what) }
    }
    // the caret goes past it in one step, as past nothing
    let r = Rig("# 甲\(m)\n里", at: 0)
    r.editor.folds = []
    var way: [Int] = []
    r.go(0)
    for k in ["moveRight:", "moveRight:", "moveRight:", "moveLeft:", "moveLeft:", "moveToEndOfParagraph:", "moveWordRight:", "moveUp:", "moveToEndOfLine:", "moveRightAndModifySelection:"] { r.key(Selector(k)); way.append(r.t.place.selection.location) }
    try equal(way, [2, 3, 3 + n + 1, 3, 2, 3, 3 + n + 2, 2, 3, 3].enumerated().map { $0 == 7 ? way[7] : $1 }, "\(way)")
    try equal(r.t.place.selection, NSRange(location: 3, length: n + 1))
    // (the caret stands where it would without it)
    let q = Rig("# 甲\n里", at: 3)
    r.go(3)
    try equal(r.t.caretX(3), q.t.caretX(3))
    r.t.selectAll(nil); r.type("字")
    try equal(r.d.string, "字")
  }
  check("folds: random writing round Bear's marks: each ends a line, none is seen beside words, none is new") {
    let m = " <!-- {\"fold\":true} -->", lines = ["# 甲乙\(m)", "- 丙\(m)", "  - 丁", "## 戊 **己**\(m)", "1. 庚\(m)", "辛\(m)", "# \(m.dropFirst())", "壬癸", "", "> 引", "# 尾<!-- {\"fold\":true} -->"]
    let keys = ["deleteBackward:", "deleteForward:", "deleteWordBackward:", "deleteWordForward:", "deleteToEndOfParagraph:", "deleteToBeginningOfLine:", "insertNewline:", "insertLineBreak:", "insertTab:", "moveLeft:", "moveRight:", "moveDown:", "moveUp:", "moveToEndOfLine:", "moveWordRight:", "moveWordLeft:", "moveRightAndModifySelection:", "moveLeftAndModifySelection:", "moveDownAndModifySelection:", "moveToEndOfLineAndModifySelection:"]
    var g = Seeded(4417)
    for round in 0..<60 { try autoreleasepool {
      let text = (0..<Int.random(in: 2...6, using: &g)).map { _ in lines.randomElement(using: &g)! }.joined(separator: "\n"), r = Rig(text, at: 0)
      if Bool.random(using: &g) { r.editor.folds = [] }
      var trail: [String] = [], most = text.components(separatedBy: "<!--").count
      for _ in 0..<40 {
        let was = r.d.string
        switch Int.random(in: 0..<10, using: &g) {
        case 0..<2: let s = ["x", " ", "字", "x y"].randomElement(using: &g)!; trail.append("type \(s)"); r.type(s)
        case 2: trail.append("word"); r.word("zi", "字")
        case 3: let s = ["x", "一\n二", "- 一\n- 二", " "].randomElement(using: &g)!; trail.append("paste \(s)"); r.board(s); r.input.paste(nil)
        case 4: let at = r.d.text.whole(NSRange(location: Int.random(in: 0...r.d.text.length, using: &g), length: 0)).location; trail.append("go \(at)"); r.go(at)
        case 5: trail.append("undo"); r.undo()
        case 6: let c = r.t.place.selection; trail.append("\(c) end"); r.key(Selector(("moveToEndOfLine:")))
        default: let k = keys.randomElement(using: &g)!; trail.append(k); r.key(Selector(k))
        }
        let what = "\(round): \(trail.suffix(5)) of \(was.debugDescription)\n    → \(r.d.string.debugDescription)", p = r.d.parsed, n = r.d.string.components(separatedBy: "<!--").count
        try equal(p.lines.filter { $0.fold != nil }.count, n - 1, "each ends a line: \(what)")
        if n > most { try expect(false, "a new one: \(what)") }
        most = max(most, n)
        for (i, l) in p.lines.enumerated() where l.fold != nil && r.t.map.piece(line: i) == nil {
          guard let t = p.tail(i) else { continue }
          let d = r.t.map.display(t)
          if !r.t.map.folds(in: t).isEmpty || r.t.map.pieces.contains(where: { $0.lines.contains(i) }) { continue }
          try expect((d.location..<NSMaxRange(d)).allSatisfy { r.t.textStorage!.attribute(.pmHidden, at: $0, effectiveRange: nil) != nil }, "it is seen: \(what)")
          let s = r.t.place.selection
          if s.length == 0 { try expect(s.location <= t.location || s.location > NSMaxRange(t), "the caret is behind it: \(what)") }
        }
        try r.check(what)
      }
      while r.d.history.canUndo { r.undo() }
      try equal(r.d.string, text, "\(round): all undone")
    } }
  }
  check("folds: a block is never cut in two") {
    for block in ["  | a | b |\n| --- | --- |\n| c | d |", "  $$\nx\n$$", "  ```mermaid\ngraph TD\n```"] {
      let r = Rig("- 一\n\(block)\n尾")
      r.editor.toggleFold(at: 0)
      try equal(r.t.string, "- 一\n尾", block)
      try r.check(block)
      r.editor.toggleFold(at: 0)
      try r.check("open: " + block)
    }
  }
  check("folds: they go with their line") {
    let r = Rig(text, at: 0)
    r.editor.folds = [at(r, "# 三")]
    r.go(at(r, "# 三") - 1)
    r.type("字")
    r.key(#selector(NSResponder.insertNewline(_:)))
    try equal(r.editor.folds, [at(r, "# 三")], "lines before it")
    r.go(at(r, "三"))
    r.type("第")
    try equal(r.editor.folds, [at(r, "# 第三")], "its words")
    try r.check("typed")
    r.undo(); r.undo(); r.undo()
    try equal(r.d.string, text)
    try equal(r.editor.folds, [at(r, "# 三")])
    try r.check("undone")
    r.redo(); r.redo(); r.redo()
    try equal(r.editor.folds, [at(r, "# 第三")])
    r.go(at(r, "# 第"))
    r.key(#selector(NSResponder.insertNewline(_:)))
    try equal(r.editor.folds, [at(r, "# 第")], "a line right before it")
    try r.check("moved down")
  }
  check("folds: no longer a heading: open; undone: folded again, redone: open again") {
    let r = Rig(text, at: 0)
    r.editor.folds = [0]
    r.d.edit(TextEdit(range: NSRange(location: 0, length: 2), text: "", selection: NSRange(location: 0, length: 0)), .other, before: r.t.place)
    try equal(r.editor.folds, [])
    try r.check("open")
    r.undo()
    try equal(r.editor.folds, [0])
    try r.check("folded again")
    r.redo()
    try equal(r.editor.folds, [])
    r.undo()
    try equal(r.editor.folds, [0])
  }
  check("folds: a line deleted never hands its fold on") {
    let r = Rig("# 一\n甲\n# 二\n乙", at: 0)
    r.editor.folds = [0]
    r.d.edit(TextEdit(range: NSRange(location: 0, length: 6), text: "", selection: NSRange(location: 0, length: 0)), .other, before: r.t.place)
    try equal(r.d.string, "# 二\n乙")
    try equal(r.editor.folds, [])
    r.undo()
    try equal(r.editor.folds, [0])
    // glued to a heading before it
    r.editor.load("# 一\n# 二\n乙")
    r.editor.folds = [4]
    r.d.edit(TextEdit(range: NSRange(location: 3, length: 1), text: "", selection: NSRange(location: 3, length: 0)), .other, before: r.t.place)
    try equal(r.editor.folds, [])
    r.undo()
    try equal(r.editor.folds, [4])
  }
  check("folds: moving past one") {
    let r = Rig(text, at: 0)
    r.editor.folds = [0]
    let end = 3, next = at(r, "# 三")
    func at2(_ s: Selector, _ from: Int, _ to: Int, _ what: String) throws {
      r.go(from)
      r.key(s)
      try equal(r.t.place.selection, NSRange(location: to, length: 0), what)
      try equal(r.editor.folds, [0], "\(what): still folded")
    }
    try at2(#selector(NSResponder.moveRight(_:)), end, next, "→")
    try at2(#selector(NSResponder.moveLeft(_:)), next, end, "←")
    try at2(#selector(NSResponder.moveDown(_:)), end, next + 3, "↓")
    try at2(#selector(NSResponder.moveUp(_:)), next, 0, "↑")
    try at2(#selector(NSResponder.moveToRightEndOfLine(_:)), 0, end, "⌘→")
    try at2(#selector(NSResponder.moveToEndOfParagraph(_:)), 0, end, "⌥↓")
    try at2(#selector(NSResponder.moveToLeftEndOfLine(_:)), next, next, "⌘←")
    r.go(end)
    r.key(#selector(NSResponder.moveWordRight(_:)))
    try expect(r.t.place.selection.location > next, "⌥→ goes on in the next line shown: \(r.t.place)")
    try equal(r.editor.folds, [0])
  }
  check("folds: what is hidden is selected, copied and never deleted unseen") {
    let r = Rig(text, at: 0)
    r.editor.folds = [0]
    let next = at(r, "# 三")
    // the folded line, as three clicks take it (its break too)
    r.t.setSelectedRange(r.t.selectionRange(forProposedRange: NSRange(location: 2, length: 0), granularity: .selectByParagraph))
    try equal(r.t.place.selection, NSRange(location: 0, length: next))
    r.t.copy(nil)
    try equal(r.t.board.string(forType: .string), String(text.prefix(next)))
    // its words alone
    r.t.setSelectedRange(NSRange(location: 0, length: 3))
    r.t.copy(nil)
    try equal(r.t.board.string(forType: .string), "# 一")
    // out of it on both sides
    r.t.setSelectedRange(NSRange(location: 2, length: 4))
    let s = r.t.place.selection
    try equal(s, NSRange(location: 2, length: next + 2 - 2))
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, text, "the first time it opens")
    try equal(r.editor.folds, [])
    try equal(r.t.place.selection, s, "the selection is the same words")
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, "# 三\n丁")
    r.undo()
    try r.check("undone")
  }
  check("folds: ⌫ and ⌦ at its edges open it") {
    for (key, from) in [(#selector(NSResponder.deleteBackward(_:)), at(Rig(text), "# 三")), (#selector(NSResponder.deleteForward(_:)), 3), (#selector(NSResponder.deleteWordForward(_:)), 3)] {
      let r = Rig(text, at: 0)
      r.editor.folds = [0]
      r.go(from)
      r.key(key)
      try equal(r.d.string, text)
      try equal(r.editor.folds, [], "\(key)")
      try equal(r.t.place.selection, NSRange(location: from, length: 0))
      try r.check("\(key)")
    }
  }
  check("folds: typing over one, ↩ at its line's end, a place in it") {
    let r = Rig(text, at: 0)
    r.editor.folds = [0]
    r.t.setSelectedRange(NSRange(location: 2, length: 4))
    r.type("新")
    try equal(r.d.string, "# 新三\n丁")
    try r.check("typed over")
    r.undo()
    try equal(r.d.string, text)
    r.editor.folds = [0]
    r.go(3)
    r.key(#selector(NSResponder.insertNewline(_:)))
    try equal(r.d.string, "# 一\n\n甲\n乙\n## 二\n丙\n\n# 三\n丁")
    try equal(r.editor.folds, [], "the new line is seen")
    r.undo()
    r.editor.folds = [0, at(r, "## 二")]
    r.go(at(r, "丙"))
    try equal(r.editor.folds, [], "both open")
    try equal(r.t.place.selection.location, at(r, "丙"))
    try r.check("gone in")
  }
  check("folds: undo lands in one") {
    let r = Rig(text, at: 0)
    r.go(at(r, "丙"))
    r.type("x")
    r.go(0)
    r.editor.folds = [0, at(r, "## 二")]
    r.undo()
    try equal(r.d.string, text)
    try equal(r.editor.folds, [])
    try r.check("undone")
  }
  check("folds: the caret goes to the end of the line it is folded at") {
    let r = Rig(text)
    r.go(at(r, "丙"))
    r.editor.toggleFold(at: 0)
    try equal(r.t.place.selection, NSRange(location: 3, length: 0))
    r.type("x")
    try equal(r.d.string, "# 一x" + text.dropFirst(3))
    try equal(r.editor.folds, [0], "writing there leaves it")
    r.undo()
    try equal(r.editor.folds, [0])
    try r.check("undone")
    // a cell being written
    let c = Rig("# 一\n| a | b |\n| --- | --- |\n| c | d |\n# 二")
    c.editor.tables.go(CellPlace(table: 4, row: 1, column: 0))
    c.editor.toggleFold(at: 0)
    try expect(c.editor.tables.active == nil && c.window.firstResponder === c.t, "the cell is left")
    try equal(c.t.place.selection, NSRange(location: 3, length: 0))
    try r.check("in a table")
    c.editor.toggleFold(at: 0)
    try r.check("the table again")
  }
  check("folds: over the cell being written, its row taller for the marks that show") {
    let r = Rig("# 一\n甲\n## 二\n| 甲 | 乙 |\n| --- | --- |\n| **丙丙丙丙** | 丁 |\n# 三\n尾", at: 0)
    let s = r.d.text.range(of: "丙")
    r.t.go(Place(selection: NSRange(location: s.location, length: 0), cell: CellPlace(table: r.d.text.range(of: "| 甲").location, row: 1, column: 0)))
    r.editor.foldAll(true)
    try equal(r.t.place.selection, NSRange(location: 3, length: 0))
    try r.check("folded")
  }
  check("folds: a selection from inside the last one to the article's end") {
    let r = Rig("头\n# 一\n甲乙丙", at: 0)
    r.go(7, 2)
    r.editor.foldAll(true)
    try equal(r.t.place.selection, NSRange(location: 5, length: 0))
    try r.check("folded")
    // from before it, it stays
    r.editor.folds = []
    r.go(0, 9)
    r.editor.foldAll(true)
    try equal(r.t.place.selection, NSRange(location: 0, length: 9))
  }
  check("folds: everything is selected and copied, the one at the end too") {
    let r = Rig(text, at: 0)
    r.editor.folds = [0, at(r, "# 三")]
    r.t.selectAll(nil)
    try equal(r.t.place.selection, NSRange(location: 0, length: r.d.text.length))
    r.t.copy(nil)
    try equal(r.t.board.string(forType: .string), text)
    try equal(r.editor.folds.count, 2)
    r.go(0)
    r.key(#selector(NSResponder.moveToEndOfDocumentAndModifySelection(_:)))
    try equal(r.t.place.selection, NSRange(location: 0, length: r.d.text.length))
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, text)
    try equal(r.editor.folds, [])
    try equal(r.t.place.selection, NSRange(location: 0, length: r.d.text.length))
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, "")
  }
  check("folds: the system writes across one: nothing is lost") {
    let r = Rig(text, at: 0)
    r.editor.folds = [0]
    let s = r.t.textStorage!
    r.t.shouldChangeText(in: NSRange(location: 0, length: s.length), replacementString: nil)
    s.replaceCharacters(in: NSRange(location: 2, length: 4), with: "都换")
    r.t.didChangeText()
    try equal(r.d.string, text)
    try equal(r.editor.folds, [])
    try r.check("shown")
    // on either side of it, it stays
    r.editor.folds = [0]
    r.t.shouldChangeText(in: NSRange(location: 2, length: 1), replacementString: nil)
    s.replaceCharacters(in: NSRange(location: 2, length: 1), with: "甲乙")
    r.t.didChangeText()
    try equal(r.editor.folds, [0])
    try expect(r.d.string.hasPrefix("# 甲乙\n甲\n乙"), r.d.string)
  }
  check("folds: the triangle and the dots") {
    let r = Rig(text + "\n- 甲\n  - 乙\n" + String(repeating: "长", count: 200), at: 0)
    try expect(r.t.triangle(0) != nil, "a triangle")
    let list = at(r, "- 甲")
    let t = r.t.triangle(list)!, h = r.t.triangle(0)!
    r.t.hover(NSPoint(x: h.midX + 200, y: h.midY))
    try equal(r.t.hovered, 0)
    r.t.hover(NSPoint(x: h.midX, y: h.midY + 40))
    try equal(r.t.hovered, nil, "a line that can't be folded")
    try expect(r.t.clickFold(NSPoint(x: t.midX, y: t.midY)), "clicked")
    try equal(r.editor.folds, [list])
    let q = r.t.map.pieces.first { $0.kind == .fold }!, dots = r.t.more(q)!
    try expect(dots.minX > t.maxX && dots.maxX <= r.t.bounds.width && abs(dots.midY - r.t.triangle(list)!.midY) < 2, "\(dots) \(t)")
    try expect(!r.t.clickFold(NSPoint(x: dots.maxX + 20, y: dots.midY)), "beside them")
    try expect(r.t.clickFold(NSPoint(x: dots.midX, y: dots.midY)), "the dots")
    try equal(r.editor.folds, [])
  }
  check("folds: what is seen stays where it is when something above folds") {
    let body = (1...80).map { "第 \($0) 行" }.joined(separator: "\n")
    let r = Rig("# 一\n\(body)\n# 二\n\(body)", at: 0)
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    let words = at(r, "# 二") + 40
    func y() -> CGFloat {
      let g = r.t.layout.glyphIndexForCharacter(at: r.t.map.display(words))
      return r.t.layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil).minY - r.editor.contentView.bounds.minY
    }
    r.t.scroll(NSPoint(x: 0, y: r.t.layout.lineFragmentRect(forGlyphAt: r.t.map.display(words) - 20, effectiveRange: nil).minY))
    let was = y()
    r.editor.toggleFold(at: 0)
    try expect(abs(y() - was) <= 2, "folded: \(was) → \(y())")
    r.editor.toggleFold(at: 0)
    try expect(abs(y() - was) <= 2, "opened: \(was) → \(y())")
  }
}
