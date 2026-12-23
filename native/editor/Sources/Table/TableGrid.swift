// One table's clipped drawing, geometry, and pointer gestures.
import AppKit

final class TableGrid: NSView {
  static let pad: CGFloat = 10
  struct Shape: Equatable {
    var widths: [CGFloat]
    var heights: [CGFloat]
    var words: [[String]]
    var columns: [TableColumn]
  }
  unowned let tables: Tables
  private(set) var shape = Shape(widths: [], heights: [], words: [], columns: [])
  private var theme = Theme()
  private(set) var table = 0
  private var xs: [CGFloat] = [0], ys: [CGFloat] = [0]
  private(set) var offset: CGFloat = 0
  private var tracking: NSTrackingArea?
  private var wheel = TableWheel()
  private let bar = NSScroller()
  private var drag: (start: CellPlace, anchor: Int)?
  private var resizing: (column: Int, x: CGFloat, width: CGFloat)?
  private(set) var preview: (column: Int, width: CGFloat)?

  init(_ t: Tables) {
    tables = t
    super.init(frame: .zero)
    wantsLayer = true
    layer?.cornerRadius = 8
    layer?.masksToBounds = true
    bar.scrollerStyle = .overlay
    bar.target = self
    bar.action = #selector(scrolled(_:))
    addSubview(bar)
  }
  required init?(coder: NSCoder) { fatalError() }
  override var isFlipped: Bool { true }
  override var wantsUpdateLayer: Bool { false }

  static func attributes(_ theme: Theme, head: Bool, align: TableColumn.Align? = nil) -> [NSAttributedString.Key: Any] {
    let s = NSMutableParagraphStyle()
    s.minimumLineHeight = theme.lineHeight()
    s.maximumLineHeight = theme.lineHeight()
    s.alignment = align == .right ? .right : align == .center ? .center : .left
    let f = theme.body(bold: head)
    return [.font: f, .foregroundColor: theme.text, .paragraphStyle: s, .baselineOffset: (theme.lineHeight() - (f.ascender - f.descender)) / 2]
  }

  func show(_ shape: Shape, _ table: Int, _ theme: Theme) {
    (self.shape, self.table, self.theme) = (shape, table, theme)
    xs = [0]; ys = [0]
    for w in shape.widths { xs.append(xs.last! + w) }
    for h in shape.heights { ys.append(ys.last! + h) }
    scroll(to: offset, reposition: false)
    needsDisplay = true
  }
  var fullWidth: CGFloat { xs.last! + 1 }
  var maxOffset: CGFloat { max(0, fullWidth - bounds.width) }
  override func setFrameSize(_ size: NSSize) {
    super.setFrameSize(size)
    scroll(to: offset, reposition: false)
  }
  func scroll(to x: CGFloat, reposition: Bool = true) {
    offset = min(maxOffset, max(0, x))
    bar.isHidden = maxOffset == 0
    bar.frame = NSRect(x: 0, y: max(0, bounds.height - 12), width: bounds.width, height: 12)
    bar.knobProportion = min(1, bounds.width / fullWidth)
    bar.doubleValue = maxOffset > 0 ? offset / maxOffset : 0
    needsDisplay = true
    if reposition { tables.positionCell() }
  }
  @objc private func scrolled(_ sender: NSScroller) { scroll(to: sender.doubleValue * maxOffset) }
  func reveal(_ c: CellPlace) {
    guard let r = rect(c.row, c.column) else { return }
    if r.minX < 0 { scroll(to: offset + r.minX) }
    else if r.maxX > bounds.width { scroll(to: offset + min(r.minX, r.maxX - bounds.width)) }
  }
  func rect(_ row: Int, _ column: Int) -> NSRect? {
    guard shape.heights.indices.contains(row), shape.widths.indices.contains(column) else { return nil }
    return NSRect(x: xs[column] - offset, y: ys[row], width: shape.widths[column], height: shape.heights[row])
  }
  private func index(_ value: CGFloat, _ starts: [CGFloat]) -> Int {
    var lo = 0, hi = starts.count - 1
    while lo < hi {
      let mid = (lo + hi + 1) / 2
      if starts[mid] <= value { lo = mid } else { hi = mid - 1 }
    }
    return min(lo, starts.count - 2)
  }

  override func draw(_ dirty: NSRect) {
    guard !shape.heights.isEmpty, !shape.widths.isEmpty else { return }
    NSGraphicsContext.saveGraphicsState()
    NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 8, yRadius: 8).addClip()
    let line = theme.muted.withAlphaComponent(0.35)
    for r in index(dirty.minY, ys)...index(dirty.maxY, ys) {
      let h = shape.heights[r], y = ys[r]
      if r == 0 || r % 2 == 0 {
        theme.muted.withAlphaComponent(r == 0 ? 0.14 : 0.035).setFill()
        NSRect(x: 0, y: y, width: bounds.width, height: h).fill()
      }
      for c in index(dirty.minX + offset, xs)...index(dirty.maxX + offset, xs) {
        let box = rect(r, c)!
        if tables.picked?.contains(table, r, c) == true { NSColor.selectedTextBackgroundColor.setFill(); box.fill() }
        let writing = tables.active.map { $0.grid === self && $0.place.row == r && $0.place.column == c } ?? false
        if !writing, c < shape.words[r].count {
          let (storage, layout, container) = textLayout(r, c)
          withExtendedLifetime(storage) {
            let glyphs = layout.glyphRange(for: container)
            layout.drawGlyphs(forGlyphRange: glyphs, at: NSPoint(x: box.minX + Self.pad, y: box.minY + 3))
          }
        }
        line.setFill()
        NSRect(x: box.minX, y: y, width: 1, height: h).fill()
      }
      line.setFill()
      NSRect(x: 0, y: y, width: bounds.width, height: 1).fill()
    }
    NSGraphicsContext.restoreGraphicsState()
    line.setStroke()
    NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 8, yRadius: 8).stroke()
  }

  func textLayout(_ row: Int, _ column: Int) -> (NSTextStorage, NSLayoutManager, NSTextContainer) {
    let words = column < shape.words[row].count ? shape.words[row][column] : ""
    return TableMeasure.layout(words, width: shape.widths[column], attributes: Self.attributes(theme, head: row == 0, align: shape.columns[column].align))
  }
  func glyph(_ row: Int, _ column: Int, at: Int, len: Int) -> NSRect? {
    guard let box = rect(row, column) else { return nil }
    if let a = tables.active, a.grid === self, a.place.row == row, a.place.column == column {
      return convert(tables.cell.glyph(at, len), from: tables.cell)
    }
    let (storage, layout, container) = textLayout(row, column)
    return withExtendedLifetime(storage) {
      let start = min(max(0, at), storage.length)
      let range = NSRange(location: start, length: min(max(0, len), storage.length - start))
      let g = layout.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
      return layout.boundingRect(forGlyphRange: g, in: container).offsetBy(dx: box.minX + Self.pad, dy: box.minY + 3)
    }
  }

  func cell(at p: NSPoint) -> CellPlace? {
    guard !shape.heights.isEmpty, !shape.widths.isEmpty, p.y >= 0, p.y <= ys.last! else { return nil }
    return CellPlace(table: table, row: index(p.y, ys), column: index(p.x + offset, xs))
  }

  func line(at x: CGFloat) -> Int? {
    guard let i = xs.dropFirst().firstIndex(where: { abs($0 - offset - x) <= 4 }) else { return nil }
    return i - 1
  }
  override func updateTrackingAreas() {
    super.updateTrackingAreas()
    if let tracking { removeTrackingArea(tracking) }
    let a = NSTrackingArea(rect: .zero, options: [.inVisibleRect, .cursorUpdate, .activeInKeyWindow, .mouseMoved], owner: self, userInfo: nil)
    addTrackingArea(a); tracking = a
  }
  override func cursorUpdate(with event: NSEvent) {
    (line(at: convert(event.locationInWindow, from: nil).x) != nil ? NSCursor.resizeLeftRight : NSCursor.iBeam).set()
  }
  override func mouseMoved(with event: NSEvent) { cursorUpdate(with: event) }

  func begin(_ p: NSPoint, shift: Bool = false, clicks: Int = 1) {
    tables.cell.endComposing()
    tables.body.document.history.cut()
    if let c = line(at: p.x) {
      if clicks == 2, let at = cell(at: p) { tables.change(CellPlace(table: at.table, row: at.row, column: c), .width(nil)); return }
      resizing = (c, p.x + offset, shape.widths[c])
      return
    }
    guard let c = cell(at: p) else { return }
    if shift, let a = tables.active, a.grid === self {
      let from = tables.cell.selectedRange().location
      drag = (a.place, from)
      if c == a.place { stretch(p) } else { tables.pick(from: a.place, to: c) }
      return
    }
    tables.go(c, all: false)
    guard tables.active?.place == c else { return }
    let at = tables.cell.characterIndexForInsertion(at: tables.cell.convert(p, from: self))
    let range = tables.cell.selectionRange(forProposedRange: NSRange(location: at, length: 0), granularity: clicks == 2 ? .selectByWord : clicks >= 3 ? .selectByParagraph : .selectByCharacter)
    tables.cell.setSelectedRange(range)
    drag = (c, at)
  }
  func stretch(_ p: NSPoint) {
    if let d = resizing {
      let w = max(theme.size * 2.5, (max(theme.size * 2.5, d.width + p.x + offset - d.x) / theme.size * 2).rounded() * theme.size / 2)
      preview = p.x + offset == d.x || w == d.width ? nil : (d.column, w)
      tables.resize()
      return
    }
    guard let d = drag else { return }
    if p.x < 16 { scroll(to: offset - 12) }
    if p.x > bounds.width - 16 { scroll(to: offset + 12) }
    if let c = cell(at: p) {
      if tables.active?.place != d.start { tables.go(d.start, all: false) }
      if c == d.start {
        tables.clearPick()
        let to = tables.cell.characterIndexForInsertion(at: tables.cell.convert(p, from: self))
        tables.cell.setSelectedRange(NSRange(location: min(d.anchor, to), length: abs(d.anchor - to)))
      } else { tables.pick(from: d.start, to: c) }
    } else {
      tables.selectBody(table, down: p.y >= bounds.height, point: tables.body.convert(p, from: self))
    }
  }
  func finish() {
    defer { resizing = nil; drag = nil }
    if let c = preview {
      preview = nil
      let row = tables.active?.grid === self ? tables.active!.place.row : 0
      tables.change(CellPlace(table: table, row: row, column: c.column), .width(Double(c.width / theme.size)))
      tables.resize()
    }
  }
  override func mouseDown(with e: NSEvent) {
    begin(convert(e.locationInWindow, from: nil), shift: e.modifierFlags.contains(.shift), clicks: e.clickCount)
    guard let window, resizing != nil || drag != nil else { return }
    let down = e.locationInWindow
    var moved = false, last = e
    NSEvent.startPeriodicEvents(afterDelay: 0.1, withPeriod: 0.05)
    defer { NSEvent.stopPeriodicEvents(); finish() }
    while let n = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp, .periodic]) {
      if n.type != .periodic { last = n }
      moved = moved || hypot(last.locationInWindow.x - down.x, last.locationInWindow.y - down.y) >= 3
      if moved {
        if n.type == .periodic { _ = tables.body.autoscroll(with: last) }
        stretch(convert(last.locationInWindow, from: nil))
      }
      if n.type == .leftMouseUp { break }
    }
  }
  override func rightMouseDown(with e: NSEvent) {
    tables.cell.endComposing()
    guard let c = cell(at: convert(e.locationInWindow, from: nil)) else { return }
    let menu = NSMenu()
    for (title, op) in tables.operations(c) {
      let item = NSMenuItem(title: title, action: #selector(applyMenu(_:)), keyEquivalent: "")
      item.target = self
      item.representedObject = MenuChange(c, op)
      menu.addItem(item)
    }
    NSMenu.popUpContextMenu(menu, with: e, for: self)
  }
  private final class MenuChange: NSObject {
    let cell: CellPlace, op: TableOp
    init(_ cell: CellPlace, _ op: TableOp) { self.cell = cell; self.op = op }
  }
  @objc private func applyMenu(_ item: NSMenuItem) {
    if let c = item.representedObject as? MenuChange { tables.change(c.cell, c.op) }
  }

  override func scrollWheel(with e: NSEvent) {
    let x = e.scrollingDeltaX, y = e.scrollingDeltaY
    let horizontal = e.modifierFlags.contains(.shift) && x == 0 ? y : x
    if wheel.handles(x: horizontal, y: e.modifierFlags.contains(.shift) ? 0 : y, phase: e.phase, momentum: e.momentumPhase, offset: offset, limit: maxOffset) {
      scroll(to: offset - horizontal)
    } else { super.scrollWheel(with: e) }
  }
}

// Keep scroll ownership across a gesture and its momentum, even at a column's end.
struct TableWheel {
  private var owned: Bool?
  mutating func handles(x: CGFloat, y: CGFloat, phase: NSEvent.Phase, momentum: NSEvent.Phase, offset: CGFloat, limit: CGFloat) -> Bool {
    let can = abs(x) > abs(y) && (x > 0 ? offset > 0 : x < 0 && offset < limit)
    if phase.isEmpty && momentum.isEmpty { return limit > 0 && x != 0 }
    if phase == .began { owned = nil }
    // (a gesture may begin with an event that moves nothing)
    if owned == nil, x != 0 || y != 0 { owned = can }
    let result = owned ?? false
    if phase == .cancelled || momentum == .ended || momentum == .cancelled { owned = nil }
    return result
  }
}
