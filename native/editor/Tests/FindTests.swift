// Document/Seen.swift and Find.swift: what is found (across marks, in cells, in addresses), and that replacing changes the
// letters of the hits and nothing else; then random words over random texts.
import AppKit

private func found(_ q: String, _ s: String) -> [String] {
  find(q, in: ParsedText(s)).map { h in h.pieces.map { (s as NSString).substring(with: $0) }.joined(separator: "+") }
}
private func done(_ c: TableChange?, _ s: String) -> String? {
  guard let c else { return nil }
  let d = EditorDocument(s)
  d.edit(c, before: Place(selection: NSRange(location: 0, length: 0)))
  return d.string
}
private func all(_ s: String, _ q: String, _ to: String, _ want: String?, _ file: StaticString = #fileID, _ line: UInt = #line) throws {
  let c = replaceAll(q, with: to, in: ParsedText(s))
  try equal(done(c, s), want, "\(q) → \(to) in \(s.debugDescription)", file, line)
  guard let c, let want else { return }
  // one step, back again whole; the caret after the last words, and nowhere outside
  let d = EditorDocument(s)
  d.edit(c, before: Place(selection: NSRange(location: 0, length: 0)))
  try equal(d.history.past.count, 1)
  try equal(d.parsed, ParsedText(want))
  d.undo()
  try equal(d.string, s)
}
private func caret(_ s: String, _ q: String, _ to: String) -> String? {
  guard let c = replaceAll(q, with: to, in: ParsedText(s)), let t = done(c, s) else { return nil }
  return (t as NSString).replacingCharacters(in: c.place.selection, with: "‸")
}

func registerFindTests() {
  check("find: what reads, whatever is between") {
    try equal(found("乙丙", "甲**乙**丙"), ["乙+丙"])
    try equal(found("甲乙丙丁", "甲**乙**[丙](https://a.com)丁"), ["甲+乙+丙+丁"])
    try equal(found("*", "**甲** 2 * 3"), ["*"])
    try equal(found("一\n二", "一\n二"), [])
    try equal(found("", "一"), [])
    // markers, quotes, fences, footnote labels don't read; pictures, formulas, code do
    try equal(found("-", "- 一\n  - 二-"), ["-"])
    try equal(found("> 一", "> 一"), [])
    try equal(found("js", "```js\njs()\n```"), ["js"])
    try equal(found("x_1", "$x_1$ ![x_1](x_1.png) `x_1`"), ["x_1", "x_1", "x_1", "x_1"])
    try equal(found("名", "[[名|字]] [[名]]"), ["名"])
    try equal(found("pm", "a :pm-cat: b"), [])
    try equal(found("a  b", "a :pm-cat: b"), [])
  }
  check("find: addresses apart from their words") {
    let s = "看[这里](https://a.com/x \"题 a.com\")、https://a.com/y"
    let hits = find("a.com", in: ParsedText(s))
    try equal(hits.map(\.site), [.address(nil), .body])
    try equal(hits.map(\.range.location), [14, (s as NSString).range(of: "a.com/y").location])
    try equal(found("题", s), [])
    let t = "| a.com |\n|---|\n| [字](https://a.com) |"
    try equal(find("a.com", in: ParsedText(t)).map(\.site), [.cell(CellPlace(table: 0, row: 0, column: 0)), .address(CellPlace(table: 0, row: 1, column: 0))])
    // in the order of the text, the address before what follows its link
    try equal(find("一", in: ParsedText("[一](https://a.com/一)一 [二](https://a.com/一)")).map(\.range.location), [1, 18, 20, 40])
  }
  check("find: cells as they read") {
    let s = "x\n\n| 名 | a\\|b |\n| --- | --- |\n| 一<br>**二** | `c\\|d` |"
    try equal(find("a|b", in: ParsedText(s)).map(\.site), [.cell(CellPlace(table: 3, row: 0, column: 1))])
    try equal(found("a|b", s), ["a\\|b"])
    try equal(found("c|d", s), ["c\\|d"])
    try equal(found("\\", s), [])
    try equal(found("一二", s), [])
    try equal(found("名a", s), [])
    try equal(found("br", s), [])
  }
  check("find: case, width, whole letters, no overlaps") {
    try equal(found("哈哈", "哈哈哈哈哈"), ["哈哈", "哈哈"])
    try equal(found("ABC", "abc ａＢc Abc"), ["abc", "ａＢc", "Abc"])
    try equal(found("（1）", "(1)（１）"), ["(1)", "（１）"])
    try equal(found("ss", "Straße SS"), ["ß", "SS"])
    try equal(found("s", "ß"), [])
    try equal(found("ガ", "ｶﾞ ガ か\u{3099}"), ["ｶﾞ", "ガ"])
    try equal(found("カ", "ｶﾞ"), [])
    try equal(found("é", "e\u{301} É e"), ["e\u{301}", "É"])
    try equal(found("e", "e\u{301}"), [])
    try equal(found("👨", "👨‍👩‍👧 👨"), ["👨"])
    try equal(found("👍", "👍🏽"), [])
    for word in ["👩‍❤️‍💋‍👨", "👩🏽‍💻", "🇸🇬", "🏴\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}", "क्\u{200D}ष", "क्ष", "\u{0600}A", "A\u{034F}B", "각", "1\u{FE0F}\u{20E3}"] where word.count == 1 {
      try equal(found(word, "一\(word)二"), [word])
      for j in 1..<word.unicodeScalars.count { try equal(found(String(String.UnicodeScalarView(word.unicodeScalars.prefix(j))), "一\(word)二"), [], word) }
    }
    try equal(found("柚 子", "柚\u{3000}子"), ["柚\u{3000}子"])
  }
  check("replace: only the letters") {
    try all("甲**乙**丙", "乙", "新", "甲**新**丙")
    try all("甲**乙**[丙](https://a.com)丁", "乙丙", "新", "甲**新**[](https://a.com)丁")
    try all("甲**乙**丙", "乙丙", "新", "甲**新**")
    try all("甲**乙**丙", "甲乙", "新", "新丙")
    try all("甲**乙丙**丁", "甲乙", "新", "新**丙**丁")
    try all("甲==**乙**==丁`乙`~乙~", "乙", "", "甲丁")
    try all("一**二 三**", "三", "", "一**二** ")
    try all("1. 甲\n9. 乙", "甲", "丙", "1. 丙\n9. 乙")
    try all("哈哈哈", "哈哈", "哈", "哈哈")
    try all("aAa", "a", "aa", "aaaaaa")
    try all("# 题\n\n- [x] 题 #题", "题", "目", "# 目\n\n- [x] 目 #目")
    try all("```js\na()\n```", "a()", "**b**", "```js\n**b**\n```")
    try all("一\n二\n三", "二", "", "一\n\n三")
    try all("一", "二", "三", nil)
    try all("一", "一", "二\n三", "二 三")
    try all("[[名|字]] [[名]]", "字", "词", "[[名|词]] [[名]]")
  }
  check("replace: addresses") {
    try all("[甲](https://a.com/x \"题\")", "a.com", "b.org", "[甲](https://b.org/x \"题\")")
    try all("[甲](https://a.com/x)", "x", "一 二)", "[甲](https://a.com/一%20二%29)")
    try all("| [甲](https://a.com/x) |\n|---|", "x", "a|b", "| [甲](https://a.com/a%7Cb) |\n|---|")
  }
  check("replace: the new words are only words") {
    try all("一二", "二", "**三**", "一\\**三**")
    try all("一二三", "二", "`x`", "一\\`x`三")
    try all("一二三", "二", "https://a.com", "一<https://a.com>三")
    try all("**二** 二", "二", "[x](y)", "**\\[x](y)** \\[x](y)")
    try all("二一 #二 一", "二", "**x", "\\*\\*x一 #**x 一")
    try all("一二 三", "二", "https://a.com", "一https://a.com 三")
    try all("[甲](https://a.com) 甲", "甲", "x]", "[x\\]](https://a.com) x]")
    try all("二甲)", "二", "[一](", "\\[一\\](甲)")
    try all("二一二", "二", "*", "\\*一\\*")
    try all("一\\甲", "甲", "*", "一\\\\*")
    // what can't be written so that it reads: nothing is replaced
    try all("甲 ![图](a.png)", ".png", " b.png", nil)
    try all("甲 乙", "甲", "#", "\\# 乙")
    try all("甲 乙", "甲", "1.", "1\\. 乙")
    try all("| 名 | 数 |\n|---|---|\n| 甲 | 乙 |", "甲", "a|b", "| 名 | 数 |\n|---|---|\n| a\\|b | 乙 |")
    try all("| 名 | 数 |\n|---|---|\n| 甲 | 乙 |", "甲", "<br>", "| 名 | 数 |\n|---|---|\n| <br\\> | 乙 |")
    try all("| 名 | 数 |\n|---|---|\n| 甲 | 乙 |", "甲", "", "| 名 | 数 |\n|---|---|\n|  | 乙 |")
    try all("| 名 | 数\n|---|---\n| 甲 | 乙", "乙", "", "| 名 | 数\n|---|---\n| 甲 | |")
    try all("| 名 | 数 |\n|---|---|\n| 甲| 乙 |", "甲", "\\", "| 名 | 数 |\n|---|---|\n| \\ | 乙 |")
    try all("| 名 |\n|---|\n| `甲` |", "甲", "a|b", "| 名 |\n|---|\n| `a\\|b` |")
  }
  check("find, replace: escaped letters") {
    try equal(found("\\", "\\*一\\* \\\\ C:\\a"), ["\\\\", "\\"])
    try equal(found("*一*", "\\*一\\*"), ["\\*一\\*"])
    try equal(found("a|b]", "[[a\\|b]] [a\\|b\\]](https://a.com)"), ["a\\|b\\]"])
    try equal(found("*|", "| \\*\\| |\n|---|"), ["\\*\\|"])
    try all("\\*一\\*", "*", "", "一")
    try all("\\*一", "*", "-", "-一")
    try all("\\*一", "*", "#", "\\#一")
    try all("\\*一 \\#二", "一", "三", "\\*三 \\#二")
    try all("[[a\\|b]]", "|", "X", "[[aXb]]")
    try all("[[ab]]", "b", "|", "[[a\\|]]")
    try all("| \\*a\\* | [[a\\|b]] |\n|---|---|", "a", "c", "| \\*c\\* | [[c\\|b]] |\n|---|---|")
    try all("| \\*a | [[a\\|b]] |\n|---|---|", "|", "-", "| \\*a | [[a-b]] |\n|---|---|")
  }
  check("replace: the caret comes after the last words") {
    try equal(caret("一甲二甲三", "甲", "乙"), "一乙二乙‸三")
    try equal(caret("一**甲**三", "甲", "乙丁"), "一**乙丁‸**三")
    try equal(caret("一甲三", "甲", ""), "一‸三")
    try equal(caret("[甲](https://a.com/x)三", "x", "y"), "[甲](https://a.com/y)‸三")
    try equal(caret("| 甲 | a |\n|---|---|", "甲", "乙"), "| 乙‸ | a |\n|---|---|")
    let c = replaceAll("甲", with: "|", in: ParsedText("x\n\n| 名 |\n|---|\n| 甲 |"))!
    try equal(c.place.cell, CellPlace(table: 3, row: 1, column: 0))
  }
  check("replace: spaces a code begins or ends with stay in it") {
    try all("`字\t`词", "字", "新", "`新\t`词")
    try all("` 字`词", "字", "新 ", "` 新`  词".replacingOccurrences(of: "  ", with: " "))
    try all("é```一段字](x新\t```mermaid", "字", "**字**", "é```一段**字**](x新\t```mermaid")
    try all("` 甲 字`", "字", "", "` 甲` ")
    try all("| `字 ` |\n| --- |", "字", "新", "| `新 ` |\n| --- |")
  }
  check("replace: one of them") {
    let s = "甲**甲**甲", p = ParsedText(s), hits = find("甲", in: p)
    try equal(hits.map { done(replace($0, with: "乙", in: p), s) }, ["乙**甲**甲", "甲**乙**甲", "甲**甲**乙"])
  }
  check("replace: random words over random texts") {
    var g = Seeded(4242)
    let bits = ["甲", "乙", "甲乙", "a", "A", "ß", "é", "哈哈", " ", "**甲**", "*乙*", "~a~", "~~甲~~", "==乙==", "`a`", "`甲|乙`", "`甲 `", "`\t乙\t`", "[甲](https://a.com/a)", "[甲 **乙**](https://a.com/乙 \"a\")", "[[甲|乙]]", "[[甲]]", "$a$", "#甲", ":pm-cat:", "👨‍👩‍👧", "https://a.com/a", "**", "|", "\\", "[", "2*3", "[^1]", "![a](a.png)"]
    let heads = ["", "", "", "# ", "- ", "- [ ] ", "1. ", "9. ", "> ", "> - ", "  - ", "[^1]: "]
    let queries = ["甲", "乙", "甲乙", "a", "A", "哈", "s", "ss", "é", " ", "乙甲", "a甲", "|", "https", ".", "👨‍👩‍👧", "*"]
    let news = ["", "新", "新 词", "甲甲", "a", "**", "*", "`", "|", "<br>", "#", "- ", "[x](y)", "\\", "~", "==", "1. ", "$", " ", "https://b.com", "```", "[[甲]]"]
    var made = 0, refused = 0
    for _ in 0..<(ProcessInfo.processInfo.environment["MANY_FINDS"] == nil ? 2500 : 60000) {
      func words() -> String { (0..<Int.random(in: 0...5, using: &g)).map { _ in bits.randomElement(using: &g)! }.joined() }
      var lines: [String] = []
      for _ in 0..<Int.random(in: 1...4, using: &g) {
        switch Int.random(in: 0..<8, using: &g) {
        case 0:
          let cell = { words().replacingOccurrences(of: "|", with: "\\|") }
          let row = { "| \(cell()) | \(cell()) |" }
          lines += ["", row(), "| --- | --- |", row(), row(), ""]
        case 1: lines += ["```", words(), "```"]
        default: lines.append(heads.randomElement(using: &g)! + words())
        }
      }
      let s = lines.joined(separator: "\n"), p = ParsedText(s)
      let q = queries.randomElement(using: &g)!, new = news.randomElement(using: &g)!
      let hits = find(q, in: p)
      // each hit is the word, its pieces in order and in one line
      for h in hits {
        let t = h.pieces.map { (s as NSString).substring(with: $0) }.joined().replacingOccurrences(of: #"\\([!-/:-@\[-`{-~])"#, with: "$1", options: .regularExpression)
        try expect(t.compare(q, options: [.caseInsensitive, .widthInsensitive]) == .orderedSame, "\(t) for \(q) in \(s.debugDescription)")
        try expect(p.lineIndex(at: h.range.location) == p.lineIndex(at: NSMaxRange(h.range)), "over lines")
      }
      guard !hits.isEmpty else { continue }
      let one = Int.random(in: 0..<2, using: &g) == 0 ? [hits.randomElement(using: &g)!] : hits
      guard let c = one.count == 1 && hits.count > 1 ? replace(one[0], with: new, in: p) : replaceAll(q, with: new, in: p) else { refused += 1; continue }
      made += 1
      let to = done(c, s)!, now = ParsedText(to), hint = "\(q) → \(new.debugDescription)\n\(s)\n---\n\(to)"
      try expect(now.lines.count == p.lines.count, "lines: \(hint)")
      // every part reads as before with the hits' letters exchanged, worked out here from the pieces alone
      let was = Seen(p), is_ = Seen(now)
      func read(_ x: Seen, _ part: Seen.Part) -> String { x.string(part).trimmingCharacters(in: CharacterSet(charactersIn: " \t")) }
      var want: [String] = []
      for part in was.parts {
        let address: Bool = if case .address = part.site { true } else { false }
        var u: [unichar] = []
        for k in part.units {
          if let h = one.first(where: { $0.pieces.contains { NSLocationInRange(was.from[k], $0) } }) {
            if h.pieces[0].location == was.from[k] { u += Array((address ? encodedAddress(new) : new).utf16) }
          } else { u.append(was.units[k]) }
        }
        want.append(String(decoding: u, as: UTF16.self).trimmingCharacters(in: CharacterSet(charactersIn: " \t")))
      }
      let got = is_.parts.map { read(is_, $0) }
      try equal(got.filter { !$0.isEmpty }, want.filter { !$0.isEmpty }, hint)
      // so do the letters that don't read, codes' backticks and spaces with them: only marks come, go or have a space move across (a new
      // word's own spaces may stand outside of a code)
      let plain = NSMutableString(string: s)
      let put = one.flatMap { h in h.pieces.enumerated().map { k, q -> (NSRange, String) in
        if case .address = h.site { return (q, k == 0 ? encodedAddress(new) : "") }
        return (q, k == 0 ? new : "")
      } }
      for (q, w) in put.sorted(by: { $0.0.location > $1.0.location }) { plain.replaceCharacters(in: q, with: w) }
      // (a code or a [[name]] left without a letter is none any more; an emptied cell gets a space)
      func count(_ x: String) -> Int { x.utf16.filter { $0 == 0x60 || $0 == 0x5B }.count }
      let gone = new.allSatisfy(\.isWhitespace) || count(to) < count(plain as String), spaced = new.trimmingCharacters(in: .whitespaces) != new
      let marks = Set(((gone ? "`[]| \t" : spaced ? " \t" : "") + "*_~=\\<>").utf16)
      func bare(_ x: String) -> String { String(decoding: x.utf16.filter { !marks.contains($0) }, as: UTF16.self) }
      try equal(bare(to), bare(plain as String), hint)
      // the lines without a hit are the same letter for letter
      let touched = Set(one.map { p.lineIndex(at: $0.range.location) })
      for i in p.lines.indices where !touched.contains(i) { try equal(now.string.substring(with: now.lineRange(i)), p.string.substring(with: p.lineRange(i)), hint) }
      let at = c.place.selection.location
      try expect(at >= 0 && at <= now.string.length && now.lineIndex(at: at) == p.lineIndex(at: one.last!.range.location), "caret: \(hint)")
    }
    print("random replacing: \(made) made, \(refused) refused")
    try expect(refused * 5 < made, "too many refused")
  }
}
