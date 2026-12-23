// A cell's words as they read and as they are written: `<br>` is a line break, `\\|` a pipe, "\\`" a backtick with no partner in
// its cell (a bare one would swallow the pipes after it). The map between the two lets an edit replace only what changed in
// the text; nothing else of the cell, its row or the table is written again.
import Foundation

struct CellText: Equatable {
  /// As it reads.
  let words: String
  /// Where each UTF-16 unit of `words` starts in the source piece (one more than there are units: the end).
  let at: [Int]

  init(_ source: String) {
    let s = source as NSString
    var out = "", at: [Int] = []
    var i = 0
    var literalEnd = 0
    while i < s.length {
      let c = s.character(at: i)
      if c == 0x5C {
        // backslashes in front of a pipe or a backtick: two are one, an odd one makes it plain
        var n = i
        while n < s.length, s.character(at: n) == 0x5C { n += 1 }
        let next: unichar = n < s.length ? s.character(at: n) : 0
        if next == 0x7C || next == 0x60 {
          for k in 0..<(n - i) / 2 { at.append(i + k * 2); out += "\\" }
          let odd = (n - i) % 2 == 1
          if next == 0x60, !odd { i = n; continue }
          at.append(odd ? n - 1 : n)
          out += next == 0x7C ? "|" : "`"
          i = n + 1
        } else {
          for k in i..<n { at.append(k); out += "\\" }
          i = n
        }
      } else if c == 0x3C, i >= literalEnd, let r = Self.breakLength(s, i) {
        at.append(i)
        out += "\n"
        i += r
      } else {
        if c == 0x60 {
          if i >= literalEnd { literalEnd = codeEnd(s, at: i) ?? i }
          var end = i
          while end < s.length && s.character(at: end) == 0x60 { end += 1 }
          at += Array(i..<end)
          out += s.substring(with: NSRange(location: i, length: end - i))
          i = end
          continue
        }
        if c == 0x5B, i >= literalEnd, i + 1 < s.length, s.character(at: i + 1) == 0x5E {
          var end = i + 2
          while end < s.length && !isJSSpace(s.character(at: end)) && s.character(at: end) != 0x5D { end += 1 }
          if end > i + 2, end < s.length, s.character(at: end) == 0x5D { literalEnd = end + 1 }
        }
        let end = NSMaxRange(s.rangeOfComposedCharacterSequence(at: i))
        at += Array(i..<end)
        out += s.substring(with: NSRange(location: i, length: end - i))
        i = end
      }
    }
    at.append(s.length)
    (words, self.at) = (out, at)
  }

  /// `<br>`, `<br >`, `<br/>`, `<br />`, any case.
  private static func breakLength(_ s: NSString, _ i: Int) -> Int? {
    for t in ["<br>", "<br >", "<br/>", "<br />"] where i + t.utf16.count <= s.length && s.substring(with: NSRange(location: i, length: t.utf16.count)).lowercased() == t { return t.utf16.count }
    return nil
  }
  /// A few words typed into a cell, as they are written.
  static func written(_ words: String) -> String {
    lines(words).replacingOccurrences(of: "|", with: "\\|").replacingOccurrences(of: "\n", with: "<br>")
  }
  /// A whole cell's words: what `init` reads back as the same, whatever is in them. Backticks that touch `plain` are only letters.
  static func whole(_ words: String, plain: NSRange? = nil) -> String {
    let u = Array(lines(words).utf16)
    // backticks that close no code: the one left over, one with a line break before the next (`<br>` in code is no break)
    let line = String(decoding: u, as: UTF16.self) as NSString
    var alone: Set<Int> = [], t = 0
    while t < u.count {
      if u[t] != 0x60 { t += 1; continue }
      var run = t
      while run < u.count && u[run] == 0x60 { run += 1 }
      if let plain, t <= NSMaxRange(plain), run >= plain.location { alone.formUnion(t..<run); t = run; continue }
      if let end = codeEnd(line, at: t, escaped: false) { t = end; continue }
      alone.formUnion(t..<run)
      t = run
    }
    var out: [unichar] = []
    var i = 0
    while i < u.count {
      var n = i
      while n < u.count, u[n] == 0x5C { n += 1 }
      let k = n - i
      guard n < u.count else { out += [unichar](repeating: 0x5C, count: k); break }
      switch u[n] {
      case 0x7C: out += [unichar](repeating: 0x5C, count: k * 2 + 1) + [0x7C]
      case 0x60: out += [unichar](repeating: 0x5C, count: k * 2 + (alone.contains(n) ? 1 : 0)) + [0x60]
      case 0x0A: out += [unichar](repeating: 0x5C, count: k) + Array("<br>".utf16)
      default: out += [unichar](repeating: 0x5C, count: k) + [u[n]]
      }
      i = n + 1
    }
    return String(decoding: out, as: UTF16.self)
  }
  static func lines(_ s: String) -> String { s.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\r", with: "\n") }

  /// `r` of the words, in the source piece.
  func source(_ r: NSRange) -> NSRange { NSRange(location: at[r.location], length: at[NSMaxRange(r)] - at[r.location]) }
  /// A source offset, in the words (inside a `<br>`: before it).
  func display(_ p: Int) -> Int { at.lastIndex { $0 <= p } ?? 0 }
  /// The first unit of the words that starts at `p` of the source or after it.
  func first(from p: Int) -> Int {
    var lo = 0, hi = at.count - 1
    while lo < hi { let m = (lo + hi) / 2; if at[m] < p { lo = m + 1 } else { hi = m } }
    return lo
  }
}

/// A cell as it is drawn: its words as they are written, what the parser found in them (offsets in them), how they read.
struct Cell {
  let raw: String, inlines: [Inline], text: CellText
  /// `words` in the row's line.
  init(_ line: NSString, _ row: Line, _ words: NSRange) {
    raw = line.substring(with: words)
    text = CellText(raw)
    inlines = row.inlines.filter { $0.range.location >= words.location && NSMaxRange($0.range) <= NSMaxRange(words) }.map { $0.moved(-words.location) }
  }
}
extension Inline {
  func moved(_ by: Int) -> Inline {
    if by == 0 { return self }
    func m(_ r: NSRange) -> NSRange { NSRange(location: r.location + by, length: r.length) }
    return Inline(kind: kind, range: m(range), content: m(content), marks: marks.map(m), atoms: atoms.map(m), children: children.map { $0.moved(by) }, escapes: escapes.map(m))
  }
}

/// Where a column's cell is in its row's line: its words (empty: where they would go, a space in) and all it may take up.
/// A row short of cells has the ones it lacks at its end, `lead` and `tail` being what makes them cells once written.
struct CellSpot: Equatable {
  var words: NSRange
  var outer: NSRange
  var lead = "", tail = ""

  init(_ line: NSString, _ column: Int) {
    let all = cellSpans(line)
    if column < all.count {
      let c = all[column]
      let blank = line.substring(with: c.outer).allSatisfy(\.isWhitespace)
      (words, outer) = (blank ? NSRange(location: c.outer.location + min(1, c.outer.length), length: 0) : c.words, c.outer)
      return
    }
    var end = line.length
    while end > 0, let u = UnicodeScalar(line.character(at: end - 1)), CharacterSet.whitespaces.contains(u) { end -= 1 }
    // An unclosed last cell includes its trailing spaces; keep them inside that cell.
    let closed = all.last.map { NSMaxRange($0.outer) < end } ?? true
    if !closed { end = line.length }
    words = NSRange(location: end, length: 0)
    outer = words
    lead = (closed ? "" : endsInEscape(line) ? " |" : "|") + String(repeating: "  |", count: column - all.count) + " "
    tail = " |"
  }
}

/// `gone` of a cell's words became `put`, the cell now reads `words`: what to write in its row's line, and where its words
/// are then. The other cells must stay what they were; nil when no way of writing it does that.
func cellWrite(_ line: NSString, _ column: Int, span: NSRange, gone: NSRange, put: String, words: String) -> (range: NSRange, text: String, span: NSRange)? {
  let was = cells(line)
  let spot = CellSpot(line, column)
  let all = CellText.whole(words)
  let canonical = CellText(all), reads = canonical.words
  // A new hard break must survive even inside text that otherwise reads literally (e.g. a footnote).
  guard reads.utf16.filter({ $0 == 10 }).count >= words.utf16.filter({ $0 == 10 }).count else { return nil }
  func ok(_ range: NSRange, _ text: String, _ s: NSRange) -> Bool {
    let new = line.replacingCharacters(in: range, with: text) as NSString
    let now = cells(new)
    guard now.count == max(was.count, column + 1), now[column].location <= s.location, NSMaxRange(s) <= NSMaxRange(now[column]) else { return false }
    // the pipe that closed it still does
    if column < was.count {
      let had = line.length - NSMaxRange(was[column]), has = new.length - NSMaxRange(now[column])
      guard has == had || had == 0 && has == 1 else { return false }
    }
    for i in was.indices where i != column {
      let old = line.substring(with: was[i]), fresh = new.substring(with: now[i])
      if !same(old, fresh) && !(i == was.count - 1 && column >= was.count && endsInEscape(line) && same(fresh, old + " ")) { return false }
    }
    return same(CellText(new.substring(with: s)).words, reads)
  }
  let piece = CellText.written(put)
  let grown = NSRange(location: span.location, length: span.length - gone.length + piece.utf16.count)
  if spot.tail.isEmpty {
    if ok(gone, piece, grown) { return (gone, piece, grown) }
    if column == was.count - 1, NSMaxRange(was[column]) == line.length {
      // The last cell may disappear when emptied. Its original trailing spaces stay before the new pipe.
      let range = NSRange(location: gone.location, length: line.length - gone.location)
      let closed = piece + line.substring(from: NSMaxRange(gone)) + "|"
      if ok(range, closed, grown) { return (range, closed, grown) }
    }
    if NSMaxRange(gone) == NSMaxRange(span) {
      for pad in [" ", " |"] where ok(gone, piece + pad, grown) { return (gone, piece + pad, grown) }
    }
  }

  // Keep unchanged source tokens when the edit needs a different spelling around its boundaries.
  let old = CellText(line.substring(with: span))
  let oldWords = old.words as NSString, newWords = reads as NSString
  let first = old.display(gone.location - span.location), last = old.display(NSMaxRange(gone) - span.location)
  let prefix = oldWords.substring(to: first), suffix = oldWords.substring(from: last)
  let a = newWords.hasPrefix(prefix) ? first : 0
  let b = newWords.hasSuffix(suffix) ? oldWords.length - last : 0
  if spot.tail.isEmpty, a + b <= newWords.length {
    var left = a, right = b
    // Escapes can cross the replacement's boundary: include the adjoining run when rewriting it.
    while left > 0 && oldWords.character(at: left - 1) == 0x5C { left -= 1 }
    while right > 0 && oldWords.character(at: oldWords.length - right) == 0x5C { right -= 1 }
    let oldPart = old.source(NSRange(location: left, length: oldWords.length - left - right))
    let newPart = canonical.source(NSRange(location: left, length: newWords.length - left - right))
    let range = NSRange(location: span.location + oldPart.location, length: oldPart.length)
    let piece = (all as NSString).substring(with: newPart)
    let grown = NSRange(location: span.location, length: span.length - oldPart.length + newPart.length)
    if ok(range, piece, grown) { return (range, piece, grown) }
    if NSMaxRange(range) == NSMaxRange(span) {
      for pad in [" ", " |"] where ok(range, piece + pad, grown) { return (range, piece + pad, grown) }
    }
  }
  // (backticks a cell before or after it has over would make a code with these, the pipe between them in it: then they are letters,
  // the ones just written or, when that doesn't do, all of them)
  let n = newWords.length
  for plain in [nil, NSRange(location: min(a, n), length: max(0, n - a - b)), NSRange(location: 0, length: n)] {
    let all = plain.map { CellText.whole(words, plain: $0) } ?? all, canonical = plain == nil ? canonical : CellText(all)
    if plain != nil, !same(canonical.words, reads) { continue }
    let encoded = NSMutableString(string: all)
    var restored: [(NSRange, String)] = []
    for i in 0..<oldWords.length where i < a || i >= oldWords.length - b {
      let j = i < a ? i : newWords.length - (oldWords.length - i)
      guard j >= 0, j < newWords.length, oldWords.character(at: i) == 10, newWords.character(at: j) == 10 else { continue }
      let token = old.source(NSRange(location: i, length: 1))
      let spelling = line.substring(with: NSRange(location: span.location + token.location, length: token.length))
      restored.append((canonical.source(NSRange(location: j, length: 1)), spelling))
    }
    for (r, spelling) in restored.reversed() { encoded.replaceCharacters(in: r, with: spelling) }

    let spelling = encoded as String
    let at = NSRange(location: span.location + spot.lead.utf16.count, length: spelling.utf16.count)
    // A space keeps a final backslash off the pipe; an open empty last cell needs a closing pipe.
    for end in spot.tail.isEmpty ? ["", " ", " |"] : [spot.tail] {
      let replacement = spot.lead + spelling + end
      if ok(span, replacement, at) {
        let original = line.substring(with: span) as NSString
        let (a, b) = common(original, replacement as NSString)
        return (NSRange(location: span.location + a, length: original.length - a - b),
                (replacement as NSString).substring(with: NSRange(location: a, length: replacement.utf16.count - a - b)), at)
      }
    }
  }
  return nil
}

/// How many UTF-16 units `a` and `b` have in common at their start and at their end; never half a surrogate pair.
func common(_ a: NSString, _ b: NSString) -> (Int, Int) {
  let n = min(a.length, b.length)
  let high = { (c: unichar) in c & 0xFC00 == 0xD800 }, low = { (c: unichar) in c & 0xFC00 == 0xDC00 }
  var i = 0
  while i < n, a.character(at: i) == b.character(at: i) { i += 1 }
  if i > 0, high(a.character(at: i - 1)) { i -= 1 }
  var j = 0
  while j < n - i, a.character(at: a.length - 1 - j) == b.character(at: b.length - 1 - j) { j += 1 }
  if j > 0, low(a.character(at: a.length - j)) { j -= 1 }
  return (i, j)
}
/// Unit by unit: Swift's == takes é for e and an accent.
func same(_ a: String, _ b: String) -> Bool { a.utf16.elementsEqual(b.utf16) }
