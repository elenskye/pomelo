// One table's clipped drawing, geometry, and pointer gestures.
import AppKit

final class TableGrid: NSView {
  static let pad: CGFloat = 10
  struct Shape: Equatable {
    var widths: [CGFloat]
    var heights: [CGFloat]
    var words: [[String]]
    var columns: [TableColumn]
    var cells: [[Cell]] = []
    static func == (a: Shape, b: Shape) -> Bool { a.widths == b.widths && a.heights == b.heights && a.words == b.words && a.columns == b.columns }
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
  /// (marks stay as they are while the mouse selects: the words would move away from under it)
  private var drag: (start: CellPlace, anchor: Int)? { didSet { tables.cell.still = drag != nil } }
  private var resizing: (column: Int, x: CGFloat, width: CGFloat)?
  private var gesture: Int?
  var gesturing: Bool { drag != nil || resizing != nil }
  private(set) var preview: (column: Int, width: CGFloat)?
  /// (View/Reading.swift)
  var speech: [SpokenRow] = []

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
    s.lineBreakStrategy = []
    let f = theme.body(bold: head)
    return [.font: f, .pmLine: f, .foregroundColor: theme.text, .paragraphStyle: s]
  }

  func show(_ shape: Shape, _ table: Int, _ theme: Theme) {
    (self.shape, self.table, self.theme) = (shape, table, theme)
    xs = [0]; ys = [0]
    for w in shape.widths { xs.append(xs.last! + w) }
    for h in shape.heights { ys.append(ys.last! + h) }
    scroll(to: offset, reposition: false)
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
    placeTips()
    if reposition { tables.positionCell() }
  }

  /// Where a note's link is drawn, and how that note begins: the words here are in no text view that would tell the mouse.
  private(set) var tips: [Tip] = []
  struct Tip: Equatable { var rect: NSRect, words: NSString }
  private func placeTips() {
    let links = tables.body.drawings.links
    var now: [Tip] = []
    if links.contains(where: { $0.value.hint != nil }) {
      func hinted(_ x: Inline) -> Bool { if case .wiki(let t, _) = x.kind { return links[linkKey(t)]?.hint != nil }; return x.children.contains(where: hinted) }
      for (r, row) in shape.cells.enumerated() {
        for (c, cell) in row.enumerated() where cell.inlines.contains(where: hinted) {
          guard let l = laid(r, c), let box = rect(r, c) else { continue }
          l.storage.enumerateAttribute(.toolTip, in: NSRange(location: 0, length: l.storage.length)) { v, at, _ in
            guard let v = v as? String else { return }
            l.layout.enumerateEnclosingRects(forGlyphRange: l.layout.glyphRange(forCharacterRange: at, actualCharacterRange: nil), withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0), in: l.container) { q, _ in
              let seen = q.offsetBy(dx: box.minX + Self.pad, dy: box.minY + 3).intersection(self.bounds)
              if !seen.isEmpty { now.append(Tip(rect: seen, words: v as NSString)) }
            }
          }
        }
      }
    }
    guard now != tips else { return }
    removeAllToolTips()
    // (nobody but `tips` keeps the words)
    tips = now
    for t in tips { addToolTip(t.rect, owner: t.words, userData: nil) }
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
    let edge = theme.border, over = theme.pen.withAlphaComponent(0.24)
    func line(_ r: NSRect) { edge.setFill(); r.fill(); over.setFill(); r.fill(using: .sourceOver) }
    for r in index(dirty.minY, ys)...index(dirty.maxY, ys) {
      let h = shape.heights[r], y = ys[r]
      if r == 0 || r % 2 == 0 {
        theme.pen.withAlphaComponent(r == 0 ? 0.09 : 0.035).setFill()
        NSRect(x: 0, y: y, width: bounds.width, height: h).fill(using: .sourceOver)
      }
      for c in index(dirty.minX + offset, xs)...index(dirty.maxX + offset, xs) {
        let box = rect(r, c)!
        if tables.picked?.contains(table, r, c) == true { NSColor.selectedTextBackgroundColor.setFill(); box.fill() }
        let writing = tables.active.map { $0.grid === self && $0.place.row == r && $0.place.column == c } ?? false
        if !writing, let l = laid(r, c) {
          let glyphs = l.layout.glyphRange(for: l.container), at = NSPoint(x: box.minX + Self.pad, y: box.minY + 3)
          l.layout.drawBackground(forGlyphRange: glyphs, at: at)
          tables.body.drawHits(CellPlace(table: table, row: r, column: c), l.layout, at)
          l.layout.drawGlyphs(forGlyphRange: glyphs, at: at)
        }
        line(NSRect(x: box.minX, y: y, width: 1, height: h))
      }
      line(NSRect(x: 0, y: y, width: bounds.width, height: 1))
    }
    NSGraphicsContext.restoreGraphicsState()
    for c in [edge, over] { c.setStroke(); NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 8, yRadius: 8).stroke() }
  }

  /// A cell as it is drawn while it isn't being written; nil: its row is short of it.
  func laid(_ row: Int, _ column: Int) -> TableMeasure.Laid? {
    guard shape.cells.indices.contains(row), column < shape.cells[row].count else { return nil }
    return tables.laid(shape.cells[row][column], head: row == 0, align: shape.columns[column].align, width: shape.widths[column])
  }
  func glyph(_ row: Int, _ column: Int, at: Int, len: Int) -> NSRect? {
    guard let box = rect(row, column) else { return nil }
    if let a = tables.active, a.grid === self, a.place.row == row, a.place.column == column {
      return convert(tables.cell.glyph(at, len), from: tables.cell)
    }
    guard let l = laid(row, column) else { return NSRect(x: box.minX + Self.pad, y: box.minY + 3, width: 0, height: theme.lineHeight()) }
    let start = min(max(0, at), l.storage.length)
    let range = NSRange(location: start, length: min(max(0, len), l.storage.length - start))
    let g = l.layout.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
    return l.layout.box(of: g).offsetBy(dx: box.minX + Self.pad, dy: box.minY + 3)
  }

  /// The words at a point, their layout and the point in it.
  private func words(at p: NSPoint) -> (place: CellPlace, layout: EditorLayout, storage: NSTextStorage, point: NSPoint)? {
    guard let c = cell(at: p), let box = rect(c.row, c.column) else { return nil }
    if tables.active?.grid === self, tables.active?.place == c {
      let q = tables.cell.convert(p, from: self), o = tables.cell.textContainerOrigin
      return (c, tables.cell.layout, tables.cell.textStorage!, NSPoint(x: q.x - o.x, y: q.y - o.y))
    }
    return laid(c.row, c.column).map { (c, $0.layout, $0.storage, NSPoint(x: p.x - box.minX - Self.pad, y: p.y - box.minY - 3)) }
  }
  func link(at p: NSPoint, command: Bool) -> LinkTarget? {
    guard line(at: p.x) == nil, let w = words(at: p), command || tables.active?.place != w.place || !tables.cell.isEditable, let d = w.layout.character(at: w.point), d < w.storage.length else { return nil }
    return (w.storage.attribute(.pmLink, at: d, effectiveRange: nil) as? LinkMark)?.target
  }
  /// (only the cell being written shows any)
  func pencil(at p: NSPoint) -> NSRange? {
    guard tables.body.isEditable, line(at: p.x) == nil, let w = words(at: p), w.layout === tables.cell.layout, let d = w.layout.character(at: w.point), d < w.storage.length, (w.storage.attribute(.pmAtom, at: d, effectiveRange: nil) as? AtomBox)?.kind == .pencil else { return nil }
    return linkRange(tables.body.document.parsed, tables.cell.source(d))
  }
  func clickLink(_ p: NSPoint, _ e: NSEvent? = nil, command: Bool = false) -> Bool {
    let body = tables.body, target = link(at: p, command: command || e?.modifierFlags.contains(.command) == true), pencil = body.editLink == nil || !body.isEditable ? nil : pencil(at: p)
    guard target != nil || pencil != nil, e.map({ pressed($0, in: window) }) ?? true else { return false }
    if let pencil { body.editLink?(pencil) } else if let target { body.opened?(target) }
    return true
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
  func pointer(at p: NSPoint, command: Bool = false) -> NSCursor {
    if tables.body.isEditable, line(at: p.x) != nil { return .resizeLeftRight }
    return link(at: p, command: command).map { !tables.body.drawings.gone($0) } == true || pencil(at: p) != nil ? .pointingHand : .iBeam
  }
  override func cursorUpdate(with event: NSEvent) { pointer(at: convert(event.locationInWindow, from: nil), command: event.modifierFlags.contains(.command)).set() }
  override func mouseMoved(with event: NSEvent) { cursorUpdate(with: event) }

  func cancelGesture(resetScroll: Bool) {
    drag = nil; resizing = nil; preview = nil; gesture = nil
    if resetScroll { scroll(to: 0, reposition: false); wheel = TableWheel() }
    needsDisplay = true
  }

  func begin(_ p: NSPoint, shift: Bool = false, clicks: Int = 1) {
    guard let hit = cell(at: p) else { return }
    let column = line(at: p.x)
    let hitWords = tables.active?.place == hit ? tables.cell.string as NSString : nil
    var at: Int
    if tables.active?.place == hit {
      at = tables.cell.characterIndexForInsertion(at: tables.cell.convert(p, from: self))
    } else if let l = laid(hit.row, hit.column) {
      let box = rect(hit.row, hit.column)!
      var fraction: CGFloat = 0
      let index = l.layout.characterIndex(for: NSPoint(x: p.x - box.minX - Self.pad, y: p.y - box.minY - 3), in: l.container, fractionOfDistanceBetweenInsertionPoints: &fraction)
      at = min(l.storage.length, index + (fraction > 0.5 ? 1 : 0))
    } else { at = 0 }
    guard tables.cell.endComposing() else { return }
    tables.body.endComposing()
    guard !tables.body.pending, tables.grids.contains(where: { $0 === self }),
      rect(hit.row, hit.column) != nil else { return }
    let c = CellPlace(table: table, row: hit.row, column: hit.column)
    if let hitWords, tables.active?.place == c {
      let now = tables.cell.string as NSString
      let (a, b) = common(hitWords, now)
      if at >= hitWords.length - b { at += now.length - hitWords.length }
      else if at > a { at = min(at, now.length - b) }
    }
    tables.body.document.history.cut()
    gesture = tables.gestureVersion
    if let column, shape.widths.indices.contains(column) {
      guard !tables.body.document.locked else { return }
      if clicks == 2 { tables.change(CellPlace(table: table, row: c.row, column: column), .width(nil)); return }
      resizing = (column, p.x + offset, shape.widths[column])
      return
    }
    if shift, let a = tables.active, a.grid === self {
      let from = tables.cell.selectedRange().location
      drag = (a.place, from)
      if c == a.place {
        let to = min(at, tables.cell.string.utf16.count)
        tables.cell.setSelectedRange(NSRange(location: min(from, to), length: abs(from - to)))
      } else { tables.pick(from: a.place, to: c) }
      return
    }
    tables.go(c, all: false)
    guard tables.active?.place == c else { return }
    let caret = min(at, tables.cell.string.utf16.count)
    let range = tables.cell.selectionRange(forProposedRange: NSRange(location: caret, length: 0), granularity: clicks == 2 ? .selectByWord : clicks >= 3 ? .selectByParagraph : .selectByCharacter)
    tables.cell.setSelectedRange(range)
    drag = (c, caret)
  }
  func stretch(_ p: NSPoint) {
    guard gesture == tables.gestureVersion else { return }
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
    defer { tables.body.flush() }
    guard gesture == tables.gestureVersion else { return }
    defer { cancelGesture(resetScroll: false) }
    if let c = preview {
      preview = nil
      let row = tables.active?.grid === self ? tables.active!.place.row : 0
      tables.change(CellPlace(table: table, row: row, column: c.column), .width(Double(c.width / theme.size)))
      tables.resize()
    }
  }
  override func mouseDown(with e: NSEvent) {
    // (the editor may go before the button is up)
    let body = tables.body
    defer { withExtendedLifetime(body) {} }
    if e.clickCount == 1, !e.modifierFlags.contains(.shift), clickLink(convert(e.locationInWindow, from: nil), e) { return }
    begin(convert(e.locationInWindow, from: nil), shift: e.modifierFlags.contains(.shift), clicks: e.clickCount)
    guard let window, resizing != nil || drag != nil else { return }
    let down = e.locationInWindow
    var moved = false, last = e
    NSEvent.startPeriodicEvents(afterDelay: 0.1, withPeriod: 0.05)
    defer { NSEvent.stopPeriodicEvents(); finish() }
    while let n = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp, .periodic]) {
      if n.type != .periodic { last = n }
      moved = moved || hypot(last.locationInWindow.x - down.x, last.locationInWindow.y - down.y) >= 3
      if gesture != tables.gestureVersion { break }
      if moved {
        if n.type == .periodic { _ = tables.body.autoscroll(with: last) }
        stretch(convert(last.locationInWindow, from: nil))
      }
      if n.type == .leftMouseUp { break }
    }
  }
  func menu(at point: NSPoint) -> NSMenu? {
    guard let hit = cell(at: point), tables.cell.endComposing() else { return nil }
    tables.body.endComposing()
    guard !tables.body.pending, tables.grids.contains(where: { $0 === self }),
      rect(hit.row, hit.column) != nil, !tables.body.document.locked else { return nil }
    let c = CellPlace(table: table, row: hit.row, column: hit.column)
    let menu = NSMenu()
    for group in tables.operations(c) {
      if menu.numberOfItems > 0 { menu.addItem(.separator()) }
      for (title, op) in group {
        let item = NSMenuItem(title: title, action: #selector(applyMenu(_:)), keyEquivalent: "")
        item.target = self
        item.representedObject = MenuChange(c, op, tables.gestureVersion)
        menu.addItem(item)
      }
    }
    return menu
  }
  override func rightMouseDown(with e: NSEvent) {
    let body = tables.body
    if let menu = menu(at: convert(e.locationInWindow, from: nil)) { NSMenu.popUpContextMenu(menu, with: e, for: self) }
    withExtendedLifetime(body) {}
  }
  private final class MenuChange: NSObject {
    let cell: CellPlace, op: TableOp, version: Int
    init(_ cell: CellPlace, _ op: TableOp, _ version: Int) { self.cell = cell; self.op = op; self.version = version }
  }
  @objc private func applyMenu(_ item: NSMenuItem) {
    if let c = item.representedObject as? MenuChange, c.version == tables.gestureVersion { tables.change(c.cell, c.op) }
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
