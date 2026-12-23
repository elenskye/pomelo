// How wide the columns are and how tall the rows: the cells dressed as they are drawn (marks hidden), laid out by the same
// TextKit as the cell being written. A cell that hasn't changed is laid out once.
import AppKit

final class TableMeasure {
  private struct WidthKey: Hashable { let raw: String; let head: Bool }
  private struct HeightKey: Hashable { let raw: String; let head: Bool; let width: CGFloat }
  private var rows: [String: [Cell]] = [:]
  private var widths: [WidthKey: CGFloat] = [:]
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
    words.enumerateAttribute(.pmAtom, in: NSRange(location: 0, length: words.length)) { v, _, _ in
      switch (v as? AtomBox)?.kind {
      case .drawn(let k)?: needs[c.raw, default: []].insert(k)
      case .file?: pictured.insert(c.raw)
      default: break
      }
    }
    return words
  }

  /// The column its longest line asks for.
  func width(_ c: Cell, head: Bool, _ s: Styler) -> CGFloat {
    if c.inlines.isEmpty { return Self.width(c.text.words, s.theme, head: head) }
    let l = Laid(dressed(c, head: head, width: nil, s), width: 100_000, s)
    var line: CGFloat = 0
    l.layout.enumerateLineFragments(forGlyphRange: l.layout.glyphRange(for: l.container)) { _, used, _, _, _ in line = max(line, used.maxX) }
    return Self.column(line, s.theme)
  }
  static func width(_ words: String, _ theme: Theme, head: Bool) -> CGFloat {
    let font = theme.body(bold: head)
    return column(words.components(separatedBy: "\n").map { ($0 as NSString).size(withAttributes: [.font: font]).width }.max() ?? 0, theme)
  }
  private static func column(_ line: CGFloat, _ theme: Theme) -> CGFloat { min(theme.size * 24, ceil(line + TableGrid.pad * 2 + 2)) }

  /// These cells are drawn otherwise now; nil: all of them.
  func forget(_ come: Set<Drawings.Come>?) {
    laid.removeAllObjects()
    guard let come else {
      (widths, heights, needs, pictured) = ([:], [:], [:], [])
      return
    }
    let keys = Set(come.compactMap { c -> RenderKey? in if case .render(let k) = c { return k }; return nil })
    let raws = Set(needs.filter { !$0.value.isDisjoint(with: keys) }.keys)
    guard !raws.isEmpty else { return }
    widths = widths.filter { !raws.contains($0.key.raw) }
    heights = heights.filter { !raws.contains($0.key.raw) }
    for r in raws { needs[r] = nil }
  }
  /// Whether any of it is in a cell.
  func uses(_ come: Set<Drawings.Come>) -> Bool {
    come.contains { c in
      switch c {
      case .render(let k): return needs.values.contains { $0.contains(k) }
      case .file: return !pictured.isEmpty
      }
    }
  }
  func keys(_ cells: [[Cell]]) -> Set<RenderKey> { needs.isEmpty ? [] : cells.joined().reduce(into: []) { if let k = needs[$1.raw] { $0.formUnion(k) } } }

  func measure(_ p: ParsedText, _ block: Int, _ s: Styler, preview: (column: Int, width: CGFloat)? = nil) -> TableGrid.Shape {
    let lines = p.blocks[block].lines, theme = s.theme
    let cells = lines.filter { $0 != lines.lowerBound + 1 }.map { i in
      let l = p.string.substring(with: p.lineRange(i))
      if let r = rows[l] { return r }
      let s = l as NSString, r = cellSpans(s).map { Cell(s, p.lines[i], s.substring(with: $0.outer).allSatisfy(\.isWhitespace) ? NSRange(location: $0.words.location, length: 0) : $0.words) }
      rows[l] = r
      return r
    }
    var columns = tableColumns(p.string.substring(with: p.lineRange(lines.lowerBound + 1)) as NSString)
    let n = max(1, columns.count, cells.map(\.count).max() ?? 1)
    while columns.count < n { columns.append(TableColumn(align: nil, width: nil)) }
    var w = columns.map { $0.width.map { CGFloat($0) * theme.size } ?? theme.size * 3 }
    for (r, row) in cells.enumerated() {
      for (i, c) in row.enumerated() where columns[i].width == nil {
        let k = WidthKey(raw: c.raw, head: r == 0)
        let measured: CGFloat
        if let v = widths[k] { measured = v } else {
          measured = width(c, head: r == 0, s)
          widths[k] = measured
        }
        w[i] = max(w[i], measured)
      }
    }
    if let preview, w.indices.contains(preview.column) { w[preview.column] = preview.width }
    let h = cells.enumerated().map { r, row -> CGFloat in
      var height = theme.lineHeight()
      for (i, c) in row.enumerated() {
        let k = HeightKey(raw: c.raw, head: r == 0, width: w[i])
        if let v = heights[k] { height = max(height, v); continue }
        let v = Laid(dressed(c, head: r == 0, width: w[i], s), width: w[i] - TableGrid.pad * 2, s).height
        heights[k] = v
        height = max(height, v)
      }
      return ceil(height) + 6
    }
    if rows.count > 12000 { rows.removeAll() }
    if widths.count > 30000 { widths.removeAll() }
    if heights.count > 60000 { heights.removeAll() }
    return TableGrid.Shape(widths: w, heights: h, words: cells.map { $0.map(\.text.words) }, columns: columns, cells: cells)
  }
}
