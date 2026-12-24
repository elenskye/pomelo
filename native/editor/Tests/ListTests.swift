// Tests for Document/Lists.swift: every `list` check from src/dev/edlab.ts, detailed coverage of ↩ / ⇧↩ / Tab /
// ⇧Tab / ⌫ / renumbering / moved (8.-start, `)`, tasks, 3-level nesting, CJK, emoji, tabs, empty items, fences,
// math blocks, tables, selections), and 3000 fixed-seed random edits compared against a direct split-the-whole-text
// translation of src/shared/editor/lists.ts.
import Foundation

// MARK: - Helpers

/// Parses `‸` or `|` as a collapsed caret or `«…»` as a selection, returning (plain text, UTF-16 NSRange).
private func marked(_ s: String) -> (NSString, NSRange) {
  let ns = s as NSString
  let open = ns.range(of: "«")
  if open.location != NSNotFound {
    let close = ns.range(of: "»")
    let a = open.location
    let b = close.location - open.length
    let stripped = s.replacingOccurrences(of: "«", with: "").replacingOccurrences(of: "»", with: "") as NSString
    return (stripped, NSRange(location: a, length: b - a))
  }
  let caret = ns.range(of: "‸")
  let mark = caret.location != NSNotFound ? caret : ns.range(of: "|")
  precondition(mark.location != NSNotFound, "missing ‸, |, or «» in \(s)")
  let stripped = ns.replacingCharacters(in: mark, with: "") as NSString
  return (stripped, NSRange(location: mark.location, length: 0))
}

private func marking(_ text: NSString, _ sel: NSRange, caret: String = "|") -> String {
  let a = sel.location
  let b = NSMaxRange(sel)
  if a == b {
    return text.substring(to: a) + caret + text.substring(from: a)
  }
  return text.substring(to: a) + "«" + text.substring(with: sel) + "»" + text.substring(from: b)
}

private func apply(_ text: NSString, _ edit: TextEdit) -> (NSString, NSRange) {
  let out = text.replacingCharacters(in: edit.range, with: edit.text) as NSString
  return (out, edit.selection)
}

private func applyAll(_ text: NSString, _ edits: [TextEdit]) -> NSString {
  let mutable = NSMutableString(string: text)
  for e in edits.reversed() {
    mutable.replaceCharacters(in: e.range, with: e.text)
  }
  return mutable as NSString
}

/// Applies an edit and then runs `renumbering` + `moved`, just as the editor does.
private func applyAndRenumber(_ text: NSString, _ edit: TextEdit) -> (NSString, NSRange) {
  let after = text.replacingCharacters(in: edit.range, with: edit.text) as NSString
  let changed = NSRange(location: edit.range.location, length: edit.text.utf16.count)
  let re = renumbering(after, changed: changed)
  if re.isEmpty { return (after, edit.selection) }
  let final = applyAll(after, re)
  let s = moved(edit.selection.location, by: re)
  let e = moved(NSMaxRange(edit.selection), by: re)
  return (final, NSRange(location: s, length: e - s))
}

/// Direct translation of `lists.ts` `changed(a, b)` for UTF-16 NSString.
private func diffRange(_ a: NSString, _ b: NSString) -> NSRange {
  let n = min(a.length, b.length)
  var p = 0
  while p < n && a.character(at: p) == b.character(at: p) { p += 1 }
  var q = 0
  while q < n - p && a.character(at: a.length - 1 - q) == b.character(at: b.length - 1 - q) { q += 1 }
  return NSRange(location: p, length: b.length - q - p)
}

// MARK: - Slow reference (direct translation of src/shared/editor/lists.ts, splitting the whole text)

private let refListRe = try! NSRegularExpression(pattern: #"^(\s*)([-*+]|\d{1,9}[.)])([ \t]+)(\[[ xX]\][ \t]+)?(.*)$"#)
private let refNumRe = try! NSRegularExpression(pattern: #"^([ \t]*)(\d{1,9})[.)]"#)
private let refFenceRe = try! NSRegularExpression(pattern: #"^([ \t]*)(`{3,}|~{3,})"#)
private let refItemLikeRe = try! NSRegularExpression(pattern: #"^[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]"#)

private struct RefRow {
  var item: Bool
  var text: Bool
  var indent: Int
  var num: Int?
  var at: Int
  var len: Int
}

/// Splits an NSString strictly on UTF-16 `\n` (0x000A), matching JS `String.prototype.split("\n")`.
/// (`NSString.components(separatedBy: "\n")` uses non-literal Unicode matching and skips `\n` before combining marks.)
private func splitLinesLiteral(_ text: NSString) -> [String] {
  var lines: [String] = []
  var pos = 0
  let len = text.length
  while true {
    let r = text.range(of: "\n", options: .literal, range: NSRange(location: pos, length: len - pos))
    if r.location == NSNotFound {
      lines.append(text.substring(with: NSRange(location: pos, length: len - pos)))
      break
    }
    lines.append(text.substring(with: NSRange(location: pos, length: r.location - pos)))
    pos = r.location + 1
  }
  return lines
}

private func slowRenumbering(_ after: NSString, changed: NSRange) -> [TextEdit] {
  let from = min(max(0, changed.location), after.length)
  let to = min(max(from, NSMaxRange(changed)), after.length)
  let lines = splitLinesLiteral(after)
  var starts: [Int] = [0]
  starts.reserveCapacity(lines.count)
  for i in 0..<(lines.count - 1) {
    starts.append(starts[i] + lines[i].utf16.count + 1)
  }
  func lineAt(_ pos: Int) -> Int {
    var lo = 0
    var hi = starts.count - 1
    while lo < hi {
      let mid = (lo + hi + 1) >> 1
      if starts[mid] <= pos { lo = mid } else { hi = mid - 1 }
    }
    return lo
  }
  let a = lineAt(from)
  let b = lineAt(max(from, to))
  var near = false
  for i in max(0, a - 1)...min(lines.count - 1, b + 1) {
    let l = lines[i]
    if refItemLikeRe.firstMatch(in: l, range: NSRange(location: 0, length: l.utf16.count)) != nil {
      near = true
      break
    }
  }
  if !near { return [] }

  var fenced = [UInt8](repeating: 0, count: lines.count)
  var openMark: (ch: Character, len: Int, indented: Bool)? = nil
  for i in 0..<lines.count {
    let l = lines[i]
    let ns = l as NSString
    let m = refFenceRe.firstMatch(in: l, range: NSRange(location: 0, length: ns.length))
    if let o = openMark {
      fenced[i] = o.indented ? 2 : 1
      if let m = m {
        let mk = ns.substring(with: m.range(at: 2))
        if mk.first == o.ch && mk.count >= o.len { openMark = nil }
      }
    } else if let m = m {
      let ind = m.range(at: 1).length > 0
      let mk = ns.substring(with: m.range(at: 2))
      openMark = (mk.first!, mk.count, ind)
      fenced[i] = ind ? 2 : 1
    }
  }

  let jsTrimSet = CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: "\u{FEFF}"))
  func row(_ i: Int) -> RefRow {
    let l = lines[i]
    let ns = l as NSString
    if fenced[i] != 0 { return RefRow(item: false, text: fenced[i] == 1, indent: 0, num: nil, at: 0, len: 0) }
    if l.trimmingCharacters(in: jsTrimSet).isEmpty { return RefRow(item: false, text: false, indent: 0, num: nil, at: 0, len: 0) }
    if let li = refListRe.firstMatch(in: l, range: NSRange(location: 0, length: ns.length)) {
      let ind = li.range(at: 1).length
      if let nm = refNumRe.firstMatch(in: l, range: NSRange(location: 0, length: ns.length)) {
        let numStr = ns.substring(with: nm.range(at: 2))
        return RefRow(item: true, text: false, indent: ind, num: Int(numStr), at: nm.range(at: 1).length, len: nm.range(at: 2).length)
      }
      return RefRow(item: true, text: false, indent: ind, num: nil, at: 0, len: 0)
    }
    let startsSpaceTab = ns.length > 0 && (ns.character(at: 0) == 0x20 || ns.character(at: 0) == 0x09)
    return RefRow(item: false, text: !startsSpaceTab, indent: 0, num: nil, at: 0, len: 0)
  }
  func isText(_ i: Int) -> Bool {
    let r = row(i)
    return !r.item && r.text
  }

  var s = a
  if !isText(a) { while s > 0 && !isText(s - 1) { s -= 1 } }
  var e = b
  if !isText(b) { while e < lines.count - 1 && !isText(e + 1) { e += 1 } }
  var rows: [RefRow] = []
  for i in s...e { rows.append(row(i)) }

  var stack: [(indent: Int, next: Int?)] = []
  var want: [Int?] = []
  for r in rows {
    if !r.item {
      if r.text { stack.removeAll() }
      want.append(nil)
      continue
    }
    while let last = stack.last, last.indent > r.indent { stack.removeLast() }
    let same = stack.last?.indent == r.indent
    if same, r.num != nil, let next = stack[stack.count - 1].next {
      want.append(next)
      stack[stack.count - 1].next = next + 1
      continue
    }
    if same { stack.removeLast() }
    let w: Int? = r.num == nil ? nil : (stack.isEmpty ? r.num : 1)
    stack.append((r.indent, w.map { $0 + 1 }))
    want.append(w)
  }

  var edits: [TextEdit] = []
  let zero = NSRange(location: 0, length: 0)
  for (k, r) in rows.enumerated() {
    if r.item, let num = r.num, let w = want[k], w != num {
      edits.append(TextEdit(range: NSRange(location: starts[s + k] + r.at, length: r.len), text: String(w), selection: zero))
    }
  }
  return edits
}

private func slowMoved(_ pos: Int, by edits: [TextEdit]) -> Int {
  var shift = 0
  for e in edits {
    let at = e.range.location
    let len = e.range.length
    let dlen = (e.text as NSString).length
    if pos <= at { break }
    if pos < at + len { return at + shift + min(pos - at, dlen) }
    shift += dlen - len
  }
  return pos + shift
}

// MARK: - Registration

func registerListTests() {
  // 1. All `list` renumber & fenced cases ported from src/dev/edlab.ts
  check("lists: edlab renumber & fenced") {
    let cases: [(String, String, String, String?, Int?, Int?)] = [
      ("插入一项", "1. a\n2. b\n3. c", "1. a\n2. x\n2. b\n3. c", "1. a\n2. x\n3. b\n4. c", nil, nil),
      ("删掉一项", "1. a\n2. b\n3. c", "1. a\n3. c", "1. a\n2. c", nil, nil),
      ("两项并成一项", "1. a\n2. b\n3. c", "1. ab\n3. c", "1. ab\n2. c", nil, nil),
      ("缩进后那层从 1 数", "1. a\n2. b\n3. c", "1. a\n  2. b\n3. c", "1. a\n  1. b\n2. c", nil, nil),
      ("缩进进已有的一层", "1. a\n  1. x\n2. b\n3. c", "1. a\n  1. x\n  2. b\n3. c", "1. a\n  1. x\n  2. b\n2. c", nil, nil),
      ("退回外层接着数", "1. a\n  1. x\n  2. y\n  3. z\n2. b", "1. a\n  1. x\n2. y\n  3. z\n2. b", "1. a\n  1. x\n2. y\n  1. z\n3. b", nil, nil),
      ("空行不断开", "1. a\n\n2. b\n3. c", "1. a\n2. n\n\n2. b\n3. c", "1. a\n2. n\n\n3. b\n4. c", nil, nil),
      ("只动碰到的那段", "1. a\n2. b\n\n文字\n\n1. x\n1. y", "1. a\n2. n\n2. b\n\n文字\n\n1. x\n1. y", "1. a\n2. n\n3. b\n\n文字\n\n1. x\n1. y", nil, nil),
      ("隔着文字的后一段照写的数", "5. a\n6. b\n文字\n3. x\n4. y", "5. a\n6. b\n文字\n3. x\n4. n\n4. y", "5. a\n6. b\n文字\n3. x\n4. n\n5. y", nil, nil),
      ("删掉中间的文字就并成一段", "1. a\n2. b\n文字\n1. x", "1. a\n2. b\n1. x", "1. a\n2. b\n3. x", nil, nil),
      ("改列表下面的文字不碰它", "1. a\n3. b\n文字", "1. a\n3. b\n文字呀", nil, nil, nil),
      ("改第一项的数，后面跟着", "1. a\n2. b", "4. a\n2. b", "4. a\n5. b", nil, nil),
      ("项目符号断开数数", "1. a\n- b\n1. c", "1. a\n2. n\n- b\n1. c", nil, nil, nil),
      ("续行不断开", "1. a\n   续行\n2. b", "1. a\n   续行呀\n2. b\n2. c", "1. a\n   续行呀\n2. b\n3. c", nil, nil),
      ("右括号照旧", "1) a\n2) b", "1) a\n2) n\n2) b", "1) a\n2) n\n3) b", nil, nil),
      ("多一位数，光标跟着挪", "8. a\n9. b\n10. c", "8. a\n9. n\n9. b\n10. c", "8. a\n9. n\n10. b\n11. c", 20, 21),
      ("代码块里的不算", "```\n1. a\n1. b\n```", "```\n1. a\n1. bc\n```", nil, nil, nil),
      ("代码块隔开两段", "1. a\n```\nx\n```\n1. b", "1. a\n2. n\n```\nx\n```\n1. b", nil, nil, nil),
      ("缩进代码块不断开列表", "1. a\n  ```\n  1. code\n  ```\n1. b", "1. a\n  ```\n  1. code\n  ```\n1. bc", "1. a\n  ```\n  1. code\n  ```\n2. bc", nil, nil),
      ("换行后紧跟肤色修饰符不跳过换行", "1. a\n2. b\n\u{1F3FD}x", "1. a\n2. n\n2. b\n\u{1F3FD}x", "1. a\n2. n\n3. b\n\u{1F3FD}x", nil, nil),
      ("待办的框照旧", "1. [ ] a\n2. [x] b", "1. [ ] a\n2. [ ] n\n2. [x] b", "1. [ ] a\n2. [ ] n\n3. [x] b", nil, nil),
    ]
    for (what, beforeStr, afterStr, want, caret, caretWant) in cases {
      let before = beforeStr as NSString
      let after = afterStr as NSString
      let ch = diffRange(before, after)
      let edits = renumbering(after, changed: ch)
      let got: String? = edits.isEmpty ? nil : (applyAll(after, edits) as String)
      try equal(got, want, what)
      try equal(edits, slowRenumbering(after, changed: ch), "\(what) matches slow ref")
      if let c = caret, let cw = caretWant {
        try equal(moved(c, by: edits), cw, "\(what) caret")
      }
    }
    // `moved` inside shrinking and growing digits
    let shrink = [TextEdit(range: NSRange(location: 4, length: 3), text: "2", selection: NSRange(location: 0, length: 0))]
    try equal(moved(4, by: shrink), 4, "moved at start of edit")
    try equal(moved(5, by: shrink), 5, "moved inside shrinking digits (within newLen)")
    try equal(moved(6, by: shrink), 5, "moved inside shrinking digits (clamped to newLen)")
    try equal(moved(7, by: shrink), 5, "moved at end of edit")
    try equal(moved(10, by: shrink), 8, "moved after edit")
  }

  // 2. Interactive sequences ported from src/dev/edlab.ts `listLive`
  check("lists: edlab live sequences") {
    func runKey(_ start: String, _ editFn: (NSString, NSRange) -> TextEdit?, _ want: String, _ what: String) throws {
      let (t, sel) = marked(start)
      guard let e = editFn(t, sel) else { throw Failure(what: "\(what): got nil edit") }
      let (out, outSel) = applyAndRenumber(t, e)
      try equal(marking(out, outSel), want, what)
    }
    try runKey("1. a|\n2. b\n3. c", { newline($0, $1) }, "1. a\n2. |\n3. b\n4. c", "↩ 插入一项")
    try runKey("1. a\n2. b|\n3. c", { indent($0, $1, out: false) }, "1. a\n  1. b|\n2. c", "Tab 那层从 1 数")
    try runKey("1. a\n  1. x\n  2. y|\n  3. z\n2. b", { indent($0, $1, out: true) }, "1. a\n  1. x\n2. y|\n  1. z\n3. b", "⇧Tab 接着外层数")
    try runKey("1. a\n  1. |\n2. b", { newline($0, $1) }, "1. a\n2. |\n3. b", "空的子项 ↩ 退一层")
    // Delete item 2 and join lines 1+2 via raw TextEdit + renumbering
    do {
      let (t, _) = marked("1. a\n2. b\n3. c|")
      let e = TextEdit(range: NSRange(location: 4, length: 5), text: "", selection: NSRange(location: 4, length: 0))
      let (out, outSel) = applyAndRenumber(t, e)
      try equal(marking(out, outSel), "1. a|\n2. c", "删掉一项")
    }
    do {
      let (t, _) = marked("1. a\n|2. b\n3. c")
      let e = TextEdit(range: NSRange(location: 4, length: 1), text: "", selection: NSRange(location: 4, length: 0))
      let (out, outSel) = applyAndRenumber(t, e)
      try equal(marking(out, outSel), "1. a|2. b\n2. c", "退格并成一行")
    }
  }

  // 3. Newline (↩) & plainNewline (⇧↩)
  check("lists: newline continuation, splitting, tasks, quotes") {
    func nl(_ s: String) -> String {
      let (t, sel) = marked(s)
      let (o, os) = apply(t, newline(t, sel))
      return marking(o, os)
    }
    func pnl(_ s: String) -> String {
      let (t, sel) = marked(s)
      let (o, os) = apply(t, plainNewline(t, sel))
      return marking(o, os)
    }

    // Start at 8. and `)` and preserve multiple spaces
    try equal(nl("8. 甲|"), "8. 甲\n9. |", "8. continues to 9.")
    try equal(nl("9. 甲|"), "9. 甲\n10. |", "9. continues to 10.")
    try equal(nl("8)   乙|"), "8)   乙\n9)   |", "right paren and spacing preserved")
    try equal(nl("  -  第一|项"), "  -  第一\n  -  |项", "split in middle preserves indent and spacing")
    try equal(nl("* a|"), "* a\n* |", "star bullet")
    try equal(nl("+ a|"), "+ a\n+ |", "plus bullet")

    // Tasks: checked continues unchecked
    try equal(nl("- [x] 做完了|"), "- [x] 做完了\n- [ ] |", "checked x task -> unchecked")
    try equal(nl("- [X] 大写|"), "- [X] 大写\n- [ ] |", "checked X task -> unchecked")
    try equal(nl("  1. [x] 买|菜"), "  1. [x] 买\n  2. [ ] |菜", "ordered task splits and increments")
    try equal(nl("- [ ]|"), "- [ ]\n- |", "no trailing space after ] is regular bullet body")

    // Emoji (UTF-16 surrogate pairs & ZWJ sequences) and Chinese
    try equal(nl("- 甲👩🏽‍💻|乙"), "- 甲👩🏽‍💻\n- |乙", "ZWJ emoji split")
    try equal(nl("1. 🍎🍊|"), "1. 🍎🍊\n2. |", "surrogate pair emoji")

    // Quotes
    try equal(nl("> 一段话|"), "> 一段话\n> |", "quote continues")
    try equal(nl(">一段|话"), ">一段\n> |话", "tight quote continues with space")
    try equal(nl("> > 嵌套|"), "> > 嵌套\n> > |", "nested quote continues")
    try equal(nl("> |"), "|", "empty quote clears line")
    try equal(nl(">|"), "|", "tight empty quote clears line")
    try equal(nl("> > |"), "|", "empty nested quote clears line")

    // Empty list items across 3 levels & tabs
    try equal(nl("    - |"), "  - |", "level 2 empty item outdents 2 spaces")
    try equal(nl("  - |"), "- |", "level 1 empty item outdents 2 spaces")
    try equal(nl("- |"), "|", "level 0 empty item exits list")
    try equal(nl("  - [ ] |"), "- [ ] |", "indented empty task outdents")
    try equal(nl("- [ ] |"), "|", "outermost empty task exits")
    try equal(nl("\t\t1. |"), "\t1. |", "2-tab empty item drops 1 tab")
    try equal(nl("\t1. |"), "1. |", "1-tab empty item drops 1 tab")
    try equal(nl(" - |"), "|", "single-space empty item (level 0) exits")

    // Caret before or inside marker -> plain newline
    try equal(nl("|- a"), "\n|- a", "caret before bullet")
    try equal(nl("-| a"), "-\n| a", "caret inside bullet marker")
    try equal(nl("  |1. a"), "  \n|1. a", "caret before number")
    try equal(nl("1|. a"), "1\n|. a", "caret inside number")
    try equal(nl("- [| ] a"), "- [\n| ] a", "caret inside task box")
    try equal(nl("|> a"), "\n|> a", "caret before quote")
    try equal(nl(">| a"), ">\n| a", "caret inside quote space")

    // Selection non-empty -> plain newline replaces selection
    try equal(nl("- 甲«乙丙»丁"), "- 甲\n|丁", "selection in list -> plain newline")
    try equal(nl("> «hello»"), "> \n|", "selection in quote -> plain newline")

    // Plain newline (⇧↩)
    try equal(pnl("  - 甲|乙"), "  - 甲\n|乙", "plainNewline top-aligned no marker")
    try equal(pnl("1. «a»b"), "1. \n|b", "plainNewline replaces selection")
  }

  // 4. Protected blocks: code fences, $$ math blocks, tables
  check("lists: code fences, math blocks, tables always plain newline") {
    func nl(_ s: String) -> String {
      let (t, sel) = marked(s)
      let (o, os) = apply(t, newline(t, sel))
      return marking(o, os)
    }

    // Backtick and tilde fences
    try equal(nl("```\n- a|\n```"), "```\n- a\n|\n```", "inside backtick fence")
    try equal(nl("~~~\n1. a|\n~~~"), "~~~\n1. a\n|\n~~~", "inside tilde fence")
    try equal(nl("```\n> q|\n```"), "```\n> q\n|\n```", "quote inside fence")
    // After closed fence, normal list resumes
    try equal(nl("```\n- a\n```\n- b|"), "```\n- a\n```\n- b\n- |", "after closed fence")
    // Unclosed fence protects to EOF
    try equal(nl("```\n- a|"), "```\n- a\n|", "unclosed fence")

    // Math blocks
    try equal(nl("$$\n- x|\n$$"), "$$\n- x\n|\n$$", "inside multiline math block")
    try equal(nl("$$\n1. x\n$$\n1. y|"), "$$\n1. x\n$$\n1. y\n2. |", "after closed math block")
    // Single-line math block doesn't swallow following lines
    try equal(nl("$$a+b$$\n- y|"), "$$a+b$$\n- y\n- |", "after single-line math block")

    // Table separator matching `- | -` (also matches LIST!)
    do {
      let (t, sel) = marked("| a | b |\n- | -‸\n| 1 | 2 |")
      let (o, os) = apply(t, newline(t, sel))
      try equal(marking(o, os, caret: "‸"), "| a | b |\n- | -\n‸\n| 1 | 2 |", "table separator row - | -")
    }
    // Indent & deleteAtMarker inside fence/math/table return nil
    do {
      let (t, sel) = marked("```\n  - |a\n```")
      try equal(indent(t, sel, out: false), nil, "indent nil in fence")
      try equal(deleteAtMarker(t, sel.location), nil, "deleteAtMarker nil in fence")
    }
    do {
      let (t, sel) = marked("```\n  |a\n```")
      try equal(deleteAtMarker(t, sel.location), nil, "indent backspace nil in fence")
    }
    do {
      let (t, sel) = marked("$$\n- |a\n$$")
      try equal(indent(t, sel, out: false), nil, "indent nil in math")
      try equal(deleteAtMarker(t, sel.location), nil, "deleteAtMarker nil in math")
    }
    do {
      let (t, sel) = marked("| a | b |\n- | ‸-")
      try equal(indent(t, sel, out: false), nil, "indent nil in table sep")
      try equal(deleteAtMarker(t, sel.location), nil, "deleteAtMarker nil in table sep")
    }
  }

  // 5. Indent / outdent (Tab / ⇧Tab)
  check("lists: indent and outdent") {
    func ind(_ s: String, out: Bool) -> String? {
      let (t, sel) = marked(s)
      guard let e = indent(t, sel, out: out) else { return nil }
      let (o, os) = apply(t, e)
      return marking(o, os)
    }

    // Non-list -> nil
    try equal(ind("普通文字|", out: false), nil, "plain text -> nil")
    try equal(ind("> 引用|", out: false), nil, "quote -> nil")
    try equal(ind("普通\n«两行»", out: false), nil, "multi-line non-list -> nil")

    // Single item indent / outdent, does NOT move unselected child or touch sibling tabs
    try equal(ind("- 父|\n  - 子", out: false), "  - 父|\n  - 子", "Tab does not move child")
    try equal(ind("  - 父|\n    - 子", out: true), "- 父|\n    - 子", "⇧Tab does not move child")
    try equal(ind("- a|\n\t- b", out: false), "  - a|\n\t- b", "Tab does not touch other line's tab")
    try equal(ind("\t- a|", out: true), "- a|", "⇧Tab removes one tab")
    try equal(ind("\t\t- a|", out: true), "\t- a|", "⇧Tab removes one of two tabs")
    try equal(ind(" - a|", out: true), "- a|", "⇧Tab removes single leading space")
    try equal(ind("- a|", out: true), "- a|", "⇧Tab at col 0 is no-op (still list, not nil)")
    try equal(ind(" | - a", out: true), "|- a", "⇧Tab clamps caret inside removed indent")
    try equal(ind("|- a", out: false), "  |- a", "Tab at col 0 shifts caret right")

    // 3-level nesting with renumbering
    do {
      let (t, sel) = marked("8. a\n  1. b\n  2. c|\n  3. d\n9. e")
      let e = indent(t, sel, out: false)!
      let (o, os) = applyAndRenumber(t, e)
      try equal(marking(o, os), "8. a\n  1. b\n    1. c|\n  2. d\n9. e", "3-level Tab renumbers")
    }

    // Multi-line selection: only list lines move, non-list lines untouched, selection follows
    try equal(ind("«- 甲\n普通行\n- 乙»", out: false), "  «- 甲\n普通行\n  - 乙»", "multi-line Tab skips plain line")
    try equal(ind("  «- 甲\n普通行\n  - 乙»", out: true), "«- 甲\n普通行\n- 乙»", "multi-line ⇧Tab round-trip")
    try equal(ind("«\t- 甲\n  - 乙»", out: true), "«- 甲\n- 乙»", "multi-line ⇧Tab handles tab + spaces")
    try equal(ind("«1. a\n»2. b", out: false), "  «1. a\n»2. b", "trailing newline does not select next line")
    try equal(ind("- 👩🏽‍💻«甲\n- 乙»丙", out: false), "  - 👩🏽‍💻«甲\n  - 乙»丙", "multi-line Tab with emoji selection")
    // Multi-line selection crossing a code fence: only lines outside fence move
    try equal(ind("«- a\n```\n- code\n```\n- b»", out: false), "  «- a\n```\n- code\n```\n  - b»", "multi-line Tab skips fenced item")
    // Multi-line ⇧Tab where one line is already col 0 and another is indented
    try equal(ind("«- a\n  - b»", out: true), "«- a\n- b»", "multi-line ⇧Tab skips col-0 item")
    // Selection starting on plain line into list item
    try equal(ind("«plain\n- a»", out: false), "«plain\n  - a»", "multi-line Tab plain + list")
  }

  // 6. deleteAtMarker (⌫)
  check("lists: deleteAtMarker") {
    func bs(_ s: String) -> String? {
      let (t, sel) = marked(s)
      guard let e = deleteAtMarker(t, sel.location) else { return nil }
      let (o, os) = apply(t, e)
      return marking(o, os)
    }

    // Empty items: one shot removes marker AND indent (Bear L09)
    try equal(bs("- |"), "|", "empty bullet col 0")
    try equal(bs("  - |"), "|", "empty indented bullet clears indent too")
    try equal(bs("    12. |"), "|", "empty 3-level ordered clears indent too")
    try equal(bs("\t- [ ] |"), "|", "empty tab task clears tab + marker")
    try equal(bs("1. a\n  1. |"), "1. a\n|", "empty nested item on line 2")

    // Non-empty outermost items: strip marker -> next ⌫ is nil
    try equal(bs("- |甲"), "|甲", "outermost bullet")
    try equal(bs("1. |甲"), "|甲", "outermost ordered")
    try equal(bs("10) |甲"), "|甲", "outermost paren ordered")
    try equal(bs("- [ ] |甲"), "|甲", "outermost open task")
    try equal(bs("- [x] |👩🏽‍💻"), "|👩🏽‍💻", "outermost done task with emoji")
    try equal(bs("|甲"), nil, "col 0 -> nil")

    // Non-empty indented items: 3-step Bear L10 (strip marker -> strip indent -> nil)
    let step1 = bs("  - |甲")
    try equal(step1, "  |甲", "L10 step 1: strip bullet, keep indent")
    let step2 = bs(step1!)
    try equal(step2, "|甲", "L10 step 2: strip whole indent")
    try equal(bs(step2!), nil, "L10 step 3: nil (merge into previous line)")

    let t1 = bs("    - [ ] |任务")
    try equal(t1, "    |任务", "3-level task step 1")
    let t2 = bs(t1!)
    try equal(t2, "|任务", "3-level task step 2")
    try equal(bs(t2!), nil, "3-level task step 3")

    let tab1 = bs("\t\t1. |项")
    try equal(tab1, "\t\t|项", "tab item step 1")
    let tab2 = bs(tab1!)
    try equal(tab2, "|项", "tab item step 2")

    // Quotes: one layer at a time
    try equal(bs("> |引文"), "|引文", "single quote")
    try equal(bs(">|引文"), "|引文", "tight quote")
    try equal(bs("> |"), "|", "empty single quote")
    let q1 = bs("> > |嵌套")
    try equal(q1, "> |嵌套", "nested quote step 1")
    let q2 = bs(q1!)
    try equal(q2, "|嵌套", "nested quote step 2")
    let eq1 = bs("> > |")
    try equal(eq1, "> |", "empty nested quote step 1")
    try equal(bs(eq1!), "|", "empty nested quote step 2")
    let iq1 = bs("  > |缩进引文")
    try equal(iq1, "  |缩进引文", "indented quote step 1")
    try equal(bs(iq1!), "|缩进引文", "indented quote step 2")
    try equal(bs("  > |"), "|", "indented empty single quote")

    // Positions where deleteAtMarker MUST return nil
    try equal(bs("- 甲|"), nil, "middle/end of body -> nil")
    try equal(bs("-| 甲"), nil, "inside bullet marker -> nil")
    try equal(bs("  |- 甲"), nil, "before marker on list item -> nil")
    try equal(bs("- [| ] 甲"), nil, "inside task box -> nil")
    try equal(bs(" |  甲"), nil, "inside plain indent -> nil")
    try equal(bs("   |"), nil, "blank indented line -> nil")
    try equal(bs("甲|"), nil, "plain line -> nil")
  }

  check("lists: a rule of dashes or stars with spaces is no item") {
    func after(_ s: String, _ act: (NSString, NSRange) -> TextEdit?) -> String? {
      let (t, sel) = marked(s)
      return act(t, sel).map { let (o, os) = apply(t, $0); return marking(o, os) }
    }
    for rule in ["- - -", "* * *", "-  -\t-", "- - - -", "- - - "] {
      try equal(after("甲\n\(rule)|\n乙", newline), "甲\n\(rule)\n|\n乙", "↩ behind \(rule)")
      try equal(after("\(rule)|", { indent($0, $1, out: false) }), nil, "Tab at \(rule)")
      try equal(after("  \(rule)|", { indent($0, $1, out: true) }), nil, "⇧Tab at \(rule)")
      try equal(after("\(rule)|", { t, r in deleteAtMarker(t, r.location) }), nil, "⌫ behind \(rule)")
    }
    try equal(after("- |- -", newline), "- \n|- -", "↩ in the middle")
    try equal(after("- |- -", { t, r in deleteAtMarker(t, r.location) }), nil, "⌫ in the middle")
    // the items beside it still move
    try equal(after("«- 甲\n- - -\n- 乙»", { indent($0, $1, out: false) }), "  «- 甲\n- - -\n  - 乙»", "Tab over all of it")
    // four spaces before it, another mark, or a word: an item
    try equal(after("    - - -|", newline), "    - - -\n    - |", "too far in")
    try equal(after("- - a|", newline), "- - a\n- |", "words")
    try equal(after("- - *|", newline), "- - *\n- |", "two kinds")
    try equal(after("- -|", newline), "- -\n- |", "only two")
  }

  // 7. 3000 fixed-seed random edits vs slow split-the-whole-text lists.ts translation
  check("lists: 3000 random edits match slow lists.ts reference") {
    var rng = Seeded(0x2026_1223_0001)
    let fragments = [
      "1. 一", "2. 二", "8. 八", "9. 九", "10. 十",
      "1) 甲", "2) 乙", "  1. 子一", "  2. 子二", "    1. 孙一",
      "\t1. 制表", "- 圆点", "  - 子圆点", "* 星号", "+ 加号",
      "- [ ] 待办", "1. [x] 完成", "  2. [X] 嵌套任务",
      "普通文字", "   续行文字", "", "```", "~~~", "  ```", "  ~~~",
      "1. 🍎👩🏽‍💻", "> 引用", "99. 九九",
    ]
    var doc: NSString = ([
      "8. 开头", "9. 第二", "  1. 子项", "  2. 子二", "    1. 孙项",
      "", "10. 空行后", "   续行", "- 圆点断开", "3. 重新数",
      "普通段落",
      "1. 列表二", "2. 🍎", "  ```", "  1. 缩进代码里", "  ```", "3. 列表二继续",
      "```", "1. 顶格代码里", "1. 不改", "```",
      "5) 括号列表", "6) 第二个", "  1) [x] 任务",
    ].joined(separator: "\n")) as NSString

    for step in 0..<3000 {
      let before = doc
      let len = before.length
      let op = Int.random(in: 0..<10, using: &rng)
      let edit: TextEdit
      if op < 3 {
        // Random insertion of a fragment (often with newlines)
        let pos = Int.random(in: 0...len, using: &rng)
        let frag = fragments[Int.random(in: 0..<fragments.count, using: &rng)]
        let ins: String
        switch Int.random(in: 0..<4, using: &rng) {
        case 0: ins = "\n" + frag
        case 1: ins = frag + "\n"
        case 2: ins = [" ", "  ", "\t", "1", "9", ".", ")", "-", "\n", "字"][Int.random(in: 0..<10, using: &rng)]
        default: ins = frag
        }
        edit = TextEdit(range: NSRange(location: pos, length: 0), text: ins, selection: NSRange(location: pos + ins.utf16.count, length: 0))
      } else if op < 5 && len > 0 {
        // Random deletion (keep doc size bounded)
        let pos = Int.random(in: 0..<len, using: &rng)
        let maxDel = min(len - pos, len > 2500 ? 120 : 25)
        let del = Int.random(in: 1...max(1, maxDel), using: &rng)
        edit = TextEdit(range: NSRange(location: pos, length: del), text: "", selection: NSRange(location: pos, length: 0))
      } else if op == 5 {
        // newline at random position or selection
        let a = Int.random(in: 0...len, using: &rng)
        let b = Bool.random(using: &rng) ? a : min(len, a + Int.random(in: 0...min(20, len - a), using: &rng))
        edit = newline(before, NSRange(location: a, length: b - a))
      } else if op == 6 {
        // indent / outdent at random position or selection
        let a = Int.random(in: 0...len, using: &rng)
        let b = Bool.random(using: &rng) ? a : min(len, a + Int.random(in: 0...min(40, len - a), using: &rng))
        let out = Bool.random(using: &rng)
        if let e = indent(before, NSRange(location: a, length: b - a), out: out) {
          edit = e
        } else {
          edit = plainNewline(before, NSRange(location: a, length: 0))
        }
      } else if op == 7 {
        let a = Int.random(in: 0...len, using: &rng)
        if let e = deleteAtMarker(before, a) {
          edit = e
        } else {
          let del = a > 0 ? 1 : 0
          edit = TextEdit(range: NSRange(location: a - del, length: del), text: "", selection: NSRange(location: a - del, length: 0))
        }
      } else {
        // Random replacement
        let pos = Int.random(in: 0...len, using: &rng)
        let del = pos < len ? Int.random(in: 0...min(15, len - pos), using: &rng) : 0
        let rep = fragments[Int.random(in: 0..<fragments.count, using: &rng)]
        edit = TextEdit(range: NSRange(location: pos, length: del), text: rep, selection: NSRange(location: pos + rep.utf16.count, length: 0))
      }

      let after = before.replacingCharacters(in: edit.range, with: edit.text) as NSString
      let ch = diffRange(before, after)
      let fastEdits = renumbering(after, changed: ch)
      let slowEdits = slowRenumbering(after, changed: ch)
      try equal(fastEdits, slowEdits, "step \(step) changed=\(ch) text=\(String(reflecting: after as String))")

      // Verify edits are strictly ordered & non-overlapping
      var prevEnd = 0
      for e in fastEdits {
        try expect(e.range.location >= prevEnd && NSMaxRange(e.range) <= after.length, "step \(step) overlapping or OOB edit \(e)")
        prevEnd = NSMaxRange(e.range)
      }

      // Verify `moved` at caret, ends, and every edit boundary + interior
      var probes = [0, after.length, min(edit.selection.location, after.length), min(NSMaxRange(edit.selection), after.length)]
      for e in fastEdits {
        probes.append(e.range.location)
        if e.range.length > 1 { probes.append(e.range.location + 1) }
        probes.append(NSMaxRange(e.range))
      }
      for p in probes {
        try equal(moved(p, by: fastEdits), slowMoved(p, by: slowEdits), "step \(step) moved(\(p))")
      }

      // Also test renumbering with the raw edit range `(edit.range.location, edit.text.utf16.count)`
      let rawChanged = NSRange(location: edit.range.location, length: edit.text.utf16.count)
      try equal(renumbering(after, changed: rawChanged), slowRenumbering(after, changed: rawChanged), "step \(step) rawChanged mismatch")

      doc = fastEdits.isEmpty ? after : applyAll(after, fastEdits)
      // Keep document size reasonable (~200-1800 chars) so edits hit all constructs often
      if doc.length > 2400 {
        let cut = doc.range(of: "\n", options: .literal, range: NSRange(location: 800, length: doc.length - 800))
        if cut.location != NSNotFound { doc = doc.substring(from: cut.location + 1) as NSString }
      }
    }
  }

  // 8. Large document (65k+ chars) sanity check
  check("lists: 65k document stays fast") {
    let para = String(repeating: "这是一段用来测试六万字长文性能的普通中文段落，里面没有列表记号。\n", count: 2000)
    let big = (para + "1. 第一项\n2. 第二项\n3. 第三项") as NSString
    try expect(big.length > 60_000, "big doc > 60k chars")
    let t0 = Date()
    // Edit in plain prose (fast-path exit)
    for _ in 0..<200 {
      try equal(renumbering(big, changed: NSRange(location: 30_000, length: 1)), [], "prose edit no renumber")
    }
    // Edit in list at end of 65k doc ("3. 第|三项")
    let pos = big.length - 2
    let nl = newline(big, NSRange(location: pos, length: 0))
    let (after, _) = applyAndRenumber(big, nl)
    try expect(after.hasSuffix("3. 第\n4. 三项"), "list at end of 65k doc")
    let elapsedMs = Date().timeIntervalSince(t0) * 1000
    try expect(elapsedMs < 2000, "65k doc took \(Int(elapsedMs)) ms")
  }
}
