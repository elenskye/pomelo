// What folds, and what a fold hides (rules: src/modules/articles/bear.ts `foldRange`, `markedFolds`). Which lines are folded
// is not here: that is the view's.
import Foundation

/// A line's heading level or list mark as folding reads them: from the whole line, Bear's fold mark too, so an empty one
/// (`# <!-- {"fold":true} -->`) still counts.
private func foldHead(_ p: ParsedText, _ i: Int) -> (heading: Int?, list: Bool) {
  let line = p.lines[i]
  if line.quote != nil { return (nil, false) }
  switch line.kind {
  case .heading, .list, .paragraph:
    if line.fold != nil {
      let r = p.lineRange(i)
      return (headingMark(p.string, in: r)?.level, parseListMark(p.string, lineStart: r.location, contentRange: r) != nil)
    }
    if case .heading(let level) = line.kind { return (level, false) }
    if case .list = line.kind { return (nil, true) }
    return (nil, false)
  default: return (nil, false)
  }
}

/// The lines a fold at `line` hides: a heading's up to the next one as big, a list item's deeper ones (blank lines between
/// them too, not those after the last; a table, a fence, a formula or a quote that starts among them whole). nil: nothing to
/// hide.
func foldRange(_ p: ParsedText, line: Int) -> Range<Int>? {
  let n = p.lines.count
  guard line >= 0, line < n else { return nil }
  let head = foldHead(p, line)
  if let level = head.heading {
    var j = line + 1
    while j < n, (foldHead(p, j).heading ?? 7) > level { j += 1 }
    return j > line + 1 ? (line + 1)..<j : nil
  }
  guard head.list else { return nil }
  let base = indentOf(p.string, in: p.lineRange(line))
  var last = line, j = line + 1
  while j < n {
    let r = p.lineRange(j)
    if !isAllJSSpace(p.string, in: r) {
      if indentOf(p.string, in: r) <= base { break }
      if let b = p.lines[j].block { j = p.blocks[b].lines.upperBound - 1 }
      last = j
    }
    j += 1
  }
  return last > line ? (line + 1)..<(last + 1) : nil
}

/// The lines Bear's mark says are folded (and that can be): shut when the article opens.
func markedFolds(_ p: ParsedText) -> [Int] {
  p.lines.indices.filter { p.lines[$0].fold != nil && foldRange(p, line: $0) != nil }
}

// Bear's mark ends the line it folds, and is never written behind, nor seen beside words.
extension ParsedText {
  /// Bear's fold mark behind line `i`'s words, with the one space it stands off by (more of them are the words'). nil: it
  /// has none, or nothing but that.
  func tail(_ i: Int) -> NSRange? {
    let l = lines[i], start = starts[i]
    guard let f = l.fold else { return nil }
    var at = f.location
    while isJSSpace(string.character(at: start + at)) { at += 1 }
    guard !isAllJSSpace(string, in: NSRange(location: start, length: at)) else { return nil }
    // (a mark without words is one only with the space behind it)
    let r = lineRange(i), head = headingMark(string, in: r)?.length ?? parseListMark(string, lineStart: start, contentRange: r)?.body ?? 0
    let from = max(at > f.location ? at - 1 : at, min(at, head))
    return NSRange(location: start + from, length: l.length - from)
  }
}

/// What else is to be written, in `now` (in order), when `pieces` made it of `was`: a line whose beginning is still there keeps
/// its mark, behind all that is on it now; one whose beginning and words are gone leaves none behind.
func tailsKept(_ was: ParsedText, _ pieces: [TableChange.Piece], _ now: ParsedText) -> [TextEdit] {
  let near = Set(pieces.flatMap { [was.lineIndex(at: $0.range.location), was.lineIndex(at: NSMaxRange($0.range))] }).filter { was.tail($0) != nil }.sorted()
  guard !near.isEmpty else { return [] }
  let pieces = pieces.map { q in
    // (from the end first: a space before the mark's own was typed before it)
    let old = was.string.substring(with: q.range) as NSString, new = q.text as NSString, n = min(old.length, new.length)
    let b = (0..<n).first { old.character(at: old.length - 1 - $0) != new.character(at: new.length - 1 - $0) } ?? n
    let a = (0..<n - b).first { old.character(at: $0) != new.character(at: $0) } ?? n - b
    return TableChange.Piece(range: NSRange(location: q.range.location + a, length: old.length - a - b), text: new.substring(with: NSRange(location: a, length: new.length - a - b)))
  }
  /// Where `x` is now: behind what was written right before it.
  func moved(_ x: Int) -> Int { pieces.reduce(x) { NSMaxRange($1.range) <= x ? $0 + $1.text.utf16.count - $1.range.length : $0 } }
  func taken(_ x: Int) -> Bool { pieces.contains { NSLocationInRange(x, $0.range) } }
  func blank(_ a: Int, _ b: Int) -> Bool { isAllJSSpace(now.string, in: NSRange(location: a, length: max(0, b - a))) }
  var out: [TextEdit] = [], kept = Set<Int>()
  func write(_ s: String, over r: NSRange) { if r.length > 0 || !s.isEmpty { out.append(TextEdit(range: r, text: s, selection: NSRange())) } }
  for i in near where !taken(was.starts[i]) {
    let t = was.tail(i)!, k = now.lineIndex(at: moved(was.starts[i])), end = now.starts[k] + now.lines[k].length
    // (partly written over: whoever did that means it)
    guard taken(t.location) == taken(NSMaxRange(t) - 1) else { continue }
    let there = taken(t.location) ? nil : NSRange(location: moved(t.location), length: t.length), mark = was.string.substring(with: t), stands = mark.first == "<"
    kept.insert(k)
    if let m = there, NSMaxRange(m) == end, m.location >= now.starts[k] {
      if blank(now.starts[k], m.location) { write("", over: m) }
      else if stands, pieces.contains(where: { NSMaxRange($0.range) == t.location && !$0.text.isEmpty }) { write(" ", over: NSRange(location: m.location, length: 0)) }
      continue
    }
    let mine = there.map { $0.location >= now.starts[k] && $0.location < end ? $0 : nil } ?? nil
    // (another's is there already: of a line that was joined to it)
    let done = now.lines[k].fold != nil || blank(now.starts[k], mine?.location ?? end) && blank(mine.map(NSMaxRange) ?? end, end)
    if let m = there, m.location < end { write("", over: m) }
    if !done { write(stands ? " " + mark : mark, over: NSRange(location: end, length: 0)) }
    if let m = there, m.location >= end { write("", over: m) }
  }
  for i in near where taken(was.starts[i]) {
    let t = was.tail(i)!, m = NSRange(location: moved(t.location), length: t.length), k = now.lineIndex(at: m.location)
    guard let q = pieces.first(where: { NSLocationInRange(was.starts[i], $0.range) && NSMaxRange($0.range) == t.location }), !kept.contains(k) else { continue }
    var folds = false
    switch now.lines[k].kind { case .heading, .list: folds = true; default: break }
    if q.range.location < was.starts[i] || !folds { write("", over: m) }
  }
  return out.sorted { $0.range.location < $1.range.location }
}
