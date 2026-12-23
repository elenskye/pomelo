// What the text view holds isn't quite the text. Three kinds of piece stand for a stretch of it there, whose Markdown never
// reaches the layout: a table and a preview (a picture, a set-in note, a formula, a diagram nobody is writing in) are one
// attachment character each; a fold is no character at all (from the end of the folded line, its break too, to the end of
// the last line it hides: the break that is left ends the folded line). Everything else is the text as it is, so an offset
// only shifts by what the pieces before it leave out.
import Foundation

struct DisplayMap: Equatable {
  enum Kind: Equatable { case table, preview, fold }
  struct Piece: Equatable {
    var kind: Kind
    /// Without its last line's break.
    var source: NSRange
    var lines: Range<Int>
    /// How many characters it is in the view.
    var width: Int { kind == .fold ? 0 : 1 }
  }
  private(set) var pieces: [Piece] = []
  /// Of these the tables, in order (Tables has a grid for each).
  private(set) var tables: [Piece] = []
  /// How much shorter the view is than the text before piece i; one more: behind them all.
  private var cut = [0]

  init() {}
  /// `folds`: the lines folded, in order; `open`: the first lines of what shows its source though it could be a preview.
  init(_ p: ParsedText, folds: [Int] = [], open: Set<Int> = []) {
    func add(_ kind: Kind, _ lines: Range<Int>) {
      let from = kind == .fold ? NSMaxRange(p.lineRange(lines.lowerBound - 1)) : p.starts[lines.lowerBound]
      let q = Piece(kind: kind, source: NSRange(location: from, length: NSMaxRange(p.lineRange(lines.upperBound - 1)) - from), lines: lines)
      pieces.append(q)
      if kind == .table { tables.append(q) }
      cut.append(cut.last! + q.source.length - q.width)
    }
    var i = 0, f = 0
    let n = p.lines.count
    while i < n {
      while f < folds.count, folds[f] < i { f += 1 }
      if f < folds.count, folds[f] == i, let hidden = hiddenLines(p, i) {
        add(.fold, hidden)
        i = hidden.upperBound
      } else if let b = p.lines[i].block, p.blocks[b].kind == .table {
        add(.table, p.blocks[b].lines)
        i = p.blocks[b].lines.upperBound
      } else if let lines = previewLines(p, i) {
        if !open.contains(i) { add(.preview, lines) }
        i = lines.upperBound
      } else { i += 1 }
    }
  }

  /// How many of the pieces, from the first, `test` holds for.
  private func first(_ test: (Int) -> Bool) -> Int {
    var lo = 0, hi = pieces.count
    while lo < hi {
      let mid = (lo + hi) / 2
      if test(mid) { lo = mid + 1 } else { hi = mid }
    }
    return lo
  }
  /// Where piece i is in the view (a fold: the end of the line it is folded at).
  private func place(_ i: Int) -> Int { pieces[i].source.location - cut[i] }
  /// What the view has for this stretch of the text (whole lines, no part of a block).
  func text(_ s: NSString, _ from: Int, _ to: Int) -> NSString {
    let out = NSMutableString()
    var at = from, i = first { NSMaxRange(pieces[$0].source) <= from }
    while i < pieces.count, pieces[i].source.location < to {
      out.append(s.substring(with: NSRange(location: at, length: pieces[i].source.location - at)))
      if pieces[i].width == 1 { out.append("\u{FFFC}") }
      at = NSMaxRange(pieces[i].source)
      i += 1
    }
    out.append(s.substring(with: NSRange(location: at, length: to - at)))
    return out
  }
  /// How long the view's text is for a text this long.
  func shown(_ length: Int) -> Int { length - cut.last! }

  /// Into the view; inside a piece: before it (`after`: behind it).
  func display(_ p: Int, after: Bool = false) -> Int {
    let n = first { pieces[$0].source.location < p }
    guard n > 0 else { return p }
    let q = pieces[n - 1]
    return p < NSMaxRange(q.source) ? place(n - 1) + (after ? q.width : 0) : p - cut[n]
  }
  func display(_ r: NSRange) -> NSRange {
    let a = display(r.location)
    return NSRange(location: a, length: max(0, display(NSMaxRange(r), after: r.length > 0) - a))
  }
  /// Out of the view; where a fold is: before it.
  func source(_ d: Int) -> Int { d + cut[first { place($0) < d }] }
  func source(_ r: NSRange) -> NSRange {
    let a = source(r.location)
    return NSRange(location: a, length: source(NSMaxRange(r)) - a)
  }
  /// The piece whose character is at `d`.
  func piece(at d: Int) -> Piece? {
    let n = first { place($0) < d + 1 }
    return n > 0 && place(n - 1) == d && pieces[n - 1].width == 1 ? pieces[n - 1] : nil
  }
  /// The piece line `i` of the text is in.
  func piece(line i: Int) -> Piece? {
    let n = first { pieces[$0].lines.lowerBound <= i }
    return n > 0 && i < pieces[n - 1].lines.upperBound ? pieces[n - 1] : nil
  }
  func table(_ at: Int) -> Piece? { tables.first { $0.source.location == at } }
  /// The folds `r` of the text takes something out of.
  func folds(in r: NSRange) -> [Piece] { pieces.filter { $0.kind == .fold && $0.source.location < NSMaxRange(r) && NSMaxRange($0.source) > r.location } }
}

/// The lines a fold at line `i` hides: whole blocks, a table or a formula is never cut in two.
func hiddenLines(_ p: ParsedText, _ i: Int) -> Range<Int>? {
  guard let r = foldRange(p, line: i) else { return nil }
  let end = p.lines[r.upperBound - 1].block.map { p.blocks[$0].lines.upperBound } ?? 0
  return r.lowerBound..<max(r.upperBound, end)
}

/// The lines of what can be drawn in place of its source, line `i` being one of them. (What nobody has closed
/// yet reaches to the end of the article: that stays words.)
func previewLines(_ p: ParsedText, _ i: Int) -> Range<Int>? {
  switch p.lines[i].kind {
  case .image, .embed: return p.lines[i].quote == nil ? i..<i + 1 : nil
  case .math, .fence, .code:
    guard let b = p.lines[i].block else { return nil }
    let lines = p.blocks[b].lines
    switch p.blocks[b].kind {
    case .math:
      let a = p.string.substring(with: p.lineRange(lines.lowerBound)).trimmingCharacters(in: .whitespaces), b = p.string.substring(with: p.lineRange(lines.upperBound - 1)).trimmingCharacters(in: .whitespaces)
      return b.hasSuffix("$$") && (lines.count > 1 || a.utf16.count > 4) ? lines : nil
    case .fence(let lang): return lang == "mermaid" && lines.count > 1 && p.lines[lines.upperBound - 1].kind == .fence ? lines : nil
    default: return nil
    }
  default: return nil
  }
}
