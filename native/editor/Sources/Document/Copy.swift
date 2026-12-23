// What a copy holds: the Markdown of the selection, with the marks of what it starts or ends in the middle of made whole
// (「丙 丁」 of `**乙丙** 丁` is `**丙** 丁`); both ends in the same words: the words only. A letter made plain keeps its `\`.
// docs/editor/bear.md「结论 · 记号」
import Foundation

func copied(_ sel: NSRange, _ p: ParsedText) -> String {
  let c = copiedParts(sel, p), i = p.lineIndex(at: c.range.location)
  // (Bear's mark is its line's: of a part of that it isn't one)
  if let t = p.tail(i), c.range.location > p.starts[i], NSMaxRange(c.range) >= NSMaxRange(t), c.range.location <= t.location {
    return c.head + p.string.substring(with: NSRange(location: c.range.location, length: t.location - c.range.location)) + p.string.substring(with: NSRange(location: NSMaxRange(t), length: NSMaxRange(c.range) - NSMaxRange(t))) + c.tail
  }
  return c.head + p.string.substring(with: c.range) + c.tail
}
/// The marks added before it, what is taken of the text, the marks added behind.
func copiedParts(_ sel: NSRange, _ p: ParsedText) -> (head: String, range: NSRange, tail: String) {
  guard sel.length > 0 else { return ("", sel, "") }
  let a = p.lineIndex(at: sel.location), b = p.lineIndex(at: NSMaxRange(sel))
  var from = sel.location, to = NSMaxRange(sel)
  var head = "", tail = ""
  func marks(_ xs: [Inline], _ base: Int, start: Bool) {
    // between a `\` and its letter: with it from the start (unless that letter is all there is), without it at the end
    if let x = xs.first(where: { $0.isEscape && base + $0.content.location == (start ? sel.location : NSMaxRange(sel)) }) {
      let lo = base + x.range.location
      if !start { to = lo } else if NSMaxRange(sel) > lo + 2 { from = lo }
      return
    }
    for x in xs where x.marks.count == 2 && x.marks[0].location == x.range.location {
      let at = start ? sel.location : NSMaxRange(sel)
      let lo = base + x.range.location, hi = base + NSMaxRange(x.range)
      guard at > lo, at < hi else { continue }
      let words = NSRange(location: base + x.content.location, length: x.content.length)
      let other = start ? NSMaxRange(sel) : sel.location
      // the other end in the same words: only the words
      if other >= words.location, other <= NSMaxRange(words), at >= words.location, at <= NSMaxRange(words) { return marks(x.children, base, start: start) }
      let open = p.string.substring(with: NSRange(location: base + x.marks[0].location, length: x.marks[0].length))
      let close = p.string.substring(with: NSRange(location: base + x.marks[1].location, length: x.marks[1].length))
      if start {
        if at <= words.location { from = min(from, lo); return }       // in its opening mark: from its start
        if at >= NSMaxRange(words) { from = max(from, hi); return }     // only (part of) its closing mark: none of it
        head += open
      } else {
        if at >= NSMaxRange(words) { to = max(to, hi); return }
        if at <= words.location { to = min(to, lo); return }
        tail = close + tail
      }
      return marks(x.children, base, start: start)
    }
  }
  marks(p.lines[a].inlines, p.starts[a], start: true)
  marks(p.lines[b].inlines, p.starts[b], start: false)
  return (head, NSRange(location: from, length: max(0, to - from)), tail)
}
