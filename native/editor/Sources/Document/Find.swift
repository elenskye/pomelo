// Finding and replacing what reads of the text (Seen.swift), marks or not between the letters; a link's address is found
// too, apart from its words. Letters match whatever their case and width (ß is ss, ｶﾞ is ガ), always whole ones: a hit never
// begins or ends inside an emoji or an accented letter.
// Replacing writes the new words where the first piece of the hit is, takes out the others and nothing else: a mark with no
// letters left between goes too, an address or a [[link]]'s target never does. The new words are words: what would be a
// mark gets a `\` as pasting gives it. The result is parsed and compared with what it should read, line by line and cell by
// cell; anything else changed and nothing is replaced at all (nil). It is a TableChange, so EditorDocument makes it one step
// and renumbers no list.
import Foundation

struct FindHit: Equatable {
  /// From its first letter to its last, in the source text.
  var range: NSRange
  /// Its letters, piece by piece (what is between them is marks).
  var pieces: [NSRange]
  var site: Seen.Site
}

func find(_ query: String, in p: ParsedText) -> [FindHit] { Finder(p).find(query) }

/// A text made ready to be looked through; good as long as the text is the same (each letter typed into the bar asks again).
struct Finder {
  private let seen: Seen
  /// The letters folded, and for each unit of that which unit of `seen` its letter starts at.
  private var folded: [unichar] = []
  private var starts: [Int32] = []

  init(_ p: ParsedText, lines: Range<Int>? = nil) {
    seen = Seen(p, lines: lines)
    (folded, starts) = Self.fold(seen.units)
  }

  func find(_ query: String) -> [FindHit] {
    let q = Self.fold(Array(query.utf16)).0
    guard let head = q.first, !q.contains(Seen.gap), !q.contains(Seen.object) else { return [] }
    var out: [FindHit] = []
    var part = 0
    folded.withUnsafeBufferPointer { f in
      starts.withUnsafeBufferPointer { s in
        var i = 0
        let last = f.count - q.count
        scan: while i <= last {
          if f[i] != head { i += 1; continue }
          var k = 1
          while k < q.count { if f[i + k] != q[k] { i += 1; continue scan }; k += 1 }
          let end = i + q.count
          // whole letters only
          guard i == 0 || s[i - 1] != s[i], end == f.count || s[end - 1] != s[end] else { i += 1; continue }
          let a = Int(s[i]), b = end == f.count ? seen.units.count : Int(s[end])
          while seen.parts[part].units.upperBound <= a { part += 1 }
          out.append(hit(a..<b, seen.parts[part].site))
          i = end
        }
      }
    }
    // (an address comes after its whole line there)
    return out.enumerated().sorted { ($0.element.range.location, $0.offset) < ($1.element.range.location, $1.offset) }.map(\.element)
  }

  private func hit(_ r: Range<Int>, _ site: Seen.Site) -> FindHit {
    var pieces: [NSRange] = []
    for i in r {
      if let l = pieces.last, NSMaxRange(l) == seen.from[i] { pieces[pieces.count - 1].length = seen.to[i] - l.location }
      else { pieces.append(NSRange(location: seen.from[i], length: seen.to[i] - seen.from[i])) }
    }
    let a = pieces[0].location
    return FindHit(range: NSRange(location: a, length: NSMaxRange(pieces.last!) - a), pieces: pieces, site: site)
  }

  private static func fold(_ u: [unichar]) -> ([unichar], [Int32]) {
    var out: [unichar] = [], starts: [Int32] = []
    out.reserveCapacity(u.count)
    starts.reserveCapacity(u.count)
    // letters of one unit that nothing after them can be part of
    func plain(_ c: unichar) -> Bool {
      c < 0x300 && c != 0x0D && c != 0xAD || (0x3400..<0xA000).contains(c) || (0x3001..<0x302A).contains(c) || (0x3041..<0x3097).contains(c) || (0x30A0..<0x3100).contains(c) || (0xFF01..<0xFF61).contains(c) || c == Seen.gap
    }
    /// The commonest ones' folding.
    func quick(_ c: unichar) -> unichar? {
      switch c {
      case 0x41...0x5A: c + 0x20
      case 0..<0x80, 0x3400..<0xA000, Seen.gap: c
      case 0x3000: 0x20
      case 0xFF21...0xFF3A: c - 0xFEE0 + 0x20
      case 0xFF01...0xFF5E: c - 0xFEE0
      default: nil
      }
    }
    var known: [Character: [unichar]] = [:]
    var i = 0
    while i < u.count {
      if i + 1 == u.count || plain(u[i + 1]), let one = quick(u[i]) { out.append(one); starts.append(Int32(i)); i += 1; continue }
      // letter by letter, as far as where one is sure to end (two plain ones; some join what comes after them too)
      var end = i + 1
      while end < u.count, !plain(u[end]) || !plain(u[end - 1]) { end += 1 }
      for letter in String(decoding: u[i..<end], as: UTF16.self) {
        let n = letter.utf16.count
        let f = (n == 1 ? quick(u[i]).map { [$0] } : nil) ?? known[letter] ?? Array(String(letter).folding(options: [.caseInsensitive, .widthInsensitive], locale: nil).precomposedStringWithCanonicalMapping.utf16)
        known[letter] = f
        out += f
        starts += [Int32](repeating: Int32(i), count: f.count)
        i += n
      }
    }
    return (out, starts)
  }
}

func replace(_ hit: FindHit, with words: String, in p: ParsedText) -> TableChange? { replaced([hit], words, p) }

/// Every hit, as one change; nil when there is none or not all of them can be.
func replaceAll(_ query: String, with words: String, in p: ParsedText) -> TableChange? {
  let hits = find(query, in: p)
  return hits.isEmpty ? nil : replaced(hits, words, p)
}

// ---------- replacing ----------

private func replaced(_ hits: [FindHit], _ words: String, _ p: ParsedText) -> TableChange? {
  let words = CellText.lines(words).replacingOccurrences(of: "\n", with: " ")
  guard hits.allSatisfy({ !$0.pieces.isEmpty && NSMaxRange($0.range) <= p.string.length }) else { return nil }
  var lines: [(line: Int, hits: [FindHit])] = []
  for h in hits {
    let i = p.lineIndex(at: h.range.location)
    if lines.last?.line == i { lines[lines.count - 1].hits.append(h) } else { lines.append((i, [h])) }
  }
  var pieces: [TableChange.Piece] = []
  for (i, hits) in lines {
    // the plainest way of writing the words that reads right there: one for the whole line, else each hit's own (harmless
    // alone, two can still be a pair: then set apart whether they need it or not)
    func written(_ hits: [FindHit], _ spellings: [Spelling]) -> [TableChange.Piece]? {
      let out = rewritten(p, i, hits, words, spellings)
      return alone(p, i, out, wanted(p, i, hits, words)) ? out : nil
    }
    func own(_ tried: [Spelling]) -> [TableChange.Piece]? {
      // (each hit reads the line again: a very long one full of them isn't worth the wait)
      if hits.count * p.lines[i].length > 2_000_000 { return nil }
      let each = hits.compactMap { h in tried.first { written([h], [$0]) != nil } }
      return each.count == hits.count ? written(hits, each) : nil
    }
    let mine = [Spelling.plain, .unmarked, .address].lazy.compactMap { x in written(hits, hits.map { _ in x }) }.first
      ?? own(Spelling.allCases) ?? own([.escaped, .plain])
    guard let mine else { return nil }
    pieces += mine
  }
  // the whole of it once more: nothing but those lines changed, and they are still what they were
  let text = NSMutableString(string: p.string)
  for q in pieces.reversed() { text.replaceCharacters(in: q.range, with: q.text) }
  let now = ParsedText(text as String)
  guard now.lines.count == p.lines.count, now.blocks == p.blocks else { return nil }
  var next = 0
  for i in p.lines.indices {
    if next < lines.count, lines[next].line == i {
      guard reads(p, i, now, i, wanted(p, i, lines[next].hits, words)) else { return nil }
      next += 1
    } else if p.lines[i] != now.lines[i] { return nil }
  }
  return TableChange(pieces: pieces, place: caret(p, now, lines.last!.line, lines.last!.hits, words, pieces))
}

private enum Spelling: CaseIterable {
  /// As they are; with a `\` where they would be a mark by themselves; an address told from what follows it; a `\` before
  /// every letter a mark can have (where those next to them would make one).
  case plain, unmarked, address, escaped

  func body(_ s: String) -> String {
    switch self {
    case .plain: return s
    case .unmarked: return plainWords(s)
    case .address: return s.range(of: "^https?://[^>\\s]+$", options: .regularExpression) == nil ? s : "<\(s)>"
    case .escaped: return s.map { "\\`*_~=[]$#<>|!:-+.)".contains($0) ? "\\\($0)" : String($0) }.joined()
    }
  }
  /// In a cell's source.
  func cell(_ s: String) -> String {
    if self == .unmarked { return plainWords(s, cell: true) }
    if self == .escaped { return body(s) }
    var out: [unichar] = [], run = 0
    for c in body(s).utf16 {
      if c == 0x7C || c == 0x60 { out += [unichar](repeating: 0x5C, count: run + 1) }
      run = c == 0x5C ? run + 1 : 0
      out.append(c)
    }
    return String(decoding: out, as: UTF16.self)
  }
}

/// A unit of a line being written again: `at` where it was in the line, nil when it is new.
private struct Unit {
  var c: unichar
  var at: Int?
}

/// The pieces of line `i` that change.
private func rewritten(_ p: ParsedText, _ i: Int, _ hits: [FindHit], _ words: String, _ spellings: [Spelling]) -> [TableChange.Piece] {
  let start = p.starts[i], line = p.lines[i]
  let s = p.string.substring(with: p.lineRange(i)) as NSString
  var gone = IndexSet(), put: [Int: [unichar]] = [:]
  for (h, spelling) in zip(hits, spellings) {
    for q in h.pieces { gone.insert(integersIn: (q.location - start)..<(NSMaxRange(q) - start)) }
    let new: String
    switch h.site {
    case .body: new = spelling.body(words)
    case .cell: new = spelling.cell(words)
    case .address: new = encodedAddress(words)
    }
    put[h.pieces[0].location - start] = Array(new.utf16)
  }

  func copy(_ a: Int, _ b: Int) -> [Unit] {
    var out: [Unit] = []
    for k in a..<max(a, b) {
      out += (put[k] ?? []).map { Unit(c: $0, at: nil) }
      if !gone.contains(k) { out.append(Unit(c: s.character(at: k), at: k)) }
    }
    return out
  }
  func write(_ a: Int, _ b: Int, _ inlines: [Inline]) -> [Unit] {
    var out: [Unit] = [], at = a
    for x in inlines {
      out += copy(at, x.range.location)
      at = NSMaxRange(x.range)
      let words = (x.content.location, NSMaxRange(x.content))
      // (an escaped letter goes with its `\`)
      if x.isEscape { out += copy(x.range.location, at); continue }
      var bare = true // its marks hold nothing but the letters
      switch x.kind {
      case .math, .image, .icon, .url, .tag:
        out += copy(x.range.location, at)
        continue
      case .link, .wiki(_, .some): bare = false
      default: break
      }
      var inside = write(words.0, words.1, x.children)[...]
      var before: [Unit] = [], after: [Unit] = []
      if bare, words.0 < words.1, gone.intersects(integersIn: words.0..<words.1) {
        // no letters left: no marks; and no space at their ends (a code may have had one there: that stays)
        let (first, last) = (isJSSpace(s.character(at: words.0)), isJSSpace(s.character(at: words.1 - 1)))
        if inside.allSatisfy({ isJSSpace($0.c) }) { out += inside; continue }
        // (written anew there: what stayed is in the order it was)
        while !first, isJSSpace(inside.first!.c) { before.append(Unit(c: inside.removeFirst().c, at: nil)) }
        while !last, isJSSpace(inside.last!.c) { after.append(Unit(c: inside.removeLast().c, at: nil)) }
      }
      out += before + copy(x.range.location, words.0) + inside + copy(words.1, at) + after
    }
    return out + copy(at, b)
  }

  var new: [Unit] = []
  if case .tableRow = line.kind {
    var at = 0
    for c in cellSpans(s) {
      let end = NSMaxRange(c.outer)
      new += copy(at, c.outer.location)
      at = end
      var cell = write(c.outer.location, end, line.inlines.filter { NSLocationInRange($0.range.location, c.outer) })
      if c.outer.length > 0, gone.intersects(integersIn: c.outer.location..<end) {
        if cell.allSatisfy({ isJSSpace($0.c) }) {
          // an empty cell keeps a space; the last one is only one with its pipe
          if cell.isEmpty { cell.append(Unit(c: 0x20, at: nil)) }
          if end == s.length { cell.append(Unit(c: 0x7C, at: nil)) }
        } else if end < s.length, endsInEscape(String(decoding: cell.map(\.c), as: UTF16.self) as NSString) { cell.append(Unit(c: 0x20, at: nil)) }
      }
      new += cell
    }
    new += copy(at, s.length)
  } else { new = write(0, s.length, line.inlines) }

  // what is new and what isn't there any more, between what stayed
  var out: [TableChange.Piece] = [], at = 0, text: [unichar] = []
  func stays(_ k: Int) {
    if k > at || !text.isEmpty { out.append(TableChange.Piece(range: NSRange(location: start + at, length: k - at), text: String(decoding: text, as: UTF16.self))) }
    text = []
    at = k + 1
  }
  for u in new { if let k = u.at { stays(k) } else { text.append(u.c) } }
  stays(s.length)
  return out
}

/// What a part of a line should read afterwards. `new`: letters put in, `look` that of the first letter they replace.
private struct Wanted {
  var units: [unichar] = []
  var look: [(look: Look, new: Bool)] = []
  /// How many units there are up to the end of the last words put in.
  var end: Int?
}

private func wanted(_ p: ParsedText, _ i: Int, _ hits: [FindHit], _ words: String) -> [Wanted] {
  let a = Seen(p, lines: i..<(i + 1)), start = p.starts[i]
  // each of the line's offsets: in a hit, at the start of one
  var gone = [Bool](repeating: false, count: p.lines[i].length), first = gone
  for h in hits {
    first[h.pieces[0].location - start] = true
    for q in h.pieces { for k in q.location..<NSMaxRange(q) { gone[k - start] = true } }
  }
  return a.parts.map { part in
    var out = Wanted()
    let isAddress: Bool = if case .address = part.site { true } else { false }
    let new = Array((isAddress ? encodedAddress(words) : words).utf16)
    for k in part.units {
      let at = a.from[k] - start
      if !gone[at] {
        out.units.append(a.units[k])
        out.look.append((a.look[k], false))
      } else if first[at] {
        out.units += new
        out.look += new.map { _ in (a.look[k], true) }
        out.end = out.units.count
      }
    }
    return out
  }
}

/// Whether line `i` with these pieces, looked at without the text around it, reads as wanted.
private func alone(_ p: ParsedText, _ i: Int, _ pieces: [TableChange.Piece], _ want: [Wanted]) -> Bool {
  let new = NSMutableString(string: p.string.substring(with: p.lineRange(i)))
  for q in pieces.reversed() { new.replaceCharacters(in: NSRange(location: q.range.location - p.starts[i], length: q.range.length), with: q.text) }
  let all = NSRange(location: 0, length: new.length)
  switch p.lines[i].kind {
  case .code: return true
  case .math where p.lines[i].block.map({ p.blocks[$0].lines.count > 1 }) ?? false: return true
  case .tableRow(let head):
    let first = p.blocks[p.lines[i].block!].lines.lowerBound
    let rule = p.string.substring(with: p.lineRange(first + 1))
    return head ? reads(p, i, ParsedText("\(new)\n\(rule)"), 0, want) : reads(p, i, ParsedText("\(p.string.substring(with: p.lineRange(first)))\n\(rule)\n\(new)"), 2, want)
  default: return !isMathOpener(new, in: all) && !isTableSep(new, in: all) && reads(p, i, ParsedText(new as String), 0, want)
  }
}

/// Whether line `j` of `now` is what line `i` of `was` was, and reads as wanted.
private func reads(_ was: ParsedText, _ i: Int, _ now: ParsedText, _ j: Int, _ want: [Wanted]) -> Bool {
  let a = was.lines[i], b = now.lines[j]
  guard a.quote?.length == b.quote?.length, a.callout == b.callout, (a.fold == nil) == (b.fold == nil) else { return false }
  let empty = want.allSatisfy { $0.units.allSatisfy(isJSSpace) }
  let same: Bool = switch (a.kind, b.kind) {
  case (.image, .image), (.embed, .embed): true
  // (all of its words went; or a picture or a card did, or one became words)
  case (.paragraph, .blank), (.image, .blank), (.embed, .blank): empty
  case (.image, .paragraph), (.embed, .paragraph): true
  default: a.kind == b.kind
  }
  guard same else { return false }
  let seen = Seen(now, lines: j..<(j + 1))
  // (a link whose address went has none to read)
  let want = want.filter { !($0.end != nil && $0.units.isEmpty) || seen.parts.count == want.count }
  if seen.parts.isEmpty { return empty }
  return seen.parts.count == want.count && zip(seen.parts, want).allSatisfy { part, w in
    var r = part.units, k = w.units.indices
    if case .cell = part.site { // the spaces at its ends don't read
      while let x = r.first, isJSSpace(seen.units[x]) { r.removeFirst() }
      while let x = r.last, isJSSpace(seen.units[x]) { r.removeLast() }
      while let x = k.first, isJSSpace(w.units[x]) { k.removeFirst() }
      while let x = k.last, isJSSpace(w.units[x]) { k.removeLast() }
    }
    return r.count == k.count && zip(r, k).allSatisfy { x, y in
      guard seen.units[x] == w.units[y] else { return false }
      if isJSSpace(w.units[y]) { return true }
      let got = seen.look[x].subtracting([.url, .tag]), had = w.look[y].look.subtracting([.url, .tag])
      // (an address may end, not swallow what was none of it)
      if !w.look[y].new { return got == had && (!seen.look[x].contains(.url) || w.look[y].look.contains(.url)) }
      // (a tag of their own they don't make)
      return got.subtracting(.autolink).isSubset(of: had) && (w.units[y] != 0x23 || !seen.look[x].contains(.tag) || w.look[y].look.contains(.tag))
    }
  }
}

/// Right after the last words put in (an address': after its link).
private func caret(_ p: ParsedText, _ now: ParsedText, _ i: Int, _ hits: [FindHit], _ words: String, _ pieces: [TableChange.Piece]) -> Place {
  let hit = hits.last!, want = wanted(p, i, hits, words), seen = Seen(now, lines: i..<(i + 1))
  // where it was, the changes before it counted
  var at = hit.range.location
  for q in pieces where NSMaxRange(q.range) <= hit.range.location { at += q.text.utf16.count - q.range.length }
  let line = now.lineRange(i)
  at = min(max(at, line.location), NSMaxRange(line))
  let before = Seen(p, lines: i..<(i + 1)).parts
  if let k = before.indices.last(where: { before[$0].site == hit.site && want[$0].end != nil }), let end = want[k].end, seen.parts.count == want.count {
    let r = seen.parts[k].units
    if end > 0, r.lowerBound + end <= r.upperBound { at = seen.to[r.lowerBound + end - 1] } else if end == 0, let first = r.first { at = seen.from[first] }
  }
  var cell: CellPlace?
  switch hit.site {
  case .body: break
  case .cell(let c): cell = c
  case .address(let c):
    cell = c
    func link(_ xs: [Inline]) {
      for x in xs where line.location + x.range.location < at && at <= line.location + NSMaxRange(x.range) {
        if case .link = x.kind { at = line.location + NSMaxRange(x.range) } else { link(x.children) }
      }
    }
    link(now.lines[i].inlines)
  }
  if var c = cell {
    c.table = now.starts[now.blocks[now.lines[i].block!].lines.lowerBound]
    let spot = CellSpot(now.string.substring(with: line) as NSString, c.column)
    at = min(max(at, line.location + spot.words.location), line.location + NSMaxRange(spot.words))
    return Place(selection: NSRange(location: at, length: 0), cell: c)
  }
  return Place(selection: NSRange(location: at, length: 0))
}
