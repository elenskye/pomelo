// What the text view holds isn't quite the text: a table is one attachment character there (its Markdown never reaches the
// layout). Everything else is the text as it is, so an offset only shifts by what the pieces before it leave out.
import Foundation

struct DisplayMap: Equatable {
  enum Kind: Equatable { case table }
  struct Piece: Equatable {
    /// Its lines in the text, without the last line's break.
    var source: NSRange
    var block: Int
  }
  private(set) var pieces: [Piece] = []

  init() {}
  init(_ p: ParsedText) {
    for (i, b) in p.blocks.enumerated() where b.kind == .table {
      let last = p.lineRange(b.lines.upperBound - 1)
      let from = p.starts[b.lines.lowerBound]
      pieces.append(Piece(source: NSRange(location: from, length: NSMaxRange(last) - from), block: i))
    }
  }

  /// Into the view; inside a piece: before it (`after`: behind it).
  func display(_ p: Int, after: Bool = false) -> Int {
    var cut = 0
    for q in pieces {
      if p <= q.source.location { break }
      if p < NSMaxRange(q.source) { return q.source.location - cut + (after ? 1 : 0) }
      cut += q.source.length - 1
    }
    return p - cut
  }
  func display(_ r: NSRange) -> NSRange {
    let a = display(r.location)
    return NSRange(location: a, length: max(0, display(NSMaxRange(r), after: r.length > 0) - a))
  }
  func source(_ d: Int) -> Int {
    var cut = 0
    for q in pieces {
      if d <= q.source.location - cut { break }
      cut += q.source.length - 1
    }
    return d + cut
  }
  func source(_ r: NSRange) -> NSRange {
    let a = source(r.location)
    return NSRange(location: a, length: source(NSMaxRange(r)) - a)
  }
  /// The piece whose character is at `d`.
  func piece(at d: Int) -> Piece? {
    var cut = 0
    for q in pieces {
      let at = q.source.location - cut
      if at == d { return q }
      if at > d { return nil }
      cut += q.source.length - 1
    }
    return nil
  }
}
