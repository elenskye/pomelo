// The two things a fold is worked with: the triangle in the margin (a line's that can be folded while the mouse is on it, a
// folded one's always) and the 「…」 behind the words of a folded line. Neither is text; both are drawn over it and clicked here.
import AppKit

extension EditorTextView {
  @discardableResult func toggleFold(at: Int) -> Bool {
    let p = document.parsed
    guard at >= 0, at <= p.string.length else { return false }
    let i = p.lineIndex(at: at), start = p.starts[i]
    guard hiddenLines(p, i) != nil else { return false }
    return fold(folds.contains(start) ? folds.filter { $0 != start } : folds + [start])
  }

  /// The visual line of `d`, in the view.
  func row(_ d: Int) -> NSRect? {
    guard length > 0 else { return nil }
    let g = layout.glyphIndexForCharacter(at: min(d, length - 1))
    return layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil).offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
  }
  /// The middle of the words on a row whose text stands at its bottom (a heading's room above is in it).
  private func middle(_ d: Int) -> CGFloat? {
    guard let r = row(d), let s = textStorage!.attribute(.paragraphStyle, at: min(d, length - 1), effectiveRange: nil) as? NSParagraphStyle else { return nil }
    guard s.maximumLineHeight > 0 else { return r.midY }
    // (a paragraph's first row has its room above in it, one that isn't the first row of it hasn't)
    let above = r.height - s.maximumLineHeight >= s.paragraphSpacingBefore ? s.paragraphSpacingBefore : 0
    return r.minY + above + s.maximumLineHeight / 2
  }

  /// The triangle of the line that starts at `start` (in the text). nil: that line isn't shown.
  func triangle(_ start: Int) -> NSRect? {
    let p = document.parsed, i = p.lineIndex(at: start)
    guard map.piece(line: i) == nil, let mid = middle(map.display(start)) else { return nil }
    let size = styler.theme.size, gutter = styler.theme.gutter
    var x = gutter - size * 1.35
    if case .heading = p.lines[i].kind { x = gutter - size * 2.55 }
    return NSRect(x: textContainerOrigin.x + x, y: mid - size * 0.55, width: size, height: size * 1.1)
  }
  /// The 「…」 of a fold: behind the line's words, in the margin when there is no room left.
  func more(_ q: DisplayMap.Piece) -> NSRect? {
    let d = map.display(q.source.location), size = styler.theme.size
    guard let mid = middle(max(0, d - 1)) else { return nil }
    let w = size * 1.45, h = size * 1.15, right = textContainerOrigin.x + textContainer!.size.width
    let x = textContainerOrigin.x + caretX(d, upstream: true) + size * 0.4
    return NSRect(x: x + w <= right ? x : min(right + 2, bounds.width - w), y: mid - h / 2, width: w, height: h)
  }

  private var marked: [(line: Int, folded: Bool)] {
    let shut = map.pieces.filter { $0.kind == .fold }.map { document.parsed.starts[$0.lines.lowerBound - 1] }
    return shut.map { ($0, true) } + (hovered.map { h in shut.contains(h) ? [] : [(h, false)] } ?? [])
  }

  func drawFolds(_ glyphs: NSRange) {
    guard map.pieces.contains(where: { $0.kind == .fold }) || hovered != nil else { return }
    let chars = layout.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil), theme = styler.theme
    for m in marked {
      let d = map.display(m.line)
      guard d >= chars.location, d <= NSMaxRange(chars), let r = triangle(m.line) else { continue }
      let k = theme.size * 0.22, path = NSBezierPath()
      path.lineWidth = theme.size * 0.11
      path.lineCapStyle = .round
      path.lineJoinStyle = .round
      if m.folded {
        path.move(to: NSPoint(x: r.midX - k * 0.6, y: r.midY - k * 1.2))
        path.line(to: NSPoint(x: r.midX + k * 0.6, y: r.midY))
        path.line(to: NSPoint(x: r.midX - k * 0.6, y: r.midY + k * 1.2))
      } else {
        path.move(to: NSPoint(x: r.midX - k * 1.2, y: r.midY - k * 0.6))
        path.line(to: NSPoint(x: r.midX, y: r.midY + k * 0.6))
        path.line(to: NSPoint(x: r.midX + k * 1.2, y: r.midY - k * 0.6))
      }
      theme.muted.withAlphaComponent(0.75).setStroke()
      path.stroke()
    }
    for q in map.pieces where q.kind == .fold {
      let d = map.display(q.source.location)
      guard d >= chars.location, d <= NSMaxRange(chars), let r = more(q) else { continue }
      theme.code.setFill()
      NSBezierPath(roundedRect: r, xRadius: 6, yRadius: 6).fill()
      theme.muted.setFill()
      for k in -1...1 { NSBezierPath(ovalIn: NSRect(x: r.midX + CGFloat(k) * theme.size * 0.3 - 1.25, y: r.midY - 1.25, width: 2.5, height: 2.5)).fill() }
    }
  }

  /// A click on one of them.
  func clickFold(_ p: NSPoint) -> Bool {
    guard let line = foldHit(p) else { return false }
    return toggleFold(at: line)
  }
  func foldHit(_ p: NSPoint) -> Int? {
    for m in marked { if triangle(m.line)?.insetBy(dx: -2, dy: -2).contains(p) == true { return m.line } }
    // (the mouse needn't have moved there first)
    if let l = line(at: p), triangle(l)?.contains(p) == true, hiddenLines(document.parsed, document.parsed.lineIndex(at: l)) != nil { return l }
    for q in map.pieces where q.kind == .fold { if more(q)?.contains(p) == true { return document.parsed.starts[q.lines.lowerBound - 1] } }
    return nil
  }
  /// Where the line at this height starts, in the text.
  private func line(at p: NSPoint) -> Int? {
    guard length > 0 else { return nil }
    let y = p.y - textContainerOrigin.y
    let g = layout.glyphIndex(for: NSPoint(x: 0, y: y), in: textContainer!)
    let r = layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil)
    guard y >= r.minY, y <= r.maxY else { return nil }
    let t = document.parsed
    return t.starts[t.lineIndex(at: map.source(layout.characterIndexForGlyph(at: g)))]
  }

  override func updateTrackingAreas() {
    super.updateTrackingAreas()
    for a in trackingAreas where a.userInfo?["pm"] != nil { removeTrackingArea(a) }
    addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self, userInfo: ["pm": true]))
  }
  override func mouseMoved(with e: NSEvent) {
    if editor?.covered(e) == true { hovered = nil; return NSCursor.arrow.set() }
    let p = convert(e.locationInWindow, from: nil)
    hover(p)
    if foldHit(p) != nil { NSCursor.arrow.set() } else if opens(at: p, command: e.modifierFlags.contains(.command)) { NSCursor.pointingHand.set() } else { super.mouseMoved(with: e) }
  }
  override func mouseExited(with e: NSEvent) {
    super.mouseExited(with: e)
    hovered = nil
  }
  func hover(_ p: NSPoint) {
    let l = line(at: p)
    if l != hovered { hovered = l.flatMap { hiddenLines(document.parsed, document.parsed.lineIndex(at: $0)) == nil ? nil : $0 } }
  }
}
