// How each way of writing looks, in the body and in a cell; what a click on it opens.
import AppKit

private func at(_ r: Rig, _ s: String, _ by: Int = 0) -> Int { r.d.text.range(of: s).location + by }
private func look(_ r: Rig, _ s: String, _ by: Int = 0) -> [NSAttributedString.Key: Any] { r.t.textStorage!.attributes(at: r.t.map.display(at(r, s, by)), effectiveRange: nil) }
/// The middle of a character, in the view.
private func point(_ r: Rig, _ s: String, _ by: Int = 0) -> NSPoint {
  r.t.layout.ensureLayout(for: r.t.textContainer!)
  let g = r.t.layout.glyphRange(forCharacterRange: NSRange(location: r.t.map.display(at(r, s, by)), length: 1), actualCharacterRange: nil)
  let b = r.t.layout.box(of: g)
  return NSPoint(x: b.midX + r.t.textContainerOrigin.x, y: b.midY + r.t.textContainerOrigin.y)
}
private func band(_ r: Rig, _ s: String) -> Band? { look(r, s)[.pmBand] as? Band }
private func patch(_ r: Rig, _ s: String) -> Patch? { look(r, s)[.pmPatch] as? Patch }

func registerLookTests() {
  check("look: a link to nothing is grey, one to a note says how that begins") {
    let text = "头\n看 [[甲]] 和 [[ 甲 |这里]] 和 [[念念不忘/a]]\n\n| [[甲]] | [[念念不忘/a]] | b |\n| --- | --- | --- |\n| c | d | e |\n末"
    let r = Rig(text, at: 0), g = r.editor.tables.grids[0], theme = r.editor.theme, table = (text as NSString).range(of: "| [[").location
    r.drawing()
    r.settle()
    func at(_ s: NSTextStorage, _ d: Int) -> [NSAttributedString.Key: Any] { s.attributes(at: d, effectiveRange: nil) }
    func body(_ what: String, _ skip: Int) -> [NSAttributedString.Key: Any] { at(r.t.textStorage!, r.t.map.display((text as NSString).range(of: what).location + skip)) }
    func drawn(_ c: Int) -> [NSAttributedString.Key: Any] { let s = g.laid(0, c)!.storage; return at(s, s.length - 3) }
    func same(_ a: [NSAttributedString.Key: Any], _ c: NSColor, _ what: String) throws {
      try equal(a[.foregroundColor] as? NSColor, c, what)
      if let p = a[.pmPatch] as? Patch { try equal(p.colour, c.withAlphaComponent(c == theme.muted ? c.alphaComponent * 0.08 : 0.09), what) }
      if let u = a[.underlineColor] as? NSColor { try equal(u, c, what) }
    }
    func all(_ gone: Bool, _ hint: String?, _ what: String) throws {
      let ink = gone ? theme.muted : theme.pomelo
      try same(body("[[甲]]", 2), ink, what + ": a chip"); try same(body("这里", 0), ink, what + ": its own words"); try same(drawn(0), ink, what + ": in a cell")
      try same(body("[[念念不忘/a]]", 7), theme.pomelo, what + ": the note")
      try equal(body("[[念念不忘/a]]", 7)[.toolTip] as? String, hint, what); try equal(drawn(1)[.toolTip] as? String, hint, what)
      try expect(body("[[甲]]", 2)[.toolTip] == nil, what)
      try equal(g.tips.map { $0.words as String }, hint.map { [$0] } ?? [], what)
      try r.check(what)
    }
    try all(false, nil, "not known yet")
    let steps = r.d.history.past.count, note = linkKey("念念不忘/a")
    r.t.drawings.learn(["甲": Linked(gone: true), note: Linked(hint: "买菜")])
    r.settle()
    try all(true, "买菜", "found and not found")
    // the mouse stops on the words in the cell, and nothing there says it can be clicked
    let box = g.rect(0, 1)!, tip = g.tips[0].rect
    try expect(box.contains(tip) && tip.width > 25 && tip.height > 10, "\(tip) in \(box)")
    try expect(g.pointer(at: NSPoint(x: tip.maxX - 4, y: tip.midY)) == .pointingHand && g.pointer(at: NSPoint(x: g.rect(0, 0)!.midX, y: tip.midY)) == .iBeam, "the pointer")
    // written in, the cell looks the same; what is composed is let be, and catches up
    r.t.go(Place(selection: NSRange(location: table + 2, length: 0), cell: CellPlace(table: table, row: 0, column: 0)))
    try same(at(r.cell.textStorage!, 2), theme.muted, "the cell being written")
    r.t.go(Place(selection: NSRange(location: text.utf16.count, length: 0)))
    r.compose("ni")
    r.t.drawings.learn(["甲": Linked()])
    r.settle(0.05)
    try same(body("[[甲]]", 2), theme.muted, "while composing")
    r.input.insertText("你", replacementRange: r.none)
    r.settle()
    try all(false, "买菜", "there again")
    try equal(r.d.history.past.count, steps + 1, "only what was typed is a step")
  }
  check("looks: quotes and callouts, from their first line to their last") {
    let r = Rig("头\n> 甲\n> 乙\n\n> [!WARNING] 丙\n> 丁\n尾", at: 0)
    r.drawing()
    r.settle()
    try equal(band(r, "甲"), Band(.quote, top: true))
    try equal(band(r, "乙"), Band(.quote, bottom: true))
    try equal(band(r, "丙"), Band(.callout("warning"), top: true))
    try expect(band(r, "丁")!.bottom && band(r, "丁")!.below == 3, "\(band(r, "丁")!)")
    try equal(look(r, "丁")[.foregroundColor] as? NSColor, r.t.styler.theme.text)
    try equal(look(r, "甲")[.foregroundColor] as? NSColor, r.t.styler.theme.muted)
    try expect(r.t.drawings.asked.isEmpty, "the head's icon is there")
    // the last line taken away: the one before it ends the block now
    r.go(at(r, "> 乙"), 4)
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(band(r, "甲"), Band(.quote, top: true, bottom: true))
    r.settle()
    try r.check("one line less")
    // another kind
    r.go(at(r, "WARNING"), 7)
    r.t.insertText("TIP", replacementRange: r.none)
    try equal(band(r, "丁")?.kind, .callout("tip"))
    r.settle()
    try r.check("another kind")
  }
  check("looks: a callout's first line of only its mark takes no room away from the caret") {
    let r = Rig("头\n> [!TIP]\n> 甲\n尾", at: 0)
    r.drawing()
    r.settle()
    let one = r.t.styler.theme.lineHeight(), head = r.t.row(r.t.map.display(at(r, "> [")))!
    try equal(head.height, 0)
    try expect(band(r, "甲")!.top && band(r, "甲")!.bottom, "it begins at the next line")
    let was = r.y(at(r, "尾"))
    // the words stand behind the icon
    let x = r.t.caretX(r.t.map.display(at(r, "甲")))
    try expect(x > r.t.styler.theme.gutter + r.t.styler.theme.quote + 20, "\(x)")
    try r.check("shut")
    r.go(1)
    r.key(#selector(NSResponder.moveDown(_:)))
    try expect(r.t.place.selection.location > 1 && r.t.place.selection.location <= at(r, "尾"), "\(r.t.place)")
    try expect(r.t.row(r.t.map.display(at(r, "> [")))!.height >= one, "there with the caret in the block")
    try equal(r.y(at(r, "尾")), was + one)
    try expect(!band(r, "甲")!.top, "the icon is on the first line again")
    r.settle()
    try r.check("open")
    r.go(0)
    try equal(r.y(at(r, "尾")), was)
    // with words behind it, or alone, it is a line like others
    for s in ["> [!TIP] 题\n> 甲\n尾", "> [!TIP]\n尾"] { let q = Rig("头\n" + s, at: 0); try expect(q.t.row(q.t.map.display(2))!.height >= one, s) }
  }
  check("looks: code's colours, and what is written in it before the new ones are there") {
    let r = Rig("头\n```swift\nlet a = 1\n\nlet b = 2\n```\n尾", at: 0)
    let source = r.drawing(), theme = r.t.styler.theme
    func colour(_ s: String, _ by: Int = 0) -> NSColor? { look(r, s, by)[.foregroundColor] as? NSColor }
    try equal(colour("let a"), theme.text, "plain until they come")
    r.settle()
    try equal(colour("let a"), theme.tone[.keyword])
    try equal(colour("2"), theme.tone[.number])
    try equal(colour("a ="), theme.text)
    try expect(band(r, "```swift")!.top && band(r, "```\n尾")!.bottom, "round ends")
    try equal(r.t.row(r.t.map.display(at(r, "```swift", 8)))!.height, theme.codeHeight + (theme.codePad * 0.35).rounded(), "a fence has its line though its marks are hidden")
    try r.check("coloured")
    source.delay = 0.05
    r.go(at(r, "let b"))
    r.type("x ")
    try equal(colour("let b"), theme.tone[.keyword], "still, moved with it")
    try equal(colour("2"), theme.tone[.number])
    try equal(colour("let a"), theme.tone[.keyword])
    r.settle()
    try r.check("new colours")
    r.type("/*")
    r.settle()
    r.undo()
    r.settle()
    try r.check("undone")
  }
  check("looks: a rule, highlights, inline code, tags, footnotes, a done task") {
    let r = Rig("头\n---\n==默== ==🟢绿== `码` #签/二 注[^1]\n- [x] 完", at: 0)
    let theme = r.t.styler.theme
    try equal(band(r, "---"), Band(.rule(from: 0)))
    try equal(look(r, "---")[.foregroundColor] as? NSColor, .clear)
    // a mark's one character is as wide as it is drawn, its hidden marks take nothing
    let one = r.t.layout.box(of: r.t.layout.glyphRange(forCharacterRange: r.t.map.display(NSRange(location: at(r, "默"), length: 1)), actualCharacterRange: nil))
    try equal(one.width, theme.size)
    try equal(patch(r, "默"), Patch(theme.marker, 0.42, 0.92))
    try equal(patch(r, "绿"), Patch(theme.tints["mint"]!, radius: 3))
    try equal(patch(r, "码"), Patch(theme.code, radius: 4))
    try equal(patch(r, "签"), Patch(theme.marker, 0.56, 0.94))
    try expect((look(r, "1]")[.baselineOffset] as? CGFloat ?? 0) > 0, "raised")
    try expect(look(r, "完")[.strikethroughStyle] != nil, "struck")
    try r.check("shut")
    r.go(at(r, "---", 1))
    try equal(band(r, "---"), Band(.rule(from: theme.size * 3)))
    try expect(look(r, "---")[.foregroundColor] as? NSColor != .clear, "its marks show")
    try r.check("on the rule")
    r.go(at(r, "码"))
    try r.check("in the code")
  }
  check("looks: 柚子链接") {
    let r = Rig("头\n[[念念不忘/一条]] [[文章]] [[摸鱼读读/书|那本]] [报告](%E6%8A%A5.pdf)", at: 0)
    r.drawing(["报.pdf": NSSize(width: 10, height: 10)])
    r.settle()
    func box(_ s: String) -> AtomBox.Kind? { (look(r, s)[.pmAtom] as? AtomBox)?.kind }
    if case .drawn(let k)? = box("[[念") { try equal(k.kind, .mark("module/notes")) } else { throw Failure(what: "a sticker in front") }
    if case .drawn(let k)? = box("[[文") { try equal(k.kind, .mark("module/articles")) } else { throw Failure(what: "a sticker in front") }
    try expect(look(r, "念念不忘/")[.pmHidden] != nil && look(r, "一条")[.pmHidden] == nil, "the module's name is a mark")
    try equal(box("[报"), .clip)
    try equal((look(r, "那本")[.pmLink] as? LinkMark)?.target, .wiki("摸鱼读读/书"))
    try expect(look(r, "摸鱼")[.pmHidden] != nil, "only the words")
    try r.check("shut")
    r.go(at(r, "一条"))
    try expect(look(r, "念念不忘/")[.pmHidden] == nil, "all of it with the caret in it")
    r.settle()
    try r.check("open")
  }
  check("links: other lines at once, the one being written with ⌘; the pencil") {
    let r = Rig("头\n[字](https://e.com) www.a.cn [[念念不忘/一条]] #签/ [报](a.pdf)\n尾", at: 0)
    r.drawing(["a.pdf": NSSize(width: 10, height: 10)])
    r.settle()
    var opened: [LinkTarget] = [], edited: [NSRange] = []
    r.editor.opened = { opened.append($0) }
    let want: [(String, Int, LinkTarget)] = [("字]", 0, .url("https://e.com")), ("www", 1, .url("https://www.a.cn")), ("一条", 0, .wiki("念念不忘/一条")), ("#签", 1, .tag("签")), ("报]", 0, .file("a.pdf"))]
    for (s, by, target) in want {
      opened = []
      try expect(r.t.opens(at: point(r, s, by), command: false), "a hand on \(s)")
      try expect(r.t.clickLink(point(r, s, by)), s)
      try equal(opened, [target])
    }
    try equal(r.t.place.selection.location, 0, "the caret stays")
    try expect(!r.t.clickLink(point(r, "头")) && !r.t.clickLink(NSPoint(x: 700, y: point(r, "头").y)), "words, and beside them")
    r.go(at(r, "字]"))
    opened = []
    try expect(!r.t.clickLink(point(r, "www", 1)), "on the line being written")
    try expect(r.t.clickLink(point(r, "www", 1), command: true), "⌘")
    try equal(opened, [.url("https://www.a.cn")])
    let link = NSRange(location: at(r, "[字"), length: "[字](https://e.com)".utf16.count), pencil = point(r, "https://e")
    r.editor.editLink = nil
    try expect(!r.t.clickLink(pencil), "nobody to ask")
    r.editor.editLink = { edited.append($0) }
    try expect(r.t.clickLink(pencil), "the pencil")
    try equal(edited, [link])
    let on = r.window.convertToScreen(r.t.convert(NSRect(origin: pencil, size: .zero), to: nil)).origin
    try expect(r.editor.pencilRect(link)?.contains(on) == true, "where it is: \(String(describing: r.editor.pencilRect(link))) \(on)")
    r.go(0)
    try expect(r.editor.pencilRect(link) == nil, "not showing")
    r.window.makeFirstResponder(nil)
    opened = []
    try expect(r.t.clickLink(point(r, "字]")), "no line is being written")
  }
  check("cells: dressed; the one being written shows the marks at the caret") {
    let r = Rig("头\n\n| 甲 | 乙 |\n| --- | --- |\n| a **粗** `x\\|y` 尾 | [字](https://example.com/\(String(repeating: "a", count: 60))) |\n| $x$ ![](p.png) | 丙<br>*丁* |\n", at: 0)
    r.drawing(["p.png": NSSize(width: 600, height: 600)])
    r.settle()
    let g = r.editor.tables.grids[0], theme = r.t.styler.theme
    func cell(_ row: Int, _ c: Int) -> NSTextStorage { g.laid(row, c)!.storage }
    func look(_ s: NSTextStorage, _ w: String) -> [NSAttributedString.Key: Any] { s.attributes(at: (s.string as NSString).range(of: w).location, effectiveRange: nil) }
    try equal(cell(1, 0).string, "a **粗** `x|y` 尾")
    try expect((look(cell(1, 0), "粗")[.font] as! NSFont).fontName.contains("Semibold") && look(cell(1, 0), "**")[.pmHidden] != nil, "bold, its marks gone")
    try expect(look(cell(1, 0), "x|y")[.pmPatch] != nil, "code")
    try expect(look(cell(2, 1), "丁")[.obliqueness] != nil, "after a break")
    // as wide as what reads
    try expect(g.shape.widths[1] < theme.size * 5, "the address doesn't count: \(g.shape.widths)")
    let picture = cell(2, 0).attribute(.pmAtom, at: (cell(2, 0).string as NSString).range(of: "![").location, effectiveRange: nil) as! AtomBox
    try expect(picture.width <= theme.size * 12 && g.shape.heights[2] > 80, "\(picture.width) \(g.shape.heights)")
    try r.check("nobody in it")
    // the caret in a cell: only the group it touches
    let c = CellPlace(table: g.table, row: 1, column: 0)
    r.t.go(Place(selection: NSRange(location: at(r, "a **"), length: 0), cell: c))
    try expect(look(r.cell.textStorage!, "**")[.pmHidden] != nil, "not touched")
    let width = g.shape.widths[0]
    for _ in 0..<2 { r.key(#selector(NSResponder.moveRight(_:))) }
    try equal(r.cell.place.selection.location, at(r, "**粗"))
    try expect(look(r.cell.textStorage!, "**")[.pmHidden] == nil && look(r.cell.textStorage!, "`")[.pmHidden] == nil, "touched")
    try expect(look(r.cell.textStorage!, "`")[.pmAtom] != nil, "the code isn't")
    try equal(g.shape.widths[0], width, "the column stays")
    r.type("字")
    try equal(r.d.text.substring(with: NSRange(location: at(r, "| a 字"), length: 9)), "| a 字**粗*")
    r.undo()
    r.key(#selector(NSResponder.moveRight(_:))); r.key(#selector(NSResponder.moveRight(_:)))
    r.type("更")
    try expect(r.d.string.contains("**更粗**"), r.d.string)
    try expect((look(r.cell.textStorage!, "更")[.font] as! NSFont).fontName.contains("Semibold"), "bold as it is typed")
    try r.check("typed")
    // the address is one stop, one delete
    let l = CellPlace(table: g.table, row: 1, column: 1)
    r.t.go(Place(selection: NSRange(location: at(r, "](h", 1), length: 0), cell: l))
    var stops: [Int] = []
    for _ in 0..<3 { r.key(#selector(NSResponder.moveRight(_:))); stops.append(r.cell.place.selection.location) }
    let end = at(r, ") |") // after the address
    try equal(stops, [at(r, "https"), end, end + 1])
    r.key(#selector(NSResponder.moveLeft(_:))); r.key(#selector(NSResponder.moveLeft(_:)))
    try equal(r.cell.place.selection.location, at(r, "https"))
    try r.check("in the link")
    r.key(#selector(NSResponder.moveRight(_:)))
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try expect(r.d.string.contains("| [字]() |"), r.d.string)
    r.undo()
    try expect(r.d.string.contains("https://example.com/aaa"), "back")
    r.editor.tables.out(0)
    r.settle()
    try r.check("out again")
  }
  check("look: the sticker belongs to its link") {
    let text = "头\n看 [[文]] 和 [[念念不忘/a]]\n\n| 甲 [[文]] | 二 |\n| --- | --- |\n末"
    let r = Rig(text, at: 0), g = r.editor.tables.grids[0]
    r.drawing()
    r.settle()
    var opened: [LinkTarget] = []
    r.editor.opened = { opened.append($0) }
    let one = point(r, "[[文]]"), note = point(r, "[[念念不忘/a]]"), b = g.glyph(0, 0, at: 2, len: 1)!, cell = NSPoint(x: b.midX, y: b.midY)
    try expect([one, note].allSatisfy { r.t.opens(at: $0, command: false) } && g.pointer(at: cell) == .pointingHand, "the hand")
    try expect(r.t.clickLink(one) && r.t.clickLink(note) && g.clickLink(cell), "a click")
    try equal(opened, [.wiki("文"), .wiki("念念不忘/a"), .wiki("文")])
    // where it is being written: as the name, with ⌘
    r.go(at(r, "看"))
    try expect(!r.t.opens(at: one, command: false) && !r.t.clickLink(one) && r.t.opens(at: one, command: true) && r.t.clickLink(one, command: true), "on the line being written")
    r.t.go(Place(selection: NSRange(location: at(r, "甲 "), length: 0), cell: CellPlace(table: g.table, row: 0, column: 0)))
    r.settle()
    try expect(g.pointer(at: cell) == .iBeam && !g.clickLink(cell) && g.pointer(at: cell, command: true) == .pointingHand && g.clickLink(cell, command: true), "in the cell being written")
    // nothing of that name: no hand, the page says so
    r.t.drawings.learn(["文": Linked(gone: true)])
    r.settle()
    try expect(!r.t.opens(at: one, command: true) && r.t.clickLink(one, command: true), "there is none")
    try r.check("after it")
  }
  check("cells: links open where it is only read") {
    let r = Rig("头\n\n| 甲 | [字](https://e.com) | [[念念不忘/a]] |\n| --- | --- | --- |\n| [附件](r.pdf) | #标签 | 二 |\n末", at: 0)
    r.drawing()
    r.editor.files = ["r.pdf": URL(fileURLWithPath: "/tmp/r.pdf")]
    r.t.drawings.learn([linkKey("念念不忘/a"): Linked(hint: "买菜")])
    r.settle()
    let g = r.editor.tables.grids[0]
    var opened: [LinkTarget] = []
    r.editor.opened = { opened.append($0) }
    func mid(_ row: Int, _ c: Int, _ at: Int) -> NSPoint { let b = g.glyph(row, c, at: at, len: 1)!; return NSPoint(x: b.midX, y: b.midY) }
    let links = [mid(0, 1, 1), mid(0, 2, 0), mid(0, 2, 7), mid(1, 0, 1), mid(1, 1, 1)], words = [mid(0, 0, 0), mid(1, 2, 0)]
    func all(_ what: String) throws {
      opened = []
      for p in links + words {
        let q = r.t.convert(p, from: g)
        try expect(r.t.hitTest(r.t.superview!.convert(q, from: r.t)) === r.t, what + ": the text takes the press")
        try equal(r.t.clickLink(q), links.contains(p), what + ": a click at \(p)")
        try expect(r.t.opens(at: q, command: false) == links.contains(p) && (g.pointer(at: p) == .pointingHand) == links.contains(p), what + ": the hand at \(p)")
      }
      try equal(opened, [.url("https://e.com"), .wiki("念念不忘/a"), .wiki("念念不忘/a"), .file("r.pdf"), .tag("标签")], what)
      try expect(g.tips.count == 1 && g.tips[0].words == "买菜" && g.tips[0].rect.contains(links[1]) && g.tips[0].rect.contains(links[2]), what + ": how it begins")
    }
    r.editor.readOnly = true
    try all("read")
    // it was being written in a cell when that ended
    r.editor.readOnly = false
    r.t.go(Place(selection: NSRange(location: at(r, "[字"), length: 0), cell: CellPlace(table: g.table, row: 0, column: 1)))
    r.settle()
    r.editor.readOnly = true
    r.settle()
    opened = []
    let p = mid(0, 1, 1)
    try expect(r.t.opens(at: r.t.convert(p, from: g), command: false) && r.t.clickLink(r.t.convert(p, from: g)), "the cell it was in")
    try equal(opened, [.url("https://e.com")])
    let pencil = mid(0, 1, 4)
    try expect(!r.t.opens(at: r.t.convert(pencil, from: g), command: false) && g.pointer(at: pencil) == .iBeam, "nothing to ask for with a pencil")
    // beside the table there is nothing
    try expect(!r.t.clickLink(NSPoint(x: g.frame.maxX + 30, y: g.frame.midY)), "beside it")
  }
  check("cells: links open, the pencil asks") {
    let r = Rig("头\n\n| 甲 | [字](https://e.com) |\n| --- | --- |\n| [[文]] | 二 |\n", at: 0)
    r.drawing()
    r.settle()
    let g = r.editor.tables.grids[0]
    var opened: [LinkTarget] = [], edited: [NSRange] = []
    r.editor.opened = { opened.append($0) }
    r.editor.editLink = { edited.append($0) }
    func mid(_ row: Int, _ c: Int, _ at: Int) -> NSPoint { let b = g.glyph(row, c, at: at, len: 1)!; return NSPoint(x: b.midX, y: b.midY) }
    try expect(g.clickLink(mid(0, 1, 1)) && g.clickLink(mid(1, 0, 2)), "both")
    try equal(opened, [.url("https://e.com"), .wiki("文")])
    try expect(!g.clickLink(mid(0, 0, 0)), "words")
    r.t.go(Place(selection: NSRange(location: at(r, "字]"), length: 0), cell: CellPlace(table: g.table, row: 0, column: 1)))
    try expect(!g.clickLink(mid(0, 1, 1)), "in the cell being written")
    try expect(g.clickLink(mid(0, 1, 1), command: true), "⌘")
    try expect(g.clickLink(mid(0, 1, 4)), "the pencil")
    let link = NSRange(location: at(r, "[字"), length: "[字](https://e.com)".utf16.count)
    try equal(edited, [link])
    try expect(r.editor.pencilRect(link) != nil, "where it is")
  }
  check("cells: what they are drawn with comes late; a row grows with it, the words above stay") {
    let r = Rig("头\n\n| 甲 | $x$ |\n| --- | --- |\n| :pm-star: | 二 |\n尾", at: 0)
    r.drawing()
    let source = FakeRenderer(delay: 0.02)
    source.instead = { k in k.kind == .math(display: false) ? .picture(Picture(image: NSImage(size: NSSize(width: 90, height: 70)), size: NSSize(width: 90, height: 70), descent: 20)) : nil }
    r.editor.renders = Renders(source)
    let was = r.editor.tables.grids[0].shape
    r.settle()
    let now = r.editor.tables.grids[0].shape
    try expect(now.heights[0] > was.heights[0] + 30 && now.widths[1] > was.widths[1], "\(was.heights) \(now.heights)")
    try expect(Set(source.asked).count == source.asked.count, "each once")
    try r.check("there")
  }
  check("looks: a backslash that escapes in a [[name]] is hidden with the marks, in a cell too") {
    let r = Rig("头\n[[甲\\|乙]] 丙\n\n| [[甲\\|乙]] | `x\\|y` |\n| --- | --- |\n| [[a\\*b]] | 丁 |\n", at: 0)
    r.drawing()
    r.settle()
    try expect(look(r, "\\|乙")[.pmHidden] != nil && look(r, "|乙")[.pmHidden] == nil, "the backslash goes, what it escapes stays")
    try r.check("shut")
    r.go(at(r, "甲"))
    try expect(look(r, "\\|乙")[.pmHidden] == nil, "it shows with the caret in it")
    r.settle()
    try r.check("open")
    r.go(0)
    let g = r.editor.tables.grids[0]
    /// What reads of a cell.
    func reads(_ s: NSTextStorage) -> String {
      var out = ""
      for i in 0..<s.length where s.attribute(.pmHidden, at: i, effectiveRange: nil) == nil && s.attribute(.pmAtom, at: i, effectiveRange: nil) == nil { out += (s.string as NSString).substring(with: NSRange(location: i, length: 1)) }
      return out
    }
    try equal(reads(g.laid(0, 0)!.storage), "甲|乙", "one name with a pipe in it, as on the web")
    try equal(reads(g.laid(0, 1)!.storage), "x|y")
    try equal(reads(g.laid(1, 0)!.storage), "a*b")
    r.t.go(Place(selection: NSRange(location: at(r, "a\\*b"), length: 0), cell: CellPlace(table: g.table, row: 1, column: 0)))
    try equal(reads(r.cell.textStorage!), "[[a\\*b]]", "all of it with the caret in it")
    r.settle()
    try r.check("in the cell")
  }
  check("looks: a picture that isn't there is its source, in red, alone on its line too; a file that is no picture only its source") {
    let r = Rig("头\n![](没有.png)\n段 ![图](没有.png) 落\n![](a.txt)\n> ![](没有.png)\n尾", at: 0), theme = Theme()
    r.drawing()
    r.editor.files = ["a.txt": URL(fileURLWithPath: #filePath)]
    r.settle()
    try equal(r.t.string, r.d.string, "no card")
    for by in [0, 3] {
      try equal(look(r, "![](没", by)[.foregroundColor] as? NSColor, theme.destructive)
      try equal(look(r, "![图]", by)[.foregroundColor] as? NSColor, theme.destructive)
      try equal(look(r, "> ![", by + 2)[.foregroundColor] as? NSColor, theme.destructive)
      try equal(look(r, "![](a", by)[.foregroundColor] as? NSColor, theme.text)
    }
    try expect(look(r, "![](没")[.pmHidden] == nil, "nothing of it is hidden")
    try r.check("shut")
    r.go(at(r, "![](没"))
    try expect(r.t.under.isEmpty, "nothing under it")
    try r.check("in it")
    r.go(0)
    // it is there now
    r.editor.files = ["没有.png": Rig.png(NSSize(width: 40, height: 30))]
    try expect(r.t.map.pieces.contains { $0.kind == .preview }, "a picture")
    try r.check("there")
    r.editor.files = [:]
    try equal(r.t.string, r.d.string)
    try r.check("gone again")
  }
}
