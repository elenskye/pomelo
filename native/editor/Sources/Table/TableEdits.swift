// Structural edits to a Markdown table. All pieces refer to the original UTF-16 source; only the affected cells, pipes
// and newlines are written. The same cell ranges as the parser are used, including short rows and an open last cell.
import Foundation

/// Several replacements, one step; ranges in the text as it is now, in order, not overlapping. `place`: where the caret goes, in the new text.
struct TableChange: Equatable {
  var pieces: [Piece]
  var place: Place
  struct Piece: Equatable { var range: NSRange; var text: String }
}

enum TableOp: Equatable {
  /// (moved by one, up or left when it is -1)
  case moveRow(Int), moveColumn(Int)
  case rowAbove, rowBelow, columnLeft, columnRight, deleteRow, deleteColumn, deleteTable, align(TableColumn.Align), width(Double?), autoWidths
}

private struct TableSource {
  let start: Int
  let ranges: [NSRange]
  let lines: [NSString]
  let spans: [[CellSpan]]
  let columns: Int
  var rows: Int { lines.count - 1 }
  var end: Int { NSMaxRange(ranges.last!) }

  init?(_ p: ParsedText, _ table: Int) {
    guard table >= 0, table < p.string.length else { return nil }
    let first = p.lineIndex(at: table)
    guard p.starts[first] == table, let b = p.lines[first].block,
      p.blocks[b].kind == .table, p.blocks[b].lines.lowerBound == first else { return nil }
    start = table
    ranges = p.blocks[b].lines.map { p.lineRange($0) }
    lines = ranges.map { p.string.substring(with: $0) as NSString }
    spans = lines.enumerated().map { cellSpans($0.element, rule: $0.offset == 1) }
    columns = spans.map(\.count).max() ?? 0
  }

  func line(_ row: Int) -> Int { row == 0 ? 0 : row + 1 }
  func contains(_ c: CellPlace) -> Bool {
    c.table == start && c.row >= 0 && c.row < rows && c.column >= 0 && c.column < columns
  }
  func piece(_ i: Int, _ range: NSRange, _ text: String) -> TableChange.Piece {
    TableChange.Piece(range: NSRange(location: ranges[i].location + range.location, length: range.length), text: text)
  }

  // Insert before the next existing cell, or after the last one, before any whitespace outside it.
  func insert(_ i: Int, _ column: Int, _ text: String) -> TableChange.Piece? {
    let l = lines[i], cells = spans[i]
    if column < cells.count {
      return piece(i, NSRange(location: cells[column].outer.location, length: 0), text)
    }
    let end = trimmedRange(l, in: NSRange(location: 0, length: l.length)).upperBound
    let open = cells.last.map { NSMaxRange($0.outer) == l.length } ?? false
    let at = open ? l.length : end
    let close = open || l.character(at: end - 1) != 0x7C ? (endsInEscape(l) ? " |" : "|") : ""
    let blank = i == 1 ? " --- |" : "  |"
    return piece(i, NSRange(location: at, length: 0), close + String(repeating: blank, count: column - cells.count) + text)
  }

  /// Line `i` with its cells `k` and the next in each other's place: only these two are written. nil: it has neither, or no
  /// words in the one that would move past its end; `fail`: it can't be written.
  func swapped(_ i: Int, _ k: Int) -> (pieces: [TableChange.Piece], fail: Bool) {
    let l = lines[i], all = spans[i]
    guard k < all.count else { return ([], false) }
    guard k + 1 < all.count else {
      let blank = i == 1 ? tableColumns(l)[k] == TableColumn(align: nil, width: nil) : isAllJSSpace(l, in: all[k].outer)
      return (blank ? [] : [insert(i, k, i == 1 ? " --- |" : "  |")!], false)
    }
    let a = all[k].outer, b = all[k + 1].outer, first = l.substring(with: b), last = l.substring(with: a)
    // (a last cell without its pipe needs one when nothing is in it, and must not make a letter of the one it comes before)
    let ways = [TableChange.Piece(range: a, text: first + (endsInEscape(first as NSString) ? " " : "")), TableChange.Piece(range: b, text: last + (NSMaxRange(b) == l.length && isAllJSSpace(l, in: a) ? "|" : ""))]
    let now = NSMutableString(string: l)
    for q in ways.reversed() { now.replaceCharacters(in: q.range, with: q.text) }
    let want = all.indices.map { l.substring(with: all[$0 == k ? k + 1 : $0 == k + 1 ? k : $0].outer) }, have = cells(now, rule: i == 1).map { now.substring(with: $0) }
    if have.count == want.count, zip(have, want).allSatisfy({ same($0, $1) || same($0, $1 + " ") }) { return (ways.map { piece(i, $0.range, $0.text) }, false) }
    // a backtick one has over would make a code with the other's: written as letters then
    var line = l
    for (n, of) in [(k, k + 1), (k + 1, k)] {
      let words = CellText(l.substring(with: all[of].words)).words, s = CellSpot(line, n).words
      guard let w = cellWrite(line, n, span: s, gone: s, put: words, words: words) else { return ([], true) }
      line = line.replacingCharacters(in: w.range, with: w.text) as NSString
    }
    let (x, y) = common(l, line)
    return ([piece(i, NSRange(location: x, length: l.length - x - y), line.substring(with: NSRange(location: x, length: line.length - x - y)))], false)
  }

  // Derive the source caret from the patched table, including its virtual cells. The pieces, rather than this temporary
  // string, are what is committed to the document.
  func change(_ pieces: [TableChange.Piece], to c: CellPlace) -> TableChange? {
    guard !pieces.isEmpty else { return nil }
    let edited = NSMutableString(string: lines.map { $0 as String }.joined(separator: "\n"))
    for q in pieces.reversed() {
      edited.replaceCharacters(in: NSRange(location: q.range.location - start, length: q.range.length), with: q.text)
    }
    let newLines = (edited as String).components(separatedBy: "\n")
    var c = c
    let count = newLines.enumerated().map { cells($0.element as NSString, rule: $0.offset == 1).count }.max() ?? 1
    c.column = min(c.column, max(0, count - 1))
    let i = line(c.row)
    let offset = start + newLines[..<i].reduce(0) { $0 + $1.utf16.count + 1 }
    let spot = CellSpot(newLines[i] as NSString, c.column)
    return TableChange(pieces: pieces, place: Place(selection: NSRange(location: offset + spot.words.location, length: 0), cell: c))
  }
}

func endsInEscape(_ line: NSString) -> Bool {
  var i = line.length
  while i > 0 && line.character(at: i - 1) == 0x5C { i -= 1 }
  return (line.length - i) % 2 != 0
}

private func ruleWord(_ align: TableColumn.Align?, _ dashes: Int) -> String {
  (align == .left || align == .center ? ":" : "") + String(repeating: "-", count: dashes) + (align == .right || align == .center ? ":" : "")
}

func tableChange(_ p: ParsedText, _ c: CellPlace, _ op: TableOp) -> TableChange? {
  guard let t = TableSource(p, c.table), t.contains(c) else { return nil }
  let i = t.line(c.row), rule = t.lines[1], columns = tableColumns(rule)
  var to = c
  var pieces: [TableChange.Piece] = []
  switch op {
  case .rowAbove, .rowBelow:
    let row = "|" + String(repeating: "  |", count: t.columns)
    if op == .rowAbove && c.row == 0 {
      pieces = [t.piece(0, NSRange(location: 0, length: t.lines[0].length), row),
                t.piece(1, NSRange(location: rule.length, length: 0), "\n" + (t.lines[0] as String))]
    } else if op == .rowAbove {
      pieces = [t.piece(i, NSRange(location: 0, length: 0), row + "\n")]
    } else {
      let after = max(1, i)
      pieces = [t.piece(after, NSRange(location: t.lines[after].length, length: 0), "\n" + row)]
      to.row += 1
    }
  case .columnLeft, .columnRight:
    to.column += op == .columnRight ? 1 : 0
    for j in t.lines.indices {
      guard let q = t.insert(j, to.column, j == 1 ? " --- |" : "  |") else { return nil }
      pieces.append(q)
    }
  case .deleteRow:
    guard c.row > 0 else { return nil }
    let r = t.ranges[i]
    // At the last row, keep any newline after the table and remove the preceding one.
    let hasNext = i < t.lines.count - 1
    pieces = [TableChange.Piece(range: NSRange(location: r.location - (hasNext ? 0 : 1), length: r.length + 1), text: "")]
    if !hasNext { to.row -= 1 }
  case .deleteColumn:
    guard t.columns > 1 else { return nil }
    to.column = min(c.column, t.columns - 2)
    for j in t.lines.indices where c.column < t.spans[j].count {
      let l = t.lines[j], cells = t.spans[j], r = cells[c.column].outer
      var gone = r
      if NSMaxRange(r) < l.length {
        gone.length += 1
      } else if c.column > 0 && !isAllJSSpace(l, in: cells[c.column - 1].outer) {
        // The shared pipe may go only if the preceding cell is still a cell without it.
        gone.location -= 1
        gone.length += 1
      }
      if j == 1 {
        let remaining = l.replacingCharacters(in: gone, with: "") as NSString
        if !isTableSep(remaining, in: NSRange(location: 0, length: remaining.length)) {
          // A lone unframed dash needs a pipe, while an entirely removed rule needs a default cell.
          if !cellSpans(remaining, rule: true).isEmpty {
            pieces.append(t.piece(j, gone, "|"))
          } else {
            let w = cells[c.column].words
            if l.substring(with: w) != "---" { pieces.append(t.piece(j, w, "---")) }
          }
          continue
        }
      }
      pieces.append(t.piece(j, gone, ""))
    }
  case .moveRow(let by):
    to.row += by
    guard c.row > 0, to.row > 0, to.row < t.rows else { return nil }
    let a = min(i, i + by)
    // (the CR of a CRLF is the last letter of its line here, and stays where it is: the last row may have none)
    func row(_ k: Int) -> NSRange { NSRange(location: 0, length: t.lines[k].length - (t.lines[k].hasSuffix("\r") ? 1 : 0)) }
    pieces = [(a, a + 1), (a + 1, a)].map { k, from in TableChange.Piece(range: NSRange(location: t.ranges[k].location, length: row(k).length), text: t.lines[from].substring(with: row(from))) }
  case .moveColumn(let by):
    to.column += by
    guard to.column >= 0, to.column < t.columns else { return nil }
    for j in t.lines.indices {
      let s = t.swapped(j, min(c.column, to.column))
      if s.fail { return nil }
      pieces += s.pieces
    }
  case .deleteTable:
    let after = t.end < p.string.length
    let before = !after && t.start > 0
    let from = t.start - (before ? 1 : 0)
    let length = t.end - t.start + (after || before ? 1 : 0)
    return TableChange(pieces: [TableChange.Piece(range: NSRange(location: from, length: length), text: "")],
                       place: Place(selection: NSRange(location: from, length: 0)))
  case .align, .width, .autoWidths:
    let selected = op == .autoWidths ? columns.indices.filter { columns[$0].width != nil } : [c.column]
    for k in selected {
      var count = 3
      var align: TableColumn.Align? = k < columns.count ? columns[k].align : nil
      if k < columns.count {
        let words = t.spans[1][k].words
        count = rule.substring(with: words).filter { $0 == "-" }.count
      }
      switch op {
      case .align(let a): align = a
      case .width(let w):
        if let w {
          guard w.isFinite, w * 2 < Double(Int.max) else { return nil }
          count = Int(max(5, (w * 2).rounded()))
        } else { count = 3 }
      case .autoWidths: count = 3
      default: break
      }
      let new = ruleWord(align, count)
      if k < columns.count {
        let w = t.spans[1][k].words, old = rule.substring(with: w) as NSString
        if same(old as String, new) { continue }
        if case .align = op {
          let wasLeft = old.hasPrefix(":"), isLeft = new.hasPrefix(":")
          let wasRight = old.hasSuffix(":"), isRight = new.hasSuffix(":")
          if wasLeft != isLeft {
            pieces.append(t.piece(1, NSRange(location: w.location, length: wasLeft ? 1 : 0), isLeft ? ":" : ""))
          }
          if wasRight != isRight {
            pieces.append(t.piece(1, NSRange(location: NSMaxRange(w) - (wasRight ? 1 : 0), length: wasRight ? 1 : 0), isRight ? ":" : ""))
          }
        } else {
          let (a, b) = common(old, new as NSString)
          pieces.append(t.piece(1, NSRange(location: w.location + a, length: w.length - a - b),
                                (new as NSString).substring(with: NSRange(location: a, length: new.utf16.count - a - b))))
        }
      } else {
        guard let q = t.insert(1, k, " " + new + " |") else { return nil }
        pieces.append(q)
      }
    }
  }
  return t.change(pieces, to: to)
}

func clearCells(_ p: ParsedText, _ table: Int, rows: ClosedRange<Int>, columns: ClosedRange<Int>, caret: CellPlace) -> TableChange? {
  guard let t = TableSource(p, table), t.contains(caret) else { return nil }
  var pieces: [TableChange.Piece] = []
  var nonempty = false
  for r in rows where r >= 0 && r < t.rows {
    let i = t.line(r), l = t.lines[i]
    for k in columns where k >= 0 && k < t.spans[i].count {
      let s = t.spans[i][k]
      if isAllJSSpace(l, in: s.outer) {
        if s.outer.length == 0 { pieces.append(t.piece(i, s.outer, " ")) }
        continue
      }
      nonempty = true
      let fill = s.outer.length == s.words.length ? " " : ""
      pieces.append(t.piece(i, s.words, fill))
      if NSMaxRange(s.outer) == l.length {
        // A space-only final cell without a closing pipe disappears from the parser.
        pieces.append(t.piece(i, NSRange(location: l.length, length: 0), "|"))
      }
    }
  }
  return nonempty ? t.change(pieces, to: caret) : nil
}

func copiedCells(_ p: ParsedText, _ table: Int, rows: ClosedRange<Int>, columns: ClosedRange<Int>) -> (markdown: String, html: String) {
  guard let t = TableSource(p, table), rows.lowerBound >= 0, rows.upperBound < t.rows,
    columns.lowerBound >= 0, columns.upperBound < t.columns else { return ("", "") }
  let rules = tableColumns(t.lines[1])
  let aligns = columns.map { $0 < rules.count ? rules[$0].align : nil }
  var md: [String] = [], html = "<table>"
  for r in rows {
    let i = t.line(r), l = t.lines[i], tag = r == rows.lowerBound ? "th" : "td"
    var row = "|"
    html += "<tr>"
    for (n, k) in columns.enumerated() {
      let s = k < t.spans[i].count ? t.spans[i][k] : nil
      let raw = s.map { l.substring(with: $0.outer) } ?? " "
      // Leave a final escape open, or separate it from the new pipe if the copy includes more cells.
      let escape = endsInEscape(raw as NSString)
      row += raw + (escape ? (k == columns.upperBound ? "" : " |") : "|")
      let words = s.map { isAllJSSpace(l, in: $0.outer) ? "" : CellText(l.substring(with: $0.words)).words } ?? ""
      let escaped = words.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
        .replacingOccurrences(of: ">", with: "&gt;").replacingOccurrences(of: "\"", with: "&quot;")
        .replacingOccurrences(of: "\n", with: "<br style=\"mso-data-placement:same-cell\">")
      let style = aligns[n].map { " style=\"text-align:\($0)\"" } ?? ""
      html += "<\(tag)\(style)>\(escaped)</\(tag)>"
    }
    md.append(row)
    if r == rows.lowerBound { md.append("| " + aligns.map { ruleWord($0, 3) }.joined(separator: " | ") + " |") }
    html += "</tr>"
  }
  return (md.joined(separator: "\n"), html + "</table>")
}

func leaveEmptyRow(_ p: ParsedText, _ c: CellPlace) -> TableChange? {
  guard let t = TableSource(p, c.table), t.contains(c), c.row > 0, c.row == t.rows - 1 else { return nil }
  let i = t.line(c.row)
  guard t.spans[i].allSatisfy({ isAllJSSpace(t.lines[i], in: $0.outer) }) else { return nil }
  return TableChange(pieces: [TableChange.Piece(range: t.ranges[i], text: "")],
                     place: Place(selection: NSRange(location: t.ranges[i].location, length: 0)))
}
