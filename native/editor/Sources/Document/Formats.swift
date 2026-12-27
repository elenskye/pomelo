// What a `Format` writes (pure: a parsed text, where the caret or the selection is → the change and the place after it).
// Rules (LiveText.tsx `format` has the simpler ones of the web's boxes):
// - Marks go round the words of each line by itself, never its `- `, `# ` or `> `, never the spaces at the ends, and never half
//   of something that has marks of its own (`**a [b** c]` is two stretches). Once all the words are so, it is taken off them;
//   what else had those marks keeps them. Told by what the parser found, not by the letters: `*` isn't half of a `**`.
// - Nothing selected: the caret between a pair of marks; between an empty pair they go. In words that are so already: at their
//   end (start) the caret steps out, in the middle they are two, what is typed between isn't so.
// - An empty pair never makes another line of its line (`****` is a rule, `~~~~` a fence with all under it code, `* **` a rule
//   too): then the other letter, else a no-break space stands between them, selected (`filler`). What is typed takes its place,
//   ⌫ takes the marks with it, to the formats it is the caret between an empty pair.
// - A `[[…]]` names just the words that were selected (`|` and brackets get their \), or it isn't made.
// - Lines: all of them or, when each is so already, none; a heading's, an item's, a quote's marks take each other's place.
//   In a quote, an item or a heading is changed where it is. Not touched: code, formulas, tables, rules, footnotes.
// - In a callout another kind takes the place of its own; that is all that is written.
// - A line with new marks is parsed again and compared with what it should read, letter by letter; one that can't be
//   made so stays as it was. Blocks get the blank lines they need to be what they are.
import Foundation

/// `lang`: what a new block of code is in.
func formatting(_ p: ParsedText, _ at: Place, _ f: Format, lang: String = "") -> TableChange? {
  switch f {
  case .bold, .italic, .underline, .strike, .code, .highlight, .link, .wiki: return at.cell == nil ? marking(p, at.selection, f) : markingCell(p, at, f)
  case .heading, .list, .ordered, .task, .quote: return at.cell == nil ? lining(p, at.selection, f) : nil
  case .codeBlock: return coding(p, at, lang)
  case .table, .rule, .math, .diagram, .callout: return block(p, at, f)
  case .footnote: return noting(p, at)
  case .insert(let words): return inserting(p, at, words)
  }
}

/// Whether that is what the caret, or all that is selected, is in already. Asked at every move of the caret: it only looks at
/// the lines there, and stops at the first that isn't.
func formatted(_ p: ParsedText, _ at: Place, _ f: Format) -> Bool {
  switch f {
  case .bold, .italic, .underline, .strike, .code, .highlight, .link, .wiki:
    let r = at.selection
    if let c = at.cell {
      guard let w = CellLine(p, r, c.column) else { return false }
      return r.length == 0 ? inside(w.line, w.inlines, w.at, f) : allMarked(w.parts.map { (w.line, w.inlines, $0) }, f)
    }
    if r.length == 0 {
      let i = p.lineIndex(at: r.location), s = p.string.substring(with: p.lineRange(i)) as NSString
      return (p.lines[i].block.map { if case .quote = p.blocks[$0].kind { return true }; return false } != false || p.opened(i, r)) && inside(s, p.lines[i].inlines, NSRange(location: r.location - p.starts[i], length: 0), f)
    }
    if hollow(p, r) { let i = p.lineIndex(at: r.location); return pairs(p.string.substring(with: p.lineRange(i)) as NSString, NSRange(location: r.location - p.starts[i], length: 1)).contains { $0.f == f } }
    var some = false
    for i in picked(p, r) {
      guard let q = p.words(i, r) else { continue }
      if !covered(p.string.substring(with: p.lineRange(i)) as NSString, p.lines[i].inlines, q, f) { return false }
      some = true
    }
    return some
  case .heading, .list, .ordered, .task, .quote:
    guard at.cell == nil else { return false }
    let lines = picked(p, at.selection), several = lines.count > 1
    var some = false
    for i in lines where takes(p, i) && !(several && p.lines[i].kind == .blank) {
      if !has(p.lines[i], f) { return false }
      some = true
    }
    return some
  case .codeBlock: return at.cell == nil && p.lines[p.lineIndex(at: at.selection.location)].block.map { if case .fence = p.blocks[$0].kind { return true }; return false } == true
  case .callout(let k): return calloutAt(p, at)?.kind == k
  default: return false
  }
}

/// Whether there is something there it could be done to (it may still turn out that it can't be written).
func formattable(_ p: ParsedText, _ at: Place, _ f: Format) -> Bool {
  switch f {
  case .bold, .italic, .underline, .strike, .code, .highlight, .link, .wiki, .footnote:
    let r = at.selection
    // (words a link can't have for its name)
    if f == .wiki, r.length > 0, !hollow(p, r) {
      // (asked at each move of the caret: of many lines one will do, a cell's each looked at alone; the rest is tried when it is pressed)
      if let c = at.cell {
        guard let w = CellLine(p, r, c.column) else { return false }
        let parts = w.stretches
        return parts.count > 40 || parts.contains { part, whole in
          let s = "| \(w.line.substring(with: whole)) |" as NSString, q = NSRange(location: part.location - whole.location + 2, length: part.length)
          return covered(s, parsed(s, row: true).lines[0].inlines, q, f) || made(s, q, row: true, f) != nil
        }
      }
      let lines = picked(p, r)
      return lines.prefix(40).contains { i in p.words(i, r).map { q in
        let s = p.string.substring(with: p.lineRange(i)) as NSString
        return covered(s, p.lines[i].inlines, q, f) || made(s, q, row: false, f) != nil
      } == true } || lines.dropFirst(40).contains { p.words($0, r) != nil }
    }
    if at.cell != nil { return true }
    if r.length == 0 || f == .footnote || hollow(p, r) { return p.bounds(picked(p, r).upperBound - 1, r) != nil }
    return picked(p, r).contains { p.words($0, r) != nil }
  case .heading(0): return at.cell == nil && picked(p, at.selection).contains { if case .heading = p.lines[$0].kind { return true }; return takes(p, $0) && p.lines[$0].quote == nil && has(p.lines[$0], f) }
  case .heading, .list, .ordered, .task, .quote: return at.cell == nil && picked(p, at.selection).contains { takes(p, $0) }
  case .codeBlock: return !formatted(p, at, f)
  case .table, .rule, .math, .diagram, .callout, .insert: return true
  }
}

/// The lines of a selection; one that ends where a line starts has nothing of that line.
private func picked(_ p: ParsedText, _ r: NSRange) -> Range<Int> {
  let a = p.lineIndex(at: r.location), b = p.lineIndex(at: NSMaxRange(r))
  return a..<(b > a && NSMaxRange(r) == p.starts[b] ? b : b + 1)
}

// ---------- marks round words ----------

extension ParsedText {
  /// The caret is between an empty pair that made another line of its line (its words were deleted): `****`, a rule, or
  /// `~~~~`, a fence nothing shuts.
  fileprivate func opened(_ i: Int, _ r: NSRange) -> Bool {
    let l = lines[i]
    guard r.length == 0, r.location >= starts[i], r.location <= starts[i] + l.length else { return false }
    if l.kind == .fence {
      guard let b = l.block.map({ blocks[$0].lines }), b.lowerBound == i, b.count == 1 || lines[b.upperBound - 1].kind != .fence else { return false }
    } else if l.kind != .rule { return false }
    return !pairs(string.substring(with: lineRange(i)) as NSString, NSRange(location: r.location - starts[i], length: 0)).isEmpty
  }
  /// Where marks can be in line `i`; nil: nowhere. (`at`: the caret, which may be in such a pair.)
  fileprivate func bounds(_ i: Int, _ at: NSRange? = nil) -> NSRange? {
    let l = lines[i]
    if let at, opened(i, at) { let from = l.quote.map(NSMaxRange) ?? 0; return NSRange(location: from, length: l.length - from) }
    switch l.kind {
    case .rule, .fence, .code, .math, .image, .embed, .tableRow, .tableRule: return nil
    default: break
    }
    let a = l.kind == .blank ? l.quote.map(NSMaxRange) ?? 0 : head(i), b = max(a, l.fold?.location ?? l.length)
    return NSRange(location: a, length: b - a)
  }
  /// What of line `i`'s words is in `r`, in the line.
  fileprivate func words(_ i: Int, _ r: NSRange) -> NSRange? {
    guard let b = bounds(i) else { return nil }
    let a = max(b.location, r.location - starts[i]), e = min(NSMaxRange(b), NSMaxRange(r) - starts[i])
    guard a < e else { return nil }
    let s = trimmed(string.substring(with: lineRange(i)) as NSString, NSRange(location: a, length: e - a))
    return s.length > 0 ? s : nil
  }
}

private func trimmed(_ s: NSString, _ r: NSRange) -> NSRange {
  var a = r.location, b = NSMaxRange(r)
  while a < b, isJSSpace(s.character(at: a)) { a += 1 }
  while b > a, isJSSpace(s.character(at: b - 1)) { b -= 1 }
  return NSRange(location: a, length: b - a)
}
/// Stands between an empty pair of marks that couldn't be written without it, selected.
private let filler = "\u{A0}"
/// `r` is that (in a code, where marks are letters, it is one of them).
func hollow(_ p: ParsedText, _ r: NSRange) -> Bool {
  guard r.length == 1, p.string.character(at: r.location) == 0xA0 else { return false }
  let i = p.lineIndex(at: r.location), at = r.location - p.starts[i]
  guard p.bounds(i) != nil, !all(p.lines[i].inlines).contains(where: { [.code, .math].contains($0.look) && inRange(at, $0.range) }) else { return false }
  return !pairs(p.string.substring(with: p.lineRange(i)) as NSString, NSRange(location: r.location - p.starts[i], length: 1)).isEmpty
}
/// It and the marks round it, which go with it: without it they would be what it kept them from being.
func hollowed(_ p: ParsedText, _ r: NSRange) -> NSRange? {
  guard hollow(p, r) else { return nil }
  let i = p.lineIndex(at: r.location), all = pairs(p.string.substring(with: p.lineRange(i)) as NSString, NSRange(location: r.location - p.starts[i], length: 1)).last!, from = p.starts[i] + all.open.location
  return NSRange(location: from, length: p.starts[i] + NSMaxRange(all.close) - from)
}
/// The empty pairs of marks the caret (or the filler) is between, from the inside (`**_¦_**` is two): what they are, and where.
private func pairs(_ s: NSString, _ at: NSRange) -> [(f: Format, open: NSRange, close: NSRange)] {
  var out: [(f: Format, open: NSRange, close: NSRange)] = [], a = at.location, b = NSMaxRange(at)
  /// Exactly these letters: `**` isn't two of `*`.
  func stands(_ open: String, _ close: String) -> Bool {
    let n = open.utf16.count, m = close.utf16.count
    guard a >= n, b + m <= s.length, same(s.substring(with: NSRange(location: a - n, length: n)), open), same(s.substring(with: NSRange(location: b, length: m)), close) else { return false }
    let before = a > n ? s.character(at: a - n - 1) : 0, behind = b + m < s.length ? s.character(at: b + m) : 0
    return before != 0x5C && !(before == open.utf16.first! && behind == close.utf16.first!)
  }
  while let (f, open, close) = Format.paired.lazy.map({ f in f.marks.first { stands($0.0, $0.1) }.map { (f, $0.0.utf16.count, $0.1.utf16.count) } }).first(where: { $0 != nil }) ?? nil {
    out.append((f, NSRange(location: a - open, length: open), NSRange(location: b, length: close)))
    a -= open
    b += close
  }
  return out
}

extension Format {
  fileprivate static let paired: [Format] = [.bold, .italic, .strike, .underline, .code, .link, .wiki] + ["", "🟢", "🔴", "🔵", "🟡", "🟣"].map(Format.highlight)
  /// What it can be written with, the usual one first.
  fileprivate var marks: [(String, String)] {
    switch self {
    // (`***a***`, `**a*b***`: one of the two in the other letter)
    case .bold: return [("**", "**"), ("__", "__")]
    case .italic: return [("*", "*"), ("_", "_")]
    case .underline: return [("~", "~")]
    case .strike: return [("~~", "~~")]
    case .code: return [("`", "`")]
    case .highlight(let t): return [("==" + t, "==")]
    case .link: return [("[", "](https://)")]
    case .wiki: return [("[[", "]]")]
    default: return []
    }
  }
  fileprivate var look: Look {
    switch self {
    case .bold: return .bold
    case .italic: return .italic
    case .underline: return .underline
    case .strike: return .strike
    case .code: return .code
    case .highlight: return .highlight
    case .link: return .link
    case .wiki: return .wiki
    default: return []
    }
  }
  /// `x` of the line `s` is this (a highlight: with this patch).
  fileprivate func made(_ x: Inline, _ s: NSString) -> Bool {
    guard !x.isEscape, x.look == look else { return false }
    if case .highlight(let t) = self { return same(s.substring(with: x.marks[0]), "==" + t) }
    return true
  }
  /// What stands next to more of it is one with that. (A link has its own address.)
  fileprivate var joins: Bool { self != .link && self != .wiki }
  /// The letters in it are read as they are written: they may look otherwise than before.
  fileprivate var literal: Bool { self == .code || self == .wiki }
}

extension Inline {
  /// Marks round words that may have marks too; the others are only whole.
  fileprivate var open: Bool {
    switch kind {
    case .bold, .italic, .strike, .underline, .highlight, .link: return !isEscape
    default: return false
    }
  }
}
private func all(_ xs: [Inline]) -> [Inline] { xs.flatMap { [$0] + all($0.children) } }
private func inRange(_ i: Int, _ r: NSRange) -> Bool { NSLocationInRange(i, r) }
/// A line's (in order, none over another) that have some of `r`.
private func those(_ xs: [Inline], in r: NSRange) -> [Inline] {
  var lo = 0, hi = xs.count
  while lo < hi { let m = (lo + hi) / 2; if NSMaxRange(xs[m].range) <= r.location { lo = m + 1 } else { hi = m } }
  return Array(xs[lo...].prefix { $0.range.location < NSMaxRange(r) })
}

/// Only hidden marks from `a` to `b`.
private func onlyMarks(_ xs: [Inline], _ a: Int, _ b: Int) -> Bool {
  let hidden = all(xs).filter { $0.open }.flatMap(\.marks)
  return (a..<max(a, b)).allSatisfy { i in hidden.contains { inRange(i, $0) } }
}
/// Every letter of `r` is made so.
private func covered(_ s: NSString, _ xs: [Inline], _ r: NSRange, _ f: Format) -> Bool {
  let xs = all(those(xs, in: r)).filter { NSIntersectionRange($0.range, r).length > 0 }, mine = xs.filter { f.made($0, s) }.map(\.content)
  if mine.isEmpty { return false }
  let hidden = xs.filter { switch $0.kind { case .math, .image: return false; default: return true } }.flatMap { $0.marks + $0.escapes }
  var some = false
  for i in r.location..<NSMaxRange(r) where !isJSSpace(s.character(at: i)) && !hidden.contains(where: { inRange(i, $0) }) {
    if !mine.contains(where: { inRange(i, $0) }) { return false }
    some = true
  }
  return some
}
private func allMarked(_ parts: [(NSString, [Inline], NSRange)], _ f: Format) -> Bool { !parts.isEmpty && parts.allSatisfy { covered($0.0, $0.1, $0.2, f) } }

/// The innermost one the caret is in the words of.
private func holder(_ s: NSString, _ xs: [Inline], _ at: Int, _ f: Format) -> Inline? {
  all(xs).last { f.made($0, s) && $0.content.location <= at && at <= NSMaxRange($0.content) }
}
private func inside(_ s: NSString, _ xs: [Inline], _ at: NSRange, _ f: Format) -> Bool { NSMaxRange(at) <= s.length && (holder(s, xs, at.location, f) != nil || pairs(s, at).contains { $0.f == f }) }

/// A line some of which is to be written anew: what is taken out of it and what is put in.
private struct Rewrite {
  let s: NSString
  /// `close`: it ends what is before it (the caret goes behind it).
  /// `its`: it belongs to the letter behind it.
  private var ins: [(at: Int, text: String, close: Bool, its: Bool)] = []
  private var out: [NSRange] = []
  init(_ s: NSString) { self.s = s }
  mutating func put(_ text: String, _ at: Int, close: Bool, its: Bool = false) { ins.append((at, text, close, its)) }
  mutating func cut(_ r: NSRange) { if r.length > 0, !out.contains(r) { out.append(r) } }

  private func at(_ p: Int, _ also: (Bool, Bool) -> Bool) -> Int {
    p - out.reduce(0) { $0 + max(0, min(p, NSMaxRange($1)) - $1.location) } + ins.reduce(0) { $1.at < p || $1.at == p && also($1.close, $1.its) ? $0 + $1.text.utf16.count : $0 }
  }
  /// Where `r` is then, without what is put in at its ends; empty: behind what ends there, before what begins.
  func moved(_ r: NSRange) -> NSRange {
    if r.length == 0 { return NSRange(location: at(r.location) { close, _ in close }, length: 0) }
    let a = at(r.location) { !$1 }
    return NSRange(location: a, length: at(NSMaxRange(r)) { _, _ in false } - a)
  }
  var line: NSString {
    let t = NSMutableString(string: s)
    let edits = ins.enumerated().map { (NSRange(location: $1.at, length: 0), $1.text, $1.close ? 0 : 1, $0) } + out.map { ($0, "", 2, 0) }
    for e in edits.sorted(by: { ($0.0.location, $0.2, $0.3) > ($1.0.location, $1.2, $1.3) }) { t.replaceCharacters(in: e.0, with: e.1) }
    return t
  }
}

private func parsed(_ s: NSString, row: Bool) -> ParsedText { row && rowsRead != nil ? readRow(s).parsed : ParsedText(row ? "\(s)\n| --- |" : s as String) }
/// While a cell is gone through line by line: the last few rows, what was made of one line being what the next is made in.
private var rowsRead: [(line: NSString, parsed: ParsedText, reads: Reads)]?
private func readRow(_ s: NSString) -> (line: NSString, parsed: ParsedText, reads: Reads) {
  if let r = rowsRead!.last(where: { $0.line.isEqual(s) }) { return r }
  let p = ParsedText("\(s)\n| --- |")
  rowsRead = rowsRead!.suffix(2) + [(s, p, Reads(p))]
  return rowsRead!.last!
}

/// What a line reads, without its links' addresses.
private struct Reads {
  var units: [unichar] = [], from: [Int] = [], look: [Look] = []
  init(_ p: ParsedText) {
    let seen = Seen(p, lines: 0..<1)
    for part in seen.parts {
      if case .address = part.site { continue }
      for i in part.units {
        units.append(seen.units[i])
        from.append(seen.from[i])
        // (an address or a tag is one by itself, not by marks)
        look.append(isJSSpace(seen.units[i]) ? [] : seen.look[i].subtracting([.url, .tag]))
      }
    }
  }
}
/// `new` reads as `old` does, but that the letters of `inOld` (they are at `inNew` now) are made so, or not any more.
private func reads(_ old: NSString, _ new: NSString, row: Bool, _ inOld: [NSRange], _ inNew: [NSRange], _ f: Format, on: Bool) -> Bool {
  let p = parsed(old, row: row), q = parsed(new, row: row)
  guard p.lines[0].kind == q.lines[0].kind || p.lines[0].kind == .rule else { return false }
  let a = row && rowsRead != nil ? readRow(old).reads : Reads(p), b = row && rowsRead != nil ? readRow(new).reads : Reads(q)
  func split(_ x: Reads, _ r: [NSRange]) -> (in: [Int], out: [Int]) {
    var i: [Int] = [], o: [Int] = []
    for k in x.units.indices { if r.contains(where: { inRange(x.from[k], $0) }) { i.append(k) } else { o.append(k) } }
    return (i, o)
  }
  let (i, o) = split(a, inOld), (j, u) = split(b, inNew)
  guard o.count == u.count, zip(o, u).allSatisfy({ a.units[$0] == b.units[$1] && a.look[$0] == b.look[$1] }), !j.isEmpty else { return false }
  guard j.allSatisfy({ isJSSpace(b.units[$0]) || b.look[$0].contains(f.look) == on }) else { return false }
  if f.literal { return true }
  return i.count == j.count && zip(i, j).allSatisfy { a.units[$0] == b.units[$1] && (isJSSpace(a.units[$0]) || (on ? a.look[$0].union(f.look) : a.look[$0].subtracting(f.look)) == b.look[$1]) }
}
/// The same for what will be typed where the caret is.
private func types(_ old: NSString, _ new: NSString, _ at: Int, row: Bool, _ f: Format, on: Bool) -> Bool {
  let now = new.replacingCharacters(in: NSRange(location: at, length: 0), with: "x") as NSString
  let p = parsed(old, row: row), q = parsed(now, row: row), a = Reads(p), b = Reads(q)
  guard let k = b.from.firstIndex(of: at), b.units[k] == 0x78, b.look[k].contains(f.look) == on else { return false }
  // (a blank line's spaces read once there is a word)
  if p.lines[0].kind == .blank { return b.units.indices.allSatisfy { $0 == k || isJSSpace(b.units[$0]) } }
  guard a.units.count + 1 == b.units.count else { return false }
  return a.units.indices.allSatisfy { let j = $0 < k ? $0 : $0 + 1; return a.units[$0] == b.units[j] && a.look[$0] == b.look[j] }
}

/// The stretches of `r` that can have marks round them, half of nothing in any. `outer`: words that are all of something's are
/// taken with its marks.
private func stretches(_ s: NSString, _ r: NSRange, _ xs: [Inline], _ f: Format, outer: Bool) -> [NSRange] {
  var out: [NSRange] = [], a = r.location, b = NSMaxRange(r)
  func add(_ from: Int, _ to: Int) {
    guard from < to else { return }
    var q = trimmed(s, NSRange(location: from, length: to - from))
    if q.length == 0 { return }
    if f.joins {
      if let x = xs.first(where: { f.made($0, s) && NSMaxRange($0.range) == q.location }) { q = NSUnionRange(x.range, q) }
      if let x = xs.first(where: { f.made($0, s) && $0.range.location == NSMaxRange(q) }) { q = NSUnionRange(q, x.range) }
    }
    out.append(q)
  }
  for x in xs where NSIntersectionRange(x.range, NSRange(location: a, length: b - a)).length > 0 {
    let c = x.content, whole = a <= c.location && b >= NSMaxRange(c), within = a >= c.location && b <= NSMaxRange(c)
    if x.open, !(f.made(x, s) && f.joins), within, !(whole && outer) { return stretches(s, r, x.children, f, outer: outer) }
    // (part of a code's letters, of an address)
    if !x.open, within, !whole { return [] }
    if whole || !x.open || f.made(x, s) && f.joins {
      a = min(a, x.range.location)
      b = max(b, NSMaxRange(x.range))
    } else {
      add(a, x.range.location)
      let from = max(a, c.location), to = min(b, NSMaxRange(c))
      if from < to { out += stretches(s, NSRange(location: from, length: to - from), x.children, f, outer: outer) }
      a = NSMaxRange(x.range)
    }
  }
  add(a, b)
  return out
}

/// `r` of the line made so.
private func made(_ s: NSString, _ r: NSRange, row: Bool, _ f: Format) -> (NSString, NSRange)? {
  let xs = parsed(s, row: row).lines[0].inlines
  // another patch goes first
  if case .highlight = f, let old = all(xs).first(where: { $0.look == .highlight && !f.made($0, s) && NSIntersectionRange($0.content, r).length > 0 }) {
    let was = Format.highlight(String(s.substring(with: old.marks[0]).dropFirst(2)))
    guard let (t, q) = unmade(s, r, row: row, was) else { return nil }
    return made(t, q, row: row, f)
  }
  if !f.joins, all(xs).contains(where: { NSIntersectionRange($0.range, r).length > 0 && [.link, .wiki].contains($0.look) }) { return nil }
  for outer in [false, true] {
    let runs = stretches(s, r, xs, f, outer: outer)
    if runs.isEmpty { continue }
    // (then the other letter only where the usual one would run into another's)
    for way in 0..<(f.marks.count == 2 ? 3 : 1) {
      for escaped in f.joins ? [false] : [false, true] {
        var w = Rewrite(s)
        for q in runs {
          var (open, close) = f.marks[way % 2]
          if way == 2, [q.location - 1, NSMaxRange(q)].contains(where: { $0 >= 0 && $0 < s.length && s.character(at: $0) == 0x2A }) { (open, close) = f.marks[1] }
          if f == .code {
            let n = codeMark(s.substring(with: q).utf16)
            (open, close) = (String(repeating: "`", count: n), String(repeating: "`", count: n))
          }
          w.put(open, q.location, close: false)
          w.put(close, NSMaxRange(q), close: true)
          let within = all(xs).filter { NSIntersectionRange($0.range, q).length > 0 }
          if f.joins { for x in within where f.made(x, s) { x.marks.forEach { w.cut($0) } } }
          if escaped, f == .wiki { for i in q.location..<NSMaxRange(q) where [0x5B, 0x5C, 0x5D, 0x7C].contains(s.character(at: i)) { w.put("\\", i, close: false, its: true) } }
          else if escaped { for i in q.location..<NSMaxRange(q) where [0x5B, 0x5D].contains(s.character(at: i)) && !within.contains(where: { inRange(i, $0.range) }) { w.put("\\", i, close: false, its: true) } }
        }
        let new = w.line, now = runs.map(w.moved)
        guard reads(s, new, row: row, runs, now, f, on: true), f != .wiki || zip(runs, now).allSatisfy({ names(new, $1, row: row, s.substring(with: $0)) }) else { continue }
        let sel = w.moved(NSRange(location: runs[0].location, length: NSMaxRange(runs.last!) - runs[0].location))
        // (what it was one with isn't selected with it)
        return (new, runs.count == 1 && f.joins ? within(w.moved(r), sel) : sel)
      }
    }
  }
  return nil
}
/// The `[[…]]` round `r` names `words`, as they are written or as they read, and shows them.
private func names(_ s: NSString, _ r: NSRange, row: Bool, _ words: String) -> Bool {
  guard let x = all(parsed(s, row: row).lines[0].inlines).first(where: { $0.look == .wiki && NSIntersectionRange($0.range, r).length > 0 }), case .wiki(let target, nil) = x.kind else { return false }
  return same(target, words) || same(target, words.replacingOccurrences(of: #"\\([!-/:-@\[-`{-~])"#, with: "$1", options: .regularExpression))
}
private func within(_ r: NSRange, _ all: NSRange) -> NSRange {
  let q = NSIntersectionRange(r, all)
  return q.length > 0 ? q : all
}

/// `r` of the line not so any more; empty: what is typed there won't be.
private func unmade(_ s: NSString, _ r: NSRange, row: Bool, _ f: Format) -> (NSString, NSRange)? {
  let xs = parsed(s, row: row).lines[0].inlines
  var r = r
  /// Words that are all of something's go with its marks.
  func grow(_ xs: [Inline]) {
    for x in xs {
      grow(x.children)
      if r.length > 0, !f.made(x, s), r.location <= x.content.location, NSMaxRange(r) >= NSMaxRange(x.content) { r = NSUnionRange(r, x.range) }
    }
  }
  let words = r
  grow(xs)
  var w = Rewrite(s), some = false
  for x in all(xs) where f.made(x, s) {
    let c = x.content, a = max(r.location, c.location), b = min(NSMaxRange(r), NSMaxRange(c))
    guard r.length == 0 ? a == b : a < b, let open = x.marks.first, let close = x.marks.last else { continue }
    some = true
    let left = trimmed(s, NSRange(location: c.location, length: a - c.location)), right = trimmed(s, NSRange(location: b, length: NSMaxRange(c) - b))
    if !f.joins { (x.marks + x.escapes).forEach { w.cut($0) }; continue }
    if left.length > 0 { w.put(s.substring(with: close), NSMaxRange(left), close: true) } else { w.cut(open) }
    if right.length > 0 { w.put(s.substring(with: open), right.location, close: false) } else { w.cut(close) }
  }
  guard some else { return nil }
  let new = w.line, now = w.moved(words)
  let good: Bool
  if r.length == 0 { good = types(s, new, now.location, row: row, f, on: false) } else {
    let whole = f.joins ? r : all(xs).filter { f.made($0, s) && NSIntersectionRange($0.content, r).length > 0 }.reduce(r) { NSUnionRange($0, $1.range) }
    good = reads(s, new, row: row, [whole], [w.moved(whole)], f, on: false)
  }
  return good ? (new, now) : nil
}

/// The caret at `at` of the line: what can be written, the best first (nothing says yet what kind of line that is).
private func marked(_ s: NSString, _ at: Int, row: Bool, _ f: Format) -> [(NSString, NSRange)] {
  func caret(_ i: Int) -> NSRange { NSRange(location: i, length: 0) }
  let xs = parsed(s, row: row).lines[0].inlines
  // (among a code's letters they are letters)
  if f != .code, all(xs).contains(where: { [.code, .math].contains($0.look) && $0.content.location <= at && at <= NSMaxRange($0.content) }) { return [] }
  let empty = pairs(s, caret(at))
  if let q = empty.first(where: { $0.f == f }) { return [((s.replacingCharacters(in: q.close, with: "") as NSString).replacingCharacters(in: q.open, with: "") as NSString, caret(at - q.open.length))] }
  if f.joins, let x = holder(s, xs, at, f) {
    if onlyMarks(x.children, at, NSMaxRange(x.content)) { return [(s, caret(NSMaxRange(x.range)))] }
    if onlyMarks(x.children, x.content.location, at) { return [(s, caret(x.range.location))] }
    return [unmade(s, caret(at), row: row, f)].compactMap { $0 }
  }
  return f.marks.compactMap { open, close in
    let new = s.replacingCharacters(in: caret(at), with: open + close) as NSString, to = at + open.utf16.count
    // (the empty pairs round it aren't there once there are words)
    let bare = empty.last.map { s.replacingCharacters(in: NSUnionRange($0.open, $0.close), with: "") as NSString } ?? s
    return types(bare, new, to, row: row, f, on: true) ? (new, caret(to)) : nil
  }
}

/// What of the line that starts at `start` was written anew.
private func piece(_ start: Int, _ old: NSString, _ new: NSString) -> TableChange.Piece? {
  let (a, b) = common(old, new)
  if a + b == old.length, old.length == new.length { return nil }
  return .init(range: NSRange(location: start + a, length: old.length - a - b), text: new.substring(with: NSRange(location: a, length: new.length - a - b)))
}
/// No line but those written (`lines`, now) is another kind than it was: no fence opened, no quote took in what is under it.
private func keeps(_ p: ParsedText, _ q: ParsedText, _ lines: Range<Int>) -> Bool {
  let behind = q.lines.count - lines.upperBound, by = q.lines.count - p.lines.count
  return zip(p.lines[..<lines.lowerBound], q.lines[..<lines.lowerBound]).allSatisfy { $0.kind == $1.kind && ($0.callout == nil) == ($1.callout == nil) }
    && zip(p.lines[(p.lines.count - behind)...], q.lines[(p.lines.count - behind + by)...]).allSatisfy { $0.kind == $1.kind && ($0.callout == nil) == ($1.callout == nil) }
}
private func after(_ p: ParsedText, _ pieces: [TableChange.Piece]) -> ParsedText {
  var q = p
  for x in pieces.reversed() { q.replace(x.range, with: x.text) }
  return q
}

private func marking(_ p: ParsedText, _ r: NSRange, _ f: Format) -> TableChange? {
  func line(_ i: Int) -> NSString { p.string.substring(with: p.lineRange(i)) as NSString }
  let filled = hollow(p, r)
  if r.length == 0 || filled {
    let i = p.lineIndex(at: r.location), s = line(i), x = NSRange(location: r.location - p.starts[i], length: r.length)
    guard let b = p.bounds(i, r) else { return nil }
    let bare = s.replacingCharacters(in: filled ? x : NSRange(), with: "") as NSString, tries = marked(bare, filled ? x.location : max(b.location, min(x.location, NSMaxRange(b))), row: false, f)
    // (a fence took all under it)
    let own = i..<(p.lines[i].kind == .fence ? p.lines.count : i + 1)
    for full in [false, true] {
      for (new, at) in tries {
        let new = full ? new.replacingCharacters(in: at, with: filler) as NSString : new, pieces = [piece(p.starts[i], s, new)].compactMap { $0 }, q = after(p, pieces), empty = pairs(new, NSRange(location: at.location, length: full ? 1 : 0)).isEmpty
        if full && empty { continue }
        // (the line it is with nothing between them is the one it will be)
        let kind = empty ? nil : ParsedText(new.replacingCharacters(in: NSRange(location: at.location, length: full ? 1 : 0), with: "x")).lines[0].kind
        guard kind == nil || kind == q.lines[i].kind, keeps(p, q, own.lowerBound..<min(own.upperBound, q.lines.count)) else { continue }
        return TableChange(pieces: pieces, place: Place(selection: NSRange(location: p.starts[i] + at.location, length: full ? 1 : 0)))
      }
    }
    return nil
  }
  let lines = picked(p, r).compactMap { i in p.words(i, r).map { (i, $0) } }
  let off = allMarked(lines.map { (line($0), p.lines[$0].inlines, $1) }, f)
  var pieces: [TableChange.Piece] = [], from: Int?, to = 0, by = 0
  for (i, q) in lines {
    let s = line(i)
    var sel = q
    // (a line that can't be made so stays as it is)
    if off || !covered(s, p.lines[i].inlines, q, f), let (new, now) = off ? unmade(s, q, row: false, f) : made(s, q, row: false, f), let x = piece(p.starts[i], s, new) {
      sel = now
      pieces.append(x)
      if from == nil { from = p.starts[i] + by + sel.location }
      to = p.starts[i] + by + NSMaxRange(sel)
      by += new.length - s.length
      continue
    }
    if from == nil { from = p.starts[i] + by + sel.location }
    to = p.starts[i] + by + NSMaxRange(sel)
  }
  guard let from, !pieces.isEmpty, lines.count > 0 else { return nil }
  let q = after(p, pieces)
  guard zip(p.lines, q.lines).allSatisfy({ $0.kind == $1.kind }) else { return nil }
  return TableChange(pieces: pieces, place: Place(selection: NSRange(location: from, length: to - from)))
}

/// A row's line and the cell in it that is written in; a cell its row hasn't got yet is there.
private struct CellLine {
  let old: NSString, line: NSString, start: Int, inlines: [Inline]
  /// The selection, and the cell's words with it, in `line`.
  let at: NSRange, words: NSRange
  init?(_ p: ParsedText, _ r: NSRange, _ column: Int) {
    let i = p.lineIndex(at: r.location)
    guard case .tableRow = p.lines[i].kind else { return nil }
    start = p.starts[i]
    old = p.string.substring(with: p.lineRange(i)) as NSString
    let spot = CellSpot(old, column)
    if spot.tail.isEmpty {
      (line, inlines) = (old, p.lines[i].inlines)
      at = NSRange(location: r.location - start, length: r.length)
      guard at.location >= spot.outer.location, NSMaxRange(at) <= NSMaxRange(spot.outer) else { return nil }
      words = NSUnionRange(spot.words, at)
    } else {
      line = (old.substring(to: spot.words.location) + spot.lead + spot.tail) as NSString
      inlines = p.lines[i].inlines
      at = NSRange(location: spot.words.location + spot.lead.utf16.count, length: 0)
      words = at
    }
  }
  /// What is selected, line by line (`<br>`).
  var parts: [NSRange] { stretches.map(\.part) }
  /// And each with the line it is in.
  var stretches: [(part: NSRange, whole: NSRange)] { lines.filter { $0.part.length > 0 } }
  /// All of them, those nothing is selected of too.
  var lines: [(part: NSRange, whole: NSRange)] {
    let t = CellText(line.substring(with: words)), n = t.words as NSString
    var out: [(part: NSRange, whole: NSRange)] = [], a = 0
    for k in 0...n.length where k == n.length || n.character(at: k) == 0x0A {
      let l = NSRange(location: words.location + t.at[a], length: t.at[k] - t.at[a])
      out.append((trimmed(line, NSIntersectionRange(l, at)), l))
      a = min(k + 1, n.length)
    }
    return out
  }
  /// The row as `new`, none of its other cells touched.
  func written(_ new: NSString, _ sel: NSRange, _ c: CellPlace) -> TableChange? {
    let was = cells(line), now = cells(new)
    guard was.count == now.count, zip(was, now).filter({ !same(line.substring(with: $0), new.substring(with: $1)) }).count <= 1 else { return nil }
    return TableChange(pieces: [piece(start, old, new)].compactMap { $0 }, place: Place(selection: NSRange(location: start + sel.location, length: sel.length), cell: c))
  }
}

/// Nothing in these words waits for what may stand behind them: whatever could open something (Scan.swift) does, and shuts there
/// too, or can't whatever comes. `s` goes on behind `r`, with a break or the cell's end.
private func shut(_ s: NSString, _ r: NSRange, _ xs: [Inline]) -> Bool {
  func plain(_ a: Int, _ b: Int) -> Bool {
    var i = a
    while i < b {
      let c = s.character(at: i), next = s.character(at: i + 1), spaced = isJSSpace(next)
      switch c {
      case 0x5C: if isASCIIPunct(next), next != 0x3C { i += 1 } // \
      case 0x60: return false // `
      case 0x24, 0x2A, 0x7E: if !spaced { return false } // $ * ~
      case 0x5F: if !spaced, next == c || i == r.location || !isWord(s.character(at: i - 1)) { return false } // _
      case 0x3D: if next == c { return false } // =
      case 0x5B: // [
        var e = i + 1
        while e < b, s.character(at: e) != 0x5D { e += s.character(at: e) == 0x5C ? 2 : 1 }
        if e >= b || s.character(at: e + 1) == 0x28 || s.character(at: e + 1) == 0x5D { return false }
      default: break
      }
      i += 1
    }
    return true
  }
  var at = r.location
  for x in xs {
    guard plain(at, x.range.location) else { return false }
    at = NSMaxRange(x.range)
    // (an address with a bracket or a title may end further on, a colour with nothing behind it is a word as long as no `==` follows)
    switch x.kind {
    case .link, .image: if (NSMaxRange(x.content) + 2..<at).contains(where: { [0x22, 0x28].contains(s.character(at: $0)) }) { return false }
    case .highlight(nil): if s.character(at: x.content.location) == 0xD83D { return false }
    default: break
    }
    if x.open, !shut(s, x.content, x.children) { return false }
  }
  return plain(at, NSMaxRange(r))
}
/// (Scan.swift `letter`; half of one is none here)
private func isWord(_ c: unichar) -> Bool {
  if c == 0x5F { return true }
  switch UnicodeScalar(c)?.properties.generalCategory {
  case .uppercaseLetter, .lowercaseLetter, .titlecaseLetter, .modifierLetter, .otherLetter, .decimalNumber, .letterNumber, .otherNumber: return true
  default: return false
  }
}
/// All the lines of a cell at once, each made so (`off`: not so any more) in a row of its own: what one after the other in the
/// whole row gives, but for that the row is read again and again, seconds long with some hundred lines. nil: a line may have to
/// do with another (a lone `*`), or together they don't read as each by itself.
private func apart(_ w: CellLine, off: Bool, _ f: Format) -> (NSString, NSRange)? {
  let lines = w.lines, end = NSMaxRange(w.words), new = NSMutableString(string: w.line.substring(to: w.words.location))
  var xs = w.inlines.filter { $0.range.location < w.words.location }, from: Int?, to = 0
  for (k, (part, whole)) in lines.enumerated() {
    // (with the breaks round it: a `#` behind one is no tag; the one before it is written already)
    let a = k > 0 ? NSMaxRange(lines[k - 1].whole) : whole.location, b = k + 1 < lines.count ? lines[k + 1].whole.location : end
    let lead = whole.location - a, tail = b - NSMaxRange(whole), by = new.length - lead - 2
    var s = "| \(w.line.substring(with: NSRange(location: a, length: b - a))) |" as NSString
    func read() -> [Inline]? {
      let l = parsed(s, row: true).lines[0]
      return cells(s).count == 1 && shut(s, NSRange(location: 2 + lead, length: s.length - 4 - lead - tail), l.inlines) ? l.inlines : nil
    }
    guard var mine = read() else { return nil }
    if part.length > 0 {
      var now = NSRange(location: part.location - a + 2, length: part.length)
      if off || !covered(s, mine, now, f), let x = off ? unmade(s, now, row: true, f) : made(s, now, row: true, f) {
        (s, now) = x
        guard let x = read() else { return nil }
        mine = x
      }
      if from == nil { from = now.location + by }
      to = NSMaxRange(now) + by
    }
    new.append(s.substring(with: NSRange(location: 2 + lead, length: s.length - 4 - lead)))
    xs += mine.map { $0.moved(by) }
  }
  let more = new.length - end
  new.append(w.line.substring(from: end))
  xs += w.inlines.filter { $0.range.location >= end }.map { $0.moved(more) }
  let words = NSRange(location: w.words.location, length: end + more - w.words.location)
  guard let from, parsed(new, row: true).lines[0].inlines == xs, CellText(new.substring(with: words)).words.utf16.filter({ $0 == 0x0A }).count == lines.count - 1 else { return nil }
  return (new, NSRange(location: from, length: to - from))
}

/// `slow`: one line after the other whatever they are (the tests').
func markingCell(_ p: ParsedText, _ at: Place, _ f: Format, slow: Bool = false) -> TableChange? {
  guard let c = at.cell, let w = CellLine(p, at.selection, c.column) else { return nil }
  if at.selection.length == 0 { return marked(w.line, w.at.location, row: true, f).first.flatMap { w.written($0, $1, c) } }
  let parts = w.parts, off = allMarked(parts.map { (w.line, w.inlines, $0) }, f)
  if !slow, parts.count > 1, let (line, sel) = apart(w, off: off, f) { return same(line as String, w.line as String) ? nil : w.written(line, sel, c) }
  rowsRead = []
  defer { rowsRead = nil }
  var line = w.line, sel: NSRange?
  for q in parts.reversed() {
    let s = line, xs = parsed(s, row: true).lines[0].inlines
    let to = off || !covered(s, xs, q, f) ? off ? unmade(s, q, row: true, f) : made(s, q, row: true, f) : nil
    let now = to?.1 ?? q
    line = to?.0 ?? s
    sel = NSRange(location: now.location, length: sel.map { NSMaxRange($0) + line.length - s.length - now.location } ?? now.length)
  }
  guard let sel, !same(line as String, w.line as String) else { return nil }
  return w.written(line, sel, c)
}

// ---------- lines ----------

private func takes(_ p: ParsedText, _ i: Int) -> Bool {
  switch p.lines[i].kind {
  case .blank, .paragraph, .heading, .list, .image, .embed: return true
  case .rule, .footnote, .fence, .code, .math, .tableRow, .tableRule: return false
  }
}
private func has(_ l: Line, _ f: Format) -> Bool {
  switch (f, l.kind) {
  case (.quote, _): return l.quote != nil
  case (.heading(0), .paragraph), (.heading(0), .blank): return l.quote == nil
  case (.heading(let n), .heading(let level)): return n == level
  case (.list, .list(let m)): return m.number == nil && m.task == nil
  case (.ordered, .list(let m)): return m.number != nil && m.task == nil
  case (.task, .list(let m)): return m.task != nil
  default: return false
  }
}
/// What stands before the line's words is to be another mark (nil: none): from where to where, and it.
private func relined(_ l: Line, _ s: NSString, _ f: Format?, over: Format) -> (NSRange, String) {
  let quote = l.quote.map(NSMaxRange) ?? 0, mark: String
  switch f {
  case .heading(let n)?: mark = n > 0 ? String(repeating: "#", count: n) + " " : ""
  case .list?: mark = "- "
  // (EditorDocument counts them)
  case .ordered?: mark = "1. "
  case .task?: mark = "- [ ] "
  case .quote?: mark = "> "
  default: mark = ""
  }
  var from = 0, end = 0
  func spaces() { while end < l.length, isJSSpace(s.character(at: end)) { end += 1 } }
  switch l.kind {
  case .heading: (from, end) = (quote, l.marks.first.map(NSMaxRange) ?? quote)
  case .list(let m): (from, end) = (quote, m.body)
  default: (from, end) = (0, l.callout.map(NSMaxRange) ?? quote)
  }
  // what is in a quote stays in it, but for the quote's own mark
  if over == .quote { from = 0; if l.quote != nil { end = l.callout.map(NSMaxRange) ?? quote } }
  if l.callout != nil { spaces() }
  switch f {
  case .heading?: spaces()
  case .list?, .ordered?, .task?:
    if case .list(let m) = l.kind { from = m.marker.location } else if l.quote == nil, from == end { spaces(); from = end }
  default: break
  }
  return (NSRange(location: from, length: end - from), mark)
}

private func lining(_ p: ParsedText, _ r: NSRange, _ f: Format) -> TableChange? {
  let all = picked(p, r), lines = all.filter { takes(p, $0) && !(all.count > 1 && p.lines[$0].kind == .blank) }
  if lines.isEmpty { return nil }
  let plain = f == .heading(0), off = !plain && lines.allSatisfy { has(p.lines[$0], f) }
  var pieces: [TableChange.Piece] = [], done: [Int] = []
  for i in lines {
    let l = p.lines[i], s = p.string.substring(with: p.lineRange(i)) as NSString
    if plain { guard case .heading = l.kind else { continue } } else if !off, has(l, f) { continue }
    let (q, mark) = relined(l, s, off || plain ? nil : f, over: f)
    pieces.append(.init(range: NSRange(location: p.starts[i] + q.location, length: q.length), text: mark))
    done.append(i)
  }
  if pieces.isEmpty { return nil }
  let now = after(p, pieces)
  guard done.allSatisfy({ has(now.lines[$0], f) != (off) || plain }), keeps(p, now, all.lowerBound..<all.upperBound) else { return nil }
  /// What stood before the mark's end stands behind it.
  func moved(_ x: Int) -> Int {
    var by = 0
    for q in pieces where q.range.location <= x {
      if x <= NSMaxRange(q.range) { return q.range.location + by + q.text.utf16.count }
      by += q.text.utf16.count - q.range.length
    }
    return x + by
  }
  // (one that ends where the next line starts still does)
  let a = moved(r.location), b = moved(NSMaxRange(r))
  return TableChange(pieces: pieces, place: Place(selection: NSRange(location: a, length: r.length == 0 ? 0 : max(0, b - a))))
}

// ---------- blocks ----------

/// The last line of what `at` is in: a block goes under all of that.
private func bottom(_ p: ParsedText, _ at: Place) -> Int {
  let i = picked(p, at.selection).upperBound - 1
  return p.lines[i].block.map { p.blocks[$0].lines.upperBound - 1 } ?? i
}

/// The callout all of the selection is in: its kind, and where that is written.
private func calloutAt(_ p: ParsedText, _ at: Place) -> (kind: String, word: NSRange)? {
  let some = picked(p, at.selection)
  guard at.cell == nil, let b = p.lines[some.lowerBound].block, p.lines[some.upperBound - 1].block == b, case .quote(let k?, _) = p.blocks[b].kind, let mark = p.lines[p.blocks[b].lines.lowerBound].callout else { return nil }
  return (k, NSRange(location: p.starts[p.blocks[b].lines.lowerBound] + mark.location + 2, length: k.utf16.count))
}
private func recalled(_ p: ParsedText, _ at: Place, _ c: (kind: String, word: NSRange), _ k: String) -> TableChange? {
  if c.kind == k { return nil }
  let by = k.utf16.count - c.word.length, end = NSMaxRange(c.word)
  func moved(_ x: Int) -> Int { x >= end ? x + by : min(x, end + by) }
  let a = moved(at.selection.location)
  return TableChange(pieces: [.init(range: c.word, text: k.uppercased())], place: Place(selection: NSRange(location: a, length: moved(NSMaxRange(at.selection)) - a)))
}

private func block(_ p: ParsedText, _ at: Place, _ f: Format, _ lang: String = "") -> TableChange? {
  switch f {
  case .math: return block(p, at, "$$\nE = mc^2\n$$", 3) { $0.kind == .math && $0.lines.count == 3 }
  case .diagram: return block(p, at, "```mermaid\nflowchart LR\n  开始 --> 结束\n```", 11) { $0.kind == .fence(lang: "mermaid") && $0.lines.count == 4 }
  case .table: return block(p, at, "|  |  |\n| --- | --- |\n|  |  |", 2) { $0.kind == .table && $0.lines.count == 3 }
  case .rule: return block(p, at, "---\n", 4, nil)
  case .callout(let k):
    if let c = calloutAt(p, at) { return recalled(p, at, c, k) }
    return block(p, at, "> [!\(k.uppercased())]\n> ", k.utf16.count + 8) { $0.kind == .quote(callout: k, folded: false) && $0.lines.count == 2 }
  case .codeBlock: return block(p, at, "```\(lang)\n\n```", 4 + lang.utf16.count) { $0.kind == .fence(lang: lang.lowercased()) && $0.lines.count == 3 }
  default: return nil
  }
}
/// `text` on lines of its own under what `at` is in (an empty line becomes it), the caret `caret` into it. `good`: what it has to
/// be (nil: a rule).
private func block(_ p: ParsedText, _ at: Place, _ text: String, _ caret: Int, _ good: ((Block) -> Bool)?) -> TableChange? {
  let i = bottom(p, at), empty = p.lines[i].kind == .blank && p.lines[i].quote == nil, table = p.lines[i].block.map { p.blocks[$0].kind == .table } == true
  let range = empty ? p.lineRange(i) : NSRange(location: NSMaxRange(p.lineRange(i)), length: 0)
  // (with an empty line before it or behind it where it would be one with what is there)
  for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
    let lead = String(repeating: "\n", count: (empty ? 0 : table ? 2 : 1) + x), q = TableChange.Piece(range: range, text: lead + text + String(repeating: "\n", count: y))
    let now = after(p, [q]), from = range.location + lead.utf16.count, a = now.lineIndex(at: from), first = now.lineIndex(at: range.location), last = now.lineIndex(at: range.location + q.text.utf16.count)
    if let good { guard let b = now.lines[a].block.map({ now.blocks[$0] }), b.lines.lowerBound == a, good(b) else { continue } } else if now.lines[a].kind != .rule { continue }
    guard keeps(p, now, (empty ? first : first + 1)..<last + 1) else { continue }
    let end = from + caret
    var place = Place(selection: NSRange(location: end, length: 0))
    // (a table is written in in its cells)
    if text.hasPrefix("|") { place.cell = CellPlace(table: from, row: 0, column: 0) }
    return TableChange(pieces: [q], place: place)
  }
  return nil
}

/// The selected lines as code, whole blocks of them; in a table, a formula: an empty one under it.
private func coding(_ p: ParsedText, _ at: Place, _ lang: String) -> TableChange? {
  let some = picked(p, at.selection), own = p.lines[some.lowerBound].block.map { p.blocks[$0].kind }
  if some.count == 1, case .fence? = own { return nil }
  if at.cell != nil || some.count == 1 && (own == .table || own == .math) || at.selection.length == 0 && p.lines[some.lowerBound].kind == .blank && p.lines[some.lowerBound].quote == nil { return block(p, at, .codeBlock, lang) }
  func whole(_ i: Int) -> Range<Int> {
    guard let b = p.lines[i].block.map({ p.blocks[$0] }) else { return i..<i + 1 }
    if case .quote = b.kind { return i..<i + 1 }
    return b.lines
  }
  let lines = whole(some.lowerBound).lowerBound..<whole(some.upperBound - 1).upperBound, a = p.starts[lines.lowerBound], b = NSMaxRange(p.lineRange(lines.upperBound - 1))
  // (longer than any in it)
  let fence = String(repeating: "`", count: max(3, codeMark(p.string.substring(with: NSRange(location: a, length: b - a)).utf16)))
  let pieces = [TableChange.Piece(range: NSRange(location: a, length: 0), text: fence + lang + "\n"), .init(range: NSRange(location: b, length: 0), text: "\n" + fence)]
  let now = after(p, pieces)
  guard let k = now.lines[lines.lowerBound].block, now.blocks[k].lines == lines.lowerBound..<lines.upperBound + 2, keeps(p, now, now.blocks[k].lines) else { return nil }
  return TableChange(pieces: pieces, place: Place(selection: NSRange(location: b + (fence + lang).utf16.count + 1, length: 0)))
}

// ---------- a footnote, words ----------

private func noting(_ p: ParsedText, _ at: Place) -> TableChange? {
  let s = p.string, ids = try! NSRegularExpression(pattern: "\\[\\^([0-9]{1,9})\\]")
  let n = ids.matches(in: s as String, range: NSRange(location: 0, length: s.length)).compactMap { Int(s.substring(with: $0.range(at: 1))) }.max() ?? 0
  let note = "[^\(n + 1)]"
  var line: NSString, start: Int, to: Int, old: NSString, xs: [Inline]
  if let c = at.cell {
    guard let w = CellLine(p, at.selection, c.column) else { return nil }
    (line, start, to, old, xs) = (w.line, w.start, NSMaxRange(w.at), w.old, w.inlines)
  } else {
    let i = picked(p, at.selection).upperBound - 1
    guard let b = p.bounds(i) else { return nil }
    (start, xs, old) = (p.starts[i], p.lines[i].inlines, p.string.substring(with: p.lineRange(i)) as NSString)
    (line, to) = (old, max(b.location, min(NSMaxRange(at.selection) - start, NSMaxRange(b))))
  }
  // (the last line may be an empty one: with the note in it, it isn't any more)
  let i = p.lineIndex(at: start), end = p.lines.count - 1, free = i != end && p.lines[end].length == 0, above = p.lines[free ? end - 1 : end]
  // an empty line before it, unless there is one, or another note
  var apart = true
  if case .footnote = above.kind { apart = above.quote != nil } else if above.kind == .blank, above.quote == nil { apart = i == (free ? end - 1 : end) }
  let tail = (free ? "" : "\n") + (apart ? "\n" : "") + note + ": "
  // (in what has no footnotes, a code or an address: behind it)
  for to in [to] + xs.filter({ $0.range.location < to && to < NSMaxRange($0.range) }).map({ NSMaxRange($0.range) }) {
    let new = line.replacingCharacters(in: NSRange(location: to, length: 0), with: note) as NSString
    guard let q = piece(start, old, new) else { continue }
    var pieces = [q]
    let end = NSRange(location: s.length, length: 0)
    if NSMaxRange(q.range) == s.length { pieces[0].text += tail } else { pieces.append(.init(range: end, text: tail)) }
    let now = after(p, pieces), last = now.lines.count - 1
    guard case .footnote("\(n + 1)") = now.lines[last].kind, all(now.lines[i].inlines).contains(where: { $0.range == NSRange(location: to, length: note.utf16.count) && $0.look == .footnote }), now.lines[i].kind == p.lines[i].kind || p.lines[i].kind == .blank else { continue }
    if at.cell != nil, cells(line).count != cells(new).count { continue }
    return TableChange(pieces: pieces, place: Place(selection: NSRange(location: now.string.length, length: 0)))
  }
  return nil
}

private func inserting(_ p: ParsedText, _ at: Place, _ words: String) -> TableChange? {
  if words.isEmpty { return nil }
  if let c = at.cell { return cellPut(p, at.selection, c.column, words).map { TableChange(pieces: [.init(range: $0.range, text: $0.text)], place: Place(selection: $0.selection, cell: c)) } }
  let r = at.selection, tables = p.blocks.filter { $0.kind == .table }.map { NSRange(location: p.starts[$0.lines.lowerBound], length: NSMaxRange(p.lineRange($0.lines.upperBound - 1)) - p.starts[$0.lines.lowerBound]) }
  let x = p.pasting(words, over: r, asIs: !words.contains("\n"), beside: (tables.contains { NSMaxRange($0) == r.location }, tables.contains { $0.location == NSMaxRange(r) }))
  return TableChange(pieces: [.init(range: x.over, text: x.text)], place: Place(selection: x.caret))
}
