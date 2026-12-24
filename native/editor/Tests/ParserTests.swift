// Tests for the Swift Markdown parser (Inline.swift, Blocks.swift, Parser.swift):
// 1. Hand-written unit checks for every inline/block/table/fold rule and edge case (held against bear.ts: editor-parity.mjs).
// 2. Fixed-seed randomized edit fuzzing (25 seeds × 350 steps) asserting incremental == full reparse every step.
// 3. 60k-char single-keystroke timing benchmark (prints median & worst ms; no assertion).
import Foundation

func registerParserTests() {
  check("parse/inline-basic", testInlineBasic)
  check("parse/inline-nesting-and-edges", testInlineNestingAndEdges)
  check("parse/inline-unicode-and-js-space", testInlineUnicodeAndJSSpace)
  check("parse/blocks-and-lines", testBlocksAndLines)
  check("parse/tables", testTables)
  check("parse/fold-range", testFoldRange)
  check("parse/marked-folds", testMarkedFolds)
  check("parse/as-bear-ts", testAsBear)
  check("parse/line-index-and-cow", testLineIndexAndCoW)
  check("parse/incremental-edge-cases", testIncrementalEdgeCases)
  check("parse/fuzz-random-edits", testFuzzRandomEdits)
  check("parse/fuzz-block-lines", testFuzzBlockLines)
  check("parse/bench-60k", testBench60k)
  check("parse/long-lines", testLongLines)
  check("parse/break-in-names", testBreakInNames)
}

/// In a cell the `\` of a `\<br>` is a letter, in a name as in the words; in the text it is an escape.
private func testBreakInNames() throws {
  let s = "[[a\\<br>b]]" as NSString, all = NSRange(location: 0, length: s.length)
  try equal(parseInline(s, in: all, cell: s.length).map(\.kind), [.wiki(target: "a\\<br>b", alias: nil)])
  try equal(parseInline(s, in: all).map(\.kind), [.wiki(target: "a<br>b", alias: nil)])
}

/// A line of marks that find no partner costs a pass, not one for each of them.
private func testLongLines() throws {
  let bits = ["[", "![", "[[", "**a ", "*a ", "~~", "~~a ", "==", "==a ", "==🟢a ", "`", "`a``b```c", "$", "$a ", "\\", "\\`", "\\|", "](", "[](", "[a](b ", "[^", "(", "<", "<https://", "_a ", "__a ", "~a ", ":pm-", "#", "　\"", "<br>", "[a"]
  var worst = (0.0, "")
  for b in bits {
    let long = String(repeating: b, count: 20_000 / b.utf16.count)
    for text in [long, "x " + long, "| \(long) |\n| --- |", "> - \(long)"] {
      var best = Double.infinity
      for _ in 0..<3 where best > 40 { // (the machine may be busy with something else)
        let from = CFAbsoluteTimeGetCurrent()
        _ = ParsedText(text)
        best = min(best, (CFAbsoluteTimeGetCurrent() - from) * 1000)
      }
      if best > worst.0 { worst = (best, String(text.prefix(12))) }
      try expect(best < 50, "20 000 of \(text.prefix(12).debugDescription): \(best) ms")
    }
  }
  // as many links as a long article can have, with no end, or all with the same one
  for b in ["](", "[](", "![](a", "](a()b", "[a](b ", "[](<", "[](%41"] {
    for end in ["", ")", " \"t\")"] {
      let text = "甲 " + String(repeating: b, count: 200_000 / b.utf16.count) + end
      var best = Double.infinity
      for _ in 0..<3 where best > 400 {
        let from = CFAbsoluteTimeGetCurrent()
        _ = ParsedText(text)
        best = min(best, (CFAbsoluteTimeGetCurrent() - from) * 1000)
      }
      try expect(best < 500, "200 000 of \(b.debugDescription), then \(end.debugDescription): \(best) ms")
    }
  }
  print(String(format: "long lines: worst %.1f ms, %@", worst.0, worst.1.debugDescription))
}

private func sub(_ s: NSString, _ r: NSRange) -> String { s.substring(with: r) }

private func testInlineBasic() throws {
  // Code: single and multi-backtick
  do {
    let s: NSString = "a `x` b ``y`z`` c"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 2)
    try equal(r[0].kind, .code)
    try equal(sub(s, r[0].range), "`x`")
    try equal(sub(s, r[0].content), "x")
    try equal(r[0].marks.map { sub(s, $0) }, ["`", "`"])
    try equal(r[1].kind, .code)
    try equal(sub(s, r[1].content), "y`z")
    try equal(r[1].marks.map { sub(s, $0) }, ["``", "``"])
  }

  // Inline math and $5 和 $6
  do {
    let s: NSString = "价 $5 和 $6 与 $a+b$ 和 $x$ 和 $ y$ 和 $$"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 2)
    try equal(r[0].kind, .math)
    try equal(sub(s, r[0].range), "$a+b$")
    try equal(sub(s, r[0].content), "a+b")
    try equal(r[0].marks, [r[0].range])
    try equal(r[1].kind, .math)
    try equal(sub(s, r[1].content), "x")
  }

  // Inline image (with title, %20 decode, invalid %ZZ fallback, NBSP in target)
  do {
    let s: NSString = "![图](a%20b.png \"题\") ![x](<c%ZZd.png>) ![y](a\u{00A0}b.png)"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 3)
    try equal(r[0].kind, .image(name: "a b.png"))
    try equal(sub(s, r[0].content), "图")
    try equal(r[0].marks, [r[0].range])
    try equal(r[1].kind, .image(name: "c%ZZd.png"))
    try equal(r[2].kind, .image(name: "a\u{00A0}b.png"))
  }

  // Wiki links: plain, alias, escapes
  do {
    // a name's own brackets don't shut it
    for (was, target, alias) in [("甲\\[1\\]", "甲[1]", nil), ("甲\\|乙", "甲|乙", nil), ("甲\\]\\]乙", "甲]]乙", nil), ("甲\\\\", "甲\\", nil), ("甲\\[1\\]|字", "甲[1]", "字"), ("甲\\]|a\\]", "甲]", "a\\]")] as [(String, String, String?)] {
      let t = "字 [[\(was)]] 后"
      try equal(parseInline(t as NSString, in: NSRange(location: 0, length: t.utf16.count)).map(\.kind), [.wiki(target: target, alias: alias)], t)
      try equal(ParsedText("![[念念不忘/\(was)]]").lines[0].kind, .embed(target: "念念不忘/" + target), t)
    }
    for t in ["[[甲\\]]", "[[甲\\]"] { try expect(!parseInline(t as NSString, in: NSRange(location: 0, length: t.utf16.count)).contains { if case .wiki = $0.kind { return true }; return false }, t); try equal(ParsedText("!" + t).lines[0].kind, .paragraph, t) }
    let s: NSString = "[[ 目标 ]] [[a\\|b|别名]] [[x\\*y]] [[k\\\\|m]]"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 4)
    try equal(r[0].kind, .wiki(target: "目标", alias: nil))
    try equal(r[0].marks.map { sub(s, $0) }, ["[[", "]]"])
    try equal(sub(s, r[0].content), " 目标 ")
    try equal(r[1].kind, .wiki(target: "a|b", alias: "别名"))
    try equal(r[1].marks.map { sub(s, $0) }, ["[[a\\|b|", "]]"])
    try equal(sub(s, r[1].content), "别名")
    try equal(r[2].kind, .wiki(target: "x*y", alias: nil))
    // the backslash is the escaped one, not the `|`
    try equal(r[3].kind, .wiki(target: "k\\", alias: "m"))
  }

  // Footnote ref
  do {
    let s: NSString = "正文[^fn-1]结尾"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 1)
    try equal(r[0].kind, .footnote(id: "fn-1"))
    try equal(sub(s, r[0].content), "fn-1")
    try equal(r[0].marks.map { sub(s, $0) }, ["[^", "]"])
  }

  // Links: marks, atoms, title, empty href, #tag suppressed inside link label
  do {
    let s: NSString = "[**标** #不算](https://a.b/c \"标题\") [空]()"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 2)
    try equal(r[0].kind, .link(href: "https://a.b/c"))
    try equal(sub(s, r[0].content), "**标** #不算")
    try equal(r[0].marks.map { sub(s, $0) }, ["[", "](https://a.b/c \"标题\")"])
    try equal(r[0].atoms.map { sub(s, $0) }, ["https://a.b/c \"标题\""])
    // Child has bold, NO tag
    try equal(r[0].children.count, 1)
    try equal(r[0].children[0].kind, .bold)
    try equal(sub(s, r[0].children[0].content), "标")
    // Empty href link
    try equal(r[1].kind, .link(href: ""))
    try equal(r[1].atoms, [])
  }

  // Autolink, icon, tag, bare URL
  do {
    let s: NSString = "<https://x.y> :pm-star-1: :nope: #标签/子/ #/bad #a//b 看https://a.b/c?x=1). www.foo.bar!?"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 5)
    try equal(r[0].kind, .autolink(href: "https://x.y"))
    try equal(r[0].marks.map { sub(s, $0) }, ["<", ">"])
    try equal(r[1].kind, .icon(name: "star-1"))
    try equal(r[1].marks, [])
    try equal(r[2].kind, .tag(name: "标签/子"))
    try equal(sub(s, r[2].range), "#标签/子/")
    try equal(r[2].marks, [])
    try equal(r[3].kind, .url(href: "https://a.b/c?x=1"))
    try equal(sub(s, r[3].range), "https://a.b/c?x=1")
    try equal(r[4].kind, .url(href: "www.foo.bar"))
    try equal(sub(s, r[4].range), "www.foo.bar")
  }
}

private func testInlineNestingAndEdges() throws {
  // Adjacent bold `**甲****乙**` and underscore bold `__丙__` and mismatch `**a__`
  do {
    let s: NSString = "**甲****乙** __丙__ **不__"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 3)
    try equal(r.map { sub(s, $0.content) }, ["甲", "乙", "丙"])
  }

  // Word-internal underscores `a_b_c` vs `(_b_)` vs `中_斜_文`
  do {
    let s: NSString = "a_b_c 中_斜_文 (_斜_) _首_"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 2)
    try equal(r.map { $0.kind }, [.italic, .italic])
    try equal(r.map { sub(s, $0.content) }, ["斜", "首"])
  }

  // Strike `~~删~~`, underline `~下~`, nested `~~甲~下~乙~~`, and `~~~删下~~~` (matches bear.ts lazy ~~)
  do {
    let s: NSString = "~~删~~ 和 ~下~ 和 ~~甲~下~乙~~ 和 ~~~删下~~~"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 4)
    try equal(r[0].kind, .strike)
    try equal(sub(s, r[0].content), "删")
    try equal(r[1].kind, .underline)
    try equal(sub(s, r[1].content), "下")
    try equal(r[2].kind, .strike)
    try equal(r[2].children.count, 1)
    try equal(r[2].children[0].kind, .underline)
    try equal(sub(s, r[2].children[0].content), "下")
    try equal(r[3].kind, .strike)
    try equal(sub(s, r[3].range), "~~~删下~~")
    try equal(sub(s, r[3].content), "~删下")
    try equal(r[3].children, [])
  }

  // Highlights: default + all 5 colour patches + patch-only backtracking `==🟢==`
  do {
    let s: NSString = "==默== ==🟢绿== ==🔴红== ==🔵蓝== ==🟡黄== ==🟣紫== ==🟢=="
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 7)
    try equal(r.map { $0.kind }, [
      .highlight(tint: nil),
      .highlight(tint: "mint"),
      .highlight(tint: "pink"),
      .highlight(tint: "sky"),
      .highlight(tint: "yuzu"),
      .highlight(tint: "grape"),
      .highlight(tint: nil),
    ])
    try equal(r[1].marks.map { sub(s, $0) }, ["==🟢", "=="])
    try equal(sub(s, r[1].content), "绿")
    try equal(r[6].marks.map { sub(s, $0) }, ["==", "=="])
    try equal(sub(s, r[6].content), "🟢")
  }

  // Deep nesting & tag inside bold vs inside link inside bold
  do {
    let s: NSString = "**#有效 [链 #无效 *斜*](https://u) ==🟡~下~==**"
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 1)
    try equal(r[0].kind, .bold)
    try equal(r[0].children.count, 3)
    try equal(r[0].children[0].kind, .tag(name: "有效"))
    try equal(r[0].children[1].kind, .link(href: "https://u"))
    try equal(r[0].children[1].children.count, 1) // only *斜*, #无效 skipped
    try equal(r[0].children[1].children[0].kind, .italic)
    try equal(r[0].children[2].kind, .highlight(tint: "yuzu"))
    try equal(r[0].children[2].children.count, 1)
    try equal(r[0].children[2].children[0].kind, .underline)
  }

  // Tag 50 vs 51 scalar limit
  do {
    let t50 = "#" + String(repeating: "柚", count: 50)
    let t51 = "#" + String(repeating: "柚", count: 51)
    let s = "\(t50) \(t51)" as NSString
    let r = parseInline(s, in: NSRange(location: 0, length: s.length))
    try equal(r.count, 1)
    try equal(r[0].kind, .tag(name: String(repeating: "柚", count: 50)))
  }

  // Plain text fast-path (no trigger chars)
  do {
    let s: NSString = "这是一段普通中文，还有 English words. www without dot!"
    try equal(parseInline(s, in: NSRange(location: 0, length: s.length)), [])
  }
}

private func testInlineUnicodeAndJSSpace() throws {
  // Emoji + skin tone + ZWJ UTF-16 offsets:
  // 甲 (1) + 👩🏽‍💻 (👩=2, 🏽=2, ZWJ=1, 💻=2 => 7) + 乙 (1) + space (1) = 10
  let s: NSString = "甲👩🏽‍💻乙 **丙** 丁👍🏿 [戊](https://a.b)"
  let r = parseInline(s, in: NSRange(location: 0, length: s.length))
  try equal(r.count, 2)
  try equal(r[0].range, NSRange(location: 10, length: 5))
  try equal(r[0].content, NSRange(location: 12, length: 1))
  try equal(sub(s, r[0].content), "丙")
  // After `**丙**` (end 15): ` ` (1) + `丁` (1) + `👍` (2) + `🏿` (2) + ` ` (1) = 7 => link starts at 22
  try equal(r[1].range.location, 22)
  try equal(sub(s, r[1].content), "戊")
  try equal(r[1].atoms.map { sub(s, $0) }, ["https://a.b"])

  // JS \s vs ICU \s: \u00A0 and \uFEFF ARE JS spaces; \u0085 (NEL) is NOT a JS space!
  let nbsp: NSString = "\u{00A0}#甲 \u{FEFF}#乙 \u{0085}#丙"
  let tags = parseInline(nbsp, in: NSRange(location: 0, length: nbsp.length))
  try equal(tags.map { $0.kind }, [.tag(name: "甲"), .tag(name: "乙")])

  // Line with only \u0085 is NOT blank in JS, while \u00A0 and \uFEFF ARE blank
  let p = ParsedText("\u{00A0}\u{FEFF}\n\u{0085}")
  try equal(p.lines[0].kind, .blank)
  try equal(p.lines[1].kind, .paragraph)
}

private func testBlocksAndLines() throws {
  let doc = """
  # 标题一 <!-- {"fold":true} -->
  ---
  [^n1]: 脚注 **粗**
  ![[念念不忘/a\\|b|别名]]
  ![图](p%201.png "题")
  8. 有序项
  \t- [x] 制表符任务
    \t- [ ] 混缩进
  > [!TIP]- 提示头 **粗**
  > ## 引用里标题
  >
  > - 引用列表
  ```Swift
  # 不是标题
  **不是粗**
  ```
  $$
  a + b
  $$
  $$c + d$$
  $$
  未闭合公式 **还是粗**
  ~~~py
  未闭合围栏
  第二行
  """
  let p = ParsedText(doc)
  // Line 0: heading + fold
  try equal(p.lines[0].kind, .heading(level: 1))
  try equal(p.lines[0].marks, [NSRange(location: 0, length: 2)])
  try expect(p.lines[0].fold != nil, "expected fold mark")
  try equal(sub(p.string, NSRange(location: p.starts[0] + p.lines[0].fold!.location, length: p.lines[0].fold!.length)), " <!-- {\"fold\":true} -->")

  // Line 1: rule
  try equal(p.lines[1].kind, .rule)
  try equal(p.lines[1].marks, [NSRange(location: 0, length: 3)])

  // Line 2: footdef
  try equal(p.lines[2].kind, .footnote(id: "n1"))
  try equal(p.lines[2].marks, [NSRange(location: 0, length: 6)])
  try equal(p.lines[2].inlines.count, 1)

  // Line 3: embed
  try equal(p.lines[3].kind, .embed(target: "念念不忘/a|b"))
  try equal(p.lines[3].marks, [NSRange(location: 0, length: p.lines[3].length)])

  // Line 4: image
  try equal(p.lines[4].kind, .image(alt: "图", name: "p 1.png"))
  try equal(p.lines[4].marks, [NSRange(location: 0, length: p.lines[4].length)])

  // Line 5: `8. 有序项`
  guard case .list(let l5) = p.lines[5].kind else { throw Failure(what: "line 5 should be list") }
  try equal(l5.indent, 0)
  try equal(l5.level, 0)
  try equal(l5.number, 8)
  try equal(l5.marker, NSRange(location: 0, length: 2))
  try equal(l5.space, NSRange(location: 2, length: 1))
  try equal(l5.task, nil)
  try equal(l5.done, false)
  try equal(l5.body, 3)

  // Line 6: `\t- [x] 制表符任务`
  guard case .list(let l6) = p.lines[6].kind else { throw Failure(what: "line 6 should be list") }
  try equal(l6.indent, 1)
  try equal(l6.level, 2) // tab = 4 cols => 4 / 2 = 2
  try equal(l6.number, nil)
  try equal(l6.marker, NSRange(location: 1, length: 1))
  try equal(l6.task, NSRange(location: 3, length: 4))
  try equal(l6.done, true)
  try equal(l6.body, 7)

  // Line 7: `  \t- [ ] 混缩进` (2 + 4 = 6 cols => level 3)
  guard case .list(let l7) = p.lines[7].kind else { throw Failure(what: "line 7 should be list") }
  try equal(l7.indent, 3)
  try equal(l7.level, 3)
  try equal(l7.done, false)

  // Lines 8..11: callout quote block
  try equal(p.blocks[0], Block(kind: .quote(callout: "tip", folded: true), lines: 8..<12))
  try equal(p.lines[8].quote, NSRange(location: 0, length: 2))
  try equal(p.lines[8].callout, NSRange(location: 2, length: 7))
  try equal(p.lines[8].kind, .paragraph)
  try equal(p.lines[8].inlines.count, 1) // **粗**
  // Line 9: `> ## 引用里标题` -> heading mark is 2..<5 relative to whole line
  try equal(p.lines[9].quote, NSRange(location: 0, length: 2))
  try equal(p.lines[9].kind, .heading(level: 2))
  try equal(p.lines[9].marks, [NSRange(location: 2, length: 3)])
  // Line 10: `>` -> blank inside quote
  try equal(p.lines[10].quote, NSRange(location: 0, length: 1))
  try equal(p.lines[10].kind, .blank)
  // Line 11: `> - 引用列表` -> list offsets relative to whole line
  guard case .list(let l11) = p.lines[11].kind else { throw Failure(what: "line 11 should be list") }
  try equal(l11.indent, 0)
  try equal(l11.marker, NSRange(location: 2, length: 1))
  try equal(l11.body, 4)

  // Lines 12..15: closed fence (lang lowercased, no inline parsing inside)
  try equal(p.blocks[1], Block(kind: .fence(lang: "swift"), lines: 12..<16))
  try equal(p.lines[12].kind, .fence)
  try equal(p.lines[13].kind, .code)
  try equal(p.lines[14].kind, .code)
  try equal(p.lines[14].inlines, [])
  try equal(p.lines[15].kind, .fence)

  // Lines 16..18: multi-line math block
  try equal(p.blocks[2], Block(kind: .math, lines: 16..<19))
  try equal(p.lines[16].kind, .math)
  try equal(p.lines[17].kind, .math)
  try equal(p.lines[18].kind, .math)

  // Line 19: single-line math block
  try equal(p.blocks[3], Block(kind: .math, lines: 19..<20))
  try equal(p.lines[19].kind, .math)

  // Lines 20..21: unclosed `$$` -> NOT a math block, falls through to paragraph!
  try equal(p.lines[20].block, nil)
  try equal(p.lines[20].kind, .paragraph)
  try equal(p.lines[21].block, nil)
  try equal(p.lines[21].inlines.count, 1) // **还是粗**

  // Lines 22..24: unclosed fence -> fence block to end, body lines are .code
  try equal(p.blocks[4], Block(kind: .fence(lang: "py"), lines: 22..<25))
  try equal(p.lines[22].kind, .fence)
  try equal(p.lines[23].kind, .code)
  try equal(p.lines[24].kind, .code)
}

private func testTables() throws {
  // Escaped pipe, pipe inside code, spaces-only cell, missing trailing pipe
  do {
    let row: NSString = "| a\\|b | `x|y` |   | **粗** "
    let sp = cellSpans(row)
    try equal(sp.count, 4)
    try equal(sub(row, sp[0].words), "a\\|b")
    try equal(sub(row, sp[1].words), "`x|y`")
    try equal(sub(row, sp[2].outer), "   ")
    try equal(sp[2].words, sp[2].outer) // spaces-only cell keeps outer
    try equal(sub(row, sp[3].words), "**粗**")
  }

  // tableColumns, tableRule, withTableWidths
  do {
    let sep: NSString = "  | :--- | :------: | ---: | --- |"
    let cols = tableColumns(sep)
    try equal(cols, [
      TableColumn(align: .left, width: nil),
      TableColumn(align: .center, width: 3.0),
      TableColumn(align: .right, width: nil),
      TableColumn(align: nil, width: nil),
    ])
    try equal(tableRule(sep, cols), "  | :--- | :------: | ---: | --- |")
    try equal(withTableWidths(sep, [5.0, nil, 2.0, 4.5, 6.0]), "  | :---------- | :---: | -----: | --------- | ------------ |")
  }

  // Table block: 1-dash rule `| :-: |`, inline parsing inside cells relative to whole line
  do {
    let doc = """
    | **头** | 列2 |
    | :-: | - |
    | `a|b` | ==🟢高== |
    """
    let p = ParsedText(doc)
    try equal(p.blocks, [Block(kind: .table, lines: 0..<3)])
    try equal(p.lines[0].kind, .tableRow(head: true))
    try equal(p.lines[1].kind, .tableRule)
    try equal(p.lines[1].inlines, [])
    try equal(p.lines[2].kind, .tableRow(head: false))
    // Header inline `**头**` at 2..<7
    try equal(p.lines[0].inlines.count, 1)
    try equal(p.lines[0].inlines[0].kind, .bold)
    try equal(p.lines[0].inlines[0].range, NSRange(location: 2, length: 5))
    // Body inlines: `` `a|b` `` and `==🟢高==`
    try equal(p.lines[2].inlines.count, 2)
    try equal(p.lines[2].inlines[0].kind, .code)
    try equal(sub(p.string, NSRange(location: p.starts[2] + p.lines[2].inlines[0].content.location, length: p.lines[2].inlines[0].content.length)), "a|b")
    try equal(p.lines[2].inlines[1].kind, .highlight(tint: "mint"))
  }

  // Single `-` without `|` is NOT a table separator
  do {
    let p = ParsedText("| a |\n-\n| b |")
    try equal(p.blocks, [])
  }
}

private func testFoldRange() throws {
  let doc = """
  # H1
  正文
  ```
  # 围栏里的标题不算
  ```
  ## H2
  小节
  # 下一个H1
  - 父项
    - 子项1
  \t- 孙项

    续行

  - 兄弟项
  > # 引用标题不折
  > 正文
  """
  let p = ParsedText(doc)
  try equal(foldRange(p, line: 0), 1..<7)    // # H1 folds up to # 下一个H1 (line 7)
  try equal(foldRange(p, line: 3), nil)      // # inside fence cannot fold
  try equal(foldRange(p, line: 5), 6..<7)    // ## H2 folds line 6
  try equal(foldRange(p, line: 7), 8..<17)   // # 下一个H1 folds to end
  try equal(foldRange(p, line: 8), 9..<13)   // - 父项 folds 9..12, trailing blank line 13 excluded
  try equal(foldRange(p, line: 9), 10..<11)  // - 子项1 (col 2) folds \t- 孙项 (col 4)
  try equal(foldRange(p, line: 14), nil)     // - 兄弟项 has no deeper children
  try equal(foldRange(p, line: 15), nil)     // heading inside quote cannot fold
  // a block that starts among an item's deeper lines goes with it whole, one below them doesn't
  let table = "- 项\n  | A |\n  | --- |\n| B |\n后面"
  try equal(foldRange(ParsedText(table), line: 0), 1..<4)
  try equal(foldRange(ParsedText("- 项\n  $$\nx\n  $$\n后面"), line: 0), 1..<4)
  try equal(foldRange(ParsedText("- 项\n  ```\nx\n\n  ```\n  后面\n完"), line: 0), 1..<6)
  try equal(foldRange(ParsedText("- 项\n| A |\n| --- |\n  | B |"), line: 0), nil)
  try equal(foldRange(ParsedText("- - -\n  下面"), line: 0), nil)
}

private func testMarkedFolds() throws {
  let mark = #" <!-- {"fold":true} -->"#
  let p = ParsedText("""
  # 折着\(mark)
  正文
  ## 没有内容\(mark)
  # 没标
  - 父\(mark)
    - 子
  - 没有子项\(mark)
  ```
  # 围栏里\(mark)
  x
  ```
  #\(mark)
  空标题的内容
  -\(mark)
    空项的内容
  # \u{2028}\(mark)
  不是标题
  """)
  try equal(markedFolds(p), [0, 4, 11, 13])
  try equal(foldRange(p, line: 11), 12..<17) // `# \u{2028}` is no heading
  try equal(foldRange(p, line: 13), 14..<15)
}

/// What scripts/editor-parity.mjs found read otherwise here than in bear.ts.
private func testAsBear() throws {
  func inlines(_ s: String) -> [Inline] { parseInline(s as NSString, in: NSRange(location: 0, length: s.utf16.count)) }
  // code opens with a whole run of backticks and closes with one as long
  try equal(inlines("``a`"), [])
  try equal(inlines("```a``"), [])
  try equal(inlines("`a``b`").map { $0.content }, [NSRange(location: 1, length: 4)])

  // the module's name is a mark; so is a backslash that escapes, but not the one it escapes
  let s: NSString = #"[[念念不忘/a\*b]] [[见字如面/甲]] [[念念不忘/]] [[a\\\*b]] [[a\b]]"#
  let w = parseInline(s, in: NSRange(location: 0, length: s.length))
  try equal(w.map { sub(s, $0.marks[0]) }, ["[[念念不忘/", "[[", "[[", "[[", "[["])
  try equal(w.map { sub(s, $0.content) }, [#"a\*b"#, "见字如面/甲", "念念不忘/", #"a\\\*b"#, #"a\b"#])
  try equal(w.map { x in x.escapes.map { $0.location - x.content.location } }, [[1], [], [], [1, 3], []])

  // only a note is set in as a card
  let p = ParsedText("![[念念不忘/甲]]\n![[某篇]]\n![[摸鱼读读/乙]]\n![[念念不忘/ ]]")
  try equal(p.lines.map(\.kind), [.embed(target: "念念不忘/甲"), .paragraph, .paragraph, .paragraph])
  try equal(p.lines[1].inlines.map(\.range), [NSRange(location: 1, length: 6)])

  // a line separator inside the line: no heading, quote, item or footnote
  try equal(ParsedText("# a\u{2028}b\n> a\u{2028}b\n- a\u{2029}b\n[^1]: a\u{2028}b").lines.map(\.kind), [.paragraph, .paragraph, .paragraph, .paragraph])

  // a variation selector or an accent after a `/`, `<` or `%` doesn't hide it
  try equal(inlines("#/\u{FE0F}a #a//\u{301} #a/\u{FE0F}b").map(\.kind), [.tag(name: "a/\u{FE0F}b")])
  try equal(decodeName("<\u{301}a>"), "\u{301}a")
  try equal(linkModule("念念不忘/\u{301}甲"), "念念不忘")
}

private func testLineIndexAndCoW() throws {
  // Empty document
  let empty = ParsedText("")
  try equal(empty.lines.count, 1)
  try equal(empty.starts, [0])
  try equal(empty.lineIndex(at: 0), 0)
  try equal(empty.lineRange(0), NSRange(location: 0, length: 0))

  // Trailing newline
  var p = ParsedText("甲\n乙\n")
  try equal(p.lines.count, 3)
  try equal(p.starts, [0, 2, 4])
  try equal(p.lineIndex(at: 0), 0)
  try equal(p.lineIndex(at: 1), 0)
  try equal(p.lineIndex(at: 2), 1)
  try equal(p.lineIndex(at: 4), 2)

  // Copy-on-write value semantics
  let copy = p
  p.replace(NSRange(location: 0, length: 1), with: "# 丙")
  try equal(copy.string as String, "甲\n乙\n")
  try equal(copy.lines[0].kind, .paragraph)
  try equal(p.string as String, "# 丙\n乙\n")
  try equal(p.lines[0].kind, .heading(level: 1))
}

private func testIncrementalEdgeCases() throws {
  func verify(_ p: inout ParsedText, _ range: NSRange, _ rep: String, _ label: String) throws {
    let oldLines = p.lines
    let oldLineCount = oldLines.count
    let touched = p.replace(range, with: rep)
    let fresh = ParsedText(p.string as String)
    try equal(p, fresh, label)
    try expect(touched.lowerBound >= 0 && touched.upperBound <= p.lines.count, "\(label): reparsed range out of bounds \(touched)")
    // Lines outside `touched` must not have changed content (only shifted).
    let deltaLines = p.lines.count - oldLineCount
    for i in 0..<touched.lowerBound {
      var a = p.lines[i]; a.block = nil
      var b = oldLines[i]; b.block = nil
      try equal(a, b, "\(label): line \(i) before touched changed")
    }
    for i in touched.upperBound..<p.lines.count {
      var a = p.lines[i]; a.block = nil
      var b = oldLines[i - deltaLines]; b.block = nil
      try equal(a, b, "\(label): line \(i) after touched changed")
    }
  }

  // 1. Opening and closing a fence flips a downstream fence
  var p = ParsedText("a\nb\n```\nc\n```\nd")
  try verify(&p, NSRange(location: 0, length: 1), "```", "open fence before existing fence")
  try verify(&p, NSRange(location: 0, length: 3), "a", "remove opened fence")

  // 2. Unclosed `$$` far above closed by a later edit, then broken again
  var m = ParsedText("$$\n甲\n乙\n| a |\n| --- |\n| b |\n丙")
  try verify(&m, NSRange(location: m.string.length, length: 0), "\n$$", "close earlier unclosed $$")
  try equal(m.blocks, [Block(kind: .math, lines: 0..<8)])
  try verify(&m, NSRange(location: m.string.length - 2, length: 2), "x", "break closing $$")
  try equal(m.blocks, [Block(kind: .table, lines: 3..<6)])

  // 3. Unclosed `$$` before a table; typing `$$` inside table body closes it!
  var mt = ParsedText("$$\n| a |\n| --- |\n| b |")
  let bLoc = mt.starts[3] + 2
  try verify(&mt, NSRange(location: bLoc, length: 3), "$$", "close earlier $$ inside table body")
  try equal(mt.blocks, [Block(kind: .math, lines: 0..<4)])

  // 4. Making line i a table separator pulls line i-1 into a table
  var t = ParsedText("| a |\nhello\n| b |")
  try verify(&t, NSRange(location: 6, length: 5), "| --- |", "turn line into table sep")
  try equal(t.blocks, [Block(kind: .table, lines: 0..<3)])
  try verify(&t, NSRange(location: 6, length: 7), "hello", "break table sep")
  try equal(t.blocks, [])

  // A block between a head and its separator, gone again: the table is back. A block's first line made the quote's, the row's.
  var back = ParsedText("| a |\n| --- |\n| b |")
  try verify(&back, NSRange(location: 6, length: 0), "$$x$$\n", "a formula under a table's head")
  try equal(back.blocks, [Block(kind: .math, lines: 1..<2)])
  try verify(&back, NSRange(location: 6, length: 6), "", "and gone")
  try equal(back.blocks, [Block(kind: .table, lines: 0..<3)])
  var more = ParsedText("> 一\n$$x$$\n| a |\n| - |\n```\nx\n```")
  try verify(&more, NSRange(location: more.starts[1], length: 0), "> ", "a formula into the quote above")
  try verify(&more, NSRange(location: more.starts[4], length: 0), "|", "a fence's first line into the table above")
  try equal(more.blocks, [Block(kind: .quote(callout: nil, folded: false), lines: 0..<2), Block(kind: .table, lines: 2..<5), Block(kind: .fence(lang: ""), lines: 6..<7)])

  // 5. Interior edits in table, quote, fence, math
  var interior = ParsedText("| a |\n| --- |\n| b |\n| c |\n\n> [!TIP]\n> q1\n> q2\n\n```\ncode1\n```\n\n$$\nm1\n$$")
  try verify(&interior, NSRange(location: interior.starts[2] + 2, length: 1), "**B**", "edit table body row")
  try verify(&interior, NSRange(location: interior.starts[6] + 2, length: 2), "## h", "edit quote body row")
  try verify(&interior, NSRange(location: interior.starts[10], length: 5), "code2", "edit fence body row")
  try verify(&interior, NSRange(location: interior.starts[14], length: 2), "m2", "edit math body row")
}

private func testFuzzRandomEdits() throws {
  let base = """
  # 标题 **粗** 👩🏽‍💻
  普通段 ~~删~~ ~下~ ==🟢高== [链](https://x.y "t") [[目|别]] $a+b$ `c` #标
  > [!TIP]- 提示
  > ## 引用标题
  > - [x] 任务
  > 分\u{2028}行 [[念念不忘/a\\*b]]

  | 头1 | 头2 |
  | :--- | ---: |
  | a\\|b | `x|y` |
  | **甲** | 👍🏿 |

  ```swift
  let x = 1
  ```

  $$
  x^2 + y^2
  $$

  - 列表
  \t- 子项 <!-- {"fold":true} -->
  8. 编号
  ---
  [^1]: 脚注
  ![[念念不忘/1]]
  ![图](a.png)
  """

  let tokens = [
    "a", "甲", "👩🏽‍💻", "👍🏿", "🟢", "\n", "\n\n", " ", "\t", "\u{00A0}",
    "```", "```js\n", "~~~", "$$", "$$a$$", "|", "| --- |", "| :-: | - |",
    "> ", "> [!WARNING]- ", "# ", "## ", "- ", "- [x] ", "8. ", "---",
    "**", "__", "~~", "~", "==", "==🔴", "`", "$", "[", "]", "(", ")",
    "[[", "]]", "![", "[^1]: ", " <!-- {\"fold\":true} -->", "\\|", "https://a.b/c.",
    "\u{2028}", "``", "\\", "![[念念不忘/", "[[念念不忘/a\\*", "/\u{FE0F}", "<br>",
  ]

  // whole lines of the samples, so that a text the deletes wore down grows back
  let dir = "native/editor/corpus"
  let samples = try FileManager.default.contentsOfDirectory(atPath: dir).filter { $0.hasSuffix(".md") }.sorted()
    .flatMap { try String(contentsOfFile: "\(dir)/\($0)", encoding: .utf8).components(separatedBy: "\n") }

  let seeds = 25
  let steps = 350
  for seed in 1...seeds {
    var rng = Seeded(UInt64(seed * 7919 + 42))
    var parsed = ParsedText(base)
    for step in 0..<steps {
      let len = parsed.string.length
      // Pick UTF-16 positions (avoiding splitting surrogate pairs in Swift String conversions if any, though NSString handles both;
      // align to composed-ish scalar boundaries so `parsed.string as String` is always valid UTF-16).
      func validPos() -> Int {
        if len == 0 { return 0 }
        let p = Int(rng.next() % UInt64(len + 1))
        if p > 0 && p < len {
          let prev = parsed.string.character(at: p - 1)
          if prev >= 0xD800 && prev <= 0xDBFF { return p - 1 }
        }
        return p
      }
      let op = len < 500 && rng.next() % 2 == 0 ? 3 : rng.next() % 3
      let a = validPos()
      let range: NSRange
      let rep: String
      switch op {
      case 0: // insert
        range = NSRange(location: a, length: 0)
        rep = tokens[Int(rng.next() % UInt64(tokens.count))]
      case 1: // delete
        let b = validPos()
        let lo = min(a, b)
        let hi = min(max(a, b), lo + 40)
        // Adjust hi if it lands inside a surrogate pair
        var adjHi = hi
        if adjHi > lo && adjHi < len {
          let prev = parsed.string.character(at: adjHi - 1)
          if prev >= 0xD800 && prev <= 0xDBFF { adjHi -= 1 }
        }
        range = NSRange(location: lo, length: adjHi - lo)
        rep = ""
      case 3: // a few lines
        range = NSRange(location: a, length: 0)
        rep = "\n" + (0..<3).map { _ in samples[Int(rng.next() % UInt64(samples.count))] }.joined(separator: "\n") + "\n"
      default: // replace
        let b = validPos()
        let lo = min(a, b)
        var hi = min(max(a, b), lo + 25)
        if hi > lo && hi < len {
          let prev = parsed.string.character(at: hi - 1)
          if prev >= 0xD800 && prev <= 0xDBFF { hi -= 1 }
        }
        range = NSRange(location: lo, length: hi - lo)
        rep = tokens[Int(rng.next() % UInt64(tokens.count))]
      }

      let oldLines = parsed.lines
      let oldCount = oldLines.count
      let touched = parsed.replace(range, with: rep)
      let fresh = ParsedText(parsed.string as String)
      if parsed != fresh {
        throw Failure(what: "seed=\(seed) step=\(step) range=\(range) rep=\(rep.debugDescription)\n  blocks got=\(parsed.blocks)\n  blocks want=\(fresh.blocks)\n  lines count got=\(parsed.lines.count) want=\(fresh.lines.count)")
      }
      let deltaLines = parsed.lines.count - oldCount
      try expect(touched.lowerBound >= 0 && touched.upperBound <= parsed.lines.count, "seed=\(seed) step=\(step) bad touched \(touched)")
      for i in 0..<touched.lowerBound {
        var x = parsed.lines[i]; x.block = nil
        var y = oldLines[i]; y.block = nil
        if x != y { throw Failure(what: "seed=\(seed) step=\(step) line \(i) before touched changed") }
      }
      for i in touched.upperBound..<parsed.lines.count {
        var x = parsed.lines[i]; x.block = nil
        var y = oldLines[i - deltaLines]; y.block = nil
        if x != y { throw Failure(what: "seed=\(seed) step=\(step) line \(i) after touched changed") }
      }
    }
  }
}

/// Whole lines that begin, end or hold blocks, put in, taken out, moved in and joined: where one block ends another's
/// lines may start, or a table come back.
private func testFuzzBlockLines() throws {
  let bits = ["$$", "$$x$$", "$$x", "x$$", "```", "```js", "~~~", "````", "| 甲 | 乙 |", "| 甲", "|", "| --- | --- |", "|---|", "---", "- | -", ":-:", "> 一", "> [!TIP] 二", ">", "> | 甲 |", "> $$", "> ```", "", "  ", "字", "  缩进", "- 项", "  - 项", "# 题", "\\| 甲 |", "\\$$", "\\> 一", "* * *"]
  let ends = ["", " ", "  ", "$$", "|", ">", "`", "-", "\\"]
  for seed in 1...600 {
    var g = Seeded(UInt64(seed * 104729))
    var p = ParsedText((0..<Int.random(in: 1...10, using: &g)).map { _ in bits.randomElement(using: &g)! }.joined(separator: "\n"))
    for step in 0..<80 {
      let n = p.lines.count, i = Int.random(in: 0..<n, using: &g), r = p.lineRange(i), was = p.string.copy() as! String
      let last = min(n - 1, i + Int.random(in: 0...3, using: &g)), whole = NSRange(location: r.location, length: NSMaxRange(p.lineRange(last)) - r.location)
      let edit: (NSRange, String) = switch Int.random(in: 0..<(n > 14 ? 9 : 7), using: &g) {
      case 0, 1: (NSRange(location: r.location, length: 0), bits.randomElement(using: &g)! + "\n")
      case 2: (NSRange(location: NSMaxRange(r), length: 0), "\n" + bits.randomElement(using: &g)! + "\n" + bits.randomElement(using: &g)!)
      case 3: (whole, bits.randomElement(using: &g)!)
      case 4: (NSRange(location: r.location, length: 0), ends.randomElement(using: &g)!)
      case 5: (NSRange(location: NSMaxRange(r), length: 0), ends.randomElement(using: &g)!)
      // joined with the next; its first letter gone; the lines gone
      case 6: i + 1 < n ? (NSRange(location: NSMaxRange(r), length: 1), "") : (NSRange(location: r.location, length: min(1, r.length)), "")
      default: (NSRange(location: whole.location, length: min(whole.length + 1, p.string.length - whole.location)), "")
      }
      p.replace(edit.0, with: edit.1)
      let now = p.string as String
      try expect(p == ParsedText(now), "seed \(seed) step \(step): \(edit.0) became \(edit.1.debugDescription) in\n\(was.debugDescription)\nnow\n\(now.debugDescription)")
    }
  }
}

private func testBench60k() throws {
  // Build ~60,000-character realistic document (mix of plain text, inline marks, headings, lists, quotes, code, tables).
  let chunk = """
  ## 章节标题
  这是一段普通的中文正文，里面偶尔有 **粗体** 和 [链接](https://example.com/path) 以及 ==🟡高亮==，用来模拟日常在见字如面里写的长文章。
  另一段完全没有记号的纯文本，只是平平淡淡地记着今天发生的事情、读过的书和想到的念头，大约六十来个字。
  - 第一条列表，带 `行内代码` 和 #标签
    - [x] 子任务，含表情 👩🏽‍💻
  > 引用一段话，保持结构丰富。
  | 列甲 | 列乙 | 列丙 |
  | :--- | :---: | ---: |
  | 一 | 二 | 三 |
  ```swift
  let sum = (0..<10).reduce(0, +)
  ```

  """
  var text = ""
  text.reserveCapacity(65_000)
  while (text as NSString).length < 60_000 { text += chunk }

  let initStart = CFAbsoluteTimeGetCurrent()
  var parsed = ParsedText(text)
  let initMs = (CFAbsoluteTimeGetCurrent() - initStart) * 1000.0

  // Type 200 characters near the middle: 100 on a formatted line (bold/link/highlight) + 100 on a plain line.
  let midLine = parsed.lines.count / 2
  var fmtLine = midLine
  while fmtLine < parsed.lines.count && parsed.lines[fmtLine].inlines.isEmpty { fmtLine += 1 }
  var plainLine = midLine
  while plainLine < parsed.lines.count && !(parsed.lines[plainLine].kind == .paragraph && parsed.lines[plainLine].inlines.isEmpty && parsed.lines[plainLine].block == nil) { plainLine += 1 }

  let sampleChars = Array("柚儿园原生编辑器写字很快乐，这是在六万字长文中间连续输入两百个字的计时测试。")
  var times: [Double] = []
  times.reserveCapacity(200)
  var pos = parsed.starts[fmtLine] + 5
  for k in 0..<100 {
    let ch = String(sampleChars[k % sampleChars.count])
    let t0 = CFAbsoluteTimeGetCurrent()
    parsed.replace(NSRange(location: pos, length: 0), with: ch)
    times.append((CFAbsoluteTimeGetCurrent() - t0) * 1000.0)
    pos += (ch as NSString).length
  }
  pos = parsed.starts[plainLine] + 5
  for k in 100..<200 {
    let ch = String(sampleChars[k % sampleChars.count])
    let t0 = CFAbsoluteTimeGetCurrent()
    parsed.replace(NSRange(location: pos, length: 0), with: ch)
    times.append((CFAbsoluteTimeGetCurrent() - t0) * 1000.0)
    pos += (ch as NSString).length
  }
  times.sort()
  let median = times[times.count / 2]
  let worst = times.last ?? 0
  print(String(format: "bench 60k (%d UTF-16 chars, %d lines): init %.2f ms, 200 keystrokes median %.4f ms, worst %.4f ms",
               parsed.string.length, parsed.lines.count, initMs, median, worst))
}
