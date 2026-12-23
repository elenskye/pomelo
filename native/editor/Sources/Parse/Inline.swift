// Inline Markdown parsing matching src/modules/articles/bear.ts (INLINE, URL_RE, wikiParts, decodeName, indentOf).
// JS \s differs from ICU \s (\u00A0, \uFEFF, \u2000-\u200A, \u2028, \u2029, \u202F, \u205F, \u3000; not U+0085),
// and JS \w / \d are ASCII while ICU's are Unicode, so every class is written explicitly. All ranges are UTF-16.
import Foundation

// ECMAScript WhiteSpace | LineTerminator (exact match for JS \s and String.prototype.trim).
let jsSpaceChars = "\\t\\n\\x0B\\f\\r \\u00A0\\u1680\\u2000-\\u200A\\u2028\\u2029\\u202F\\u205F\\u3000\\uFEFF"

@inline(__always)
func isJSSpace(_ c: unichar) -> Bool {
  switch c {
  case 0x0009...0x000D, 0x0020, 0x00A0, 0x1680, 0x2000...0x200A, 0x2028, 0x2029, 0x202F, 0x205F, 0x3000, 0xFEFF:
    return true
  default:
    return false
  }
}

@inline(__always)
func isJSLineTerminator(_ c: unichar) -> Bool {
  c == 0x000A || c == 0x000D || c == 0x2028 || c == 0x2029
}

@inline(__always)
func isASCIIPunct(_ c: unichar) -> Bool {
  (c >= 0x21 && c <= 0x2F) || (c >= 0x3A && c <= 0x40) || (c >= 0x5B && c <= 0x60) || (c >= 0x7B && c <= 0x7E)
}

func isAllJSSpace(_ s: NSString, in range: NSRange) -> Bool {
  let end = range.upperBound
  var i = range.location
  while i < end {
    if !isJSSpace(s.character(at: i)) { return false }
    i += 1
  }
  return true
}

func trimmedRange(_ s: NSString, in range: NSRange) -> NSRange {
  var a = range.location
  var b = range.upperBound
  while a < b && isJSSpace(s.character(at: a)) { a += 1 }
  while b > a && isJSSpace(s.character(at: b - 1)) { b -= 1 }
  return NSRange(location: a, length: b - a)
}

func trimJSSpace(_ str: String) -> String {
  let ns = str as NSString
  let r = trimmedRange(ns, in: NSRange(location: 0, length: ns.length))
  return r.length == ns.length ? str : ns.substring(with: r)
}

/// Column width of leading spaces/tabs (tab = 4 columns). bear.ts `indentOf`.
func indentOf(_ s: NSString, in range: NSRange) -> Int {
  var col = 0
  var i = range.location
  let end = range.upperBound
  while i < end {
    let c = s.character(at: i)
    if c == 0x20 { col += 1 }
    else if c == 0x09 { col += 4 }
    else { break }
    i += 1
  }
  return col
}

/// Percent-decode a link or image target after stripping a single leading `<` and/or trailing `>`. bear.ts `decodeName`.
func decodeName(_ raw: String) -> String {
  // (by code unit: Swift's characters take in an accent or a variation selector after a `<`, `%` or `/`)
  var utf8 = Array(raw.utf8)
  if utf8.first == 0x3C { utf8.removeFirst() }
  if utf8.last == 0x3E { utf8.removeLast() }
  if !utf8.contains(0x25) { return String(decoding: utf8, as: UTF8.self) }
  var bytes: [UInt8] = []
  bytes.reserveCapacity(utf8.count)
  var i = 0
  while i < utf8.count {
    if utf8[i] == 0x25 {
      guard i + 2 < utf8.count, let hi = hexVal(utf8[i + 1]), let lo = hexVal(utf8[i + 2]) else { return raw }
      bytes.append((hi << 4) | lo)
      i += 3
    } else {
      bytes.append(utf8[i])
      i += 1
    }
  }
  return String(bytes: bytes, encoding: .utf8) ?? raw
}

@inline(__always)
private func hexVal(_ b: UInt8) -> UInt8? {
  switch b {
  case 0x30...0x39: return b - 0x30
  case 0x41...0x46: return b - 0x41 + 10
  case 0x61...0x66: return b - 0x61 + 10
  default: return nil
  }
}

/// Inside of `[[…]]`: (target with \x escapes undone, alias if an unescaped `|` was present, UTF-16 pipe offset or nil).
/// Follows bear.ts `wikiParts`: the first `|` that is not escaped.
func wikiParts(_ s: NSString, in range: NSRange) -> (target: String, alias: String?, pipeOffset: Int?) {
  let start = range.location
  let end = range.upperBound
  var pipe: Int? = nil
  var i = start
  while i < end {
    if s.character(at: i) == 0x5C, i + 1 < end, isASCIIPunct(s.character(at: i + 1)) { i += 2; continue }
    if s.character(at: i) == 0x7C { pipe = i - start; break }
    i += 1
  }
  let rawEnd = pipe.map { start + $0 } ?? end
  // Unescape \x where x is ASCII punctuation ([!-/:-@[-`{-~]).
  var out: [unichar] = []
  out.reserveCapacity(rawEnd - start)
  var j = start
  while j < rawEnd {
    let c = s.character(at: j)
    if c == 0x5C && j + 1 < rawEnd && isASCIIPunct(s.character(at: j + 1)) {
      out.append(s.character(at: j + 1))
      j += 2
    } else {
      out.append(c)
      j += 1
    }
  }
  let target = String(utf16CodeUnits: out, count: out.count)
  let alias: String? = pipe.map { s.substring(with: NSRange(location: start + $0 + 1, length: end - (start + $0 + 1))) }
  return (target, alias, pipe)
}

/// The backslashes in `r` that only escape what follows them, offsets in `s`: a `[[name]]`'s, a file's label's.
func escapes(_ s: NSString, in r: NSRange) -> [NSRange] {
  var out: [NSRange] = [], i = r.location
  while i + 1 < NSMaxRange(r) {
    if s.character(at: i) == 0x5C, isASCIIPunct(s.character(at: i + 1)) { out.append(NSRange(location: i, length: 1)); i += 1 }
    i += 1
  }
  return out
}

/// The modules a link's target can name, 见字如面 (a bare title) left out. shared/links/links.ts `KINDS`.
private let linkModules = ["念念不忘", "摸鱼读读", "好奇看看", "玩物有志"]

private func startsWith(_ s: NSString, _ r: NSRange, _ head: String) -> Bool {
  let n = head.utf16.count
  return r.length >= n && s.compare(head, options: .literal, range: NSRange(location: r.location, length: n)) == .orderedSame
}

/// The module a target names (nil: an article). shared/links/links.ts `targetOf`.
func linkModule(_ target: String) -> String? {
  let s = target as NSString
  let t = trimmedRange(s, in: NSRange(location: 0, length: s.length))
  return linkModules.first { startsWith(s, t, "\($0)/") && !isAllJSSpace(s, in: NSRange(location: t.location + $0.utf16.count + 1, length: t.length - $0.utf16.count - 1)) }
}

// Highlight colour patches after `==`. bear.ts `HIGHLIGHTS`.
private let highlightTints: [String: String] = [
  "🟢": "mint",
  "🔴": "pink",
  "🔵": "sky",
  "🟡": "yuzu",
  "🟣": "grape",
]

// What the expressions are made of (bear.ts, the same names).
private let punct = "[!-/:-@\\[-`\\{-~]"
private let breakTag = "<[bB][rR] ?/?>"
/// One step through words: an escape, or any one character but `not` and a line's end.
private func step(_ not: String = "", _ punct: String = punct, end: String = "\\n\\r\\u2028\\u2029") -> String { "(?:\\\\\(punct)|[^\\\\\(end)\(not)]|\\\\(?!\(punct)))" }
private let label = "\(step("\\]", end: ""))*"
private let linkAddress = "(?:\\([^() \\t\\n]*\\)|[^) \\t\\n])"
private let title = "(?:[\(jsSpaceChars)]+\"[^\"]*\")?"

/// bear.ts IMAGE_ONLY: 1 the words, 2 the address.
let imageOnlyRegex = try! NSRegularExpression(pattern: "^[\(jsSpaceChars)]*!\\[(\(label))\\]\\((\(linkAddress)+)\(title)\\)[\(jsSpaceChars)]*\\z")

// bear.ts `constructs`: the same order and capture groups (1..21; an escape has none).
private let inlineRegex = constructs(cell: false), cellRegex = constructs(cell: true)
private func constructs(cell: Bool) -> NSRegularExpression {
  let s = jsSpaceChars
  let ns = "[^\(s)]"
  let punct = cell ? "(?!\(breakTag))\(punct)" : punct
  let any = step("", punct), last = step(s, punct)
  let opens = "(?<!(?<!\\\\)(?:\\\\\\\\){0,9}`)(`+)(?!`)"
  // 1,2: code  3: math  4,5: image  6: wiki  7: footnote  8,9: link  10,11: bold  12: strike
  // 13,14: highlight  15: italic(*)  16: italic(_)  17: underline(~)  18: autolink  19: icon  20: tag  21: url
  let parts = [
    "\\\\\(punct)",
    cell ? "\(opens)((?:\\\\.|[^\\\\`\\n\\r\\u2028\\u2029]|(?!\\1(?!`))`+(?!`))+?)\\1(?!`)" : "\(opens)([^\\n\\r\\u2028\\u2029]+?)(?<!`)\\1(?!`)",
    "\\$(?=\(ns))(\(step("$", punct, end: "\\n"))*?\(step("$\(s)", punct, end: "")))\\$(?![0-9])",
    "!\\[(\(label))\\]\\((\(linkAddress)*)\(title)\\)",
    "\\[\\[([^\\]\\n]+)\\]\\]",
    "\\[\\^([^\\]\(s)]+)\\]",
    "\\[(\(label))\\]\\((\(linkAddress)*)\(title)\\)",
    "(\\*\\*|__)(?=\(ns))(\(any)*?\(last))\\10",
    "~~(?=\(ns))(\(any)*?\(last))~~",
    "==(?=\(ns))(🟢|🔴|🔵|🟡|🟣)?(\(any)*?\(last))==",
    "\\*(?=[^\(s)\\*])(\(any)*?\(step("\(s)*", punct)))\\*(?!\\*)",
    "(?<![\\p{L}\\p{N}_])_(?=\(ns))(\(any)*?\(last))_(?![\\p{L}\\p{N}_])",
    "(?<!~)~(?=[^\(s)~])(\(step("~", punct, end: ""))*?\(step("\(s)~", punct, end: "")))~(?!~)",
    "<(https?://[^>\(s)]+)>",
    ":pm-([a-z0-9-]+):",
    "(?<=^|[\(s)])#(\(cell ? "(?:(?!\(breakTag))[^\(s)#])+" : "[^\(s)#]+"))",
    "(?<![A-Za-z0-9_/])((?:https?://|www\\.)[^\(s)<>\"'，。；！？、）】」』]+)",
  ]
  return try! NSRegularExpression(pattern: parts.joined(separator: "|"), options: [])
}

/// Cheap scan: true only if `range` contains a character that can trigger at least one INLINE alternative.
func mayHaveInline(_ line: NSString, in range: NSRange) -> Bool {
  let end = range.upperBound
  var i = range.location
  while i < end {
    let c = line.character(at: i)
    switch c {
    case 0x60, // `
         0x24, // $
         0x5B, // [  (covers ![img], [[wiki]], [^fn], [link])
         0x2A, // *
         0x5F, // _
         0x7E, // ~
         0x3D, // =
         0x3C, // <
         0x3A, // :  (covers :pm-icon:, http://, https://)
         0x5C, // \
         0x23: // #
      return true
    case 0x77: // 'w' — only trigger for literal "www."
      if i + 3 < end && line.character(at: i + 1) == 0x77 && line.character(at: i + 2) == 0x77 && line.character(at: i + 3) == 0x2E {
        return true
      }
    default:
      break
    }
    i += 1
  }
  return false
}

@inline(__always)
private func isTrailingURLPunct(_ c: unichar) -> Bool {
  switch c {
  case 0x2E, 0x2C, 0x3B, 0x3A, 0x21, 0x3F, 0x29, 0x5D: // . , ; : ! ? ) ]
    return true
  default:
    return false
  }
}

/// Parse inline constructs inside `range` of `line`. Returned ranges are relative to `line` (UTF-16). `cell`: where the
/// words of the table cell they are in end (a `<br>` ends a tag there; the escapes the cell reads as its own, CellText, are none).
func parseInline(_ line: NSString, in range: NSRange, link: Bool = false, cell: Int? = nil) -> [Inline] {
  guard range.length > 0, mayHaveInline(line, in: range) else { return [] }
  // Match on the exact slice so ^/$/lookarounds match JS's `text.slice(...).matchAll(INLINE)` and an NSMutableString
  // backing a large document is never bridged in full.
  let subStr = line.substring(with: range)
  let subNS = subStr as NSString
  let matches = (cell == nil ? inlineRegex : cellRegex).matches(in: subStr, options: [], range: NSRange(location: 0, length: range.length))
  if matches.isEmpty { return [] }
  let base = range.location
  @inline(__always) func shift(_ r: NSRange) -> NSRange { NSRange(location: r.location + base, length: r.length) }
  var out: [Inline] = []
  out.reserveCapacity(matches.count)

  for m in matches {
    let all = shift(m.range(at: 0))
    if line.character(at: all.location) == 0x5C {
      let end = cell ?? line.length
      var next = all.location + 1
      while next < end, line.character(at: next) == 0x5C { next += 1 }
      if cell == nil || next == end || ![0x7C, 0x60].contains(line.character(at: next)) { out.append(.escape(all.location)) }
      continue
    }
    let r1 = m.range(at: 1)
    if r1.location != NSNotFound {
      // `code`
      let sr1 = shift(r1)
      let sr2 = shift(m.range(at: 2))
      let close = NSRange(location: sr2.upperBound, length: sr1.length)
      out.append(Inline(kind: .code, range: all, content: sr2, marks: [sr1, close], atoms: [], children: []))
      continue
    }
    let r3 = m.range(at: 3)
    if r3.location != NSNotFound {
      // $math$
      out.append(Inline(kind: .math, range: all, content: shift(r3), marks: [all], atoms: [], children: []))
      continue
    }
    let r4 = m.range(at: 4)
    if r4.location != NSNotFound {
      // ![alt](name)
      let r5 = m.range(at: 5)
      let name = decodeName(subNS.substring(with: r5))
      out.append(Inline(kind: .image(name: name), range: all, content: shift(r4), marks: [all], atoms: [], children: []))
      continue
    }
    let r6 = m.range(at: 6)
    if r6.location != NSNotFound {
      // [[target]] or [[target|alias]]
      let sr6 = shift(r6)
      let parts = wikiParts(subNS, in: r6)
      let target = trimJSSpace(parts.target)
      let close = NSRange(location: all.upperBound - 2, length: 2)
      if let pipe = parts.pipeOffset {
        let open = NSRange(location: all.location, length: 2 + pipe + 1)
        let content = NSRange(location: open.upperBound, length: sr6.length - pipe - 1)
        out.append(Inline(kind: .wiki(target: target, alias: parts.alias), range: all, content: content, marks: [open, close], atoms: [], children: []))
      } else {
        // the module's name goes with the marks; a pair of backslashes is one that reads
        let head = linkModule(target).map { startsWith(subNS, r6, "\($0)/") ? $0.utf16.count + 1 : 0 } ?? 0
        let open = NSRange(location: all.location, length: 2 + head)
        let words = NSRange(location: open.upperBound, length: sr6.length - head)
        out.append(Inline(kind: .wiki(target: target, alias: nil), range: all, content: words, marks: [open, close], atoms: [], children: [], escapes: escapes(line, in: words)))
      }
      continue
    }
    let r7 = m.range(at: 7)
    if r7.location != NSNotFound {
      // [^fn]
      let open = NSRange(location: all.location, length: 2)
      let close = NSRange(location: all.upperBound - 1, length: 1)
      out.append(Inline(kind: .footnote(id: subNS.substring(with: r7)), range: all, content: shift(r7), marks: [open, close], atoms: [], children: []))
      continue
    }
    let r9 = m.range(at: 9)
    if r9.location != NSNotFound {
      // [text](href "title")
      let sr8 = shift(m.range(at: 8))
      let open = NSRange(location: all.location, length: 1)
      let closeStart = sr8.upperBound
      let close = NSRange(location: closeStart, length: all.upperBound - closeStart)
      let atomStart = closeStart + 2 // right after `](`
      let atomLen = all.upperBound - 1 - atomStart // right before `)`
      let atoms = atomLen > 0 ? [NSRange(location: atomStart, length: atomLen)] : []
      let href = subNS.substring(with: r9)
      let children = parseInline(line, in: sr8, link: true, cell: cell)
      out.append(Inline(kind: .link(href: href), range: all, content: sr8, marks: [open, close], atoms: atoms, children: children))
      continue
    }
    let r10 = m.range(at: 10)
    if r10.location != NSNotFound {
      // **bold** / __bold__
      let sr10 = shift(r10)
      let sr11 = shift(m.range(at: 11))
      let close = NSRange(location: all.upperBound - sr10.length, length: sr10.length)
      let children = parseInline(line, in: sr11, link: link, cell: cell)
      out.append(Inline(kind: .bold, range: all, content: sr11, marks: [sr10, close], atoms: [], children: children))
      continue
    }
    let r12 = m.range(at: 12)
    if r12.location != NSNotFound {
      // ~~strike~~
      let sr12 = shift(r12)
      let open = NSRange(location: all.location, length: 2)
      let close = NSRange(location: all.upperBound - 2, length: 2)
      let children = parseInline(line, in: sr12, link: link, cell: cell)
      out.append(Inline(kind: .strike, range: all, content: sr12, marks: [open, close], atoms: [], children: children))
      continue
    }
    let r14 = m.range(at: 14)
    if r14.location != NSNotFound {
      // ==[patch]highlight==
      let r13 = m.range(at: 13)
      let sr14 = shift(r14)
      let patchLen = r13.location != NSNotFound ? r13.length : 0
      let tint = r13.location != NSNotFound ? highlightTints[subNS.substring(with: r13)] : nil
      let open = NSRange(location: all.location, length: 2 + patchLen)
      let close = NSRange(location: all.upperBound - 2, length: 2)
      let children = parseInline(line, in: sr14, link: link, cell: cell)
      out.append(Inline(kind: .highlight(tint: tint), range: all, content: sr14, marks: [open, close], atoms: [], children: children))
      continue
    }
    let r15 = m.range(at: 15)
    if r15.location != NSNotFound {
      // *italic*
      let sr15 = shift(r15)
      let open = NSRange(location: all.location, length: 1)
      let close = NSRange(location: all.upperBound - 1, length: 1)
      let children = parseInline(line, in: sr15, link: link, cell: cell)
      out.append(Inline(kind: .italic, range: all, content: sr15, marks: [open, close], atoms: [], children: children))
      continue
    }
    let r16 = m.range(at: 16)
    if r16.location != NSNotFound {
      // _italic_
      let sr16 = shift(r16)
      let open = NSRange(location: all.location, length: 1)
      let close = NSRange(location: all.upperBound - 1, length: 1)
      let children = parseInline(line, in: sr16, link: link, cell: cell)
      out.append(Inline(kind: .italic, range: all, content: sr16, marks: [open, close], atoms: [], children: children))
      continue
    }
    let r17 = m.range(at: 17)
    if r17.location != NSNotFound {
      // ~underline~
      let sr17 = shift(r17)
      let open = NSRange(location: all.location, length: 1)
      let close = NSRange(location: all.upperBound - 1, length: 1)
      let children = parseInline(line, in: sr17, link: link, cell: cell)
      out.append(Inline(kind: .underline, range: all, content: sr17, marks: [open, close], atoms: [], children: children))
      continue
    }
    let r18 = m.range(at: 18)
    if r18.location != NSNotFound {
      // <https://…>
      let open = NSRange(location: all.location, length: 1)
      let close = NSRange(location: all.upperBound - 1, length: 1)
      out.append(Inline(kind: .autolink(href: subNS.substring(with: r18)), range: all, content: shift(r18), marks: [open, close], atoms: [], children: []))
      continue
    }
    let r19 = m.range(at: 19)
    if r19.location != NSNotFound {
      // :pm-icon:
      out.append(Inline(kind: .icon(name: subNS.substring(with: r19)), range: all, content: all, marks: [], atoms: [], children: []))
      continue
    }
    let r20 = m.range(at: 20)
    if r20.location != NSNotFound {
      // #tag (not inside a link's label)
      if link { continue }
      var tagEnd = r20.upperBound
      while tagEnd > r20.location && subNS.character(at: tagEnd - 1) == 0x2F { tagEnd -= 1 }
      let tagLen = tagEnd - r20.location
      if tagLen == 0 { continue }
      let tagRange = NSRange(location: r20.location, length: tagLen)
      let tag = subNS.substring(with: tagRange)
      if subNS.character(at: r20.location) != 0x2F, subNS.range(of: "//", options: .literal, range: tagRange).location == NSNotFound, tag.unicodeScalars.count <= 50 {
        out.append(Inline(kind: .tag(name: tag), range: all, content: all, marks: [], atoms: [], children: []))
      }
      continue
    }
    let r21 = m.range(at: 21)
    if r21.location != NSNotFound {
      // bare URL, trailing punctuation stripped
      var urlEnd = r21.upperBound
      while urlEnd > r21.location && isTrailingURLPunct(subNS.character(at: urlEnd - 1)) { urlEnd -= 1 }
      let subUrlRange = NSRange(location: r21.location, length: urlEnd - r21.location)
      let urlRange = shift(subUrlRange)
      let href = subNS.substring(with: subUrlRange)
      out.append(Inline(kind: .url(href: href), range: urlRange, content: urlRange, marks: [], atoms: [], children: []))
      continue
    }
  }
  return out
}
