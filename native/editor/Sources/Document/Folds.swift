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
