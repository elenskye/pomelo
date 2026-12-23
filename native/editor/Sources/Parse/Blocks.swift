// Line-level and block-level Markdown scanners and table helpers matching src/modules/articles/bear.ts.
// Written directly on UTF-16 NSString ranges so block/line classification avoids regex overhead and matches JS \s/\d/.
import Foundation

// ---------- block boundary scanners ----------

/// Matches bear.ts `FENCE = /^(\s*)(`{3,}|~{3,})\s*([^`\s]*)?.*$/`.
func parseFenceOpen(_ s: NSString, in range: NSRange) -> (char: unichar, count: Int, lang: String)? {
  let end = range.upperBound
  var i = range.location
  while i < end && isJSSpace(s.character(at: i)) { i += 1 }
  guard i < end else { return nil }
  let ch = s.character(at: i)
  guard ch == 0x60 || ch == 0x7E else { return nil } // ` or ~
  let markStart = i
  while i < end && s.character(at: i) == ch { i += 1 }
  let count = i - markStart
  guard count >= 3 else { return nil }
  while i < end && isJSSpace(s.character(at: i)) { i += 1 }
  let langStart = i
  while i < end {
    let c = s.character(at: i)
    if c == 0x60 || isJSSpace(c) { break }
    i += 1
  }
  let langEnd = i
  // JS `.` in `.*$` rejects line terminators (\n, \r, \u2028, \u2029).
  while i < end {
    if isJSLineTerminator(s.character(at: i)) { return nil }
    i += 1
  }
  let lang = langEnd > langStart ? s.substring(with: NSRange(location: langStart, length: langEnd - langStart)).lowercased() : ""
  return (ch, count, lang)
}

/// Closing fence line: after JS-trim, consists only of `char` with length >= `count`.
func isFenceClose(_ s: NSString, in range: NSRange, char: unichar, count: Int) -> Bool {
  let tr = trimmedRange(s, in: range)
  guard tr.length >= count else { return false }
  var i = tr.location
  let end = tr.upperBound
  while i < end {
    if s.character(at: i) != char { return false }
    i += 1
  }
  return true
}

@inline(__always)
private func hasPrefixDoubleDollar(_ s: NSString, in tr: NSRange) -> Bool {
  tr.length >= 2 && s.character(at: tr.location) == 0x24 && s.character(at: tr.location + 1) == 0x24
}

@inline(__always)
private func hasSuffixDoubleDollar(_ s: NSString, in tr: NSRange) -> Bool {
  tr.length >= 2 && s.character(at: tr.upperBound - 2) == 0x24 && s.character(at: tr.upperBound - 1) == 0x24
}

/// `lines[i].trim() === "$$" || (lines[i].trim().startsWith("$$") && !lines[i].trim().endsWith("$$"))`.
func isMathOpener(_ s: NSString, in range: NSRange) -> Bool {
  let tr = trimmedRange(s, in: range)
  if tr.length == 2 { return hasPrefixDoubleDollar(s, in: tr) }
  return hasPrefixDoubleDollar(s, in: tr) && !hasSuffixDoubleDollar(s, in: tr)
}

/// `lines[j].trim().endsWith("$$")`.
func endsWithDoubleDollar(_ s: NSString, in range: NSRange) -> Bool {
  hasSuffixDoubleDollar(s, in: trimmedRange(s, in: range))
}

/// `/^\s*\$\$.+\$\$\s*$/`.
func isSingleLineMath(_ s: NSString, in range: NSRange) -> Bool {
  let tr = trimmedRange(s, in: range)
  guard tr.length >= 5, hasPrefixDoubleDollar(s, in: tr), hasSuffixDoubleDollar(s, in: tr) else { return false }
  var i = tr.location + 2
  let end = tr.upperBound - 2
  while i < end {
    if isJSLineTerminator(s.character(at: i)) { return false }
    i += 1
  }
  return true
}

/// `/^\s*\|/`.
func startsWithPipe(_ s: NSString, in range: NSRange) -> Bool {
  var i = range.location
  let end = range.upperBound
  while i < end && isJSSpace(s.character(at: i)) { i += 1 }
  return i < end && s.character(at: i) == 0x7C
}

/// Matches bear.ts `TABLE_SEP = /^(?=.*(?:\||--))\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/`.
func isTableSep(_ s: NSString, in range: NSRange) -> Bool {
  let end = range.upperBound
  var i = range.location
  var hasPipeOrDoubleDash = false
  var lineTermBeforeTrigger = false

  @inline(__always)
  func skipSpaces() {
    while i < end && isJSSpace(s.character(at: i)) {
      if !hasPipeOrDoubleDash && isJSLineTerminator(s.character(at: i)) { lineTermBeforeTrigger = true }
      i += 1
    }
  }

  @inline(__always)
  func scanCell() -> Bool {
    if i < end && s.character(at: i) == 0x3A { i += 1 } // optional :
    let dStart = i
    while i < end && s.character(at: i) == 0x2D { i += 1 } // -+
    let dashes = i - dStart
    if dashes == 0 { return false }
    if dashes >= 2 && !lineTermBeforeTrigger { hasPipeOrDoubleDash = true }
    if i < end && s.character(at: i) == 0x3A { i += 1 } // optional :
    return true
  }

  skipSpaces()
  if i < end && s.character(at: i) == 0x7C {
    if !lineTermBeforeTrigger { hasPipeOrDoubleDash = true }
    i += 1
    skipSpaces()
  }
  guard scanCell() else { return false }
  skipSpaces()
  while i < end && s.character(at: i) == 0x7C {
    if !lineTermBeforeTrigger { hasPipeOrDoubleDash = true }
    i += 1
    skipSpaces()
    if i == end { break } // trailing pipe
    guard scanCell() else { return false }
    skipSpaces()
  }
  return i == end && hasPipeOrDoubleDash
}

/// The `(.*)$` a line's rule ends with: a line separator (U+2028, U+2029, a lone CR) left in the line fails it.
private func reachesEnd(_ s: NSString, from: Int, _ end: Int) -> Bool {
  var i = from
  while i < end {
    if isJSLineTerminator(s.character(at: i)) { return false }
    i += 1
  }
  return true
}

/// Matches bear.ts `QUOTE = /^(\s*(?:>[ \t]?)+)(.*)$/`. Returns length of the `>` prefix (relative to `range.location`).
func quotePrefixLength(_ s: NSString, in range: NSRange) -> Int? {
  let end = range.upperBound
  var i = range.location
  while i < end && isJSSpace(s.character(at: i)) { i += 1 }
  var gt = 0
  while i < end && s.character(at: i) == 0x3E {
    gt += 1
    i += 1
    if i < end && (s.character(at: i) == 0x20 || s.character(at: i) == 0x09) { i += 1 }
  }
  return gt > 0 && reachesEnd(s, from: i, end) ? i - range.location : nil
}

/// Matches bear.ts `CALLOUT = /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]([+-]?)/i`.
func parseCallout(_ s: NSString, in range: NSRange) -> (kind: String, folded: Bool, length: Int)? {
  let start = range.location
  let end = range.upperBound
  guard end - start >= 6, s.character(at: start) == 0x5B, s.character(at: start + 1) == 0x21 else { return nil }
  // Longest callout word is IMPORTANT (9 chars), so `]` must be within start + 11.
  let searchEnd = min(end, start + 12)
  var close = start + 2
  while close < searchEnd && s.character(at: close) != 0x5D { close += 1 }
  guard close < searchEnd else { return nil }
  let word = s.substring(with: NSRange(location: start + 2, length: close - (start + 2))).lowercased()
  guard word == "note" || word == "tip" || word == "important" || word == "warning" || word == "caution" else { return nil }
  var len = close - start + 1
  var folded = false
  if close + 1 < end {
    let next = s.character(at: close + 1)
    if next == 0x2B || next == 0x2D { // + or -
      len += 1
      folded = (next == 0x2D)
    }
  }
  return (word, folded, len)
}

// ---------- line-level scanners ----------

private let foldJSON: [unichar] = Array("{\"fold\":true}".utf16)

/// Matches bear.ts `FOLD_MARK = /\s*<!--\s*\{"fold":true\}\s*-->\s*$/`. Returned range is relative to `range.location`.
func parseFoldMark(_ s: NSString, in range: NSRange) -> NSRange? {
  let start = range.location
  var i = range.upperBound
  while i > start && isJSSpace(s.character(at: i - 1)) { i -= 1 }
  // `-->`
  guard i - start >= 3, s.character(at: i - 3) == 0x2D, s.character(at: i - 2) == 0x2D, s.character(at: i - 1) == 0x3E else { return nil }
  i -= 3
  while i > start && isJSSpace(s.character(at: i - 1)) { i -= 1 }
  // `{"fold":true}`
  guard i - start >= foldJSON.count else { return nil }
  let jsonStart = i - foldJSON.count
  for k in 0..<foldJSON.count {
    if s.character(at: jsonStart + k) != foldJSON[k] { return nil }
  }
  i = jsonStart
  while i > start && isJSSpace(s.character(at: i - 1)) { i -= 1 }
  // `<!--`
  guard i - start >= 4, s.character(at: i - 4) == 0x3C, s.character(at: i - 3) == 0x21, s.character(at: i - 2) == 0x2D, s.character(at: i - 1) == 0x2D else { return nil }
  i -= 4
  while i > start && isJSSpace(s.character(at: i - 1)) { i -= 1 }
  return NSRange(location: i - start, length: range.upperBound - i)
}

/// Matches bear.ts `HEADING = /^(#{1,6})([ \t]+)(.*)$/`: the level, and how long `## ` is.
func headingMark(_ s: NSString, in range: NSRange) -> (level: Int, length: Int)? {
  let start = range.location, end = range.upperBound
  var i = start
  while i < end && s.character(at: i) == 0x23 && i - start < 7 { i += 1 }
  let level = i - start
  guard level >= 1, level <= 6 else { return nil }
  while i < end && (s.character(at: i) == 0x20 || s.character(at: i) == 0x09) { i += 1 }
  guard i > start + level, reachesEnd(s, from: i, end) else { return nil }
  return (level, i - start)
}

/// Parse one line's body (bear.ts `lineHtml` order): HEADING, RULE, FOOTDEF, EMBED_ONLY, IMAGE_ONLY, LIST, paragraph.
/// `lineStart` is where the full line begins in `doc`; `contentRange` is inside that line (in `doc` coordinates).
/// Returned ranges are all relative to `lineStart`.
func parseLineBody(_ doc: NSString, lineStart: Int, contentRange: NSRange) -> (kind: Line.Kind, marks: [NSRange], inlines: [Inline]) {
  let start = contentRange.location
  let end = contentRange.upperBound
  let rel = { (loc: Int, len: Int) in NSRange(location: loc - lineStart, length: len) }

  // Helper to run parseInline on a subrange of `doc` and shift results to be relative to `lineStart`.
  func inlineRel(_ sub: NSRange) -> [Inline] {
    guard sub.length > 0, mayHaveInline(doc, in: sub) else { return [] }
    let lineNS = doc.substring(with: NSRange(location: lineStart, length: end - lineStart)) as NSString
    return parseInline(lineNS, in: NSRange(location: sub.location - lineStart, length: sub.length))
  }

  // 1. HEADING
  if let h = headingMark(doc, in: contentRange) {
    return (.heading(level: h.level), [rel(start, h.length)], inlineRel(NSRange(location: start + h.length, length: contentRange.length - h.length)))
  }

  // 2. RULE: /^ {0,3}([-*_])([ \t]*\1){2,}[ \t]*$/
  if isRule(doc, in: contentRange) {
    return (.rule, [rel(start, contentRange.length)], [])
  }

  // 3. FOOTDEF: /^(\[\^[^\]\s]+\]:)([ \t]*)(.*)$/
  if start + 4 <= end && doc.character(at: start) == 0x5B && doc.character(at: start + 1) == 0x5E {
    var i = start + 2
    while i < end {
      let c = doc.character(at: i)
      if c == 0x5D || isJSSpace(c) { break }
      i += 1
    }
    if i > start + 2 && i + 1 < end && doc.character(at: i) == 0x5D && doc.character(at: i + 1) == 0x3A {
      let id = doc.substring(with: NSRange(location: start + 2, length: i - (start + 2)))
      let markEnd = i + 2
      var bodyStart = markEnd
      while bodyStart < end && (doc.character(at: bodyStart) == 0x20 || doc.character(at: bodyStart) == 0x09) { bodyStart += 1 }
      let body = NSRange(location: bodyStart, length: end - bodyStart)
      if reachesEnd(doc, from: bodyStart, end) { return (.footnote(id: id), [rel(start, markEnd - start)], inlineRel(body)) }
    }
  }

  // 4. EMBED_ONLY: /^\s*!\[\[([^\]\n]+)\]\]\s*$/, a note
  if let target = parseEmbedOnly(doc, in: contentRange), linkModule(target) == "念念不忘" {
    return (.embed(target: target), [rel(start, contentRange.length)], [])
  }

  // 5. IMAGE_ONLY: /^\s*!\[([^\]]*)\]\(([^) \t\n]+)(?:\s+"[^"]*")?\)\s*$/
  if let img = parseImageOnly(doc, in: contentRange) {
    return (.image(alt: img.alt, name: img.name), [rel(start, contentRange.length)], [])
  }

  // 6. LIST: /^(\s*)([-*+]|\d{1,9}[.)])([ \t]+)(\[[ xX]\][ \t]+)?(.*)$/
  if let lm = parseListMark(doc, lineStart: lineStart, contentRange: contentRange) {
    let body = NSRange(location: lineStart + lm.body, length: end - (lineStart + lm.body))
    return (.list(lm), [], inlineRel(body))
  }

  // 7. Paragraph
  return (.paragraph, [], inlineRel(contentRange))
}

private func isRule(_ s: NSString, in range: NSRange) -> Bool {
  let end = range.upperBound
  var i = range.location
  var spaces = 0
  while i < end && s.character(at: i) == 0x20 && spaces < 3 { i += 1; spaces += 1 }
  guard i < end else { return false }
  let ch = s.character(at: i)
  guard ch == 0x2D || ch == 0x2A || ch == 0x5F else { return false } // - * _
  var count = 0
  while i < end {
    let c = s.character(at: i)
    if c == ch { count += 1 }
    else if c != 0x20 && c != 0x09 { return false }
    i += 1
  }
  return count >= 3
}

private func parseEmbedOnly(_ s: NSString, in range: NSRange) -> String? {
  let end = range.upperBound
  var i = range.location
  while i < end && isJSSpace(s.character(at: i)) { i += 1 }
  guard i + 5 <= end, s.character(at: i) == 0x21, s.character(at: i + 1) == 0x5B, s.character(at: i + 2) == 0x5B else { return nil }
  let innerStart = i + 3
  i = innerStart
  while i < end {
    let c = s.character(at: i)
    if c == 0x5D || c == 0x0A { break }
    i += 1
  }
  guard i > innerStart, i + 1 < end, s.character(at: i) == 0x5D, s.character(at: i + 1) == 0x5D else { return nil }
  let innerEnd = i
  i += 2
  while i < end {
    if !isJSSpace(s.character(at: i)) { return nil }
    i += 1
  }
  let parts = wikiParts(s, in: NSRange(location: innerStart, length: innerEnd - innerStart))
  return trimJSSpace(parts.target)
}

private func parseImageOnly(_ s: NSString, in range: NSRange) -> (alt: String, name: String)? {
  let end = range.upperBound
  var i = range.location
  while i < end && isJSSpace(s.character(at: i)) { i += 1 }
  guard i + 5 <= end, s.character(at: i) == 0x21, s.character(at: i + 1) == 0x5B else { return nil }
  let altStart = i + 2
  i = altStart
  while i < end && s.character(at: i) != 0x5D { i += 1 }
  guard i + 1 < end, s.character(at: i) == 0x5D, s.character(at: i + 1) == 0x28 else { return nil }
  let altEnd = i
  let srcStart = i + 2
  i = srcStart
  while i < end {
    let c = s.character(at: i)
    if c == 0x29 || c == 0x20 || c == 0x09 || c == 0x0A { break }
    i += 1
  }
  let srcEnd = i
  guard srcEnd > srcStart, i < end else { return nil }
  // Optional title `(?:\s+"[^"]*")?`
  if isJSSpace(s.character(at: i)) {
    while i < end && isJSSpace(s.character(at: i)) { i += 1 }
    guard i < end && s.character(at: i) == 0x22 else { return nil }
    i += 1
    while i < end && s.character(at: i) != 0x22 { i += 1 }
    guard i < end && s.character(at: i) == 0x22 else { return nil }
    i += 1
  }
  guard i < end && s.character(at: i) == 0x29 else { return nil }
  i += 1
  while i < end {
    if !isJSSpace(s.character(at: i)) { return nil }
    i += 1
  }
  let alt = s.substring(with: NSRange(location: altStart, length: altEnd - altStart))
  let rawName = s.substring(with: NSRange(location: srcStart, length: srcEnd - srcStart))
  return (alt, decodeName(rawName))
}

func parseListMark(_ s: NSString, lineStart: Int, contentRange: NSRange) -> ListMark? {
  let start = contentRange.location
  let end = contentRange.upperBound
  var i = start
  while i < end && isJSSpace(s.character(at: i)) { i += 1 }
  let indent = i - start
  guard i < end else { return nil }

  let markerStart = i
  var number: Int? = nil
  let first = s.character(at: i)
  if first == 0x2D || first == 0x2A || first == 0x2B { // - * +
    i += 1
  } else if first >= 0x30 && first <= 0x39 {
    var val = 0
    var digits = 0
    while i < end && digits < 9 {
      let c = s.character(at: i)
      if c < 0x30 || c > 0x39 { break }
      val = val * 10 + Int(c - 0x30)
      digits += 1
      i += 1
    }
    guard digits >= 1, i < end, (s.character(at: i) == 0x2E || s.character(at: i) == 0x29) else { return nil }
    i += 1
    number = val
  } else {
    return nil
  }
  let markerEnd = i

  // [ \t]+
  guard i < end && (s.character(at: i) == 0x20 || s.character(at: i) == 0x09) else { return nil }
  let spaceStart = i
  while i < end && (s.character(at: i) == 0x20 || s.character(at: i) == 0x09) { i += 1 }
  let spaceEnd = i

  // Optional `(\[[ xX]\][ \t]+)?`
  var task: NSRange? = nil
  var done = false
  if i + 4 <= end && s.character(at: i) == 0x5B && s.character(at: i + 2) == 0x5D {
    let mid = s.character(at: i + 1)
    if (mid == 0x20 || mid == 0x78 || mid == 0x58) && (s.character(at: i + 3) == 0x20 || s.character(at: i + 3) == 0x09) {
      let taskStart = i
      i += 3
      while i < end && (s.character(at: i) == 0x20 || s.character(at: i) == 0x09) { i += 1 }
      task = NSRange(location: taskStart - lineStart, length: i - taskStart)
      done = (mid == 0x78 || mid == 0x58)
    }
  }

  guard reachesEnd(s, from: i, end) else { return nil }
  let level = indentOf(s, in: contentRange) / 2
  return ListMark(
    indent: indent,
    level: level,
    marker: NSRange(location: markerStart - lineStart, length: markerEnd - markerStart),
    number: number,
    space: NSRange(location: spaceStart - lineStart, length: spaceEnd - spaceStart),
    task: task,
    done: done,
    body: i - lineStart
  )
}

// ---------- tables ----------

/// The matching run of backticks, if there is one on this line.
func codeEnd(_ line: NSString, at start: Int, escaped: Bool = true) -> Int? {
  var i = start
  while i < line.length && line.character(at: i) == 0x60 { i += 1 }
  let count = i - start, content = i
  while i < line.length {
    let c = line.character(at: i)
    if c == 10 || c == 13 { return nil }
    if escaped && c == 0x5C { i += 2; continue }
    if c != 0x60 { i += 1; continue }
    let from = i
    while i < line.length && line.character(at: i) == 0x60 { i += 1 }
    if from > content && i - from == count { return i }
  }
  return nil
}

/// A table row's cells as UTF-16 ranges between pipes. A separator can omit its first pipe.
func cells(_ line: NSString, rule: Bool = false) -> [NSRange] {
  let len = line.length
  var start = 0
  while start < len && isJSSpace(line.character(at: start)) { start += 1 }
  if start < len && line.character(at: start) == 0x7C { start += 1 }
  else if !rule { return [] }
  var out: [NSRange] = []
  var i = start
  while i < len {
    let c = line.character(at: i)
    if c == 0x5C { i += 2; continue }
    if c == 0x60 {
      if let end = codeEnd(line, at: i) { i = end; continue }
      while i < len && line.character(at: i) == 0x60 { i += 1 }
      continue
    }
    if c == 0x7C {
      out.append(NSRange(location: start, length: i - start))
      start = i + 1
    }
    i += 1
  }
  if start < len && !isAllJSSpace(line, in: NSRange(location: start, length: len - start)) {
    out.append(NSRange(location: start, length: len - start))
  }
  return out
}

/// A table row's cells: between pipes (`outer`) and trimmed words (`words`; spaces-only keeps `outer`). bear.ts `cellSpans`.
func cellSpans(_ line: NSString, rule: Bool = false) -> [CellSpan] {
  cells(line, rule: rule).map { outer in
    let tr = trimmedRange(line, in: outer)
    return CellSpan(outer: outer, words: tr.length == 0 ? outer : tr)
  }
}

/// The columns a table's rule line writes. bear.ts `tableCols`.
func tableColumns(_ rule: NSString) -> [TableColumn] {
  cells(rule, rule: true).map { r in
    let tr = trimmedRange(rule, in: r)
    var dashes = 0
    var i = tr.location
    let end = tr.upperBound
    while i < end {
      if rule.character(at: i) == 0x2D { dashes += 1 }
      i += 1
    }
    let l = tr.length > 0 && rule.character(at: tr.location) == 0x3A
    let ri = tr.length > 1 && rule.character(at: tr.upperBound - 1) == 0x3A
    let align: TableColumn.Align? = (l && ri) ? .center : ri ? .right : l ? .left : nil
    let width: Double? = dashes > 3 ? Double(dashes) / 2.0 : nil
    return TableColumn(align: align, width: width)
  }
}

/// A rule line for these columns (leading JS whitespace kept from `old`). bear.ts `tableRule`.
func tableRule(_ old: NSString, _ columns: [TableColumn]) -> String {
  var i = 0
  while i < old.length && isJSSpace(old.character(at: i)) { i += 1 }
  let indent = i > 0 ? old.substring(with: NSRange(location: 0, length: i)) : ""
  let parts = columns.map { c -> String in
    let count = c.width.map { max(5, Int(floor($0 * 2.0 + 0.5))) } ?? 3
    let d = String(repeating: "-", count: count)
    switch c.align {
    case .center: return ":\(d):"
    case .right: return "\(d):"
    case .left: return ":\(d)"
    case nil: return d
    }
  }
  return "\(indent)| \(parts.joined(separator: " | ")) |"
}

/// The rule line with these widths (nil: auto; columns past its end added). bear.ts `withTableWidths`.
func withTableWidths(_ old: NSString, _ widths: [Double?]) -> String {
  var cols = tableColumns(old)
  if widths.count > cols.count {
    cols.append(contentsOf: repeatElement(TableColumn(align: nil, width: nil), count: widths.count - cols.count))
  }
  for (idx, w) in widths.enumerated() {
    cols[idx] = TableColumn(align: cols[idx].align, width: w)
  }
  return tableRule(old, cols)
}
