// How wide the columns are and how tall the rows: the cells dressed as they are drawn (marks hidden), laid out by the same
// TextKit as the cell being written. A cell that hasn't changed is laid out once; one whose lines all fit its column isn't
// laid out for its height at all (`Ask.whole`). A table keeps its rows from one change to the next: only a line that reads
// otherwise is looked up again, and a table written the same is the same shape. What a cell is drawn with coming (`forget`)
// is the only thing else that changes them.
import AppKit

final class TableMeasure {
  private struct Written: Hashable { let raw: NSString; let head: Bool }
  private struct HeightKey: Hashable { let raw: String; let head: Bool; let width: CGFloat }
  /// What a cell asks for: the column its longest line does; in one at least `whole` wide no line breaks and it is `height` tall.
  struct Ask { let column: CGFloat, whole: CGFloat, height: CGFloat }
  private final class Row {
    let line: NSString, cells: [Cell], words: [String], asks: [Ask]
    /// Its height in columns this wide.
    var widths: [CGFloat] = [], height: CGFloat = 0
    init(_ line: NSString, _ cells: [Cell], _ asks: [Ask]) { (self.line, self.cells, self.asks, words) = (line, cells, asks, cells.map(\.text.words)) }
  }
  private var rows: [Written: Row] = [:]
  /// Each table (by its block) as it was measured last.
  private var last: [Int: (source: NSString, rows: [Row], shape: TableGrid.Shape)] = [:]
  private var asks: [Written: Ask] = [:]
  private var heights: [HeightKey: CGFloat] = [:]
  /// What each cell is drawn with, by how it is written; a cell that needs nothing isn't here.
  private var needs: [String: Set<RenderKey>] = [:]
  private var pictured = Set<String>()
  private let laid = NSCache<NSString, Laid>()

  init() { laid.countLimit = 600 }

  final class Laid {
    let storage: NSTextStorage, layout: EditorLayout, container: NSTextContainer
    init(_ words: NSAttributedString, width: CGFloat, _ s: Styler) {
      storage = NSTextStorage(attributedString: words)
      layout = EditorLayout()
      layout.theme = s.theme
      layout.drawings = s.drawings
      layout.cell = true
      container = NSTextContainer(size: NSSize(width: max(1, width), height: .greatestFiniteMagnitude))
      container.lineFragmentPadding = 0
      storage.addLayoutManager(layout)
      layout.addTextContainer(container)
      layout.ensureLayout(for: container)
    }
    var height: CGFloat { max(layout.usedRect(for: container).height, layout.extraLineFragmentUsedRect.maxY) }
  }
  /// A cell in a column this wide, to be drawn.
  func laid(_ c: Cell, head: Bool, align: TableColumn.Align?, width: CGFloat, _ s: Styler) -> Laid {
    let key = "\(head) \(align.map { "\($0)" } ?? "") \(width) \(c.raw)" as NSString
    if let l = laid.object(forKey: key) { return l }
    let l = Laid(dressed(c, head: head, align: align, width: width, s), width: width - TableGrid.pad * 2, s)
    laid.setObject(l, forKey: key)
    return l
  }
  private func dressed(_ c: Cell, head: Bool, align: TableColumn.Align? = nil, width: CGFloat?, _ s: Styler) -> NSAttributedString {
    let words = s.cell(c, head: head, align: align, width: width.map { $0 - TableGrid.pad * 2 })
    if c.inlines.isEmpty { return words }
    // (looked up once: a long cell's words take their time to be told from others)
    var drawn = Set<RenderKey>(), filed = false
    words.enumerateAttribute(.pmAtom, in: NSRange(location: 0, length: words.length)) { v, _, _ in
      switch (v as? AtomBox)?.kind {
      case .drawn(let k)?: drawn.insert(k)
      case .file?: filed = true
      default: break
      }
    }
    if !drawn.isEmpty { needs[c.raw, default: []].formUnion(drawn) }
    if filed { pictured.insert(c.raw) }
    return words
  }

  /// The column its longest line asks for.
  func width(_ c: Cell, head: Bool, _ s: Styler) -> CGFloat { ask(c, head: head, s).column }
  func ask(_ c: Cell, head: Bool, _ s: Styler) -> Ask {
    let line: CGFloat, height: CGFloat
    // (a break or a tab in it, a picture, which is as large as its column lets it be: only laid out can one say)
    var sure = !c.text.words.unicodeScalars.contains { $0.value < 0x20 || (0x7F...0x9F).contains($0.value) || $0.value == 0x2028 || $0.value == 0x2029 }
    if c.inlines.isEmpty {
      (line, height) = (Self.line(c.text.words, s.theme, head: head), s.theme.lineHeight())
    } else {
      let l = Laid(dressed(c, head: head, width: nil, s), width: 100_000, s)
      var most: CGFloat = 0
      l.layout.enumerateLineFragments(forGlyphRange: l.layout.glyphRange(for: l.container)) { _, used, _, _, _ in most = max(most, used.maxX) }
      (line, height) = (most, l.height)
      if pictured.contains(c.raw) { sure = false }
    }
    return Ask(column: Self.column(line, s.theme), whole: sure ? Self.room(line) : .infinity, height: height)
  }
  static func width(_ words: String, _ theme: Theme, head: Bool) -> CGFloat { column(line(words, theme, head: head), theme) }
  private static func line(_ words: String, _ theme: Theme, head: Bool) -> CGFloat {
    let font = theme.body(bold: head)
    return words.components(separatedBy: "\n").map { ($0 as NSString).size(withAttributes: [.font: font]).width }.max() ?? 0
  }
  private static func room(_ line: CGFloat) -> CGFloat { ceil(line + TableGrid.pad * 2 + 2) }
  private static func column(_ line: CGFloat, _ theme: Theme) -> CGFloat { min(theme.size * 24, room(line)) }

  /// These cells are drawn otherwise now; nil: all of them.
  func forget(_ come: Set<Drawings.Come>?) {
    laid.removeAllObjects()
    guard let come else {
      (rows, last, asks, heights, needs, pictured) = ([:], [:], [:], [:], [:], [])
      return
    }
    let keys = Set(come.compactMap { c -> RenderKey? in if case .render(let k) = c { return k }; return nil })
    let raws = Set(needs.filter { !$0.value.isDisjoint(with: keys) }.keys)
    guard !raws.isEmpty else { return }
    (rows, last) = ([:], [:])
    asks = asks.filter { !raws.contains($0.key.raw as String) }
    heights = heights.filter { !raws.contains($0.key.raw) }
    for r in raws { needs[r] = nil }
  }
  /// Whether any of it is in a cell.
  func uses(_ come: Set<Drawings.Come>) -> Bool {
    come.contains { c in
      switch c {
      case .render(let k): return needs.values.contains { $0.contains(k) }
      case .file: return !pictured.isEmpty
      case .link: return true
      }
    }
  }
  func keys(_ cells: [[Cell]]) -> Set<RenderKey> { needs.isEmpty ? [] : cells.joined().reduce(into: []) { if let k = needs[$1.raw] { $0.formUnion(k) } } }

  func measure(_ p: ParsedText, _ block: Int, _ s: Styler, preview: (column: Int, width: CGFloat)? = nil) -> TableGrid.Shape {
    let lines = p.blocks[block].lines, theme = s.theme, from = p.starts[lines.lowerBound]
    let source = p.string.substring(with: NSRange(location: from, length: NSMaxRange(p.lineRange(lines.upperBound - 1)) - from)) as NSString
    let was = last[block]
    if preview == nil, let was, was.source.isEqual(to: source as String) { return was.shape }
    let table = rows(p, lines, was?.rows ?? [], s)
    var columns = tableColumns(p.string.substring(with: p.lineRange(lines.lowerBound + 1)) as NSString)
    let n = max(1, columns.count, table.map(\.cells.count).max() ?? 1)
    while columns.count < n { columns.append(TableColumn(align: nil, width: nil)) }
    var w = columns.map { $0.width.map { CGFloat($0) * theme.size } ?? theme.size * 3 }
    let auto = columns.map { $0.width == nil }
    for row in table { for (i, a) in row.asks.enumerated() where auto[i] { w[i] = max(w[i], a.column) } }
    if let preview, w.indices.contains(preview.column) { w[preview.column] = preview.width }
    let h = table.enumerated().map { r, row -> CGFloat in
      if row.widths == w { return row.height }
      var height = theme.lineHeight()
      for (i, a) in row.asks.enumerated() { height = max(height, w[i] >= a.whole ? a.height : tall(row.cells[i], head: r == 0, width: w[i], s)) }
      (row.widths, row.height) = (w, ceil(height) + 6)
      return row.height
    }
    let shape = TableGrid.Shape(widths: w, heights: h, words: table.map(\.words), columns: columns, cells: table.map(\.cells))
    if rows.count > 12000 { rows.removeAll() }
    if asks.count > 30000 { asks.removeAll() }
    if heights.count > 60000 { heights.removeAll() }
    if last.count > 60 { last.removeAll() }
    if preview == nil { last[block] = (source, table, shape) }
    return shape
  }
  /// `old`: the table's rows before the change; those above and below it are the same ones.
  private func rows(_ p: ParsedText, _ lines: Range<Int>, _ old: [Row], _ s: Styler) -> [Row] {
    let n = lines.count - 1, more = n - old.count
    var above = true
    return (0..<n).map { r in
      let i = lines.lowerBound + (r == 0 ? 0 : r + 1), line = p.string.substring(with: p.lineRange(i)) as NSString
      if above, r < old.count, old[r].line.isEqual(to: line as String) { return old[r] }
      above = false
      if r > 0, r - more > 0, r - more < old.count, old[r - more].line.isEqual(to: line as String) { return old[r - more] }
      return row(line, p.lines[i], head: r == 0, s)
    }
  }
  private func row(_ line: NSString, _ parsed: Line, head: Bool, _ s: Styler) -> Row {
    let key = Written(raw: line, head: head)
    if let r = rows[key] { return r }
    let cells = cellSpans(line).map { Cell(line, parsed, line.substring(with: $0.outer).allSatisfy(\.isWhitespace) ? NSRange(location: $0.words.location, length: 0) : $0.words) }
    let r = Row(line, cells, cells.map { c in
      let k = Written(raw: c.raw as NSString, head: head)
      if let a = asks[k] { return a }
      let a = ask(c, head: head, s)
      asks[k] = a
      return a
    })
    rows[key] = r
    return r
  }
  private func tall(_ c: Cell, head: Bool, width: CGFloat, _ s: Styler) -> CGFloat {
    let k = HeightKey(raw: c.raw, head: head, width: width)
    if let v = heights[k] { return v }
    let v = Laid(dressed(c, head: head, width: width, s), width: width - TableGrid.pad * 2, s).height
    heights[k] = v
    return v
  }
}
