// Structural table edits: exact source, caret, and a single history step.
import Foundation

private final class TableEditView: DocumentView {
  var changes: [(Range<Int>, Place?)] = []
  func documentChanged(_ lines: Range<Int>, place: Place?, by step: TextStep) { changes.append((lines, place)) }
}

private func applyTableEdit(_ source: String, _ change: TableChange?, _ expected: String, _ before: Place, _ cell: CellPlace?, at: Int? = nil) throws {
  guard let change else { throw Failure(what: "missing change for \(source.debugDescription)") }
  for (a, b) in zip(change.pieces, change.pieces.dropFirst()) {
    try expect(NSMaxRange(a.range) <= b.range.location, "pieces overlap or are out of order")
  }
  let d = EditorDocument(source), view = TableEditView()
  d.view = view
  func notified(_ old: ParsedText) throws {
    let lines = view.changes.last!.0
    try expect(lines.lowerBound >= 0 && lines.upperBound <= d.parsed.lines.count, "notified range out of bounds")
    let delta = d.parsed.lines.count - old.lines.count
    for i in d.parsed.lines.indices where !lines.contains(i) {
      let j = i < lines.lowerBound ? i : i - delta
      try expect(old.lines.indices.contains(j), "unreported new line")
      var now = d.parsed.lines[i], was = old.lines[j]
      now.block = nil; was.block = nil
      try equal(now, was, "line outside notification changed")
    }
  }
  let original = d.parsed
  d.edit(change, before: before)
  try expect(same(d.string, expected), "got \(d.string.debugDescription), want \(expected.debugDescription)")
  try equal(d.parsed, ParsedText(expected))
  try equal(d.revision, 1)
  try equal(d.history.past.count, 1)
  try equal(view.changes.count, 1)
  try equal(view.changes.last?.1, change.place)
  try notified(original)
  try equal(change.place.cell, cell)
  if let at { try equal(change.place.selection, NSRange(location: at, length: 0)) }
  if let c = cell {
    let line = d.parsed.lineIndex(at: c.table) + (c.row == 0 ? 0 : c.row + 1)
    let range = d.parsed.lineRange(line)
    let spot = CellSpot(d.text.substring(with: range) as NSString, c.column)
    try equal(change.place.selection, NSRange(location: range.location + spot.words.location, length: 0))
  }
  let edited = d.parsed
  d.undo()
  try expect(same(d.string, source), "undo differs")
  try equal(d.parsed, ParsedText(source))
  try equal(d.revision, 2)
  try equal(view.changes.count, 2)
  try equal(view.changes.last?.1, before)
  try notified(edited)
  try expect(!d.history.canUndo, "extra undo step")
  d.redo()
  try expect(same(d.string, expected), "redo differs")
  try equal(d.parsed, ParsedText(expected))
  try equal(d.revision, 3)
  try equal(view.changes.count, 3)
  try equal(view.changes.last?.1, change.place)
  try notified(original)
}

func registerTableEditTests() {
  func edit(_ source: String, _ row: Int, _ column: Int, _ op: TableOp, _ want: String, _ to: (Int, Int)?, table: Int = 0, at: Int? = nil) throws {
    let c = CellPlace(table: table, row: row, column: column)
    let before = Place(selection: NSRange(location: table + 1, length: 0), cell: c)
    try applyTableEdit(source, tableChange(ParsedText(source), c, op), want, before, to.map { CellPlace(table: table, row: $0.0, column: $0.1) }, at: at)
  }
  check("table edit/rows") {
    let s = "  |a| b  |  \n| :- | ------ |\n|x| y|z  "
    try edit(s, 0, 1, .rowAbove, "|  |  |  |\n| :- | ------ |\n  |a| b  |  \n|x| y|z  ", (0, 1))
    try edit("|a|\n|-|-|-|", 0, 0, .rowBelow, "|a|\n|-|-|-|\n|  |  |  |", (1, 0))
    try edit(s, 0, 1, .rowBelow, "  |a| b  |  \n| :- | ------ |\n|  |  |  |\n|x| y|z  ", (1, 1))
    try edit(s, 1, 2, .rowAbove, "  |a| b  |  \n| :- | ------ |\n|  |  |  |\n|x| y|z  ", (1, 2))
    try edit(s, 1, 2, .rowBelow, s + "\n|  |  |  |", (2, 2))
    try edit("before\n|a|\n|----|\n|b|\nafter", 1, 0, .deleteRow, "before\n|a|\n|----|\nafter", (0, 0), table: 7)
    try edit("|a|\n|----|\n|b|", 1, 0, .deleteRow, "|a|\n|----|", (0, 0))
    // the caret stays: the next row comes up under it, only behind the last one is there none
    try edit("|a|b|\n|--|--|\n|c|d|\n|e|f|\n|g|h|", 1, 1, .deleteRow, "|a|b|\n|--|--|\n|e|f|\n|g|h|", (1, 1))
    try edit("|a|b|\n|--|--|\n|c|d|\n|e|f|\n|g|h|", 3, 1, .deleteRow, "|a|b|\n|--|--|\n|c|d|\n|e|f|", (2, 1))
    try equal(tableChange(ParsedText(s), CellPlace(table: 0, row: 0, column: 0), .deleteRow), nil)
  }
  check("table edit/columns") {
    let s = "  || 🥝|    \n | :-:|  ------ |\n|a  \n|x|y|z|  "
    try edit(s, 0, 0, .columnLeft, "  |  || 🥝|    \n | --- | :-:|  ------ |\n|  |a  \n|  |x|y|z|  ", (0, 0))
    try edit(s, 0, 1, .columnRight, "  || 🥝|  |    \n | :-:|  ------ | --- |\n|a  |  |  |\n|x|y|  |z|  ", (0, 2))
    try edit(s, 1, 1, .deleteColumn, "  ||    \n | :-:|\n|a  \n|x|z|  ", (1, 1))
    try edit("|a|b|c|\n|--|--|--|\n|x|y|z|", 1, 0, .deleteColumn, "|b|c|\n|--|--|\n|y|z|", (1, 0))
    try edit("|a|b|c|\n|--|--|--|\n|x|y|z|", 0, 2, .deleteColumn, "|a|b|\n|--|--|\n|x|y|", (0, 1))
    try edit("| a | b\n|---| -\n|x| y", 0, 1, .deleteColumn, "| a \n|---\n|x", (0, 0))
    try edit("|a|b|\n|---|\n|x|", 0, 0, .deleteColumn, "|b|\n|---|\n|", (0, 0))
    try equal(tableChange(ParsedText("|a|\n|-|"), CellPlace(table: 0, row: 0, column: 0), .deleteColumn), nil)
  }
  check("review4 8: deleting from unframed rules") {
    try edit("|a|b|\n:-|-", 0, 0, .deleteColumn, "|b|\n|-", (0, 0))
    try edit("|a|b|\n-|:-", 0, 1, .deleteColumn, "|a|\n-|", (0, 0))
  }
  check("table edit/delete table") {
    try edit("|a|\n|-|\nafter", 0, 0, .deleteTable, "after", nil, at: 0)
    try edit("before\n|a|\n|-|", 0, 0, .deleteTable, "before", nil, table: 7, at: 6)
    try edit("|a|\n|-|", 0, 0, .deleteTable, "", nil, at: 0)
    try edit("before\n|a|\n|-|\nafter", 0, 0, .deleteTable, "before\nafter", nil, table: 7, at: 7)
  }
  check("table edit/rule") {
    let s = "|a|b|c|\n  | -  |  :------: |  \n|x|y|z|"
    try edit(s, 1, 0, .align(.right), "|a|b|c|\n  | -:  |  :------: |  \n|x|y|z|", (1, 0))
    try edit(s, 1, 1, .align(.left), "|a|b|c|\n  | -  |  :------ |  \n|x|y|z|", (1, 1))
    try edit(s, 1, 1, .width(3.75), "|a|b|c|\n  | -  |  :--------: |  \n|x|y|z|", (1, 1))
    try edit(s, 0, 0, .width(0.5), "|a|b|c|\n  | -----  |  :------: |  \n|x|y|z|", (0, 0))
    try edit(s, 0, 1, .width(nil), "|a|b|c|\n  | -  |  :---: |  \n|x|y|z|", (0, 1))
    try edit(s, 0, 2, .align(.center), "|a|b|c|\n  | -  |  :------: | :---: |  \n|x|y|z|", (0, 2))
    try edit("|a|b|c|\n|---\n|x|", 0, 2, .width(4), "|a|b|c|\n|---| --- | -------- |\n|x|", (0, 2))
    try edit(s, 1, 2, .autoWidths, "|a|b|c|\n  | -  |  :---: |  \n|x|y|z|", (1, 2))
    try edit("|a|b|c|\n|:------- |  -:| -----: |", 0, 0, .autoWidths, "|a|b|c|\n|:--- |  -:| ---: |", (0, 0))
    try equal(tableChange(ParsedText("|a|\n|-|"), CellPlace(table: 0, row: 0, column: 0), .autoWidths), nil)
  }
  check("table edit/clear and copy") {
    let s = "|h|  z  |\n|:-----:|---:|\n||  `x|y` \\|<BR> 🥝  |\n|one|last  "
    let p = ParsedText(s), c = CellPlace(table: 0, row: 2, column: 1)
    let before = Place(selection: NSRange(location: 1, length: 0), cell: c)
    try applyTableEdit(s, clearCells(p, 0, rows: 1...2, columns: 0...1, caret: c), "|h|  z  |\n|:-----:|---:|\n| |    |\n| |  |", before, c)
    let copied = copiedCells(p, 0, rows: 1...2, columns: 0...1)
    try equal(copied.markdown, "||  `x|y` \\|<BR> 🥝  |\n| :---: | ---: |\n|one|last  |")
    try equal(copied.html, "<table><tr><th style=\"text-align:center\"></th><th style=\"text-align:right\">`x|y` |<br style=\"mso-data-placement:same-cell\"> 🥝</th></tr><tr><td style=\"text-align:center\">one</td><td style=\"text-align:right\">last</td></tr></table>")
    let short = "|&<>\"|**b**|\n|---|---|\n| x|"
    let cp = copiedCells(ParsedText(short), 0, rows: 0...1, columns: 0...1)
    try equal(cp.markdown, "|&<>\"|**b**|\n| --- | --- |\n| x| |")
    try equal(cp.html, "<table><tr><th>&amp;&lt;&gt;&quot;</th><th>**b**</th></tr><tr><td>x</td><td></td></tr></table>")
    try equal(clearCells(ParsedText("||  |\n|---|---|"), 0, rows: 0...0, columns: 0...1, caret: CellPlace(table: 0, row: 0, column: 0)), nil)
  }
  check("table edit/leave empty row") {
    let s = "|a|\n|-|\n  | |  \nnext", c = CellPlace(table: 0, row: 1, column: 0)
    try applyTableEdit(s, leaveEmptyRow(ParsedText(s), c), "|a|\n|-|\n\nnext", Place(selection: NSRange(location: 12, length: 0), cell: c), nil, at: 8)
    try applyTableEdit("|a|\n|-|\n| |", leaveEmptyRow(ParsedText("|a|\n|-|\n| |"), c), "|a|\n|-|\n", Place(selection: NSRange(location: 10, length: 0), cell: c), nil, at: 8)
    try equal(leaveEmptyRow(ParsedText("|a|\n|-|\n|<br>|"), c), nil)
    try equal(leaveEmptyRow(ParsedText(s), CellPlace(table: 0, row: 0, column: 0)), nil)
    try equal(leaveEmptyRow(ParsedText("|a|\n|-|\n| |\n| |"), c), nil)
  }
  check("table edit/short and open cells") {
    try edit("|a|b|\n|---|---|\n| |last", 1, 1, .deleteColumn, "|a|\n|---|\n| |", (1, 0))
    try edit("|a|b|\n| --- |\n|\tlast", 1, 0, .deleteColumn, "|b|\n| --- |\n|", (1, 0))
    try edit("|a|b|\n  --\n|x|y|", 0, 0, .align(.left), "|a|b|\n  :--\n|x|y|", (0, 0))
    try edit("|a|b|\n|---|---|\n|x|y  ", 1, 1, .columnRight, "|a|b|  |\n|---|---| --- |\n|x|y  |  |", (1, 2))
    try edit("|a|b|\n|-|---|", 0, 0, .align(.center), "|a|b|\n|:-:|---|", (0, 0))
    try edit("1. earlier\n|a|\n|-|\n9. later", 0, 0, .deleteTable, "1. earlier\n9. later", nil, table: 11, at: 11)
    let c = CellPlace(table: 0, row: 1, column: 0)
    let s = "|a|b|\n|---|---|\n|`open"
    try edit(s, 1, 0, .columnRight, "|a|  |b|\n|---| --- |---|\n|`open|  |", (1, 1))
    try equal(copiedCells(ParsedText(s), 0, rows: 1...1, columns: 0...1).markdown, "|`open| |\n| --- | --- |")
    let short = "|a|b|\n|---|---|\n|x|"
    try applyTableEdit(short, clearCells(ParsedText(short), 0, rows: 1...1, columns: 0...1, caret: c),
      "|a|b|\n|---|---|\n| |", Place(selection: NSRange(location: 0, length: 0), cell: c), c)
  }
  check("backticks are letters in a cell when a cell beside it would make a code with them") {
    func write(_ line: String, _ c: Int, _ words: String) throws -> String {
      let l = line as NSString, span = CellSpot(l, c).words, old = CellText(l.substring(with: span)), (a, b) = common(old.words as NSString, words as NSString)
      let gone = old.source(NSRange(location: a, length: old.words.utf16.count - a - b)), put = (words as NSString).substring(with: NSRange(location: a, length: words.utf16.count - a - b))
      guard let w = cellWrite(l, c, span: span, gone: NSRange(location: span.location + gone.location, length: gone.length), put: put, words: words) else { throw Failure(what: "\(words.debugDescription) can't be written in \(line)") }
      let new = l.replacingCharacters(in: w.range, with: w.text) as NSString
      try expect(cells(new).count == max(cells(l).count, c + 1) && same(CellText(new.substring(with: w.span)).words, words), "\(words.debugDescription) in \(line): \(new)")
      for (i, r) in cells(l).enumerated() where i != c { try equal(new.substring(with: cells(new)[i]), l.substring(with: r), "the cell beside it") }
      return new as String
    }
    try equal(try write("| - ``` | ``\\`😀``😀 |", 1, "```😀```😀"), "| - ``` | \\```😀\\```😀 |".replacingOccurrences(of: "\\```", with: "\\`\\`\\`"))
    try equal(try write("| ` | 字 |", 1, "字`"), "| ` | 字\\` |")
    try equal(try write("| 字 | ` |", 0, "字`"), "| 字\\` | ` |")
    try equal(try write("| `` | `a` b |", 1, "`a` ``b"), "| `` | `a` \\`\\`b |")
    var dice = Seeded(24)
    let bits = ["`", "`", "``", "```", "a", "字", "😀", " ", "|", "\\", "\n", "**"]
    for _ in 0..<20000 {
      let line = "|" + (0..<3).map { _ in " " + CellText.whole((0..<Int.random(in: 0...4, using: &dice)).map { _ in bits.randomElement(using: &dice)! }.joined()) + " |" }.joined()
      guard cells(line as NSString).count == 3 else { continue }
      let c = Int.random(in: 0..<3, using: &dice), words = CellText((line as NSString).substring(with: CellSpot(line as NSString, c).words)).words as NSString
      let at = words.rangeOfComposedCharacterSequences(for: NSRange(location: Int.random(in: 0...words.length, using: &dice), length: 0)).location
      _ = try write(line, c, words.replacingCharacters(in: NSRange(location: at, length: 0), with: bits.randomElement(using: &dice)!))
    }
  }
  check("table edit/a row moved") {
    let s = "|h|i|\n|:--|---|\n  |a| b  |  \n|c\n| e |f|g|\nafter"
    try edit(s, 1, 1, .moveRow(1), "|h|i|\n|:--|---|\n|c\n  |a| b  |  \n| e |f|g|\nafter", (2, 1))
    try edit(s, 2, 0, .moveRow(-1), "|h|i|\n|:--|---|\n|c\n  |a| b  |  \n| e |f|g|\nafter", (1, 0))
    try edit(s, 3, 2, .moveRow(-1), "|h|i|\n|:--|---|\n  |a| b  |  \n| e |f|g|\n|c\nafter", (2, 2))
    for (row, by) in [(0, 1), (0, -1), (1, -1), (3, 1)] { try equal(tableChange(ParsedText(s), CellPlace(table: 0, row: row, column: 0), .moveRow(by)), nil, "row \(row) by \(by)") }
    // line breaks stay where they are, whatever they are written as
    try edit("|h|\r\n|-|\r\n|a|\r\n|c|", 1, 0, .moveRow(1), "|h|\r\n|-|\r\n|c|\r\n|a|", (2, 0))
    try edit("|h|\r\n|-|\r\n|a|\r\n|c|", 2, 0, .moveRow(-1), "|h|\r\n|-|\r\n|c|\r\n|a|", (1, 0))
    try edit("|h|\r\n|-|\r\n|a|\r\n|c\r\n尾", 1, 0, .moveRow(1), "|h|\r\n|-|\r\n|c\r\n|a|\r\n尾", (2, 0))
    try edit("|h|\n|-|\n|a|\n|c|\r\n尾", 1, 0, .moveRow(1), "|h|\n|-|\n|c|\n|a|\r\n尾", (2, 0))
  }
  check("table edit/a column moved") {
    let s = "|h|  i |j|\n| :-- | -----: |---|\n|a| b  |c|  \n|x"
    try edit(s, 1, 0, .moveColumn(1), "|  i |h|j|\n| -----: | :-- |---|\n| b  |a|c|  \n|  |x", (1, 1))
    try edit(s, 0, 1, .moveColumn(-1), "|  i |h|j|\n| -----: | :-- |---|\n| b  |a|c|  \n|  |x", (0, 0))
    try edit(s, 2, 2, .moveColumn(-1), "|h|j|  i |\n| :-- |---| -----: |\n|a|c| b  |  \n|x", (2, 1))
    for (column, by) in [(0, -1), (2, 1)] { try equal(tableChange(ParsedText(s), CellPlace(table: 0, row: 1, column: column), .moveColumn(by)), nil, "column \(column) by \(by)") }
    // a rule short of it, without its pipes; a last cell without one: empty it would be none, a \\ would make its pipe a letter
    try edit("|a|b|\n:-----|-", 0, 0, .moveColumn(1), "|b|a|\n-|:-----", (0, 1))
    try edit("|a|b|\n| :---: |", 0, 0, .moveColumn(1), "|b|a|\n| --- | :---: |", (0, 1))
    try edit("|a|b|\n|---|---|\n| |c", 1, 1, .moveColumn(-1), "|b|a|\n|---|---|\n|c| |", (1, 0))
    try edit("|a|b|\n|---|---|\n|c|d\\", 1, 1, .moveColumn(-1), "|b|a|\n|---|---|\n|d\\ |c", (1, 0))
    // (a backtick by itself would make a code with those it comes before)
    try edit("|a|b|\n|---|---|\n| `c` | ` d |", 1, 1, .moveColumn(-1), "|b|a|\n|---|---|\n| \\` d | `c` |", (1, 0))
  }
  check("table edit/moved about at random, and back") {
    var dice = Seeded(77)
    func n(_ a: ClosedRange<Int>) -> Int { Int.random(in: a, using: &dice) }
    let bits = ["", " ", "x", "  y ", "🥝", "\\|", "`a|b`", "a<BR />b", "**x**", "` z", "`q`", "p\\"]
    for trial in 0..<3000 {
      func row(_ all: [String]) -> String {
        let cells = (0..<n(1...4)).map { _ in all.randomElement(using: &dice)! }, last = cells.last!
        return "|" + cells.map { $0.hasSuffix("\\") ? $0 + " " : $0 }.joined(separator: "|") + (last.allSatisfy(\.isWhitespace) || n(0...2) > 0 ? "|" : "")
      }
      let lines = [row(bits), row(["---", " :-- ", "-----:", ":--:"])] + (0..<n(0...3)).map { _ in row(bits) }
      let source = "前\n" + lines.joined(separator: "\n") + "\n后", p = ParsedText(source), g = lines.map { l in cells(l as NSString).map { CellText((l as NSString).substring(with: $0)).words.trimmingCharacters(in: .whitespaces) } }
      let rows = lines.count - 1, columns = g.map(\.count).max()!, c = CellPlace(table: 2, row: n(0...rows - 1), column: n(0...columns - 1)), by = n(0...1) * 2 - 1
      let context = "trial \(trial) \(source.debugDescription) \(c) by \(by)"
      func full(_ r: [String]) -> [String] { r + Array(repeating: "", count: columns - r.count) }
      func grid(_ s: String) -> [[String]] { s.components(separatedBy: "\n").dropFirst().dropLast().map { l in full(cells(l as NSString).map { CellText((l as NSString).substring(with: $0)).words.trimmingCharacters(in: .whitespaces) }) } }
      let rule = tableColumns(lines[1] as NSString), before = Place(selection: NSRange(location: 2, length: 0), cell: c)
      func result(_ x: TableChange) -> String { let s = NSMutableString(string: source); for q in x.pieces.reversed() { s.replaceCharacters(in: q.range, with: q.text) }; return s as String }
      if let x = tableChange(p, c, .moveRow(by)) {
        try expect(c.row > 0 && c.row + by > 0 && c.row + by < rows, context)
        var want = lines; want.swapAt(c.row + 1, c.row + 1 + by)
        try equal(result(x), "前\n" + want.joined(separator: "\n") + "\n后", context)
        if want != lines { try applyTableEdit(source, x, result(x), before, CellPlace(table: 2, row: c.row + by, column: c.column)) }
      } else { try expect(c.row == 0 || c.row + by == 0 || c.row + by == rows, context) }
      if let x = tableChange(p, c, .moveColumn(by)) {
        let k = c.column + by, now = result(x)
        try expect(k >= 0 && k < columns, context)
        var want = g.map(full); for i in want.indices where i != 1 { want[i].swapAt(c.column, k) }
        var got = grid(now); got[1] = want[1]
        try equal(got, want, context + "\n  \(now.debugDescription)")
        let none = TableColumn(align: nil, width: nil)
        var r = rule + Array(repeating: none, count: columns - rule.count), q = tableColumns(now.components(separatedBy: "\n")[2] as NSString)
        r.swapAt(c.column, k)
        q += Array(repeating: none, count: columns - q.count)
        try equal(q, r, context)
        if now != source { try applyTableEdit(source, x, now, before, CellPlace(table: 2, row: c.row, column: k)) }
      } else { try expect(c.column + by < 0 || c.column + by == columns, context) }
    }
  }
  check("table edit/random 3000 operations", randomTableEdits)

}

// Each trial starts with independently generated source, so the checking of untouched cells does not rely on the edits.
private func randomTableEdits() throws {
  var rng = Seeded(0xE0175)
  func number(_ a: ClosedRange<Int>) -> Int { Int.random(in: a, using: &rng) }
  func pick<T>(_ a: [T]) -> T { a.randomElement(using: &rng)! }
  func generatedRow(_ rule: Bool) -> String {
    let count = number(1...5)
    let values = (0..<count).map { _ -> String in
      let words: String
      if rule {
        words = pick(["", ":"]) + String(repeating: "-", count: number(1...9)) + pick(["", ":"])
      } else {
        words = pick(["", "", "x", "🥝", "e\u{301}", "\\|", "`a|b`", "<br>", "a<BR />b", "**x**", "a\\", "&<>"])
      }
      return pick(["", " ", "  ", "\t"]) + words + (words.hasSuffix("\\") ? " " : pick(["", " ", "  "]))
    }
    let closed = number(0...1) == 0 || values.last!.allSatisfy(\.isWhitespace)
    return pick(["", " ", "\t"]) + "|" + values.joined(separator: "|") + (closed ? "|" + pick(["", " ", "  "]) : "")
  }
  func snapshot(_ text: String) -> [[String]] {
    text.components(separatedBy: "\n").map { line in
      let s = line as NSString
      return cellSpans(s).map { s.substring(with: $0.outer) }
    }
  }
  var applied = 0
  for trial in 0..<4500 {
    if applied == 3000 { break }
    let prefix = pick(["", "前🥝\n", "before\n1. previous\n"])
    let suffix = pick(["", "\n", "\n后文", "\n9. after\n"])
    let count = number(1...5)
    var lines = [generatedRow(false), generatedRow(true)] + (1..<count).map { _ in generatedRow(false) }
    if count > 1 && number(0...4) == 0 { lines[lines.count - 1] = "  | |  |  " }
    let table = lines.joined(separator: "\n"), source = prefix + table + suffix
    let old = snapshot(table), maxCols = old.map(\.count).max()!
    let start = prefix.utf16.count, p = ParsedText(source)
    let row = number(0...count - 1), col = number(0...maxCols - 1)
    let c = CellPlace(table: start, row: row, column: col)
    let rowLine = row == 0 ? 0 : row + 1
    let oldRule = tableColumns(lines[1] as NSString)
    let context = "trial \(trial) \(source.debugDescription) row=\(row) col=\(col)"
    try equal(p.blocks.filter { $0.kind == .table }.count, 1, context)
    let spot = CellSpot(lines[rowLine] as NSString, col)
    let before = Place(selection: NSRange(location: p.starts[p.lineIndex(at: start) + rowLine] + spot.words.location, length: 0), cell: c)
    let ops: [TableOp] = [.rowAbove, .rowBelow, .columnLeft, .columnRight, .deleteRow, .deleteColumn, .deleteTable,
                          .align(pick([.left, .center, .right])), .width(pick([nil, 1, 3.75, 6.5])), .autoWidths]
    let opIndex = number(0...11)
    let op = opIndex < ops.count ? ops[opIndex] : nil
    let lastCell = CellPlace(table: start, row: count - 1, column: col)
    let selectedRows = min(row, number(0...count - 1))...row
    let selectedCols = min(col, number(0...maxCols - 1))...col
    let copied = copiedCells(p, start, rows: selectedRows, columns: selectedCols)
    let copyParsed = ParsedText(copied.markdown)
    try equal(copyParsed.blocks, [Block(kind: .table, lines: 0..<(selectedRows.count + 1))], context)
    let copyRows = snapshot(copied.markdown)
    for (j, r) in selectedRows.enumerated() {
      let cells = old[r == 0 ? 0 : r + 1]
      let wanted = selectedCols.map { $0 < cells.count ? cells[$0] : " " }
      try equal(copyRows[j == 0 ? 0 : j + 1], wanted, context)
    }
    try equal(tableColumns(copied.markdown.components(separatedBy: "\n")[1] as NSString),
      selectedCols.map { TableColumn(align: $0 < oldRule.count ? oldRule[$0].align : nil, width: nil) }, context)
    let change: TableChange?
    var target: CellPlace? = c
    if let op {
      change = tableChange(p, c, op)
      switch op {
      case .rowBelow: target?.row += 1
      case .columnRight: target?.column += 1
      case .deleteRow:
        if row == count - 1 { target?.row -= 1 }
        if row > 0 { target?.column = min(col, max(0, old.enumerated().filter { $0.offset != rowLine }.map { $0.element.count }.max()! - 1)) }
      case .deleteColumn: target?.column = max(0, min(col, maxCols - 2))
      case .deleteTable: target = nil
      default: break
      }
    } else if opIndex == 10 {
      change = clearCells(p, start, rows: selectedRows, columns: selectedCols, caret: c)
    } else {
      change = leaveEmptyRow(p, lastCell)
      target = nil
    }
    guard let change else {
      let allowed: Bool
      switch op {
      case .deleteRow: allowed = row == 0
      case .deleteColumn: allowed = maxCols == 1
      case .align(let a): allowed = col < oldRule.count && oldRule[col].align == a
      case .width(let w):
        let dashes = w.map { max(5, Int(($0 * 2).rounded())) } ?? 3
        allowed = col < oldRule.count && old[1][col].filter { $0 == "-" }.count == dashes
      case .autoWidths: allowed = oldRule.allSatisfy { $0.width == nil }
      case nil where opIndex == 10:
        allowed = selectedRows.allSatisfy { r in
          let cells = old[r == 0 ? 0 : r + 1]
          return selectedCols.allSatisfy { k in k >= cells.count || cells[k].allSatisfy(\.isWhitespace) }
        }
      case nil: allowed = count == 1 || !old.last!.allSatisfy { $0.allSatisfy(\.isWhitespace) }
      default: allowed = false
      }
      try expect(allowed, "\(context) unexpectedly missing \(String(describing: op))")
      continue
    }
    applied += 1
    let result = NSMutableString(string: source)
    for q in change.pieces.reversed() { result.replaceCharacters(in: q.range, with: q.text) }
    let after = result as String
    do {
      try applyTableEdit(source, change, after, before, target)
      if op == .deleteTable {
        let remaining = !suffix.isEmpty ? prefix + String(suffix.dropFirst()) : (prefix.isEmpty ? "" : String(prefix.dropLast()))
        try expect(same(after, remaining), "outside deleted table changed")
        try equal(ParsedText(after).blocks.filter { $0.kind == .table }.count, 0)
        continue
      }
      let fresh = ParsedText(after)
      let tables = fresh.blocks.filter { $0.kind == .table }
      try equal(tables.count, 1)
      let block = tables[0], from = fresh.starts[block.lines.lowerBound], end = NSMaxRange(fresh.lineRange(block.lines.upperBound - 1))
      try equal(from, start)
      try expect(same(fresh.string.substring(to: from), prefix), "prefix changed")
      let leave = opIndex == 11
      try expect(same(fresh.string.substring(from: end), (leave ? "\n" : "") + suffix), "suffix changed")
      let new = snapshot(fresh.string.substring(with: NSRange(location: from, length: end - from)))
      let newRule = tableColumns(fresh.string.substring(with: fresh.lineRange(block.lines.lowerBound + 1)) as NSString)
      let newMax = new.map(\.count).max()!
      var expectedRows = old.count
      var expectedCols = maxCols
      var rowMap = old.indices.map(Optional.some)
      switch op {
      case .rowAbove:
        expectedRows += 1
        if row == 0 { rowMap = [nil, 1, 0] + rowMap.dropFirst(2) }
        else { rowMap.insert(nil, at: rowLine) }
      case .rowBelow:
        expectedRows += 1; rowMap.insert(nil, at: max(1, rowLine) + 1)
      case .deleteRow:
        expectedRows -= 1; rowMap.remove(at: rowLine)
        expectedCols = rowMap.compactMap { $0 }.map { old[$0].count }.max()!
      case .columnLeft, .columnRight: expectedCols += 1
      case .deleteColumn: expectedCols -= 1
      case nil where leave:
        expectedRows -= 1; rowMap.removeLast()
        expectedCols = rowMap.compactMap { $0 }.map { old[$0].count }.max()!
      default: break
      }
      try equal(new.count, expectedRows)
      try equal(newMax, expectedCols)
      for (j, original) in rowMap.enumerated() {
        guard let i = original else {
          try equal(new[j], Array(repeating: "  ", count: maxCols))
          continue
        }
        let cells = old[i]
        switch op {
        case .columnLeft, .columnRight:
          let k = col + (op == .columnRight ? 1 : 0)
          try equal(new[j].count, max(cells.count, k) + 1)
          for n in cells.indices {
            try expect(same(cells[n], new[j][n < k ? n : n + 1]), "old cell \(i),\(n) changed")
          }
          try equal(new[j][k], i == 1 ? " --- " : "  ")
        case .deleteColumn:
          let soleRule = i == 1 && cells.count == 1 && col == 0
          try equal(new[j].count, soleRule ? 1 : cells.count - (col < cells.count ? 1 : 0))
          for n in cells.indices where n != col {
            try expect(same(cells[n], new[j][n < col ? n : n - 1]), "old cell \(i),\(n) changed")
          }
        default:
          let ruleEdit = i == 1 && (opIndex == 7 || opIndex == 8 || opIndex == 9)
          let growsRule = ruleEdit && opIndex != 9 && col >= cells.count
          try equal(new[j].count, growsRule ? col + 1 : cells.count)
          for n in cells.indices {
            let affectedRule = ruleEdit && (op == .autoWidths ? oldRule[n].width != nil : n == col)
            let affectedClear = opIndex == 10 && i != 1 && selectedRows.contains(i == 0 ? 0 : i - 1) && selectedCols.contains(n)
            if affectedClear {
              try expect(!new[j][n].isEmpty && new[j][n].allSatisfy(\.isWhitespace), "cell not cleared")
            } else if !affectedRule {
              try expect(same(cells[n], new[j][n]), "old cell \(i),\(n) changed")
            }
          }
        }
      }
      switch op {
      case .align(let a):
        try equal(newRule[col].align, a)
        try equal(newRule[col].width, col < oldRule.count ? oldRule[col].width : nil)
      case .width(let w):
        try equal(newRule[col].width, w.map { max(5, ($0 * 2).rounded()) / 2 })
        try equal(newRule[col].align, col < oldRule.count ? oldRule[col].align : nil)
      case .autoWidths:
        try equal(newRule, oldRule.map { TableColumn(align: $0.align, width: nil) })
      default: break
      }
      if opIndex == 7 || opIndex == 8 {
        for k in oldRule.indices where k != col { try equal(newRule[k], oldRule[k]) }
      }
    } catch let f as Failure {
      throw Failure(what: "\(context) op=\(String(describing: op)) index=\(opIndex)\n  after=\(after.debugDescription)\n  \(f.what)")
    }
  }
  try equal(applied, 3000, "successful random operations")
}
