// TextKit 1's layout manager with two things of our own: characters marked hidden make no glyphs (width truly nothing,
// research.md X01), and an atom's first character takes a box's width and is drawn as what it means.
import AppKit

final class EditorLayout: NSLayoutManager, NSLayoutManagerDelegate {
  var theme = Theme()
  var drawings: Drawings?
  /// The body's (a cell has nothing drawn over its text).
  weak var view: EditorTextView?

  override init() {
    super.init()
    delegate = self
    // off: the text's height is right from the start (scrolling back to a place, the caret at the end)
    allowsNonContiguousLayout = false
  }
  required init?(coder: NSCoder) { fatalError() }

  func layoutManager(_ lm: NSLayoutManager, shouldGenerateGlyphs glyphs: UnsafePointer<CGGlyph>, properties props: UnsafePointer<NSLayoutManager.GlyphProperty>, characterIndexes idx: UnsafePointer<Int>, font: NSFont, forGlyphRange range: NSRange) -> Int {
    guard let text = textStorage, range.length > 0 else { return 0 }
    var out: [NSLayoutManager.GlyphProperty]?
    var i = 0
    while i < range.length {
      var run = NSRange()
      let a = text.attributes(at: idx[i], effectiveRange: &run)
      let hidden = a[.pmHidden] != nil
      let atom = a[.pmAtom] != nil
      let from = i
      while i < range.length, idx[i] < NSMaxRange(run) { i += 1 }
      guard hidden || atom else { continue }
      if out == nil { out = Array(UnsafeBufferPointer(start: props, count: range.length)) }
      for k in from..<i { out![k] = atom ? .controlCharacter : .null }
    }
    guard let out else { return 0 }
    out.withUnsafeBufferPointer { lm.setGlyphs(glyphs, properties: $0.baseAddress!, characterIndexes: idx, font: font, forGlyphRange: range) }
    return range.length
  }

  func layoutManager(_ lm: NSLayoutManager, shouldUse action: NSLayoutManager.ControlCharacterAction, forControlCharacterAt i: Int) -> NSLayoutManager.ControlCharacterAction {
    textStorage?.attribute(.pmAtom, at: i, effectiveRange: nil) != nil ? .whitespace : action
  }
  func layoutManager(_ lm: NSLayoutManager, boundingBoxForControlGlyphAt glyph: Int, for container: NSTextContainer, proposedLineFragment rect: NSRect, glyphPosition: NSPoint, characterIndex i: Int) -> NSRect {
    guard let box = textStorage?.attribute(.pmAtom, at: i, effectiveRange: nil) as? AtomBox else { return .zero }
    return NSRect(x: glyphPosition.x, y: glyphPosition.y, width: box.width, height: rect.height)
  }

  /// Fixed line heights put the words at the bottom of the line: the baseline goes up so they stand in the middle, further
  /// where a box in the line is taller. The room over and under a paragraph is given here too: left to TextKit it comes and
  /// goes with whether the first character is hidden, and is missing under a last line without a break.
  func layoutManager(_ lm: NSLayoutManager, shouldSetLineFragmentRect rect: UnsafeMutablePointer<NSRect>, lineFragmentUsedRect used: UnsafeMutablePointer<NSRect>, baselineOffset: UnsafeMutablePointer<CGFloat>, in container: NSTextContainer, forGlyphRange range: NSRange) -> Bool {
    guard let text = textStorage, text.length > 0 else { return false }
    let chars = characterRange(forGlyphRange: range, actualGlyphRange: nil)
    let i = min(chars.location, text.length - 1)
    if let room = text.attribute(.attachment, at: i, effectiveRange: nil) as? Room, room.kind == .preview {
      rect.pointee.size.height = room.size.height
      used.pointee.size.height = room.size.height
      baselineOffset.pointee = room.size.height
      return true
    }
    if text.attribute(.pmGone, at: i, effectiveRange: nil) != nil {
      rect.pointee.size.height = 0
      used.pointee.size.height = 0
      baselineOffset.pointee = 0
      return true
    }
    guard text.attribute(.attachment, at: i, effectiveRange: nil) == nil, let s = text.attribute(.paragraphStyle, at: i, effectiveRange: nil) as? NSParagraphStyle, s.maximumLineHeight > 0, let f = text.attribute(.pmLine, at: i, effectiveRange: nil) as? NSFont else { return false }
    var over = (s.maximumLineHeight - (f.ascender - f.descender)) / 2 + f.ascender, under = s.maximumLineHeight - over
    text.enumerateAttribute(.pmAtom, in: chars) { v, _, _ in
      if let b = v as? AtomBox, b.rise + b.drop > 0 { (over, under) = (max(over, b.rise.rounded(.up)), max(under, b.drop.rounded(.up))) }
    }
    let (starts, ends) = edges(chars, text)
    let before = starts ? s.paragraphSpacingBefore : 0
    let after = ends ? s.paragraphSpacing : 0
    used.pointee.size.height = before + over + under
    rect.pointee.size.height = used.pointee.height + after
    // (the view ends where what is used does)
    if NSMaxRange(chars) >= text.length { used.pointee.size.height += after }
    baselineOffset.pointee = before + over
    return true
  }
  /// Whether a row is its paragraph's first, its last. (Hidden characters at either end, the break after them, those after
  /// that, may or may not be in the range.)
  private func edges(_ chars: NSRange, _ text: NSTextStorage) -> (Bool, Bool) {
    var start = min(chars.location, text.length - 1), end = NSMaxRange(chars)
    let i = start
    while start > 0, !paragraphStart(start, text), text.attribute(.pmHidden, at: start - 1, effectiveRange: nil) != nil { start -= 1 }
    while end < text.length, !paragraphStart(end, text), text.attribute(.pmHidden, at: end, effectiveRange: nil) != nil { end += 1 }
    return (paragraphStart(start, text), end >= text.length || (text.string as NSString).range(of: "\n", range: NSRange(location: i, length: end + 1 - i)).location != NSNotFound)
  }
  private func paragraphStart(_ i: Int, _ text: NSTextStorage) -> Bool { i == 0 || (text.string as NSString).character(at: i - 1) == 10 }

  // MARK: drawing

  override func drawBackground(forGlyphRange range: NSRange, at origin: NSPoint) {
    drawBands(range, origin)
    drawPatches(range, origin)
    super.drawBackground(forGlyphRange: range, at: origin)
    view?.drawPreviews(characterRange(forGlyphRange: range, actualGlyphRange: nil))
    view?.drawFolds(range)
  }

  /// One shape for the rows of a block that are drawn: round only where the block begins and ends.
  private func drawBands(_ range: NSRange, _ origin: NSPoint) {
    guard let text = textStorage, text.length > 0, let box = textContainers.first else { return }
    let left = origin.x + theme.gutter, width = box.size.width - theme.gutter
    var group: (kind: Band.Kind, top: Bool, y: CGFloat, end: CGFloat)?
    func close(_ bottom: Bool) {
      guard let g = group else { return }
      group = nil
      let r = NSRect(x: left, y: g.y, width: width, height: g.end - g.y), bar = NSRect(x: left, y: g.y, width: 3, height: g.end - g.y)
      switch g.kind {
      case .quote: theme.pen.withAlphaComponent(0.35).setFill(); bar.fill()
      case .callout(let k):
        guard let c = theme.callouts[k] else { return }
        c.tint.setFill()
        round(r, tl: 0, tr: g.top ? 10 : 0, bl: 0, br: bottom ? 10 : 0).fill()
        c.bar.setFill()
        bar.fill()
      case .code:
        theme.code.withAlphaComponent(0.75).setFill()
        round(r, tl: g.top ? 10 : 0, tr: g.top ? 10 : 0, bl: bottom ? 10 : 0, br: bottom ? 10 : 0).fill()
      case .rule: break
      }
    }
    var icons: [(NSPoint, Theme.Callout)] = []
    enumerateLineFragments(forGlyphRange: range) { rect, _, _, g, _ in
      let chars = self.characterRange(forGlyphRange: g, actualGlyphRange: nil), i = min(chars.location, text.length - 1)
      guard rect.height > 0, let b = text.attribute(.pmBand, at: i, effectiveRange: nil) as? Band else { return close(false) }
      let (first, last) = self.edges(chars, text), y = origin.y + rect.minY, style = text.attribute(.paragraphStyle, at: i, effectiveRange: nil) as? NSParagraphStyle
      if case .rule(let from) = b.kind {
        close(false)
        let mid = y + (style?.maximumLineHeight ?? rect.height) / 2, l = NSBezierPath()
        l.lineWidth = 1.5
        l.setLineDash([4, 3], count: 2, phase: 0)
        l.move(to: NSPoint(x: left + from, y: mid)); l.line(to: NSPoint(x: left + width, y: mid))
        self.theme.pen.withAlphaComponent(0.45).setStroke()
        return l.stroke()
      }
      if group.map({ $0.kind != b.kind || first && b.top }) ?? true { close(false); group = (b.kind, first && b.top, y, y) }
      group!.end = origin.y + rect.maxY - (last ? b.below : 0)
      if first, b.top, case .callout(let k) = b.kind, let c = self.theme.callouts[k], let style { icons.append((NSPoint(x: left + self.theme.quote, y: y + style.paragraphSpacingBefore + style.maximumLineHeight / 2), c)) }
      if last, b.bottom { close(true) }
    }
    close(false)
    let em = theme.size * 1.2
    for (p, c) in icons {
      guard let k = calloutKey(c), case .picture(let q)? = drawings?.get(k) else { continue }
      q.image.draw(in: NSRect(x: p.x, y: p.y - em / 2, width: em, height: em), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
    }
  }
  func calloutKey(_ c: Theme.Callout) -> RenderKey? {
    drawings.map { RenderKey(kind: .mark("icons/\(c.icon)"), source: "", size: theme.size, width: 0, dark: $0.dark, colour: $0.css(c.bar)) }
  }
  private func round(_ r: NSRect, tl: CGFloat, tr: CGFloat, bl: CGFloat, br: CGFloat) -> NSBezierPath {
    let p = NSBezierPath()
    // (the view is flipped: minY is the top)
    p.move(to: NSPoint(x: r.minX + tl, y: r.minY))
    p.line(to: NSPoint(x: r.maxX - tr, y: r.minY))
    if tr > 0 { p.appendArc(from: NSPoint(x: r.maxX, y: r.minY), to: NSPoint(x: r.maxX, y: r.minY + tr), radius: tr) }
    p.line(to: NSPoint(x: r.maxX, y: r.maxY - br))
    if br > 0 { p.appendArc(from: NSPoint(x: r.maxX, y: r.maxY), to: NSPoint(x: r.maxX - br, y: r.maxY), radius: br) }
    p.line(to: NSPoint(x: r.minX + bl, y: r.maxY))
    if bl > 0 { p.appendArc(from: NSPoint(x: r.minX, y: r.maxY), to: NSPoint(x: r.minX, y: r.maxY - bl), radius: bl) }
    p.line(to: NSPoint(x: r.minX, y: r.minY + tl))
    if tl > 0 { p.appendArc(from: NSPoint(x: r.minX, y: r.minY), to: NSPoint(x: r.minX + tl, y: r.minY), radius: tl) }
    p.close()
    return p
  }

  private func drawPatches(_ range: NSRange, _ origin: NSPoint) {
    guard let text = textStorage else { return }
    text.enumerateAttribute(.pmPatch, in: characterRange(forGlyphRange: range, actualGlyphRange: nil)) { v, r, _ in
      guard let patch = v as? Patch, let f = text.attribute(.pmLine, at: r.location, effectiveRange: nil) as? NSFont else { return }
      patch.colour.setFill()
      let g = glyphRange(forCharacterRange: r, actualCharacterRange: nil)
      enumerateLineFragments(forGlyphRange: g) { rect, _, _, row, _ in
        let part = NSIntersectionRange(g, row)
        guard part.length > 0, rect.height > 0 else { return }
        let b = self.box(of: part), base = origin.y + rect.minY + self.location(forGlyphAt: row.location).y
        // (a raised character says where it is itself: the row's baseline is its first glyph's)
        let top = base - f.ascender, tall = f.ascender - f.descender
        let r = NSRect(x: origin.x + b.minX, y: top + tall * patch.from, width: b.width, height: tall * (patch.to - patch.from))
        NSBezierPath(roundedRect: r, xRadius: min(patch.radius, r.width / 2), yRadius: patch.radius).fill()
      }
    }
  }
  /// Where glyphs are drawn, in the container. (The system gives a hidden mark the width of the character behind it, and that
  /// character none.)
  func box(of g: NSRange) -> NSRect {
    guard let box = textContainers.first, g.length > 0, NSMaxRange(g) <= numberOfGlyphs else { return .zero }
    var row = NSRange()
    let line = lineFragmentRect(forGlyphAt: g.location, effectiveRange: &row)
    guard NSMaxRange(g) <= NSMaxRange(row) else { return boundingRect(forGlyphRange: g, in: box) }
    let a = line.minX + location(forGlyphAt: g.location).x
    let b = NSMaxRange(g) < NSMaxRange(row) ? line.minX + location(forGlyphAt: NSMaxRange(g)).x : lineFragmentUsedRect(forGlyphAt: g.location, effectiveRange: nil).maxX
    return NSRect(x: min(a, b), y: line.minY, width: abs(b - a), height: line.height)
  }
  /// The character drawn at a point of the container; nil: nothing there.
  func character(at p: NSPoint) -> Int? {
    guard let box = textContainers.first, numberOfGlyphs > 0 else { return nil }
    let g = glyphIndex(for: p, in: box)
    guard self.box(of: NSRange(location: g, length: 1)).contains(p) else { return nil }
    return characterIndexForGlyph(at: g)
  }

  override func drawGlyphs(forGlyphRange range: NSRange, at origin: NSPoint) {
    super.drawGlyphs(forGlyphRange: range, at: origin)
    guard let text = textStorage else { return }
    text.enumerateAttribute(.pmAtom, in: characterRange(forGlyphRange: range, actualGlyphRange: nil)) { v, r, _ in
      guard let box = v as? AtomBox else { return }
      let g = glyphIndexForCharacter(at: r.location)
      let line = lineFragmentRect(forGlyphAt: g, effectiveRange: nil)
      let at = location(forGlyphAt: g)
      let font = text.attribute(.font, at: r.location, effectiveRange: nil) as? NSFont ?? theme.body()
      // `at.y` is the baseline in the line; the words' middle is about 0.36 em above it
      draw(box, NSRect(x: origin.x + line.minX + at.x, y: origin.y + line.minY + at.y, width: box.width, height: 0), font)
    }
  }

  private func draw(_ box: AtomBox, _ r: NSRect, _ font: NSFont) {
    let size = theme.size
    let mid = r.minY - font.pointSize * 0.36
    func words(_ s: String, _ f: NSFont, _ c: NSColor, right: CGFloat, baseline: CGFloat) {
      let a: [NSAttributedString.Key: Any] = [.font: f, .foregroundColor: c]
      let w = (s as NSString).size(withAttributes: a).width
      (s as NSString).draw(at: NSPoint(x: right - w, y: baseline - f.ascender), withAttributes: a)
    }
    switch box.kind {
    case .heading(let n):
      // a long line, two short ones and the number
      let w = size * 1.05, h = size * 0.66
      let x = r.maxX - size * 0.55 - w, y = mid - h / 2
      theme.muted.withAlphaComponent(0.8).setFill()
      for (dy, k) in [(CGFloat(0), CGFloat(1)), (h * 0.58 - 1, 0.38), (h - 2, 0.38)] { NSRect(x: x, y: y + dy, width: w * k, height: 2).fill() }
      words("\(n)", theme.body(size * 0.66, bold: true), theme.link, right: r.maxX - size * 0.55, baseline: y + h + 1)
    case .bullet:
      let d = size * 0.36
      theme.pen.withAlphaComponent(0.8).setFill()
      NSBezierPath(ovalIn: NSRect(x: r.maxX - size * 0.98, y: mid - d / 2, width: d, height: d)).fill()
    case .number(let s):
      words(s, theme.body(), theme.pen, right: r.maxX - size * 0.4, baseline: r.minY)
    case .task(let done):
      let b = NSRect(x: r.maxX - size * 1.4, y: mid - size / 2, width: size, height: size).insetBy(dx: 0.8, dy: 0.8)
      let p = NSBezierPath(roundedRect: b, xRadius: size * 0.28, yRadius: size * 0.28)
      p.lineWidth = 1.6
      if done { theme.marker.setFill(); p.fill() }
      theme.pen.setStroke()
      p.stroke()
      if done {
        let c = NSBezierPath()
        c.lineWidth = size * 0.13
        c.move(to: NSPoint(x: b.minX + b.width * 0.24, y: b.minY + b.height * 0.52))
        c.line(to: NSPoint(x: b.minX + b.width * 0.43, y: b.minY + b.height * 0.72))
        c.line(to: NSPoint(x: b.minX + b.width * 0.77, y: b.minY + b.height * 0.3))
        theme.text.setStroke()
        c.stroke()
      }
    case .drawn(let key):
      if case .picture(let p)? = drawings?.renders.get(key) {
        p.image.draw(in: NSRect(x: r.minX, y: r.minY - box.rise, width: r.width - box.gap, height: box.rise + box.drop), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
      } else if case .math = key.kind {
        theme.code.setFill()
        NSBezierPath(roundedRect: NSRect(x: r.minX + 1, y: mid - size * 0.55, width: r.width - 2, height: size * 1.1), xRadius: 4, yRadius: 4).fill()
      }
    case .file(let name):
      drawings?.draw(name, theme, NSRect(x: r.minX, y: r.minY - box.rise + box.drop, width: r.width, height: box.rise - box.drop))
    case .space: break
    case .clip: ("📎" as NSString).draw(at: NSPoint(x: r.minX, y: r.minY - font.ascender), withAttributes: [.font: theme.body()])
    case .pencil:
      if let i = NSImage(systemSymbolName: "pencil", accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: size * 0.72, weight: .medium).applying(.init(paletteColors: [theme.link]))) {
        i.draw(in: NSRect(x: r.minX + (r.width - i.size.width) / 2, y: mid - i.size.height / 2, width: i.size.width, height: i.size.height), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
      }
    }
  }
}
