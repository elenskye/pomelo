// Measure unchanged cell text only once, using the same TextKit layout as the active cell.
import AppKit

final class TableMeasure {
  private struct WidthKey: Hashable { let raw: String; let head: Bool }
  private struct HeightKey: Hashable { let raw: String; let head: Bool; let width: CGFloat }
  private var rows: [String: [String]] = [:]
  private var widths: [WidthKey: CGFloat] = [:]
  private var heights: [HeightKey: CGFloat] = [:]
  private var words: [String: String] = [:]

  static func layout(_ words: String, width: CGFloat, attributes: [NSAttributedString.Key: Any]) -> (NSTextStorage, NSLayoutManager, NSTextContainer) {
    let storage = NSTextStorage(string: words, attributes: attributes)
    let layout = NSLayoutManager()
    let container = NSTextContainer(size: NSSize(width: max(1, width - TableGrid.pad * 2), height: .greatestFiniteMagnitude))
    container.lineFragmentPadding = 0
    storage.addLayoutManager(layout)
    layout.addTextContainer(container)
    layout.ensureLayout(for: container)
    return (storage, layout, container)
  }
  /// The column its longest line asks for.
  static func width(_ words: String, _ theme: Theme, head: Bool) -> CGFloat {
    let font = theme.body(bold: head)
    let line = words.components(separatedBy: "\n").map { ($0 as NSString).size(withAttributes: [.font: font]).width }.max() ?? 0
    return min(theme.size * 24, ceil(line + TableGrid.pad * 2 + 2))
  }
  func measure(_ p: ParsedText, _ block: Int, _ theme: Theme, preview: (column: Int, width: CGFloat)? = nil) -> TableGrid.Shape {
    let lines = p.blocks[block].lines
    let raw = lines.filter { $0 != lines.lowerBound + 1 }.map { i in
      let l = p.string.substring(with: p.lineRange(i))
      if let r = rows[l] { return r }
      let s = l as NSString, r = cellSpans(s).map { s.substring(with: $0.outer).allSatisfy(\.isWhitespace) ? "" : s.substring(with: $0.words) }
      rows[l] = r
      return r
    }
    var columns = tableColumns(p.string.substring(with: p.lineRange(lines.lowerBound + 1)) as NSString)
    let n = max(1, columns.count, raw.map(\.count).max() ?? 1)
    while columns.count < n { columns.append(TableColumn(align: nil, width: nil)) }
    let text = raw.map { row in row.map { s -> String in
      if let w = words[s] { return w }
      let w = CellText(s).words
      words[s] = w
      return w
    } }
    var w = columns.map { $0.width.map { CGFloat($0) * theme.size } ?? theme.size * 3 }
    for (r, row) in raw.enumerated() {
      for (c, s) in row.enumerated() where columns[c].width == nil {
        let k = WidthKey(raw: s, head: r == 0)
        let measured: CGFloat
        if let v = widths[k] { measured = v } else {
          measured = Self.width(text[r][c], theme, head: r == 0)
          widths[k] = measured
        }
        w[c] = max(w[c], measured)
      }
    }
    if let preview, w.indices.contains(preview.column) { w[preview.column] = preview.width }
    let h = raw.enumerated().map { r, row -> CGFloat in
      var height = theme.lineHeight()
      for (c, s) in row.enumerated() {
        let k = HeightKey(raw: s, head: r == 0, width: w[c])
        if let v = heights[k] { height = max(height, v); continue }
        let (storage, layout, container) = Self.layout(text[r][c], width: w[c], attributes: TableGrid.attributes(theme, head: r == 0))
        let v = withExtendedLifetime(storage) { max(layout.usedRect(for: container).height, layout.extraLineFragmentUsedRect.maxY) }
        heights[k] = v
        height = max(height, v)
      }
      return ceil(height) + 6
    }
    if rows.count > 12000 { rows.removeAll() }
    if widths.count > 30000 { widths.removeAll(); words.removeAll() }
    if heights.count > 60000 { heights.removeAll() }
    return TableGrid.Shape(widths: w, heights: h, words: text, columns: columns)
  }
}
