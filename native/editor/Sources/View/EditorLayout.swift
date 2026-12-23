// TextKit 1's layout manager with two things of our own: characters marked hidden make no glyphs (width truly nothing,
// research.md X01), and an atom's first character takes a box's width and is drawn as what it means.
import AppKit

final class EditorLayout: NSLayoutManager, NSLayoutManagerDelegate {
  var theme = Theme()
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
    guard text.attribute(.attachment, at: i, effectiveRange: nil) == nil, let s = text.attribute(.paragraphStyle, at: i, effectiveRange: nil) as? NSParagraphStyle, s.maximumLineHeight > 0, let f = text.attribute(.pmLine, at: i, effectiveRange: nil) as? NSFont else { return false }
    var over = (s.maximumLineHeight - (f.ascender - f.descender)) / 2 + f.ascender, under = s.maximumLineHeight - over
    text.enumerateAttribute(.pmAtom, in: chars) { v, _, _ in
      if let b = v as? AtomBox, b.rise + b.drop > 0 { (over, under) = (max(over, b.rise), max(under, b.drop)) }
    }
    // (hidden characters at either end, the break after them, those after that, may or may not be in the range)
    var start = i, end = NSMaxRange(chars)
    while start > 0, !paragraphStart(start, text), text.attribute(.pmHidden, at: start - 1, effectiveRange: nil) != nil { start -= 1 }
    while end < text.length, !paragraphStart(end, text), text.attribute(.pmHidden, at: end, effectiveRange: nil) != nil { end += 1 }
    let ends = end >= text.length || (text.string as NSString).range(of: "\n", range: NSRange(location: i, length: end + 1 - i)).location != NSNotFound
    let before = start > 0 && paragraphStart(start, text) ? s.paragraphSpacingBefore : 0
    let after = ends ? s.paragraphSpacing : 0
    used.pointee.size.height = before + over + under
    rect.pointee.size.height = used.pointee.height + after
    // (the view ends where what is used does)
    if end >= text.length { used.pointee.size.height += after }
    baselineOffset.pointee = before + over
    return true
  }
  private func paragraphStart(_ i: Int, _ text: NSTextStorage) -> Bool { i == 0 || (text.string as NSString).character(at: i - 1) == 10 }

  // MARK: drawing

  override func drawBackground(forGlyphRange range: NSRange, at origin: NSPoint) {
    super.drawBackground(forGlyphRange: range, at: origin)
    view?.drawPreviews(characterRange(forGlyphRange: range, actualGlyphRange: nil))
    view?.drawFolds(range)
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
      if case .picture(let p)? = view?.drawings.renders.get(key) {
        p.image.draw(in: NSRect(x: r.minX, y: r.minY - box.rise, width: r.width, height: box.rise + box.drop), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
      } else if case .math = key.kind {
        theme.code.setFill()
        NSBezierPath(roundedRect: NSRect(x: r.minX + 1, y: mid - size * 0.55, width: r.width - 2, height: size * 1.1), xRadius: 4, yRadius: 4).fill()
      }
    case .file(let name):
      view?.drawFile(name, NSRect(x: r.minX, y: r.minY - box.rise + box.drop, width: r.width, height: box.rise - box.drop))
    case .pencil:
      if let i = NSImage(systemSymbolName: "pencil", accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: size * 0.72, weight: .medium).applying(.init(paletteColors: [theme.link]))) {
        i.draw(in: NSRect(x: r.minX + (r.width - i.size.width) / 2, y: mid - i.size.height / 2, width: i.size.width, height: i.size.height), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
      }
    }
  }
}
