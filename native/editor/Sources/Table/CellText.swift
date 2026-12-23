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
    var code = false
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
          at.append(odd ? n - 1 : n)
          out += next == 0x7C ? "|" : "`"
          if next == 0x60, !odd { code.toggle() }
          i = n + 1
        } else {
          for k in i..<n { at.append(k); out += "\\" }
          i = n
        }
      } else if c == 0x3C, !code, let r = Self.breakLength(s, i) {
        at.append(i)
        out += "\n"
        i += r
      } else {
        if c == 0x60 { code.toggle() }
        let r = s.rangeOfComposedCharacterSequence(at: i)
        for k in 0..<r.length { at.append(i + k) }
        out += s.substring(with: r)
        i = NSMaxRange(r)
      }
    }
    at.append(s.length)
    (words, self.at) = (out, at)
  }

  /// `<br>`, `<br/>`, `<br />`, any case.
  private static func breakLength(_ s: NSString, _ i: Int) -> Int? {
    for t in ["<br>", "<br/>", "<br />"] where i + t.utf16.count <= s.length && s.substring(with: NSRange(location: i, length: t.utf16.count)).lowercased() == t { return t.utf16.count }
    return nil
  }
  /// A few words typed into a cell, as they are written.
  static func written(_ words: String) -> String {
    lines(words).replacingOccurrences(of: "|", with: "\\|").replacingOccurrences(of: "\n", with: "<br>")
  }
  /// A whole cell's words: what `init` reads back as the same, whatever is in them.
  static func whole(_ words: String) -> String {
    let u = Array(lines(words).utf16)
    // backticks that close no code: the one left over, one with a line break before the next (`<br>` in code is no break)
    let ticks = u.indices.filter { u[$0] == 0x60 }
    var alone: Set<Int> = [], t = 0
    while t < ticks.count {
      if t + 1 < ticks.count, !u[ticks[t]..<ticks[t + 1]].contains(0x0A) { t += 2 } else { alone.insert(ticks[t]); t += 1 }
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
    lead = (closed ? "" : "|") + String(repeating: "  |", count: column - all.count) + " "
    tail = " |"
  }
}

/// It has a backtick with no partner: whatever pipe comes after it is code.
func opensCode(_ s: NSString) -> Bool {
  var code = false, i = 0
  while i < s.length {
    let c = s.character(at: i)
    if c == 0x60 { code.toggle() }
    i += c == 0x5C ? 2 : 1
  }
  return code
}

/// `gone` of a cell's words became `put`, the cell now reads `words`: what to write in its row's line, and where its words
/// are then. The other cells must stay what they were; nil when no way of writing it does that.
func cellWrite(_ line: NSString, _ column: Int, span: NSRange, gone: NSRange, put: String, words: String) -> (range: NSRange, text: String, span: NSRange)? {
  let was = cells(line)
  let spot = CellSpot(line, column)
  let reads = Array(CellText(CellText.lines(words).replacingOccurrences(of: "\\", with: "/").replacingOccurrences(of: "`", with: "'").replacingOccurrences(of: "|", with: "/")).words.utf16).count
  func ok(_ range: NSRange, _ text: String, _ s: NSRange, exact: Bool = true) -> Bool {
    let new = line.replacingCharacters(in: range, with: text) as NSString
    let now = cells(new)
    guard now.count == max(was.count, column + 1), now[column].location <= s.location, NSMaxRange(s) <= NSMaxRange(now[column]) else { return false }
    if opensCode(new.substring(with: s) as NSString) { return false }
    // the pipe that closed it still does
    if column < was.count {
      let had = line.length - NSMaxRange(was[column]), has = new.length - NSMaxRange(now[column])
      guard has == had || had == 0 && has == 1 else { return false }
    }
    for i in was.indices where i != column { if new.substring(with: now[i]) != line.substring(with: was[i]) { return false } }
    return !exact || CellText(new.substring(with: s)).words.utf16.count == reads
  }
  let piece = CellText.written(put), all = CellText.whole(words)
  let grown = NSRange(location: span.location, length: span.length - gone.length + piece.utf16.count)
  if spot.tail.isEmpty, ok(gone, piece, grown) { return (gone, piece, grown) }
  let at = NSRange(location: span.location + spot.lead.utf16.count, length: all.utf16.count)
  // (a space keeps a last backslash off the pipe; the last cell of a row left open closes when it is emptied)
  for exact in [true, false] {
    for end in spot.tail.isEmpty ? ["", " ", " |"] : [spot.tail] {
      let text = spot.lead + all + end
      if ok(span, text, at, exact: exact) { return (span, text, at) }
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
