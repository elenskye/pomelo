// List and quote editing rules (pure functions on UTF-16 NSString): renumbering (matching src/shared/editor/lists.ts
// `renumberEdit` / `map` verbatim), ↩ continuation and outdent/exit, ⇧↩ plain newline, Tab / ⇧Tab indent, and ⌫
// marker / indent deletion (docs/editor/bear.md「列表」, src/modules/articles/bear.ts, LiveText.tsx).
// Never splits the whole document: scans fences/blocks line-by-line without allocating an array of all lines, and only
// inspects lines around the selection / touched list.
import Foundation

/// One edit: replace `range` with `text`, then set the selection (in post-edit coordinates).
struct TextEdit: Equatable { var range: NSRange; var text: String; var selection: NSRange }

/// An edit wrote these digits themselves, or ends between them (`changed`: where, afterwards): they stay as they came, `1` typed
/// before `3. x` is `13. x`. The list's next edit numbers them like the others.
func inNumber(_ digits: NSRange, _ changed: NSRange) -> Bool {
  func splits(_ at: Int) -> Bool { digits.location < at && at < NSMaxRange(digits) }
  return splits(changed.location) || splits(NSMaxRange(changed)) || changed.length > 0 && changed == digits
}

/// Ordered-list number rewrites in `after` for the lists touched by `changed` (post-edit coordinates, front to back,
/// non-overlapping); empty when nothing changes. `selection` is unused (zero).
/// `plain`: the line there is a formula's, whatever it looks like.
func renumbering(_ after: NSString, changed: NSRange, plain: (Int) -> Bool = { _ in false }) -> [TextEdit] {
  let len = after.length
  let from = min(max(0, changed.location), len)
  let to = min(max(from, NSMaxRange(changed)), len)
  let lineA = lineRange(in: after, at: from)
  let lineB = to == from ? lineA : lineRange(in: after, at: to)

  // Fast exit: nothing list-like at or next to the change means no list was touched (lists.ts `ITEM_LIKE`).
  var probe = lineA.location > 0 ? lineRange(in: after, at: lineA.location - 1) : lineA
  let probeEnd = NSMaxRange(lineB) < len ? lineRange(in: after, at: NSMaxRange(lineB) + 1).location : lineB.location
  var near = false
  while true {
    if matchItemLike(after, probe) { near = true; break }
    if probe.location >= probeEnd || NSMaxRange(probe) >= len { break }
    probe = nextLine(in: after, after: probe)
  }
  if !near { return [] }

  // Walk from the top up to `lineA` tracking fence state (lists.ts `FENCE`) and the start of the contiguous non-text
  // run right above `lineA` so we find `s` in a single forward pass with O(1) memory.
  var openFence: ListFence? = nil
  var runStartOffset: Int? = nil
  var runStartFence: ListFence? = nil
  var cur = lineRange(in: after, at: 0)
  while cur.location < lineA.location {
    let fenceBefore = openFence
    let fenced = max(advanceListFence(after, cur, &openFence), plain(cur.location) ? 1 : 0)
    if isListTextLine(after, cur, fenced: fenced) {
      runStartOffset = nil
      runStartFence = nil
    } else if runStartOffset == nil {
      runStartOffset = cur.location
      runStartFence = fenceBefore
    }
    cur = nextLine(in: after, after: cur)
  }

  // Decide the start line `s` and the fence state entering `s`.
  let fenceBeforeA = openFence
  var probeFenceA = openFence
  let fencedA = max(advanceListFence(after, lineA, &probeFenceA), plain(lineA.location) ? 1 : 0)
  let isTextA = isListTextLine(after, lineA, fenced: fencedA)
  let startOffset: Int
  var walkFence: ListFence?
  if !isTextA, let rs = runStartOffset {
    startOffset = rs
    walkFence = runStartFence
  } else {
    startOffset = lineA.location
    walkFence = fenceBeforeA
  }

  // Collect rows from `s` through `e`: through `lineB`, and past `lineB` while `!isText` (if `!isText(b)`).
  var rows: [RenumberRow] = []
  var r = lineRange(in: after, at: startOffset)
  while true {
    let fenced = max(advanceListFence(after, r, &walkFence), plain(r.location) ? 1 : 0)
    let row = makeRenumberRow(after, r, fenced: fenced)
    let isText = !row.item && row.text
    if r.location > lineB.location && isText { break }
    rows.append(row)
    if r.location == lineB.location && isText { break }
    if NSMaxRange(r) >= len { break }
    r = nextLine(in: after, after: r)
  }

  // Compute desired numbers per level (lists.ts `count`).
  var stack: [(indent: Int, next: Int?)] = []
  var edits: [TextEdit] = []
  let zero = NSRange(location: 0, length: 0)
  for row in rows {
    if !row.item {
      if row.text { stack.removeAll(keepingCapacity: true) }
      continue
    }
    while let last = stack.last, last.indent > row.indent { stack.removeLast() }
    let same = stack.last?.indent == row.indent
    let want: Int?
    if same, let num = row.num, let next = stack[stack.count - 1].next {
      want = next
      stack[stack.count - 1].next = next + 1
      if next != num {
        edits.append(TextEdit(range: NSRange(location: row.lineStart + row.at, length: row.len), text: String(next), selection: zero))
      }
      continue
    }
    if same { stack.removeLast() }
    if let num = row.num {
      want = stack.isEmpty ? num : 1
    } else {
      want = nil
    }
    stack.append((indent: row.indent, next: want.map { $0 + 1 }))
    if let num = row.num, let w = want, w != num {
      edits.append(TextEdit(range: NSRange(location: row.lineStart + row.at, length: row.len), text: String(w), selection: zero))
    }
  }
  return edits
}

/// Maps `position` past `edits` (lists.ts `map`).
func moved(_ position: Int, by edits: [TextEdit]) -> Int {
  var shift = 0
  for edit in edits {
    let at = edit.range.location
    let len = edit.range.length
    let newLen = edit.text.utf16.count
    if position <= at { break }
    if position < at + len { return at + shift + min(position - at, newLen) }
    shift += newLen - len
  }
  return position + shift
}
func moved(_ r: NSRange, by edits: [TextEdit]) -> NSRange {
  let a = moved(r.location, by: edits)
  return NSRange(location: a, length: moved(NSMaxRange(r), by: edits) - a)
}

/// ↩: continues list items and quotes; outdents/exits empty items; plain newline with a selection, before/inside a
/// marker, or inside a code fence, $$ math block, or table.
func newline(_ text: NSString, _ selection: NSRange) -> TextEdit {
  let sel = clamped(selection, in: text)
  if sel.length > 0 { return plainNewline(text, sel) }
  let caret = sel.location
  let line = lineRange(in: text, at: caret)
  let col = caret - line.location

  if let li = matchItem(text, line) {
    if col < li.bodyStart { return plainNewline(text, sel) }
    if isProtectedLine(text, lineStart: line.location) { return plainNewline(text, sel) }
    if !li.empty {
      let indent = text.substring(with: NSRange(location: line.location, length: li.indentLen))
      let nextMark: String
      if let num = li.number {
        nextMark = "\(num + 1)\(UnicodeScalar(li.punct)!)"
      } else {
        nextMark = text.substring(with: NSRange(location: line.location + li.indentLen, length: li.markerLen))
      }
      let space = text.substring(with: NSRange(location: line.location + li.indentLen + li.markerLen, length: li.spaceLen))
      let task = li.hasTask ? "[ ] " : ""
      let insert = "\n" + indent + nextMark + space + task
      return TextEdit(range: NSRange(location: caret, length: 0), text: insert, selection: NSRange(location: caret + insert.utf16.count, length: 0))
    }
    // Empty list item: outdent one level if indented (2 spaces or 1 tab); outermost clears the marker and ends the list.
    let drop = emptyItemOutdent(text, lineStart: line.location, indentLen: li.indentLen)
    if drop > 0 {
      return TextEdit(range: NSRange(location: line.location, length: drop), text: "", selection: NSRange(location: caret - drop, length: 0))
    }
    return TextEdit(range: line, text: "", selection: NSRange(location: line.location, length: 0))
  }

  if let q = matchQuote(text, line) {
    if col < q.prefixLen { return plainNewline(text, sel) }
    if isProtectedLine(text, lineStart: line.location) { return plainNewline(text, sel) }
    if !q.empty {
      let prefix = text.substring(with: NSRange(location: line.location, length: q.prefixLen))
      let next = prefix.hasSuffix(" ") ? prefix : prefix + " "
      let insert = "\n" + next
      return TextEdit(range: NSRange(location: caret, length: 0), text: insert, selection: NSRange(location: caret + insert.utf16.count, length: 0))
    }
    return TextEdit(range: line, text: "", selection: NSRange(location: line.location, length: 0))
  }

  return plainNewline(text, sel)
}

/// ⇧↩: plain newline, top-aligned with no marker.
func plainNewline(_ text: NSString, _ selection: NSRange) -> TextEdit {
  let sel = clamped(selection, in: text)
  return TextEdit(range: sel, text: "\n", selection: NSRange(location: sel.location + 1, length: 0))
}

/// Tab / ⇧Tab: indents or outdents each selected list item (by 2 spaces, or removing 1 leading tab on ⇧Tab); does not
/// touch unselected children or non-list lines. Returns nil when no selected line is a list item.
func indent(_ text: NSString, _ selection: NSRange, out: Bool) -> TextEdit? {
  let sel = clamped(selection, in: text)
  let s = sel.location
  let e = NSMaxRange(sel)
  let firstLine = lineRange(in: text, at: s)
  let lastPos = (e > s && text.character(at: e - 1) == 0x0A) ? e - 1 : e
  let lastLine = lastPos == s ? firstLine : lineRange(in: text, at: lastPos)

  // Collect selected lines and check if any looks like a list item before scanning blocks from the top.
  var lines: [(range: NSRange, list: ListMatch?)] = []
  var anyList = false
  var cur = firstLine
  while true {
    let li = matchItem(text, cur)
    if li != nil { anyList = true }
    lines.append((cur, li))
    if cur.location >= lastLine.location || NSMaxRange(cur) >= text.length { break }
    cur = nextLine(in: text, after: cur)
  }
  if !anyList { return nil }

  // Filter out lines inside code fences, $$ math blocks, or tables.
  let protected = protectedLines(in: text, from: firstLine.location, through: lastLine.location)
  var touchedAny = false
  var changes: [(lineIndex: Int, at: Int, del: Int, ins: Int)] = []
  for idx in lines.indices {
    guard let li = lines[idx].list, !protected.contains(lines[idx].range.location) else { continue }
    touchedAny = true
    let at = lines[idx].range.location
    if out {
      let del = outdentCount(text, lineStart: at, indentLen: li.indentLen)
      if del > 0 { changes.append((idx, at, del, 0)) }
    } else {
      changes.append((idx, at, 0, 2))
    }
  }
  if !touchedAny { return nil }
  if changes.isEmpty {
    return TextEdit(range: NSRange(location: s, length: 0), text: "", selection: sel)
  }

  func mapPos(_ pos: Int) -> Int {
    var shift = 0
    for ch in changes {
      if ch.del > 0 {
        if pos <= ch.at { break }
        if pos < ch.at + ch.del { return ch.at + shift }
        shift -= ch.del
      } else {
        if pos < ch.at { break }
        shift += ch.ins
      }
    }
    return pos + shift
  }
  let newS = mapPos(s)
  let newE = mapPos(e)
  let newSel = NSRange(location: newS, length: max(0, newE - newS))

  // Single changed line: emit the minimal edit right at its start.
  if changes.count == 1 {
    let ch = changes[0]
    return TextEdit(range: NSRange(location: ch.at, length: ch.del), text: ch.ins > 0 ? "  " : "", selection: newSel)
  }

  // Multiple changed lines: one replacement spanning from the first changed line's start to the last changed line's end.
  let firstIdx = changes.first!.lineIndex
  let lastIdx = changes.last!.lineIndex
  let spanStart = lines[firstIdx].range.location
  let spanEnd = NSMaxRange(lines[lastIdx].range)
  var changeByLine: [Int: (del: Int, ins: Int)] = [:]
  for ch in changes { changeByLine[ch.lineIndex] = (ch.del, ch.ins) }

  var built = ""
  for idx in firstIdx...lastIdx {
    if idx > firstIdx { built.append("\n") }
    let r = lines[idx].range
    if let ch = changeByLine[idx] {
      if ch.ins > 0 { built.append("  ") }
      let bodyRange = NSRange(location: r.location + ch.del, length: r.length - ch.del)
      built.append(text.substring(with: bodyRange))
    } else {
      built.append(text.substring(with: r))
    }
  }
  return TextEdit(range: NSRange(location: spanStart, length: spanEnd - spanStart), text: built, selection: newSel)
}

/// ⌫: handles backspace at a list / quote marker (or on an empty item, or right after indentation on a plain line
/// left behind after stripping a marker). Returns nil to fall through to normal deletion.
func deleteAtMarker(_ text: NSString, _ caret: Int) -> TextEdit? {
  if caret <= 0 || caret > text.length { return nil }
  let line = lineRange(in: text, at: caret)
  let col = caret - line.location
  if col == 0 { return nil }

  if let li = matchItem(text, line) {
    if li.empty {
      if col < li.bodyStart { return nil }
      if isProtectedLine(text, lineStart: line.location) { return nil }
      // Empty item: remove both indent and marker in one step (Bear L09).
      return TextEdit(range: line, text: "", selection: NSRange(location: line.location, length: 0))
    }
    if col != li.bodyStart { return nil }
    if isProtectedLine(text, lineStart: line.location) { return nil }
    // Non-empty item: remove marker (+ space + optional task box), keeping leading indent (Bear L10 step 1).
    let start = line.location + li.indentLen
    return TextEdit(range: NSRange(location: start, length: li.bodyStart - li.indentLen), text: "", selection: NSRange(location: start, length: 0))
  }

  if let q = matchQuote(text, line) {
    if q.empty {
      if col < q.prefixLen { return nil }
      if isProtectedLine(text, lineStart: line.location) { return nil }
      if q.layerCount == 1 {
        return TextEdit(range: line, text: "", selection: NSRange(location: line.location, length: 0))
      }
      // Nested empty quote: strip one `> ` layer at a time.
      let start = line.location + q.lastLayerStart
      return TextEdit(range: NSRange(location: start, length: line.length - q.lastLayerStart), text: "", selection: NSRange(location: start, length: 0))
    }
    if col != q.prefixLen { return nil }
    if isProtectedLine(text, lineStart: line.location) { return nil }
    let start = line.location + q.lastLayerStart
    return TextEdit(range: NSRange(location: start, length: q.prefixLen - q.lastLayerStart), text: "", selection: NSRange(location: start, length: 0))
  }

  // Plain indented line (e.g. after stripping a list marker): when the caret sits right between leading indentation
  // and the line's words, delete the whole indentation in one step (Bear L10 step 2).
  var i = line.location
  let end = NSMaxRange(line)
  while i < end && isSpaceOrTab(text.character(at: i)) { i += 1 }
  let indentLen = i - line.location
  if indentLen > 0 && col == indentLen && !isAllWhitespace(text, from: i, to: end) {
    if isProtectedLine(text, lineStart: line.location) { return nil }
    return TextEdit(range: NSRange(location: line.location, length: indentLen), text: "", selection: NSRange(location: line.location, length: 0))
  }

  return nil
}

// MARK: - Line navigation & character helpers

private func clamped(_ range: NSRange, in text: NSString) -> NSRange {
  let loc = min(max(0, range.location), text.length)
  let len = min(max(0, range.length), text.length - loc)
  return NSRange(location: loc, length: len)
}

private func lineRange(in text: NSString, at pos: Int) -> NSRange {
  let p = min(max(0, pos), text.length)
  let prev = text.range(of: "\n", options: [.backwards, .literal], range: NSRange(location: 0, length: p))
  let start = prev.location == NSNotFound ? 0 : prev.location + 1
  let next = text.range(of: "\n", options: .literal, range: NSRange(location: p, length: text.length - p))
  let end = next.location == NSNotFound ? text.length : next.location
  return NSRange(location: start, length: end - start)
}

private func nextLine(in text: NSString, after line: NSRange) -> NSRange {
  let start = NSMaxRange(line) + 1
  if start >= text.length { return NSRange(location: text.length, length: 0) }
  let next = text.range(of: "\n", options: .literal, range: NSRange(location: start, length: text.length - start))
  let end = next.location == NSNotFound ? text.length : next.location
  return NSRange(location: start, length: end - start)
}

private func isSpaceOrTab(_ c: unichar) -> Bool { c == 0x20 || c == 0x09 }

private func isWhitespace(_ c: unichar) -> Bool {
  if c == 0x20 || c == 0x09 { return true }
  if c < 0x80 { return c == 0x0A || c == 0x0B || c == 0x0C || c == 0x0D }
  return c == 0x00A0 || c == 0x1680 || (c >= 0x2000 && c <= 0x200A) || c == 0x2028 || c == 0x2029 || c == 0x202F || c == 0x205F || c == 0x3000 || c == 0xFEFF
}

private func isAllWhitespace(_ text: NSString, from: Int, to: Int) -> Bool {
  var i = from
  while i < to {
    if !isWhitespace(text.character(at: i)) { return false }
    i += 1
  }
  return true
}

/// Spaces/tab to remove on ⇧Tab: 1 leading tab, or up to 2 leading spaces.
private func outdentCount(_ text: NSString, lineStart: Int, indentLen: Int) -> Int {
  if indentLen <= 0 { return 0 }
  if text.character(at: lineStart) == 0x09 { return 1 }
  var spaces = 0
  while spaces < 2 && spaces < indentLen && text.character(at: lineStart + spaces) == 0x20 { spaces += 1 }
  return spaces
}

/// Spaces/tab to remove on ↩ in an empty list item: 1 leading tab or 2 leading spaces (a single stray space is level 0).
private func emptyItemOutdent(_ text: NSString, lineStart: Int, indentLen: Int) -> Int {
  if indentLen <= 0 { return 0 }
  if text.character(at: lineStart) == 0x09 { return 1 }
  if indentLen >= 2 && text.character(at: lineStart) == 0x20 && text.character(at: lineStart + 1) == 0x20 { return 2 }
  return 0
}

// MARK: - Line matchers (consistent with bear.ts LIST, QUOTE, FENCE, TABLE_SEP and lists.ts NUM, ITEM_LIKE)

private struct ListMatch {
  var indentLen: Int
  var markerLen: Int
  var spaceLen: Int
  var hasTask: Bool
  var bodyStart: Int
  var empty: Bool
  var number: Int?
  var punct: unichar
  /// `lists.ts` NUM match (strictly `[ \t]*` indent before `\d{1,9}[.)]`).
  var listNum: Int?
  var numAt: Int
  var numLen: Int
}

private func matchList(_ text: NSString, _ line: NSRange) -> ListMatch? {
  let start = line.location
  let end = NSMaxRange(line)
  var i = start
  var asciiIndent = true
  while i < end {
    let c = text.character(at: i)
    if !isWhitespace(c) { break }
    if !isSpaceOrTab(c) { asciiIndent = false }
    i += 1
  }
  if i >= end { return nil }
  let indentLen = i - start
  let markerStart = i
  let c = text.character(at: i)
  var number: Int? = nil
  var punct: unichar = 0
  if c == 0x2D || c == 0x2A || c == 0x2B {
    i += 1
  } else if c >= 0x30 && c <= 0x39 {
    var val = 0
    while i < end {
      let d = text.character(at: i)
      if d >= 0x30 && d <= 0x39 {
        val = val * 10 + Int(d - 0x30)
        i += 1
        if i - markerStart > 9 { return nil }
      } else {
        break
      }
    }
    if i >= end { return nil }
    let p = text.character(at: i)
    if p != 0x2E && p != 0x29 { return nil }
    number = val
    punct = p
    i += 1
  } else {
    return nil
  }
  let markerLen = i - markerStart
  let spaceStart = i
  while i < end && isSpaceOrTab(text.character(at: i)) { i += 1 }
  if i == spaceStart { return nil }
  let spaceLen = i - spaceStart

  var hasTask = false
  if i + 3 < end && text.character(at: i) == 0x5B && text.character(at: i + 2) == 0x5D {
    let mid = text.character(at: i + 1)
    if (mid == 0x20 || mid == 0x78 || mid == 0x58) && isSpaceOrTab(text.character(at: i + 3)) {
      hasTask = true
      i += 4
      while i < end && isSpaceOrTab(text.character(at: i)) { i += 1 }
    }
  }
  let bodyStart = i - start
  let empty = isAllWhitespace(text, from: i, to: end)
  let listNum = asciiIndent ? number : nil
  return ListMatch(
    indentLen: indentLen,
    markerLen: markerLen,
    spaceLen: spaceLen,
    hasTask: hasTask,
    bodyStart: bodyStart,
    empty: empty,
    number: number,
    punct: punct,
    listNum: listNum,
    numAt: listNum != nil ? indentLen : 0,
    numLen: listNum != nil ? markerLen - 1 : 0
  )
}

/// An item to write in: `- - -` is a rule (bear.ts `lineKind`).
private func matchItem(_ text: NSString, _ line: NSRange) -> ListMatch? { isRule(text, in: line) ? nil : matchList(text, line) }

/// `lists.ts` `ITEM_LIKE`: `/^[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]/`.
private func matchItemLike(_ text: NSString, _ line: NSRange) -> Bool {
  let end = NSMaxRange(line)
  var i = line.location
  while i < end && isSpaceOrTab(text.character(at: i)) { i += 1 }
  if i >= end { return false }
  let c = text.character(at: i)
  if c == 0x2D || c == 0x2A || c == 0x2B {
    i += 1
  } else if c >= 0x30 && c <= 0x39 {
    let d0 = i
    while i < end {
      let d = text.character(at: i)
      if d >= 0x30 && d <= 0x39 {
        i += 1
        if i - d0 > 9 { return false }
      } else {
        break
      }
    }
    if i >= end { return false }
    let p = text.character(at: i)
    if p != 0x2E && p != 0x29 { return false }
    i += 1
  } else {
    return false
  }
  return i < end && isSpaceOrTab(text.character(at: i))
}

private struct QuoteMatch {
  var prefixLen: Int
  var lastLayerStart: Int
  var layerCount: Int
  var empty: Bool
}

/// `bear.ts` `QUOTE`: `/^(\s*(?:>[ \t]?)+)(.*)$/`.
private func matchQuote(_ text: NSString, _ line: NSRange) -> QuoteMatch? {
  let start = line.location
  let end = NSMaxRange(line)
  var i = start
  while i < end && isWhitespace(text.character(at: i)) { i += 1 }
  var lastLayer = -1
  var count = 0
  while i < end && text.character(at: i) == 0x3E {
    lastLayer = i - start
    count += 1
    i += 1
    if i < end && isSpaceOrTab(text.character(at: i)) { i += 1 }
  }
  if count == 0 { return nil }
  return QuoteMatch(prefixLen: i - start, lastLayerStart: lastLayer, layerCount: count, empty: isAllWhitespace(text, from: i, to: end))
}

/// `bear.ts` `TABLE_SEP`: `/^(?=.*(?:\||--))\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/`.
private func matchTableSep(_ text: NSString, _ line: NSRange) -> Bool {
  let end = NSMaxRange(line)
  var i = line.location
  while i < end && isWhitespace(text.character(at: i)) { i += 1 }
  var hasPipe = false
  var hasDoubleDash = false
  if i < end && text.character(at: i) == 0x7C {
    hasPipe = true
    i += 1
    while i < end && isWhitespace(text.character(at: i)) { i += 1 }
  }
  while true {
    if i < end && text.character(at: i) == 0x3A { i += 1 }
    let d0 = i
    while i < end && text.character(at: i) == 0x2D { i += 1 }
    if i == d0 { return false }
    if i - d0 >= 2 { hasDoubleDash = true }
    if i < end && text.character(at: i) == 0x3A { i += 1 }
    while i < end && isWhitespace(text.character(at: i)) { i += 1 }
    if i < end && text.character(at: i) == 0x7C {
      hasPipe = true
      i += 1
      while i < end && isWhitespace(text.character(at: i)) { i += 1 }
      if i == end { break }
      continue
    }
    break
  }
  return i == end && (hasPipe || hasDoubleDash)
}

// MARK: - Renumbering fence & row helpers (lists.ts)

private struct ListFence {
  var char: unichar
  var len: Int
  var indented: Bool
}

private struct RenumberRow {
  var lineStart: Int
  var item: Bool
  var text: Bool
  var indent: Int
  var num: Int?
  var at: Int
  var len: Int
}

/// Advances `lists.ts` fence state on `line` and returns `fenced`: 0 = outside, 1 = unindented fence, 2 = indented fence.
private func advanceListFence(_ text: NSString, _ line: NSRange, _ open: inout ListFence?) -> UInt8 {
  let end = NSMaxRange(line)
  var i = line.location
  while i < end && isSpaceOrTab(text.character(at: i)) { i += 1 }
  let indented = i > line.location
  var markChar: unichar = 0
  var markLen = 0
  if i < end {
    let c = text.character(at: i)
    if c == 0x60 || c == 0x7E {
      let m0 = i
      while i < end && text.character(at: i) == c { i += 1 }
      if i - m0 >= 3 { markChar = c; markLen = i - m0 }
    }
  }
  if let cur = open {
    let f: UInt8 = cur.indented ? 2 : 1
    if markLen > 0 && markChar == cur.char && markLen >= cur.len { open = nil }
    return f
  } else if markLen > 0 {
    open = ListFence(char: markChar, len: markLen, indented: indented)
    return indented ? 2 : 1
  }
  return 0
}

private func isListTextLine(_ text: NSString, _ line: NSRange, fenced: UInt8) -> Bool {
  if fenced != 0 { return fenced == 1 }
  if line.length == 0 { return false }
  if isSpaceOrTab(text.character(at: line.location)) { return false }
  if isAllWhitespace(text, from: line.location, to: NSMaxRange(line)) { return false }
  return matchList(text, line) == nil
}

private func makeRenumberRow(_ text: NSString, _ line: NSRange, fenced: UInt8) -> RenumberRow {
  if fenced != 0 {
    return RenumberRow(lineStart: line.location, item: false, text: fenced == 1, indent: 0, num: nil, at: 0, len: 0)
  }
  if isAllWhitespace(text, from: line.location, to: NSMaxRange(line)) {
    return RenumberRow(lineStart: line.location, item: false, text: false, indent: 0, num: nil, at: 0, len: 0)
  }
  if let li = matchList(text, line) {
    return RenumberRow(lineStart: line.location, item: true, text: false, indent: li.indentLen, num: li.listNum, at: li.numAt, len: li.numLen)
  }
  let plain = !isSpaceOrTab(text.character(at: line.location))
  return RenumberRow(lineStart: line.location, item: false, text: plain, indent: 0, num: nil, at: 0, len: 0)
}

// MARK: - Block protection scanner (code fences, $$ math blocks, tables; bear.ts `blocks`)

private func isProtectedLine(_ text: NSString, lineStart: Int) -> Bool {
  protectedLines(in: text, from: lineStart, through: lineStart).contains(lineStart)
}

/// Returns the start offsets of lines in `[from, through]` that sit inside a code fence, `$$` math block, or table.
private func protectedLines(in text: NSString, from: Int, through: Int) -> Set<Int> {
  var result: Set<Int> = []
  let len = text.length
  var cur = lineRange(in: text, at: 0)
  var noMathClose = false

  while cur.location <= through {
    let (tStart, tEnd) = trimmedBounds(text, cur)
    let tLen = tEnd - tStart

    // Code fence (bear.ts `FENCE`).
    if tLen >= 3 {
      let c = text.character(at: tStart)
      if c == 0x60 || c == 0x7E {
        var m = tStart
        while m < tEnd && text.character(at: m) == c { m += 1 }
        let markLen = m - tStart
        if markLen >= 3 {
          if cur.location >= from && cur.location <= through { result.insert(cur.location) }
          while NSMaxRange(cur) < len {
            cur = nextLine(in: text, after: cur)
            if cur.location >= from && cur.location <= through { result.insert(cur.location) }
            let (cs, ce) = trimmedBounds(text, cur)
            if ce - cs >= markLen {
              var k = cs
              while k < ce && text.character(at: k) == c { k += 1 }
              if k == ce { break }
            }
          }
          if NSMaxRange(cur) >= len { break }
          cur = nextLine(in: text, after: cur)
          continue
        }
      }
    }

    // Multi-line `$$` math block (bear.ts `blocks`).
    if !noMathClose && tLen >= 2 && text.character(at: tStart) == 0x24 && text.character(at: tStart + 1) == 0x24 {
      let endsWithDollars = tLen >= 2 && text.character(at: tEnd - 2) == 0x24 && text.character(at: tEnd - 1) == 0x24
      if tLen == 2 || !endsWithDollars {
        var probe = cur
        var closed = false
        while NSMaxRange(probe) < len {
          probe = nextLine(in: text, after: probe)
          let (ps, pe) = trimmedBounds(text, probe)
          if pe - ps >= 2 && text.character(at: pe - 2) == 0x24 && text.character(at: pe - 1) == 0x24 {
            closed = true
            break
          }
        }
        if closed {
          let closeStart = probe.location
          var walk = cur
          while true {
            if walk.location >= from && walk.location <= through { result.insert(walk.location) }
            if walk.location == closeStart { break }
            walk = nextLine(in: text, after: walk)
          }
          if NSMaxRange(probe) >= len { break }
          cur = nextLine(in: text, after: probe)
          continue
        } else {
          noMathClose = true
        }
      } else if tLen >= 5 {
        // Single-line `$$...$$` math block.
        if cur.location >= from && cur.location <= through { result.insert(cur.location) }
        if NSMaxRange(cur) >= len { break }
        cur = nextLine(in: text, after: cur)
        continue
      }
    }

    // Table block: header line starting with `|` followed by `TABLE_SEP`, then consecutive `|` lines.
    if tLen >= 1 && text.character(at: tStart) == 0x7C && NSMaxRange(cur) < len {
      let sep = nextLine(in: text, after: cur)
      if matchTableSep(text, sep) {
        if cur.location >= from && cur.location <= through { result.insert(cur.location) }
        if sep.location >= from && sep.location <= through { result.insert(sep.location) }
        cur = sep
        while NSMaxRange(cur) < len {
          let nxt = nextLine(in: text, after: cur)
          let (ns, ne) = trimmedBounds(text, nxt)
          if ne > ns && text.character(at: ns) == 0x7C {
            if nxt.location >= from && nxt.location <= through { result.insert(nxt.location) }
            cur = nxt
          } else {
            break
          }
        }
        if NSMaxRange(cur) >= len { break }
        cur = nextLine(in: text, after: cur)
        continue
      }
    }

    if NSMaxRange(cur) >= len { break }
    cur = nextLine(in: text, after: cur)
  }
  return result
}

private func trimmedBounds(_ text: NSString, _ line: NSRange) -> (Int, Int) {
  var s = line.location
  var e = NSMaxRange(line)
  while s < e && isWhitespace(text.character(at: s)) { s += 1 }
  while e > s && isWhitespace(text.character(at: e - 1)) { e -= 1 }
  return (s, e)
}
