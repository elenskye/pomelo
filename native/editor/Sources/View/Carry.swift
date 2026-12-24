// 书架: a note dragged out of the page's column (Shelf.tsx) into the article. The page can't draw over the editor, so from
// the moment it is picked up its card is a view of ours over everything, with the page's own picture of it; the page only
// hears how it ended. A line shows between which paragraphs it falls; Esc puts it back. (The pointer went down in the
// page: its events are seen in passing, by the host's monitor.)
import AppKit
import WebKit

final class CarriedCard: NSView {
  let image: NSImage, size: NSSize
  private static let room: CGFloat = 40
  init(_ image: NSImage, _ size: NSSize) {
    (self.image, self.size) = (image, size)
    super.init(frame: NSRect(origin: .zero, size: size).insetBy(dx: -Self.room, dy: -Self.room))
    setAccessibilityElement(false)
  }
  required init?(coder: NSCoder) { fatalError() }
  override var isFlipped: Bool { true }
  override func hitTest(_ p: NSPoint) -> NSView? { nil }
  /// `p` in what it lies in: the card's own corner, before it leans.
  func put(_ p: NSPoint) { setFrameOrigin(NSPoint(x: p.x - Self.room, y: p.y - Self.room)) }
  override func draw(_ dirty: NSRect) {
    // (articles.css `.ar-shelf-drag`)
    let t = NSAffineTransform()
    t.translateX(by: bounds.midX, yBy: bounds.midY)
    t.rotate(byDegrees: -2.5)
    t.concat()
    let box = NSRect(x: -size.width / 2, y: -size.height / 2, width: size.width, height: size.height), edge = NSBezierPath(roundedRect: box, xRadius: 12, yRadius: 12)
    NSGraphicsContext.saveGraphicsState()
    let s = NSShadow()
    s.shadowOffset = NSSize(width: 0, height: -14)
    s.shadowBlurRadius = 20
    s.shadowColor = NSColor.black.withAlphaComponent(effectiveAppearance.isDark ? 0.45 : 0.18)
    s.set()
    NSColor.white.setFill()
    edge.fill()
    NSGraphicsContext.restoreGraphicsState()
    edge.addClip()
    image.draw(in: box, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.high.rawValue])
  }
}

/// Between two paragraphs: `after` the end of that line (nil: before the first), drawn at `y`.
struct Gap: Equatable { var after: Int?; var y: CGFloat }

extension EditorTextView {
  /// The gap nearest to a height in the view. Not inside a table, code, a quote, nor among what is folded away: after it.
  func gap(_ y: CGFloat) -> Gap {
    layout.ensureLayout(for: textContainer!)
    let o = textContainerOrigin.y, s = textStorage!.string as NSString, p = document.parsed
    guard s.length > 0 else { return Gap(after: nil, y: o) }
    func box(_ r: NSRange) -> NSRect {
      let g = layout.glyphRange(forCharacterRange: r, actualCharacterRange: nil), a = layout.lineFragmentRect(forGlyphAt: g.location, effectiveRange: nil)
      return g.length > 0 ? a.union(layout.lineFragmentRect(forGlyphAt: NSMaxRange(g) - 1, effectiveRange: nil)) : a
    }
    let extra = layout.extraLineFragmentRect
    // the paragraph shown there, then the first whose middle is under it
    var d = s.length
    if extra.height == 0 || y - o < extra.minY {
      d = s.paragraphRange(for: NSRange(location: min(place(at: NSPoint(x: textContainerOrigin.x, y: y)).0, s.length - 1), length: 0)).location
      let r = s.paragraphRange(for: NSRange(location: d, length: 0))
      if y - o >= box(r).midY { d = NSMaxRange(r) }
    } else if y - o >= extra.midY { d = s.length + 1 }
    // (a text that ends in a line break has one more, empty line)
    let open = s.character(at: s.length - 1) == 10
    guard d > 0 else { return Gap(after: nil, y: o + box(s.paragraphRange(for: NSRange(location: 0, length: 0))).minY) }
    let last = d > s.length || d == s.length && !open
    var after = last ? p.lines.count - 1 : max(0, p.lineIndex(at: map.source(d)) - 1)
    if let b = p.lines[after].block.map({ p.blocks[$0] }), after < b.lines.upperBound - 1 { after = b.lines.upperBound - 1 }
    // under what shows that line
    let shown = map.display(NSMaxRange(p.lineRange(after))), at = min(shown, s.length - 1)
    if open && shown >= s.length { return Gap(after: after, y: o + extra.maxY) }
    return Gap(after: after, y: o + box(s.paragraphRange(for: NSRange(location: at, length: 0))).maxY)
  }
}

extension EditorView {
  /// `p` in this view. False: nothing may be put there.
  @discardableResult func showGap(_ p: NSPoint?) -> Bool {
    guard let p, contentView.frame.contains(p), !readOnly, !frozen else {
      gapMark?.removeFromSuperview()
      gapMark = nil
      return false
    }
    let g = text.gap(text.convert(p, from: self).y), v = gapMark ?? DropMark()
    v.colour = theme.pomelo
    v.frame = NSRect(x: text.textContainerOrigin.x + theme.gutter, y: g.y - 1.25, width: text.column, height: 2.5)
    if v.superview == nil { text.addSubview(v) }
    gapMark = v
    return true
  }
  /// `line` as a paragraph of its own there; one step to undo.
  @discardableResult func put(_ line: String, at p: NSPoint) -> Bool {
    showGap(nil)
    guard contentView.frame.contains(p), !readOnly, !frozen, finish() else { return false }
    let g = text.gap(text.convert(p, from: self).y), n = line.utf16.count
    let before = tables.active == nil ? text.place : tables.cell.place
    document.history.cut()
    if let after = g.after {
      let end = NSMaxRange(document.parsed.lineRange(after))
      document.edit(TextEdit(range: NSRange(location: end, length: 0), text: "\n\n" + line, selection: NSRange(location: end + 2 + n, length: 0)), .other, before: before)
    } else {
      document.edit(TextEdit(range: NSRange(location: 0, length: 0), text: line + "\n\n", selection: NSRange(location: n, length: 0)), .other, before: before)
    }
    document.history.cut()
    window?.makeFirstResponder(text)
    return true
  }
}

/// One being carried, from where it was picked up to where it is let go.
final class Carry {
  let card: CarriedCard
  /// From the card's corner to the pointer.
  let grab: NSPoint
  weak var host: EditorHost?
  init(_ card: CarriedCard, _ grab: NSPoint, _ host: EditorHost) { (self.card, self.grab, self.host) = (card, grab, host) }
  deinit { card.removeFromSuperview() }
  /// `p` in the window.
  func move(_ p: NSPoint) {
    guard let host, let web = host.web else { return }
    let q = web.convert(p, from: nil), flipped = web.isFlipped
    // (`overlay` is flipped like the page)
    card.put(NSPoint(x: q.x - grab.x, y: (flipped ? q.y : web.bounds.height - q.y) - grab.y))
    host.editor.showGap(host.isHidden ? nil : host.editor.convert(p, from: nil))
  }
}
/// Over the page and the editor, for what is carried across both.
private final class Overlay: NSView {
  override var isFlipped: Bool { true }
  override func hitTest(_ p: NSPoint) -> NSView? { nil }
}
extension EditorHost {
  /// The page has its card up at `r` (its px), the pointer at `grab` in it: a picture of it goes on from here.
  func carry(_ r: NSRect, grab: NSPoint) {
    carried = nil
    guard let web = web as? WKWebView else { return }
    let c = WKSnapshotConfiguration(), at = open
    c.rect = r
    c.afterScreenUpdates = false
    carryNo += 1
    web.takeSnapshot(with: c) { [weak self, carryNo] image, _ in
      // (let go meanwhile: nothing to carry)
      guard let self, let image, self.open == at, self.carryNo == carryNo, NSEvent.pressedMouseButtons & 1 == 1 else { return }
      self.carry(image, r.size, grab: grab)
      if let w = self.window { self.carried?.move(w.mouseLocationOutsideOfEventStream) }
      self.say(["kind": "carry", "on": true])
    }
  }
  func carry(_ image: NSImage, _ size: NSSize, grab: NSPoint) {
    guard let web else { return }
    let card = CarriedCard(image, size), over = Overlay(frame: web.frame)
    over.autoresizingMask = [.width, .height]
    over.addSubview(card)
    superview?.addSubview(over, positioned: .above, relativeTo: nil)
    carried = Carry(card, grab, self)
  }
  /// Let go: with a line for the text where the pointer is (the page's px), or with nothing.
  func letGo(_ line: String?, _ at: NSPoint?) -> Bool {
    carryNo += 1
    carried?.card.superview?.removeFromSuperview()
    carried = nil
    editor.showGap(nil)
    guard let line, let at, let web, !isHidden else { return false }
    return editor.put(line, at: editor.convert(NSPoint(x: at.x, y: web.isFlipped ? at.y : web.bounds.height - at.y), from: web))
  }
  /// Seen in passing. True: it was meant for what is carried.
  func carrying(_ e: NSEvent) -> Bool {
    guard let c = carried, e.window === window else { return false }
    if e.type == .leftMouseDragged { c.move(e.locationInWindow) }
    guard e.type == .keyDown, e.keyCode == 53 else { return false }
    _ = letGo(nil, nil)
    say(["kind": "carry", "on": false])
    return true
  }
}
