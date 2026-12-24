// The inline constructs of a line, found in one pass: src/modules/articles/scan.ts, the same names (its start says what the
// rules are and why nothing may walk to the line's end twice; src-tauri/src/modules/articles/scan.rs is the third).
// scripts/editor-parity.mjs holds them together. Works on a buffer of UTF-16, of which only [lo, hi) exists for it.
import Foundation

struct Found {
  enum Kind { case escape, code, math, image, wiki, footnote, link, bold, strike, highlight, italic, underline, autolink, icon, tag, url }
  var kind: Kind
  /// The whole of it, and its words: [a, b) and [s, e).
  var a: Int, b: Int, s: Int, e: Int
  /// Where a picture's or link's address ends (it starts at `e + 2`).
  var to = 0
}

private let highlightPatches: [[unichar]] = ["🟢", "🔴", "🔵", "🟡", "🟣"].map { Array($0.utf16) }

/// Whether a `<br>` (`<br >`, `<br/>`, `<br />`, any case) starts at `p`; `at`: a letter, 0 outside.
@inline(__always)
func isBreak(_ p: Int, _ at: (Int) -> unichar) -> Bool {
  guard at(p) == 0x3C, at(p + 1) | 0x20 == 0x62, at(p + 2) | 0x20 == 0x72 else { return false }
  var q = p + 3
  if at(q) == 0x20 { q += 1 }
  if at(q) == 0x2F { q += 1 }
  return at(q) == 0x3E
}

/// The letters a scan reads.
private struct Letters {
  let t: UnsafeBufferPointer<unichar>
  let lo: Int, hi: Int

  /// A letter, 0 outside.
  @inline(__always) func at(_ p: Int) -> unichar { p < hi && p >= lo ? t[p] : 0 }
  @inline(__always) func space(_ p: Int) -> Bool { p < hi && p >= lo && isJSSpace(t[p]) }
  func starts(_ p: Int, _ s: StaticString) -> Bool {
    let n = s.utf8CodeUnitCount
    guard p + n <= hi else { return false }
    for k in 0..<n where t[p + k] != unichar(s.utf8Start[k]) { return false }
    return true
  }
  func breakAt(_ p: Int) -> Bool { isBreak(p, at) }
  /// Whether a backslash makes the punctuation at `p` plain.
  func escaped(_ p: Int) -> Bool {
    var n = p
    while n > lo, t[n - 1] == 0x5C { n -= 1 }
    return (p - n) % 2 == 1
  }
  func letter(_ p: Int) -> Bool {
    guard p < hi, p >= lo else { return false }
    let c = t[p]
    if c < 0x80 { return c >= 0x30 && c <= 0x39 || c >= 0x41 && c <= 0x5A || c == 0x5F || c >= 0x61 && c <= 0x7A }
    let u: UnicodeScalar?
    if c & 0xFC00 == 0xD800, at(p + 1) & 0xFC00 == 0xDC00 { u = UnicodeScalar(0x10000 + (UInt32(c & 0x3FF) << 10) + UInt32(at(p + 1) & 0x3FF)) } else { u = UnicodeScalar(c) }
    switch u?.properties.generalCategory {
    case .uppercaseLetter, .lowercaseLetter, .titlecaseLetter, .modifierLetter, .otherLetter, .decimalNumber, .letterNumber, .otherNumber: return true
    default: return false
    }
  }
  func letterBefore(_ p: Int) -> Bool { letter(p - 1 > lo && at(p - 1) & 0xFC00 == 0xDC00 ? p - 2 : p - 1) }

  /// A mark's partner at `p`: not plain, a word right before it.
  @inline(__always) func partner(_ p: Int, _ c: unichar) -> Bool { t[p] == c && p > lo && !isJSSpace(t[p - 1]) && !escaped(p) }
}

struct Scan {
  private let x: Letters
  private let cell: Bool
  private var t: UnsafeBufferPointer<unichar> { x.t }
  private var lo: Int { x.lo }
  private var hi: Int { x.hi }

  init(_ t: UnsafeBufferPointer<unichar>, _ lo: Int, _ hi: Int, cell: Bool) { (x, self.cell) = (Letters(t: t, lo: lo, hi: hi), cell) }

  @inline(__always) private func at(_ p: Int) -> unichar { x.at(p) }
  @inline(__always) private func space(_ p: Int) -> Bool { x.space(p) }
  @inline(__always) private func escaped(_ p: Int) -> Bool { x.escaped(p) }

  // ---------- what was looked for ahead ----------

  /// The first place from `q` on that fits, remembered.
  private struct Next {
    var from = -1, at = -1
    @inline(__always) mutating func find(_ q: Int, _ x: Letters, _ fits: (Letters, Int) -> Bool) -> Int {
      if q >= from, q <= at { return at }
      let known = q < from ? from : -1
      var p = q
      while p < x.hi, p != known, !fits(x, p) { p += 1 }
      if p == known { return at }
      if known < 0 { (from, at) = (q, p) }
      return p
    }
  }
  private var stops = Next(), stars = Next(), star = Next(), bars = Next(), bar = Next(), tildes = Next(), tilde = Next(), equals = Next(), dollar = Next()
  private var bracket = Next(), label = Next(), noted = Next(), angle = Next()
  /// The runs of backticks that can close code, by how many they are; the next to look at of each.
  private var runs: [Int: (at: [Int], k: Int)]?
  /// A walk after an address's end that found none: one starting inside it finds none either.
  private var dead = 0..<0

  /// U+2028 …: nothing but a label goes past it.
  private mutating func stop(_ q: Int) -> Int { stops.find(q, x) { isJSLineTerminator($0.t[$1]) } }
  private mutating func twice(_ c: unichar, _ q: Int) -> Int {
    switch c {
    case 0x2A: return stars.find(q, x) { $0.partner($1, c) && $0.at($1 + 1) == c }
    case 0x5F: return bars.find(q, x) { $0.partner($1, c) && $0.at($1 + 1) == c }
    case 0x7E: return tildes.find(q, x) { $0.partner($1, c) && $0.at($1 + 1) == c }
    default: return equals.find(q, x) { $0.partner($1, c) && $0.at($1 + 1) == c }
    }
  }

  /// Just after a `](`: where the address ends and where the link does. `whole`: the link must end there.
  mutating func address(_ f: Int, whole: Int? = nil) -> (to: Int, end: Int)? {
    if dead.contains(f) { return nil }
    func ok(_ end: Int) -> Bool { whole == nil || end == whole }
    var i = f, pair = -1, run = -1
    while i < hi {
      let c = t[i]
      if c == 0x29 { break }
      if i >= run, isJSSpace(c) {
        run = i + 1
        while space(run) { run += 1 }
        if at(run) == 0x22 {
          var close = run + 1
          while close < hi, t[close] != 0x22 { close += 1 }
          if at(close + 1) == 0x29, ok(close + 2) { return (i, close + 2) }
        }
      }
      if c == 0x20 || c == 0x09 || c == 0x0A { break }
      if c == 0x28 {
        var j = i + 1
        while j < hi, t[j] != 0x28, t[j] != 0x29, t[j] != 0x20, t[j] != 0x09, t[j] != 0x0A { j += 1 }
        if at(j) == 0x29 { (i, pair) = (j, j) }
      }
      i += 1
    }
    if at(i) == 0x29, ok(i + 1) { return (i, i + 1) }
    // else the last pair's `)` was the link's own
    if pair >= 0, ok(pair + 1) { return (pair, pair + 1) }
    if whole == nil { dead = f..<(i + 1) }
    return nil
  }

  /// The backticks at `i`: how many they are (0: they can open nothing), where the words of the code they open end.
  private mutating func code(_ i: Int) -> (n: Int, e: Int?) {
    if at(i - 1) == 0x60, !escaped(i - 1) { return (0, nil) }
    var s = i
    while at(s) == 0x60 { s += 1 }
    if runs == nil {
      var all: [Int: (at: [Int], k: Int)] = [:], p = i
      while p < hi {
        if t[p] != 0x60 { p += 1; continue }
        var q = p + 1
        while at(q) == 0x60 { q += 1 }
        let from = cell && escaped(p) ? p + 1 : p
        if q > from { all[q - from, default: ([], 0)].at.append(from) }
        p = q
      }
      runs = all
    }
    guard var l = runs![s - i] else { return (s - i, nil) }
    while l.k < l.at.count, l.at[l.k] < s { l.k += 1 }
    runs![s - i]!.k = l.k
    guard l.k < l.at.count, l.at[l.k] < stop(s) else { return (s - i, nil) }
    return (s - i, l.at[l.k])
  }

  // ---------- one construct ----------

  /// `[words](address)` whose words start at `s`.
  private mutating func link(_ kind: Found.Kind, _ a: Int, _ s: Int) -> Found? {
    let e = label.find(s, x) { $0.t[$1] == 0x5D && !$0.escaped($1) }
    guard at(e + 1) == 0x28, let r = address(e + 2) else { return nil }
    return Found(kind: kind, a: a, b: r.end, s: s, e: e, to: r.to)
  }
  /// Words from `s` up to the partner at `e`, `m` letters long.
  private mutating func pair(_ kind: Found.Kind, _ a: Int, _ s: Int, _ e: Int, _ m: Int) -> Found? {
    e < hi && e < stop(s) ? Found(kind: kind, a: a, b: e + m, s: s, e: e) : nil
  }

  private mutating func one(_ i: Int, _ c: unichar) -> Found? {
    let d = at(i + 1)
    switch c {
    case 0x5C: // \
      return isASCIIPunct(d) && !(cell && x.breakAt(i + 1)) ? Found(kind: .escape, a: i, b: i + 2, s: i + 1, e: i + 2) : nil
    case 0x60: // `
      let r = code(i)
      return r.e.map { Found(kind: .code, a: i, b: $0 + r.n, s: i + r.n, e: $0) }
    case 0x24: // $
      guard i + 1 < hi, !space(i + 1) else { return nil }
      let e = dollar.find(i + 1, x) { $0.t[$1] == 0x24 && !$0.escaped($1) }
      return e < hi && e > i + 1 && !space(e - 1) && !(at(e + 1) >= 0x30 && at(e + 1) <= 0x39) ? Found(kind: .math, a: i, b: e + 1, s: i + 1, e: e) : nil
    case 0x21: // !
      return d == 0x5B ? link(.image, i, i + 2) : nil
    case 0x5B: // [
      if d == 0x5B {
        let e = bracket.find(i + 2, x) { $0.t[$1] == 0x5D && !$0.escaped($1) }
        if e > i + 2, at(e + 1) == 0x5D { return Found(kind: .wiki, a: i, b: e + 2, s: i + 2, e: e) }
      } else if d == 0x5E {
        let e = noted.find(i + 2, x) { $0.t[$1] == 0x5D || isJSSpace($0.t[$1]) }
        if e > i + 2, at(e) == 0x5D { return Found(kind: .footnote, a: i, b: e + 1, s: i + 2, e: e) }
      }
      return link(.link, i, i + 1)
    case 0x2A, 0x5F, 0x7E, 0x3D: // * _ ~ =
      if d == c, i + 2 < hi, !space(i + 2) {
        let kind: Found.Kind = c == 0x7E ? .strike : c == 0x3D ? .highlight : .bold
        // a highlight's colour is its mark, if there are words after it
        if c == 0x3D, highlightPatches.contains(where: { at(i + 2) == $0[0] && at(i + 3) == $0[1] }), i + 4 < hi, let f = pair(kind, i, i + 4, twice(c, i + 5), 2) { return f }
        if let f = pair(kind, i, i + 2, twice(c, i + 3), 2) { return f }
      }
      guard c != 0x3D, i + 1 < hi, !space(i + 1) else { return nil }
      if c == 0x5F { return x.letterBefore(i) ? nil : pair(.italic, i, i + 1, bar.find(i + 2, x) { $0.partner($1, c) && !$0.letter($1 + 1) }, 1) }
      if d == c { return nil }
      if c == 0x2A { return pair(.italic, i, i + 1, star.find(i + 2, x) { $0.partner($1, c) && $0.at($1 + 1) != c && !($0.t[$1 - 1] == c && !$0.escaped($1 - 1)) }, 1) }
      if at(i - 1) == c { return nil }
      let e = tilde.find(i + 1, x) { $0.t[$1] == c && !$0.escaped($1) }
      return e < hi && !space(e - 1) && at(e + 1) != c ? Found(kind: .underline, a: i, b: e + 1, s: i + 1, e: e) : nil
    case 0x3C: // <
      let m = x.starts(i + 1, "https://") ? 8 : x.starts(i + 1, "http://") ? 7 : 0
      guard m > 0 else { return nil }
      let e = angle.find(i + 1 + m, x) { $0.t[$1] == 0x3E || $0.t[$1] == 0x3C || isJSSpace($0.t[$1]) }
      return e > i + 1 + m && at(e) == 0x3E ? Found(kind: .autolink, a: i, b: e + 1, s: i + 1, e: e) : nil
    case 0x3A: // :
      guard x.starts(i, ":pm-") else { return nil }
      var e = i + 4
      while at(e) >= 0x61 && at(e) <= 0x7A || at(e) >= 0x30 && at(e) <= 0x39 || at(e) == 0x2D { e += 1 }
      return e > i + 4 && at(e) == 0x3A ? Found(kind: .icon, a: i, b: e + 1, s: i + 4, e: e) : nil
    case 0x23: // #
      guard i == lo || space(i - 1) else { return nil }
      var e = i + 1
      while e < hi, t[e] != 0x23, !isJSSpace(t[e]), !(cell && x.breakAt(e)) { e += 1 }
      return e > i + 1 ? Found(kind: .tag, a: i, b: e, s: i + 1, e: e) : nil
    case 0x68, 0x77: // h w
      let m = c == 0x77 ? (x.starts(i, "www.") ? 4 : 0) : x.starts(i, "https://") ? 8 : x.starts(i, "http://") ? 7 : 0
      guard m > 0, at(i - 1) != 0x2F, !(at(i - 1) < 0x80 && x.letter(i - 1)) else { return nil }
      var e = i + m
      while e < hi, !endsURL(t[e]) { e += 1 }
      return e > i + m ? Found(kind: .url, a: i, b: e, s: i, e: e) : nil
    default: return nil
    }
  }
  private func endsURL(_ c: unichar) -> Bool {
    switch c {
    case 0x3C, 0x3E, 0x22, 0x27, 0xFF0C, 0x3002, 0xFF1B, 0xFF01, 0xFF1F, 0x3001, 0xFF09, 0x3011, 0x300D, 0x300F: return true // <>"'，。；！？、）】」』
    default: return isJSSpace(c)
    }
  }

  mutating func all() -> [Found] {
    var out: [Found] = [], i = lo
    while i < hi {
      let c = t[i]
      if c < 0x80, let f = one(i, c) { out.append(f); i = f.b } else { i += 1 }
    }
    return out
  }

  /// A line that is only a picture (no white space around it): where its words and its address end.
  mutating func imageOnly() -> (words: Int, to: Int)? {
    guard at(lo) == 0x21, at(lo + 1) == 0x5B else { return nil }
    let e = label.find(lo + 2, x) { $0.t[$1] == 0x5D && !$0.escaped($1) }
    guard at(e + 1) == 0x28, let r = address(e + 2, whole: hi), r.to > e + 2 else { return nil }
    return (e, r.to)
  }
}
