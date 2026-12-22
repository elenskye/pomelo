// Incremental Markdown document parser (rules: src/modules/articles/bear.ts).
// Holds an NSMutableString (copy-on-write) alongside per-line starts, parsed Line records, and Block ranges.
// `replace(_:with:)` updates only affected lines and blocks, resuming reuse as soon as block scanning re-aligns
// with a pre-edit clean block boundary (invariant: result == ParsedText(fullText) after every edit).
import Foundation

private final class TextBuffer {
  let storage: NSMutableString
  init(_ s: NSMutableString) { self.storage = s }
}

struct ParsedText: Equatable {
  private var buffer: TextBuffer
  var string: NSString { buffer.storage }
  var lines: [Line]
  var starts: [Int]
  var blocks: [Block]
  /// Sorted line indices of top-level (non-block) unclosed `$$` openers. Empty in almost all documents; tracked so
  /// inserting a closing `$$` later in the document knows to reparse back to the earliest open `$$`.
  private var unclosedMathLines: [Int]

  static func == (lhs: ParsedText, rhs: ParsedText) -> Bool {
    lhs.starts == rhs.starts && lhs.lines == rhs.lines && lhs.blocks == rhs.blocks &&
      (lhs.buffer === rhs.buffer || lhs.buffer.storage.isEqual(to: rhs.buffer.storage as String))
  }

  init(_ text: String) {
    let storage = NSMutableString(string: text)
    self.buffer = TextBuffer(storage)
    var s: [Int] = []
    var lens: [Int] = []
    Self.scanLines(storage, in: NSRange(location: 0, length: storage.length), starts: &s, lengths: &lens)
    self.starts = s
    self.lines = lens.map { Line(length: $0, kind: .blank, quote: nil, callout: nil, marks: [], fold: nil, inlines: [], block: nil) }
    self.blocks = []
    self.unclosedMathLines = []
    let (newBlocks, newUnclosed, _) = parseRange(from: 0, minStop: lines.count, incremental: false, deltaLines: 0)
    self.blocks = newBlocks
    self.unclosedMathLines = newUnclosed
    assignBlockIndices(from: 0)
  }

  /// Binary search for the line containing UTF-16 `offset` (offset == end gives the last line).
  func lineIndex(at offset: Int) -> Int {
    var lo = 0
    var hi = starts.count - 1
    while lo < hi {
      let mid = (lo + hi + 1) >> 1
      if starts[mid] <= offset { lo = mid } else { hi = mid - 1 }
    }
    return lo
  }

  /// UTF-16 range of line `i`, excluding its trailing newline.
  func lineRange(_ i: Int) -> NSRange {
    NSRange(location: starts[i], length: lines[i].length)
  }

  /// Replace UTF-16 `range` with `replacement`, reparsing only affected lines and blocks.
  /// Returns the range of reparsed line indices in the updated document (lines outside only shifted).
  @discardableResult
  mutating func replace(_ range: NSRange, with replacement: String) -> Range<Int> {
    let firstOld = lineIndex(at: range.location)
    if range.length == 0 && replacement.isEmpty { return firstOld..<firstOld }
    let lastOld = lineIndex(at: range.upperBound)

    if !isKnownUniquelyReferenced(&buffer) {
      buffer = TextBuffer(buffer.storage.mutableCopy() as! NSMutableString)
    }
    let doc = buffer.storage
    let spanStart = starts[firstOld]
    let oldSpanEnd = starts[lastOld] + lines[lastOld].length
    let repNS = replacement as NSString
    let deltaChars = repNS.length - range.length

    doc.replaceCharacters(in: range, with: replacement)

    // Rebuild starts/lengths only for the touched span [spanStart, oldSpanEnd + deltaChars).
    var newStarts: [Int] = []
    var newLengths: [Int] = []
    Self.scanLines(doc, in: NSRange(location: spanStart, length: oldSpanEnd - spanStart + deltaChars), starts: &newStarts, lengths: &newLengths)

    let insertedCount = newStarts.count
    let removedCount = lastOld - firstOld + 1
    let deltaLines = insertedCount - removedCount
    let newLast = firstOld + insertedCount - 1

    // Update `starts` (in-place when line count didn't change, avoiding any reallocation).
    if deltaLines == 0 && insertedCount == 1 {
      // starts[firstOld] == spanStart is unchanged
    } else {
      starts.replaceSubrange(firstOld...lastOld, with: newStarts)
    }
    if deltaChars != 0 {
      for k in (newLast + 1)..<starts.count { starts[k] += deltaChars }
    }

    // Fast path: interior edit inside an existing block that cannot change block boundaries or close an earlier `$$`.
    if let fastRange = tryInteriorFastPath(firstOld: firstOld, lastOld: lastOld, newLast: newLast, newLengths: newLengths, deltaLines: deltaLines) {
      return fastRange
    }

    // Determine the earliest line index that must be reparsed (always a clean block boundary in `blocks`),
    // reading existing `lines`/`blocks` in place before mutating them (no CoW copy).
    var start = firstOld
    if let bIdx = lines[firstOld].block {
      start = min(start, blocks[bIdx].lines.lowerBound)
    } else if firstOld > 0 {
      if let prevB = lines[firstOld - 1].block {
        switch blocks[prevB].kind {
        case .table, .quote:
          start = min(start, blocks[prevB].lines.lowerBound)
        case .fence, .math:
          break
        }
      } else if startsWithPipe(doc, in: NSRange(location: starts[firstOld - 1], length: lines[firstOld - 1].length)) {
        start = min(start, firstOld - 1)
      }
    }

    // If an earlier top-level unclosed `$$` exists and any edited line now ends with `$$`, pull `start` back to it.
    if let earliest = unclosedMathLines.first, earliest < start {
      for k in firstOld...newLast {
        if endsWithDoubleDollar(doc, in: NSRange(location: starts[k], length: newLengths[k - firstOld])) {
          start = earliest
          break
        }
      }
    }

    // Adjust `lines` to the new line count and lengths (in-place when line count didn't change).
    // Lines after `newLast` keep their old `block` indices intact so `parseRange` can detect clean boundaries directly.
    if deltaLines == 0 && insertedCount == 1 {
      lines[firstOld].length = newLengths[0]
    } else {
      let placeholders = newLengths.map { Line(length: $0, kind: .blank, quote: nil, callout: nil, marks: [], fold: nil, inlines: [], block: nil) }
      lines.replaceSubrange(firstOld...lastOld, with: placeholders)
    }

    // Reparse forward from `start` until past `newLast` and aligned with an old clean block boundary.
    let (newBlocks, newUnclosed, stop) = parseRange(from: start, minStop: newLast + 1, incremental: true, deltaLines: deltaLines)
    let oldStop = stop - deltaLines

    // Partition `blocks` at [start, oldStop) (both are clean block boundaries).
    let bStart = firstBlockIndex(in: blocks, atOrAfter: start)
    let bEnd = firstBlockIndex(in: blocks, atOrAfter: oldStop)
    let deltaBlocks = newBlocks.count - (bEnd - bStart)

    blocks.replaceSubrange(bStart..<bEnd, with: newBlocks)

    // Assign block indices for newly parsed blocks.
    for offset in 0..<newBlocks.count {
      let bIdx = bStart + offset
      for li in blocks[bIdx].lines { lines[li].block = bIdx }
    }

    // Shift trailing blocks' line ranges and update their lines' block indices (only when needed).
    let tailBlockStart = bStart + newBlocks.count
    if deltaLines != 0 || deltaBlocks != 0 {
      for bIdx in tailBlockStart..<blocks.count {
        if deltaLines != 0 {
          let r = blocks[bIdx].lines
          blocks[bIdx].lines = (r.lowerBound + deltaLines)..<(r.upperBound + deltaLines)
        }
        if deltaBlocks != 0 {
          for li in blocks[bIdx].lines { lines[li].block = bIdx }
        }
      }
    }

    // Update sorted `unclosedMathLines`.
    if !unclosedMathLines.isEmpty || !newUnclosed.isEmpty {
      var merged: [Int] = []
      merged.reserveCapacity(unclosedMathLines.count + newUnclosed.count)
      for idx in unclosedMathLines where idx < start { merged.append(idx) }
      merged.append(contentsOf: newUnclosed)
      for idx in unclosedMathLines where idx >= oldStop { merged.append(idx + deltaLines) }
      unclosedMathLines = merged
    }

    return start..<stop
  }

  // ---------- fast path for interior edits ----------

  /// When editing strictly inside a table body, quote body, fence body, or math body without altering block
  /// boundaries (and without closing an earlier unclosed `$$`), reparse only the edited lines.
  private mutating func tryInteriorFastPath(
    firstOld: Int, lastOld: Int, newLast: Int, newLengths: [Int], deltaLines: Int
  ) -> Range<Int>? {
    guard let bIdx = lines[firstOld].block, lines[lastOld].block == bIdx else { return nil }
    let blk = blocks[bIdx]
    // If an earlier unclosed `$$` exists before this block and any edited line ends with `$$`, take full path.
    let doc = buffer.storage
    if let earliest = unclosedMathLines.first, earliest < blk.lines.lowerBound {
      for k in firstOld...newLast {
        if endsWithDoubleDollar(doc, in: NSRange(location: starts[k], length: newLengths[k - firstOld])) { return nil }
      }
    }

    switch blk.kind {
    case .table:
      // Must be strictly in body rows (not head, not rule) and all new lines must still start with `|`.
      guard firstOld >= blk.lines.lowerBound + 2 else { return nil }
      for k in firstOld...newLast {
        if !startsWithPipe(doc, in: NSRange(location: starts[k], length: newLengths[k - firstOld])) { return nil }
      }
      var reparsed: [Line] = []
      reparsed.reserveCapacity(newLengths.count)
      for k in firstOld...newLast {
        reparsed.append(parseTableRow(lineIndex: k, length: newLengths[k - firstOld], head: false, block: bIdx))
      }
      lines.replaceSubrange(firstOld...lastOld, with: reparsed)

    case .quote(let callout, _):
      // Must not touch the first line (which may carry a callout header) and all new lines must still match QUOTE.
      guard firstOld > blk.lines.lowerBound else { return nil }
      for k in firstOld...newLast {
        if quotePrefixLength(doc, in: NSRange(location: starts[k], length: newLengths[k - firstOld])) == nil { return nil }
      }
      var reparsed: [Line] = []
      reparsed.reserveCapacity(newLengths.count)
      for k in firstOld...newLast {
        reparsed.append(parseQuoteLine(lineIndex: k, length: newLengths[k - firstOld], callout: callout, isFirst: false, block: bIdx))
      }
      lines.replaceSubrange(firstOld...lastOld, with: reparsed)

    case .fence:
      // Must not touch the opening line, nor the closing line if closed; and no new line may close the fence.
      guard firstOld > blk.lines.lowerBound else { return nil }
      let openRange = NSRange(location: starts[blk.lines.lowerBound], length: lines[blk.lines.lowerBound].length)
      guard let open = parseFenceOpen(doc, in: openRange) else { return nil }
      let lastLineOfBlk = blk.lines.upperBound - 1
      if lastOld == lastLineOfBlk && lines[lastLineOfBlk].kind == .fence { return nil }
      for k in firstOld...newLast {
        if isFenceClose(doc, in: NSRange(location: starts[k], length: newLengths[k - firstOld]), char: open.char, count: open.count) {
          return nil
        }
      }
      let reparsed = newLengths.map { Line(length: $0, kind: .code, quote: nil, callout: nil, marks: [], fold: nil, inlines: [], block: bIdx) }
      lines.replaceSubrange(firstOld...lastOld, with: reparsed)

    case .math:
      // Must stay strictly inside a multi-line math block and no new line may end with `$$`.
      guard firstOld > blk.lines.lowerBound, lastOld < blk.lines.upperBound - 1 else { return nil }
      for k in firstOld...newLast {
        if endsWithDoubleDollar(doc, in: NSRange(location: starts[k], length: newLengths[k - firstOld])) { return nil }
      }
      let reparsed = newLengths.map { Line(length: $0, kind: .math, quote: nil, callout: nil, marks: [], fold: nil, inlines: [], block: bIdx) }
      lines.replaceSubrange(firstOld...lastOld, with: reparsed)
    }

    if deltaLines != 0 {
      blocks[bIdx].lines = blk.lines.lowerBound..<(blk.lines.upperBound + deltaLines)
      for k in (bIdx + 1)..<blocks.count {
        let r = blocks[k].lines
        blocks[k].lines = (r.lowerBound + deltaLines)..<(r.upperBound + deltaLines)
      }
      for idx in 0..<unclosedMathLines.count where unclosedMathLines[idx] > lastOld {
        unclosedMathLines[idx] += deltaLines
      }
    }
    return firstOld..<(newLast + 1)
  }

  // ---------- forward block & line scanner ----------

  /// Scan forward from `start` (clean block boundary) until `i >= minStop` and `i` aligns with a pre-edit clean
  /// boundary (or reaches `lines.count`). Updates `self.lines[start..<stop]` in place (with `block = nil`; caller
  /// fills in final block indices).
  private mutating func parseRange(
    from start: Int, minStop: Int, incremental: Bool, deltaLines: Int
  ) -> (blocks: [Block], unclosedMath: [Int], stop: Int) {
    let doc = buffer.storage
    let n = lines.count
    var outBlocks: [Block] = []
    var outUnclosed: [Int] = []
    var i = start

    while i < n {
      if incremental && i >= minStop {
        let oldIdx = i - deltaLines
        if let b = lines[i].block {
          if blocks[b].lines.lowerBound == oldIdx { break }
        } else {
          break
        }
      }

      let r = NSRange(location: starts[i], length: lines[i].length)

      // 1. Code fence
      if let f = parseFenceOpen(doc, in: r) {
        var j = i + 1
        while j < n && !isFenceClose(doc, in: NSRange(location: starts[j], length: lines[j].length), char: f.char, count: f.count) {
          j += 1
        }
        let closed = j < n
        let blkEnd = closed ? j + 1 : n
        outBlocks.append(Block(kind: .fence(lang: f.lang), lines: i..<blkEnd))
        lines[i] = Line(length: lines[i].length, kind: .fence, quote: nil, callout: nil, marks: [NSRange(location: 0, length: lines[i].length)], fold: nil, inlines: [], block: nil)
        let codeEnd = closed ? j : n
        var k = i + 1
        while k < codeEnd {
          lines[k] = Line(length: lines[k].length, kind: .code, quote: nil, callout: nil, marks: [], fold: nil, inlines: [], block: nil)
          k += 1
        }
        if closed {
          lines[j] = Line(length: lines[j].length, kind: .fence, quote: nil, callout: nil, marks: [NSRange(location: 0, length: lines[j].length)], fold: nil, inlines: [], block: nil)
        }
        i = blkEnd
        continue
      }

      // 2. Multi-line math block `$$`
      if isMathOpener(doc, in: r) {
        var j = i + 1
        while j < n && !endsWithDoubleDollar(doc, in: NSRange(location: starts[j], length: lines[j].length)) {
          j += 1
        }
        if j < n {
          let blkEnd = j + 1
          outBlocks.append(Block(kind: .math, lines: i..<blkEnd))
          for k in i..<blkEnd {
            lines[k] = Line(length: lines[k].length, kind: .math, quote: nil, callout: nil, marks: [], fold: nil, inlines: [], block: nil)
          }
          i = blkEnd
          continue
        } else {
          outUnclosed.append(i)
        }
      }

      // 3. Single-line math block `$$...$$`
      if isSingleLineMath(doc, in: r) {
        outBlocks.append(Block(kind: .math, lines: i..<(i + 1)))
        lines[i] = Line(length: lines[i].length, kind: .math, quote: nil, callout: nil, marks: [], fold: nil, inlines: [], block: nil)
        i += 1
        continue
      }

      // 4. Table
      if startsWithPipe(doc, in: r) && i + 1 < n && isTableSep(doc, in: NSRange(location: starts[i + 1], length: lines[i + 1].length)) {
        var j = i + 2
        while j < n && startsWithPipe(doc, in: NSRange(location: starts[j], length: lines[j].length)) { j += 1 }
        outBlocks.append(Block(kind: .table, lines: i..<j))
        lines[i] = parseTableRow(lineIndex: i, length: lines[i].length, head: true, block: nil)
        lines[i + 1] = Line(length: lines[i + 1].length, kind: .tableRule, quote: nil, callout: nil, marks: [], fold: nil, inlines: [], block: nil)
        for k in (i + 2)..<j {
          lines[k] = parseTableRow(lineIndex: k, length: lines[k].length, head: false, block: nil)
        }
        i = j
        continue
      }

      // 5. Quote / callout
      if let qLen = quotePrefixLength(doc, in: r) {
        var j = i
        while j + 1 < n && quotePrefixLength(doc, in: NSRange(location: starts[j + 1], length: lines[j + 1].length)) != nil { j += 1 }
        let rest = NSRange(location: r.location + qLen, length: r.length - qLen)
        let co = parseCallout(doc, in: rest)
        let blkEnd = j + 1
        outBlocks.append(Block(kind: .quote(callout: co?.kind, folded: co?.folded ?? false), lines: i..<blkEnd))
        for k in i..<blkEnd {
          lines[k] = parseQuoteLine(lineIndex: k, length: lines[k].length, callout: co?.kind, isFirst: k == i, block: nil)
        }
        i = blkEnd
        continue
      }

      // 6. Standalone line
      lines[i] = parseStandaloneLine(lineIndex: i, length: lines[i].length)
      i += 1
    }

    return (outBlocks, outUnclosed, i)
  }

  private func parseTableRow(lineIndex i: Int, length: Int, head: Bool, block: Int?) -> Line {
    let doc = buffer.storage
    let lineNS = doc.substring(with: NSRange(location: starts[i], length: length)) as NSString
    var inlines: [Inline] = []
    for sp in cellSpans(lineNS) {
      let cellInlines = parseInline(lineNS, in: sp.words)
      if !cellInlines.isEmpty { inlines.append(contentsOf: cellInlines) }
    }
    return Line(length: length, kind: .tableRow(head: head), quote: nil, callout: nil, marks: [], fold: nil, inlines: inlines, block: block)
  }

  private func parseQuoteLine(lineIndex i: Int, length: Int, callout: String?, isFirst: Bool, block: Int?) -> Line {
    let doc = buffer.storage
    let lineStart = starts[i]
    let fullRange = NSRange(location: lineStart, length: length)
    let qLen = quotePrefixLength(doc, in: fullRange) ?? 0
    let quoteRange = NSRange(location: 0, length: qLen)
    let restStart = lineStart + qLen
    let restLen = length - qLen
    let restRange = NSRange(location: restStart, length: restLen)

    if isFirst, callout != nil, let co = parseCallout(doc, in: restRange) {
      let coRange = NSRange(location: qLen, length: co.length)
      let afterLoc = qLen + co.length
      let afterLen = length - afterLoc
      let inlines: [Inline]
      if afterLen > 0 {
        let lineNS = doc.substring(with: fullRange) as NSString
        inlines = parseInline(lineNS, in: NSRange(location: afterLoc, length: afterLen))
      } else {
        inlines = []
      }
      return Line(length: length, kind: .paragraph, quote: quoteRange, callout: coRange, marks: [], fold: nil, inlines: inlines, block: block)
    }

    if isAllJSSpace(doc, in: restRange) {
      return Line(length: length, kind: .blank, quote: quoteRange, callout: nil, marks: [], fold: nil, inlines: [], block: block)
    }

    let body = parseLineBody(doc, lineStart: lineStart, contentRange: restRange)
    return Line(length: length, kind: body.kind, quote: quoteRange, callout: nil, marks: body.marks, fold: nil, inlines: body.inlines, block: block)
  }

  private func parseStandaloneLine(lineIndex i: Int, length: Int) -> Line {
    let doc = buffer.storage
    let lineStart = starts[i]
    let fullRange = NSRange(location: lineStart, length: length)
    if isAllJSSpace(doc, in: fullRange) {
      return Line(length: length, kind: .blank, quote: nil, callout: nil, marks: [], fold: nil, inlines: [], block: nil)
    }
    let fold = parseFoldMark(doc, in: fullRange)
    let contentLen = fold?.location ?? length
    let body = parseLineBody(doc, lineStart: lineStart, contentRange: NSRange(location: lineStart, length: contentLen))
    return Line(length: length, kind: body.kind, quote: nil, callout: nil, marks: body.marks, fold: fold, inlines: body.inlines, block: nil)
  }

  private mutating func assignBlockIndices(from startBlock: Int) {
    for bIdx in startBlock..<blocks.count {
      for li in blocks[bIdx].lines { lines[li].block = bIdx }
    }
  }

  private func firstBlockIndex(in bs: [Block], atOrAfter line: Int) -> Int {
    var lo = 0
    var hi = bs.count
    while lo < hi {
      let mid = (lo + hi) >> 1
      if bs[mid].lines.lowerBound < line { lo = mid + 1 } else { hi = mid }
    }
    return lo
  }

  private static func scanLines(_ s: NSString, in range: NSRange, starts: inout [Int], lengths: inout [Int]) {
    var lineStart = range.location
    let end = range.upperBound
    var i = lineStart
    while i < end {
      if s.character(at: i) == 0x0A {
        starts.append(lineStart)
        lengths.append(i - lineStart)
        lineStart = i + 1
      }
      i += 1
    }
    starts.append(lineStart)
    lengths.append(end - lineStart)
  }
}

/// Lines hidden when folding at `line` (heading: up to next heading of same/higher level; list: deeper lines).
/// Half-open Range<Int> (bear.ts `foldRange` returns inclusive [a, b]).
func foldRange(_ p: ParsedText, _ line: Int) -> Range<Int>? {
  let n = p.lines.count
  guard line >= 0, line < n else { return nil }
  let cur = p.lines[line]
  if cur.quote != nil { return nil }
  if let b = cur.block {
    switch p.blocks[b].kind {
    case .fence, .math: return nil
    case .table, .quote: break
    }
  }
  switch cur.kind {
  case .heading(let level):
    var j = line + 1
    while j < n {
      let lj = p.lines[j]
      if lj.quote == nil, case .heading(let lvl) = lj.kind, lvl <= level { break }
      j += 1
    }
    return j > line + 1 ? (line + 1)..<j : nil

  case .list:
    let doc = p.string
    let base = indentOf(doc, in: p.lineRange(line))
    var j = line + 1
    var last = line
    while j < n {
      let r = p.lineRange(j)
      let empty = isAllJSSpace(doc, in: r)
      if !empty && indentOf(doc, in: r) <= base { break }
      if !empty { last = j }
      j += 1
    }
    return last > line ? (line + 1)..<(last + 1) : nil

  default:
    return nil
  }
}
