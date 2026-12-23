// What a line's inline constructs (Scan.swift) are to the editor: ranges, marks, targets. As src/modules/articles/bear.ts
// `inline` (and wikiParts, decodeName, indentOf) draws them. All ranges are UTF-16.
// JS \s differs from Swift's white space (U+FEFF is one, U+0085 isn't), so it is written out.
import Foundation

/// ECMAScript WhiteSpace | LineTerminator (exact match for JS \s and String.prototype.trim).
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
      guard i + 2 < utf8.count, let hi = hexVal(utf8[i + 1]), let lo = hexVal(utf8[i + 2]) else { return String(decoding: utf8, as: UTF8.self) }
      bytes.append((hi << 4) | lo)
      i += 3
    } else {
      bytes.append(utf8[i])
      i += 1
    }
  }
  return String(bytes: bytes, encoding: .utf8) ?? String(decoding: utf8, as: UTF8.self)
}
/// An address (a name) in a cell without the cell's own backslashes: of those before a pipe or a backtick two are one, an
/// odd one makes it plain (CellText). scan.ts `cellRead`.
private func cellRead(_ raw: String) -> String {
  guard raw.utf8.contains(0x5C) else { return raw }
  var out: [unichar] = [], n = 0
  for c in raw.utf16 {
    if c == 0x5C { n += 1; continue }
    out += [unichar](repeating: 0x5C, count: c == 0x7C || c == 0x60 ? n / 2 : n) + [c]
    n = 0
  }
  return String(decoding: out + [unichar](repeating: 0x5C, count: n), as: UTF16.self)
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
/// Follows bear.ts `wikiParts`: the first `|` that is not escaped. `cell`: a `\` before a `<br>` is only itself.
func wikiParts(_ s: NSString, in range: NSRange, cell: Bool = false) -> (target: String, alias: String?, pipeOffset: Int?) {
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
    if c == 0x5C && j + 1 < rawEnd && isASCIIPunct(s.character(at: j + 1)) && !(cell && isBreak(j + 1) { $0 < end ? s.character(at: $0) : 0 }) {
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

/// The backslashes in `r` that only escape what follows them, offsets in `s`: a `[[name]]`'s, a file's label's. `cell`: one
/// before a `<br>` is only itself.
func escapes(_ s: NSString, in r: NSRange, cell: Bool = false) -> [NSRange] {
  var out: [NSRange] = [], i = r.location
  while i + 1 < NSMaxRange(r) {
    if s.character(at: i) == 0x5C, isASCIIPunct(s.character(at: i + 1)), !(cell && isBreak(i + 1) { $0 < NSMaxRange(r) ? s.character(at: $0) : 0 }) { out.append(NSRange(location: i, length: 1)); i += 1 }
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
func parseInline(_ line: NSString, in range: NSRange, cell: Int? = nil) -> [Inline] {
  guard range.length > 0, mayHaveInline(line, in: range) else { return [] }
  let end = cell ?? NSMaxRange(range)
  return withUnsafeTemporaryAllocation(of: unichar.self, capacity: end - range.location) { buffer in
    line.getCharacters(buffer.baseAddress!, range: NSRange(location: range.location, length: end - range.location))
    return inlines(UnsafeBufferPointer(buffer), 0, range.length, base: range.location, link: false, cell: cell != nil)
  }
}

/// `t`: from the first of these words to the end of their cell (or theirs), `base` in the line; these are [lo, hi) of it.
private func inlines(_ t: UnsafeBufferPointer<unichar>, _ lo: Int, _ hi: Int, base: Int, link: Bool, cell: Bool) -> [Inline] {
  var scan = Scan(t, lo, hi, cell: cell)
  let found = scan.all()
  if found.isEmpty { return [] }
  func r(_ a: Int, _ b: Int) -> NSRange { NSRange(location: a + base, length: b - a) }
  func text(_ a: Int, _ b: Int) -> String { String(decoding: t[a..<b], as: UTF16.self) }
  func address(_ f: Found) -> String { cell ? cellRead(text(f.e + 2, f.to)) : text(f.e + 2, f.to) }
  var out: [Inline] = []
  out.reserveCapacity(found.count)
  var slashes = 0 // where the backslashes an escape is among end

  for f in found {
    let all = r(f.a, f.b), words = r(f.s, f.e), marks = [r(f.a, f.s), r(f.e, f.b)]
    func add(_ kind: Inline.Kind, content: NSRange? = nil, marks m: [NSRange]? = nil, atoms: [NSRange] = [], children: [Inline] = [], escapes: [NSRange] = []) {
      out.append(Inline(kind: kind, range: all, content: content ?? words, marks: m ?? marks, atoms: atoms, children: children, escapes: escapes))
    }
    func inside(link l: Bool = link) -> [Inline] { inlines(t, f.s, f.e, base: base, link: l, cell: cell) }
    switch f.kind {
    case .escape:
      if cell {
        if slashes <= f.a { slashes = f.a; while slashes < t.count, t[slashes] == 0x5C { slashes += 1 } }
        if slashes < t.count, t[slashes] == 0x7C || t[slashes] == 0x60 { continue }
      }
      out.append(.escape(all.location))
    case .code: add(.code)
    case .math: add(.math, marks: [all])
    case .image: add(.image(name: decodeName(address(f))), marks: [all])
    case .wiki:
      // [[target]] or [[target|alias]]
      let inner = text(f.s, f.e) as NSString
      let parts = wikiParts(inner, in: NSRange(location: 0, length: inner.length), cell: cell)
      let target = trimJSSpace(parts.target)
      if let pipe = parts.pipeOffset {
        add(.wiki(target: target, alias: parts.alias), content: r(f.s + pipe + 1, f.e), marks: [r(f.a, f.s + pipe + 1), marks[1]])
      } else {
        // the module's name goes with the marks; a pair of backslashes is one that reads
        let head = linkModule(target).map { startsWith(inner, NSRange(location: 0, length: inner.length), "\($0)/") ? $0.utf16.count + 1 : 0 } ?? 0
        let own = escapes(inner, in: NSRange(location: head, length: inner.length - head), cell: cell).map { NSRange(location: $0.location + words.location, length: 1) }
        add(.wiki(target: target, alias: nil), content: r(f.s + head, f.e), marks: [r(f.a, f.s + head), marks[1]], escapes: own)
      }
    case .footnote: add(.footnote(id: text(f.s, f.e)))
    case .link:
      // [text](href "title")
      add(.link(href: address(f)), atoms: f.b - 1 > f.e + 2 ? [r(f.e + 2, f.b - 1)] : [], children: inside(link: true))
    case .bold: add(.bold, children: inside())
    case .strike: add(.strike, children: inside())
    case .highlight: add(.highlight(tint: f.s > f.a + 2 ? highlightTints[text(f.a + 2, f.s)] : nil), children: inside())
    case .italic: add(.italic, children: inside())
    case .underline: add(.underline, children: inside())
    case .autolink: add(.autolink(href: text(f.s, f.e)))
    case .icon: add(.icon(name: text(f.s, f.e)), content: all, marks: [])
    case .tag:
      // #tag (not inside a link's label)
      var e = f.e
      while e > f.s, t[e - 1] == 0x2F { e -= 1 }
      guard !link, e > f.s, t[f.s] != 0x2F, !(f.s..<e - 1).contains(where: { t[$0] == 0x2F && t[$0 + 1] == 0x2F }) else { continue }
      let name = text(f.s, e)
      if name.unicodeScalars.count <= 50 { add(.tag(name: name), content: all, marks: []) }
    case .url:
      // bare URL, trailing punctuation stripped
      var e = f.b
      while e > f.a, isTrailingURLPunct(t[e - 1]) { e -= 1 }
      out.append(Inline(kind: .url(href: text(f.a, e)), range: r(f.a, e), content: r(f.a, e), marks: [], atoms: [], children: []))
    }
  }
  return out
}
