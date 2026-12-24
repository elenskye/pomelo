// What a screen reader gets. The text as it shows: marks that make no glyphs are there (a place in the text stays one) but
// say nothing; a box says what it stands for; a table is a table with rows and cells, the one being written in is the cell's
// own editor.
import AppKit

private let silent: unichar = 0x200B // (as long as what it stands for)

private extension NSAttributedString {
  /// The words of `r`, without what isn't seen.
  func spoken(_ r: NSRange) -> String {
    let s = NSMutableString(string: (string as NSString).substring(with: r))
    for k in [NSAttributedString.Key.pmHidden, .pmGone] {
      enumerateAttribute(k, in: r) { v, h, _ in
        guard v != nil else { return }
        for i in h.location..<NSMaxRange(h) where (string as NSString).character(at: i) != 10 {
          s.replaceCharacters(in: NSRange(location: i - r.location, length: 1), with: String(utf16CodeUnits: [silent], count: 1))
        }
      }
    }
    return s as String
  }
}

/// A formula, a picture, a note set in: named, one letter of the text.
private final class Stood: NSAccessibilityElement {
  weak var view: EditorTextView?
  var at = 0
  override func accessibilityFrame() -> NSRect { view.map { $0.firstRect(forCharacterRange: NSRange(location: at, length: 1), actualRange: nil) } ?? .zero }
}

extension EditorTextView {
  private func clamped(_ r: NSRange) -> NSRange { NSIntersectionRange(r, NSRange(location: 0, length: length)) }
  override func accessibilityValue() -> String? { textStorage!.spoken(NSRange(location: 0, length: length)) }
  override func accessibilityString(for r: NSRange) -> String? { textStorage!.spoken(clamped(r)) }
  override func accessibilitySelectedText() -> String? { textStorage!.spoken(clamped(selectedRange())) }
  override func accessibilityAttributedString(for r: NSRange) -> NSAttributedString? {
    let r = clamped(r)
    guard let had = super.accessibilityAttributedString(for: r), had.length == r.length else { return NSAttributedString(string: textStorage!.spoken(r)) }
    let s = NSMutableAttributedString(attributedString: had)
    s.replaceCharacters(in: NSRange(location: 0, length: s.length), with: textStorage!.spoken(r))
    had.enumerateAttributes(in: NSRange(location: 0, length: had.length)) { a, q, _ in s.setAttributes(a, range: q) }
    for (at, e) in stood(r) { s.addAttribute(.accessibilityAttachment, value: e, range: NSRange(location: at - r.location, length: 1)) }
    return s
  }
  override func accessibilityChildren() -> [Any]? {
    let had = (super.accessibilityChildren() ?? []).filter { !($0 is NSView) }
    return had + (tables?.grids ?? []).filter { !$0.isHidden }.sorted { $0.table < $1.table }
  }

  /// What stands for something in `r`, by the letter it is.
  private func stood(_ r: NSRange) -> [(Int, Any)] {
    var out: [(Int, Any)] = []
    func say(_ at: Int, _ words: String) {
      let e = Stood()
      (e.view, e.at) = (self, at)
      e.setAccessibilityRole(.image)
      e.setAccessibilityParent(self)
      e.setAccessibilityLabel(words)
      out.append((at, e))
    }
    for q in map.pieces where q.width == 1 {
      let d = map.display(q.source.location)
      guard NSLocationInRange(d, r) else { continue }
      switch q.kind {
      case .table: if let g = tables?.grids.first(where: { $0.table == q.source.location }) { out.append((d, g)) }
      case .fold: say(d, "折起来的\(q.lines.count)行")
      default: say(d, document.text.substring(with: q.source).trimmingCharacters(in: .whitespacesAndNewlines))
      }
    }
    textStorage!.enumerateAttribute(.pmAtom, in: r) { v, q, _ in
      guard let a = v as? AtomBox else { return }
      switch a.kind {
      case .file(let n): say(q.location, "图片 \(n)")
      case .drawn(let k): if case .math = k.kind { say(q.location, k.source) }
      default: break
      }
    }
    return out
  }
}

final class SpokenCell: NSAccessibilityElement {
  weak var grid: TableGrid?
  let row: Int, column: Int
  init(_ g: TableGrid, _ row: Int, _ column: Int) {
    (grid, self.row, self.column) = (g, row, column)
    super.init()
    setAccessibilityRole(.cell)
    setAccessibilityRowIndexRange(NSRange(location: row, length: 1))
    setAccessibilityColumnIndexRange(NSRange(location: column, length: 1))
  }
  private var place: CellPlace? { grid.map { CellPlace(table: $0.table, row: row, column: column) } }
  private var writing: CellTextView? { grid.flatMap { g in g.tables.active.flatMap { $0.place == place ? g.tables.cell : nil } } }
  override func accessibilityValue() -> Any? { accessibilityLabel() }
  override func accessibilityLabel() -> String? { grid?.laid(row, column).map { $0.storage.spoken(NSRange(location: 0, length: $0.storage.length)).replacingOccurrences(of: "\u{200B}", with: "") } ?? "" }
  override func accessibilityChildren() -> [Any]? { writing.map { [$0] } ?? [] }
  override func accessibilityFrame() -> NSRect {
    guard let g = grid, let r = g.rect(row, column), let w = g.window else { return .zero }
    return w.convertToScreen(g.convert(r.intersection(g.bounds), to: nil))
  }
  override func accessibilityPerformPress() -> Bool {
    guard let g = grid, let p = place else { return false }
    g.tables.go(p, all: false)
    return true
  }
}
final class SpokenRow: NSAccessibilityElement {
  private(set) var cells: [SpokenCell] = []
  weak var grid: TableGrid?
  init(_ g: TableGrid, _ row: Int, _ columns: Int) {
    grid = g
    super.init()
    cells = (0..<columns).map { SpokenCell(g, row, $0) }
    setAccessibilityRole(.row)
    setAccessibilityIndex(row)
    setAccessibilityParent(g)
    cells.forEach { $0.setAccessibilityParent(self) }
  }
  override func accessibilityChildren() -> [Any]? { cells }
  override func accessibilityFrame() -> NSRect { cells.map { $0.accessibilityFrame() }.reduce(.zero) { $0.isEmpty ? $1 : $0.union($1) } }
}

extension TableGrid {
  /// The same ones while the table has as many rows and columns: a reader stays where it is.
  func spoken() -> [SpokenRow] {
    if speech.count != shape.heights.count || speech.first?.cells.count != shape.widths.count {
      speech = shape.heights.indices.map { SpokenRow(self, $0, shape.widths.count) }
    }
    return speech
  }
  override func isAccessibilityElement() -> Bool { true }
  override func accessibilityRole() -> NSAccessibility.Role? { .table }
  override func accessibilityRows() -> [Any]? { spoken() }
  override func accessibilityVisibleRows() -> [Any]? { spoken() }
  override func accessibilityChildren() -> [Any]? { spoken() }
  override func accessibilityRowCount() -> Int { shape.heights.count }
  override func accessibilityColumnCount() -> Int { shape.widths.count }
  override func accessibilityCell(forColumn c: Int, row r: Int) -> Any? { let s = spoken(); return s.indices.contains(r) && s[r].cells.indices.contains(c) ? s[r].cells[c] : nil }
  override func accessibilityParent() -> Any? { tables.body }
}
extension CellTextView {
  override func accessibilityValue() -> String? { textStorage!.spoken(NSRange(location: 0, length: textStorage!.length)) }
  override func accessibilityString(for r: NSRange) -> String? { textStorage!.spoken(NSIntersectionRange(r, NSRange(location: 0, length: textStorage!.length))) }
  override func accessibilityParent() -> Any? { tables?.active.flatMap { $0.grid.accessibilityCell(forColumn: $0.place.column, row: $0.place.row) } }
}
