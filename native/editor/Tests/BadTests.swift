// What comes from outside is never what anybody expects: a page on the clipboard, an article, what the page or Rust hands over
// in JSON. None of it may bring the editor down. (Something that does takes this program with it: `-v` says which check it was.)
import AppKit

/// How many of each batch; `MANY_BAD=20`: so many times that.
private let many = ProcessInfo.processInfo.environment["MANY_BAD"].flatMap(Int.init) ?? 1

/// Numbers as only some readers take them: full-width, Arabic, ones that are letters, too large, none.
private let numbers = ["１", "１２３", "٣", "²", "Ⅷ", "五", "½", "-1", "-9223372036854775808", "9223372036854775807", "99999999999999999999", "1e999", "nan", "inf", "0", "", "+3", "3px", "0x10", "1.5"]
private let odd = ["\u{0}", "\u{301}", "\u{200D}", "\u{FEFF}", "\u{FFFC}", "\u{2028}", "\r", "\r\n", "\u{85}", "\u{FFFF}", "\u{10FFFF}", "👨‍👩‍👧", "🇨🇳", "𝒙", "ﷺ", "İ", "ß"]

private func mangled(_ s: String, _ g: inout Seeded) -> String {
  var u = Array(s.utf16)
  for _ in 0..<Int.random(in: 0...3, using: &g) where !u.isEmpty {
    let a = Int.random(in: 0..<u.count, using: &g), b = min(u.count, a + Int.random(in: 1...12, using: &g))
    switch Int.random(in: 0..<4, using: &g) {
    case 0: u.removeSubrange(a..<b)
    case 1: u.insert(contentsOf: Array(u[a..<b]), at: Int.random(in: 0...u.count, using: &g))
    case 2: u.insert(contentsOf: Array((Bool.random(using: &g) ? numbers : odd).randomElement(using: &g)!.utf16), at: a)
    default: u[a] = UInt16.random(in: 0...0xFFFF, using: &g)
    }
  }
  // (no half of a letter: all of it comes as UTF-8, or through `whole`)
  return String(decoding: u, as: UTF16.self)
}

private func badPage(_ g: inout Seeded) -> String {
  let n = { (g: inout Seeded) in numbers.randomElement(using: &g)! }
  let words = ["甲", "a b", "1. 乙", "| x |", "`c`", "https://a.com/x", "&#", "&#x", "&amp", "&nbsp;", "<!-- {\"fold\":true} -->", "# ", "\\", "$x$", "[[文]]", "\n"]
  let tags = ["p", "div", "span", "b", "i", "u", "s", "mark", "code", "pre", "h1", "h6", "h7", "ul", "ol", "li", "blockquote", "table", "tr", "td", "th", "caption", "a", "font", "math", "annotation", "input", "img", "br", "hr", "body", "o:p", "sup"]
  func attributes(_ g: inout Seeded) -> String {
    let one = [
      "style=\"background-color:#\(n(&g))\(n(&g))\"", "style=\"background:rgb(\(n(&g)),\(n(&g)) \(n(&g))/\(n(&g))%)\"", "style=\"font-weight:\(n(&g))\"", "style='mso-list:l0 level\(n(&g)) lfo1'", "style='mso-list:Ignore'",
      "start=\(n(&g))", "value='\(n(&g))'", "colspan=\(n(&g))", "rowspan='\(n(&g))'", "width=\(n(&g))", "href='https://a.com/\(odd.randomElement(using: &g)!)'", "href='\(n(&g)):'", "href='://'", "src='//a.com/(x|y)'", "alt='\(odd.randomElement(using: &g)!)'",
      "class='language-\(odd.randomElement(using: &g)!) katex-display'", "encoding='application/x-tex'", "type=checkbox checked", "data-list=check", "align=center", "style='white-space:pre;display:block'", "hidden", "style='text-align:\(n(&g))'",
    ]
    return (0..<Int.random(in: 0...2, using: &g)).map { _ in " " + one.randomElement(using: &g)! }.joined()
  }
  var out = "", open: [String] = []
  for _ in 0..<Int.random(in: 1...30, using: &g) {
    switch Int.random(in: 0..<10, using: &g) {
    case 0..<4: let t = tags.randomElement(using: &g)!; out += "<\(t)\(attributes(&g))>"; open.append(t)
    case 4..<6: out += "</\((Bool.random(using: &g) ? open.popLast() : nil) ?? tags.randomElement(using: &g)!)>"
    case 6: out += "&#\(Bool.random(using: &g) ? "x" : "")\(n(&g));"
    default: out += Bool.random(using: &g) ? words.randomElement(using: &g)! : odd.randomElement(using: &g)!
    }
  }
  return mangled(out, &g)
}

private func badArticle(_ g: inout Seeded) -> String {
  let bits = [
    "# ", "###### ", "- ", "* ", "+ ", "1. ", "999999999. ", "1234567890. ", "１. ", "- [x] ", "- [ ]", "> ", ">", "> [!NOTE] ", "> [!TIP]\n", "```", "```js\n", "~~~~", "$$", "$$x$$", "$x$", "---", "***", "| a | b |\n| --- | :-: |\n", "| 一 |\n|-|\n| ` |",
    "| x | y\\", "|", "\\|", "<br>", "**", "__", "~~", "~", "==", "==🟢", "`", "``", "[", "]", "](", "[[", "]]", "[[念念不忘/", "![](", "![](a.png)", "![](没有.png)", "[f](a.pdf)", "[](", ")", "[^", "[^1]: ", "[^1]", "<https://a.com>", "https://a.com/%E4%B8", "www.", ":pm-star:", ":pm-", "#标签", "#a/", "<!-- {\"fold\":true} -->", " <!-- {\"fold\":true} -->",
    "\n", "\n", "\n", "\n\n", "\t", "  ", "字", "a", "The ", "\\", "%", "%25",
  ]
  return mangled((0..<Int.random(in: 1...30, using: &g)).map { _ in Int.random(in: 0..<8, using: &g) == 0 ? odd.randomElement(using: &g)! : bits.randomElement(using: &g)! }.joined(), &g)
}

func registerBadTests() {
  check("bad: a colour in full-width digits on the clipboard") {
    for c in ["#１２３", "#１２３４５６", "#ＡＢＣ", "#1２3", "#12", "#1", "#", "rgb(１,２,３)", "rgb()", "rgb(1,2", "#٣٣٣"] {
      try equal(markdown(fromHTML: "<p><b>一</b><span style=\"background-color:\(c)\">甲</span></p>"), c == "rgb(１,２,３)" ? "**一**==甲==" : "**一**甲", c)
    }
    try equal(markdown(fromHTML: "<p><b>一</b><span style=\"background-color:#FE0\">甲</span></p>"), "**一**==甲==")
  }
  check("bad: marks with nothing in them, numbers that go on too far") {
    let fold = " <!-- {\"fold\":true} -->"
    for s in ["#\(fold)", "# \(fold)", ">\(fold)", "> [!TIP]\(fold)", "- \(fold)", "> # \(fold)"] { _ = cellPaste(s) }
    for n in ["9223372036854775807", "999999999", "-9223372036854775808", "１２", "99999999999999999999"] { _ = markdown(fromHTML: "<ol start=\"\(n)\"><li>甲<li value='\(n)'>乙<ol><li>丙</ol><li>丁</ol>") }
    let t = "| 甲 |\n| --- |\n| 乙 |"
    for (table, row, column) in [(0, Int.max, 0), (0, Int.min, 0), (0, 0, Int.max), (0, 0, Int.min), (Int.min, 0, 0), (Int.max, 0, 0), (-1, 0, 0)] {
      let c = CellPlace(table: table, row: row, column: column), r = Rig(t, at: 0)
      try expect(r.editor.tables.spot(c) == nil && tableChange(r.d.parsed, c, .rowBelow) == nil, "\(c)")
      r.t.go(Place(selection: NSRange(location: 2, length: 0), cell: c))
      try expect(r.t.caret.cell != c, "\(c)")
    }
    for f in [Int.min, -1, 3, Int.max] { try expect(Folding.hidden(ParsedText("# 甲\n乙"), f) == nil, "\(f)") }
  }
  check("bad: any page can be pasted, anywhere") {
    var g = Seeded(1224)
    for n in 0..<600 * many {
      let html = badPage(&g)
      let words = markdown(fromHTML: html) ?? html
      _ = cellPaste(words)
      if n % 20 == 0 {
        let r = Rig("头\n\n| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁 |\n- 项\n末", at: 0)
        r.t.board.clearContents()
        r.t.board.setString(html, forType: .html)
        r.go(Int.random(in: 0...r.d.text.length, using: &g))
        r.t.paste(nil)
        r.undo()
        if let q = r.t.map.tables.first {
          r.t.go(Place(selection: NSRange(location: q.source.location + 2, length: 0), cell: CellPlace(table: q.source.location, row: 0, column: 0)))
          r.input.paste(nil)
        }
        try r.check("\(n): \(html.debugDescription)")
      }
    }
  }
  check("bad: an address in code no way of writing gives back") {
    // (it went on for ever: put in `<>`, taken out, put in)
    let html = "&#\u{FF11}\u{FF12}\u{FF13};[[\u{6587}]]&#\u{B2};&#x;&#x\u{2167};&#3px;\u{1D499}<code><h6 href='://;&#' href='://'>| x |<li></li>\u{FFFF}<span><math href='://' style='mso-list:Ignore'>`c`</br>&#x1.5;https://a.com/x"
    try expect(markdown(fromHTML: html)?.contains("a.com/x") == true, markdown(fromHTML: html) ?? "nil")
  }
  check("bad: rich text with anything in it") {
    var g = Seeded(1225)
    let bits = ["{", "}", "\\par ", "\\b ", "\\b0 ", "\\trowd", "\\cellx\(1000)", "\\intbl ", "\\cell ", "\\row ", "\\pard ", "\\ls1\\ilvl9 ", "{\\listtext\t1.\t}", "{\\listtext\t}", "\\'b0", "\\u-1?", "\\u55357?", "\\outlinelevel9 ", "\\highlight1 ", "\\itap9 ", "\\cellx-5", "甲", "a", "\t", "\\line ", "\\uc0"]
    for _ in 0..<200 * many {
      let rtf = "{\\rtf1\\ansi{\\fonttbl\\f0 Menlo;}{\\colortbl;\\red255\\green1\\blue1;}" + (0..<Int.random(in: 1...25, using: &g)).map { _ in bits.randomElement(using: &g)! }.joined() + "}"
      if let s = NSAttributedString(rtf: Data(rtf.utf8), documentAttributes: nil) { _ = markdown(from: s).map(cellPaste) }
    }
  }
  check("bad: any article can be read, opened, pasted into") {
    var g = Seeded(1226)
    for n in 0..<300 * many {
      let text = badArticle(&g), more = badArticle(&g), p = ParsedText(text), end = p.string.length
      _ = (p.targets, cellPaste(text), plainWords(text, cell: n % 2 == 0), markedFolds(p), decodeName(text), encodedAddress(text), Seen(p), CellText.whole(text))
      let a = Int.random(in: 0...end, using: &g), r = NSRange(location: a, length: Int.random(in: 0...end - a, using: &g))
      _ = (p.pasting(more, over: r, asIs: n % 3 == 0, beside: (n % 5 == 0, n % 7 == 0)), copied(r, p), p.into(r), linkAt(p, a))
      if n % 10 == 0 {
        let q = Rig(text, at: 0)
        q.drawing(["a.png": NSSize(width: 30, height: 20)])
        q.settle()
        for i in stride(from: 0, through: q.d.text.length, by: max(1, q.d.text.length / 6)) { q.go(i) }
        q.type("字")
        q.settle()
        // (not `check`: which font the system gives a joiner with nothing to join depends on what was there before)
        try expect(q.d.parsed == ParsedText(q.d.string), "\(n): \(text.debugDescription)")
      }
    }
  }
  check("bad: marks in marks a hundred thousand deep") {
    let n = 100_000
    for (a, b) in [("*_", "_*"), ("[", "](u)"), ("**", "**"), ("==", "=="), ("[[", "]]"), ("> ", ""), ("- ", ""), ("`", "`"), ("$", "$"), ("~~*", "*~~"), ("![", "](a)"), ("\\", ""), ("|", "|"), ("(", ")"), ("<", ">"), (":pm-", ":"), ("#a/", "")] {
      let text = String(repeating: a, count: n / a.utf16.count) + "字" + String(repeating: b, count: b.isEmpty ? 0 : n / b.utf16.count)
      let p = ParsedText(text)
      _ = (p.targets, Seen(p))
    }
  }
  check("bad: a place to go back to that is nowhere") {
    let big = [Int.min, -1, 0, 1, 7, 9, 30, 1 << 40, Int.max - 1, Int.max]
    let text = "# 题\n字\n\n| 甲 | 乙 |\n| --- | --- |\n| 一 | 二 |\n\n👨‍👩‍👧 末", at = (text as NSString).range(of: "| 甲").location
    var g = Seeded(1227)
    for n in 0..<200 * many {
      let b = Bridge()
      func any() -> Int { big.randomElement(using: &g)! }
      let part = [Double.greatestFiniteMagnitude, -1e300, -1, 0, 0.5, 1e18].randomElement(using: &g)!
      let spot = Spot(at: any(), len: any(), back: n % 2 == 0, cell: n % 3 == 0 ? nil : Spot.Cell(table: n % 3 == 1 ? at : any(), row: any(), column: any()), x: part, top: any(), part: part, folds: [0, 0, any(), any()], chars: n % 5 == 0 ? any() : text.utf16.count)
      try expect(b.load(1, text, spot: spot, same: n % 7 != 0), "not loaded")
      editorFrame(b.p, 1, 0, 0, 800, 600)
      _ = b.spot
      try equal(b.h.editor.document.string, text)
      b.h.editor.text.insertText("字", replacementRange: NSRange(location: NSNotFound, length: 0))
    }
    let b = Bridge()
    for caret in big { try expect(b.load(UInt64(b.h.open + 1), text, caret: caret), "not loaded at \(caret)") }
  }
  check("bad: anything in JSON from the page") {
    let keys = ["items", "no", "x", "y", "w", "h", "gx", "gy", "line", "icons", "edges", "mode", "assist", "from", "to", "rev", "text", "pick", "paths", "things"]
    let acts = ["links", "carry", "drop", "sizes", "dress", "bar", "suggested", "write", "files", "targets", "things", "", "?"]
    var g = Seeded(1228)
    let values: [Any] = [Int.min, -1, 0, 1, 2, Int.max, 1e300, -1e300, 0.5, "", "字", "always", "/没有/\u{0}a", "字\r\n\u{0}# 题", true, NSNull(), [Any](), [String: Any](), ["title": "字", "module": "notes", "id": Int.max, "insert": "[["], ["to": "文", "gone": true, "hint": "\u{0}"]]
    let edges = ["<svg><path d=\"M0 0L1 1\"/><path d=\"M0 0Z\"/></svg>left:1px;top:-..px", "<path d=\"M1e999 0 C\"/> d=\"Z\"", "d=\"", " d=\"M0 0L9 9\" d=\"M1 1C1 1 2 2 3e400 3\" left:9px top:9px", "\u{0}"]
    let b = Bridge()
    try expect(b.load(1, "甲 [[文]] 乙\n\n| 一 |\n| --- |\n| 二 |"), "load")
    editorFrame(b.p, 1, 50, 60, 800, 600)
    for _ in 0..<4000 * many {
      var v: [String: Any] = ["act": acts.randomElement(using: &g)!]
      for k in keys where Int.random(in: 0..<3, using: &g) == 0 {
        let any = { (g: inout Seeded) in values.randomElement(using: &g)! }
        switch k {
        case "items", "things", "paths": v[k] = (0..<Int.random(in: 0...3, using: &g)).map { _ in any(&g) }
        case "icons", "edges": v[k] = Dictionary(uniqueKeysWithValues: (FormatBar.sizes.map(Dress.key) + ["bold", "\u{0}"]).map { ($0, edges.randomElement(using: &g)!) })
        case "from", "to", "rev", "no": v[k] = [Int.min, -1, 0, 1, 2, 5, 9, 1 << 40, Int.max].randomElement(using: &g)!
        case "x", "y", "w", "h", "gx", "gy": v[k] = [-1e300, -1, 0, 1, 80, 1e300, Double.greatestFiniteMagnitude].randomElement(using: &g)!
        default: v[k] = any(&g)
        }
      }
      let d = Array(try JSONSerialization.data(withJSONObject: v))
      if let s = editorDo(b.p, 1, d, d.count) { editorFree(s) }
    }
    _ = b.h.letGo(nil, nil)
    // what isn't JSON, or is something else
    for s in ["", "{", "null", "[]", "1", "\"\"", "{\"act\":1}", "{\"act\":\"write\",\"from\":1e400}", "\u{0}", "{\"甲\":null,\"乙\":3,\"\":\"\"}"] + [String(repeating: "[", count: 100_000)] {
      let d = Array(s.utf8)
      if let s = editorDo(b.p, 1, d, d.count) { editorFree(s) }
      editorWear(b.p, d, d.count)
      editorFiles(b.p, 1, d, d.count)
      editorAttached(b.p, 1, d, d.count)
    }
    _ = b.h.picture()
  }
  check("bad: a look no page has") {
    var g = Seeded(1229)
    let sizes = [-1e300, -17, -1, 0, 1e-9, 0.5, 17, 1000, 1e9, 1e300]
    for _ in 0..<80 * many {
      let b = Bridge()
      try expect(b.load(1, "# 题\n甲 **乙** `丙` [[文]]\n- [x] 项\n> [!TIP]\n> 提\n\n| 一 |\n| --- |\n| 二 |\n```js\na\n```"), "load")
      editorFrame(b.p, 1, 50, 60, 800, 600)
      func any() -> Double { Int.random(in: 0..<3, using: &g) == 0 ? sizes.randomElement(using: &g)! : 17 }
      let look: [String: Any] = ["dark": Bool.random(using: &g), "size": any(), "leading": any(), "paragraph": any(), "width": Bool.random(using: &g) ? any() : NSNull(), "colours": ["text": [any(), any(), any(), any()], "pen": [1.0], "tint-没有": [1.0, 1.0, 1.0, 1.0]]]
      let d = Array(try JSONSerialization.data(withJSONObject: look))
      editorWear(b.p, d, d.count)
      _ = b.h.picture()
    }
  }
  check("bad: names of files, and files that aren't what they say") {
    var g = Seeded(1230)
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("pm-bad-\(getpid())")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    func svg(_ size: String) -> String { "<svg xmlns=\"http://www.w3.org/2000/svg\" \(size)><rect width=\"9\" height=\"9\"/></svg>" }
    var files: [String: String] = ["没有.png": "/没有/a.png", "夹.png": folder.path, "": "", "空.png": "\u{0}"]
    for (k, s) in [svg("width=\"1\" height=\"1e19\""), svg("width=\"1e30\" height=\"1e30\""), svg("width=\"1e-30\" height=\"5\""), svg("width=\"1e999\" height=\"1e999\""), svg("width=\"-5\" height=\"nan\""), svg("viewBox=\"0 0 0 0\""), "", "\u{89}PNG", "GIF89a"].enumerated() {
      let at = folder.appendingPathComponent("\(k).svg")
      try Data(s.utf8).write(to: at)
      files["\(k).svg"] = at.path
    }
    let names = Array(files.keys).sorted()
    for n in 0..<60 * many {
      let b = Bridge(), text = "头\n" + (0..<6).map { _ in let f = names.randomElement(using: &g)!; return "![](\(encodedAddress(f)))\n字 ![](\(f)) [甲](\(f))\n> ![](\(f))" }.joined(separator: "\n") + "\n\n| ![](\(names.randomElement(using: &g)!)) |\n| --- |\n"
      try expect(b.load(1, text, files: files), "load")
      editorFrame(b.p, 1, 0, 0, [30, 300, 800].randomElement(using: &g)!, 600)
      _ = b.h.picture()
      let all = (0..<3).map { _ in AttachedFile(name: [mangled("a%[]().png", &g), odd.randomElement(using: &g)!, ""].randomElement(using: &g)!, image: Bool.random(using: &g)) }
      _ = all.map(attachedMarkdown)
      b.h.editor.add(.files([folder]))
      b.attached(UInt64(1), all)
      RunLoop.main.run(until: Date().addingTimeInterval(n % 10 == 0 ? 0.1 : 0.001))
      _ = b.h.picture()
    }
  }
}
