// Writing a block of code (pure): what stands on its first line, and what ↩ behind that writes.
import Foundation

/// The line a block of code begins with.
struct Opening {
  var indent: String
  /// ``` or ~~~, three or more.
  var fence: String
  /// The language as it is written, and where in the text that is (nothing: where it would be).
  var lang: String, word: NSRange
  /// Where the line ends.
  var end: Int
}

extension ParsedText {
  /// nil: line `i` begins none (it ends one, is in one, is anything else).
  func opening(_ i: Int) -> Opening? {
    guard let b = lines[i].block.map({ blocks[$0] }), case .fence = b.kind, b.lines.lowerBound == i, let f = parseFenceOpen(string, in: lineRange(i)) else { return nil }
    let r = lineRange(i), end = NSMaxRange(r)
    var from = r.location
    while string.character(at: from) != f.char { from += 1 }
    var at = from + f.count
    while at < end, isJSSpace(string.character(at: at)) { at += 1 }
    // (its small letters may be more than those written)
    var to = at
    while to < end, string.character(at: to) != 0x60, !isJSSpace(string.character(at: to)) { to += 1 }
    let word = NSRange(location: at, length: to - at)
    return Opening(indent: string.substring(with: NSRange(location: r.location, length: from - r.location)), fence: string.substring(with: NSRange(location: from, length: f.count)), lang: string.substring(with: word), word: word, end: end)
  }

  /// How many fences have nothing that closes them: those of blocks that go on to the end, and, in blocks, lines that name a
  /// language as only a first line does (the block took the end that was theirs).
  private var unclosed: Int {
    var n = 0
    for b in blocks {
      guard case .fence = b.kind, let f = parseFenceOpen(string, in: lineRange(b.lines.lowerBound)) else { continue }
      if b.lines.count == 1 || lines[b.lines.upperBound - 1].kind != .fence { n += 1 }
      for i in b.lines.dropFirst() where lines[i].kind == .code { if let q = parseFenceOpen(string, in: lineRange(i)), q.char == f.char, q.count >= f.count, !q.lang.isEmpty { n += 1 } }
    }
    return n
  }
  /// Whether the block that begins at line `i` still wants its end. One that was there before (not `new`) only when nothing
  /// ends it: taken apart it would be worse than left. A new one may have taken the end of another: then with that line one more
  /// fence has none than without it, or what ends it began a block without it.
  func unended(_ i: Int, new: Bool) -> Bool {
    guard let b = lines[i].block.map({ blocks[$0] }) else { return false }
    let end = b.lines.upperBound - 1
    guard end > i, lines[end].kind == .fence else { return true }
    guard new else { return false }
    let r = lineRange(i)
    var q = self
    _ = q.replace(NSRange(location: r.location, length: r.length + 1), with: "")
    let with = unclosed, without = q.unclosed
    if with != without { return with > without }
    guard let c = q.lines[end - 1].block.map({ q.blocks[$0] }), case .fence = c.kind else { return false }
    return c.lines.lowerBound == end - 1 && c.lines.count > 1 && q.lines[c.lines.upperBound - 1].kind == .fence
  }

  /// ↩ at the end of a first line that wants its end: that is written too, the caret on the empty line between. `named`: written over
  /// what there is of the language; else, with none there, it gets `lang`. nil: ↩ is what it always is.
  func ending(_ r: NSRange, new: Bool, lang: String, named: String? = nil) -> TextEdit? {
    let i = lineIndex(at: r.location)
    guard r.length == 0, let o = opening(i), r.location == o.end, unended(i, new: new) else { return nil }
    let bare = o.lang.isEmpty && NSMaxRange(o.word) == o.end, name = named ?? (bare ? lang : "")
    let over = NSRange(location: name.isEmpty ? o.end : o.word.location, length: name.isEmpty ? 0 : o.end - o.word.location)
    return TextEdit(range: over, text: name + "\n\n" + o.indent + o.fence, selection: NSRange(location: over.location + name.utf16.count + 1, length: 0))
  }
}
