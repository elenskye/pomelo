// What the page's own drawings give to what is native over the text: the hand-drawn icons (src/shared/icons.tsx's files) and
// the hand-drawn edge of a card. Both come as whole SVGs, are kept as given and drawn as vectors. Without them: the system's
// symbols, plain round corners.
import AppKit

final class Dress {
  /// A file's name (`make("…")` in icons.tsx) → its SVG: 24 wide, in `currentColor`.
  var icons: [String: String] = [:] { didSet { drawn = [:] } }
  /// `557x40` → `Pomelo.hand.wob(557, 40, { r: 12, amp: 0.6, sw: 1.6, pad: 4, seed, fill: "currentColor" })` as it comes, for each
  /// of `FormatBar.sizes` (seed 1870; the floating one's 1871). The drawing only fits its own size.
  var edges: [String: String] = [:] { didSet { cards = [:] } }
  private var drawn: [String: NSImage] = [:]
  private var cards: [String: Edge?] = [:]

  static let symbols = [
    "heading": "textformat.size", "chevron-down": "chevron.down", "bold": "bold", "italic": "italic", "underline": "underline", "strikethrough": "strikethrough",
    "highlighter": "highlighter", "list": "list.bullet", "list-ordered": "list.number", "list-checks": "checklist", "quote": "text.quote",
    "code": "chevron.left.forwardslash.chevron.right", "link-2": "link", "wikilink": "curlybraces", "paperclip": "paperclip", "ellipsis": "ellipsis",
    "pin": "pin", "pin-off": "pin.slash", "feather": "square.and.pencil", "pen-line": "pencil.line", "lightbulb": "lightbulb", "star": "star",
    "triangle-alert": "exclamationmark.triangle", "flame": "flame",
  ]

  /// A template: it takes the colour of what it stands in.
  func icon(_ name: String, _ size: CGFloat) -> NSImage? {
    let key = "\(name) \(size)"
    if let i = drawn[key] { return i }
    let i: NSImage?
    if let svg = icons[name], let own = NSImage(data: Data(svg.utf8)), own.isValid {
      own.size = NSSize(width: size, height: size)
      i = own
    } else {
      i = Self.symbols[name].flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: size * 0.78, weight: .medium)) }
    }
    i?.isTemplate = true
    drawn[key] = i
    return i
  }

  /// y down, from the card's top left; the line itself a little outside of it.
  struct Edge {
    var fill: NSBezierPath, stroke: NSBezierPath
    static let width: CGFloat = 1.6
  }
  func edge(_ size: NSSize) -> Edge? {
    let key = Self.key(size)
    if let e = cards[key] { return e }
    let e = edges[key].flatMap(Self.edge)
    cards[key] = .some(e)
    return e
  }
  static func key(_ s: NSSize) -> String { "\(Int(s.width))x\(Int(s.height))" }
  /// Its two paths, the filling first; `left` and `top` say how far outside of the card it begins.
  static func edge(_ svg: String) -> Edge? {
    let s = svg as NSString
    func all(_ pattern: String) -> [String] {
      try! NSRegularExpression(pattern: pattern).matches(in: svg, range: NSRange(location: 0, length: s.length)).map { s.substring(with: $0.range(at: 1)) }
    }
    let paths = all(#"\sd="([^"]*)""#).map(path)
    guard paths.count == 2, let fill = paths[0], let stroke = paths[1], let x = all(#"left:(-?[\d.]+)px"#).first.flatMap(Double.init), let y = all(#"top:(-?[\d.]+)px"#).first.flatMap(Double.init) else { return nil }
    for p in [fill, stroke] { p.transform(using: AffineTransform(translationByX: x, byY: y)) }
    (stroke.lineWidth, stroke.lineCapStyle, stroke.lineJoinStyle) = (Edge.width, .round, .round)
    return Edge(fill: fill, stroke: stroke)
  }
  /// What handmade.js writes: `M`, `L`, `C` and `Z`, all from the corner, numbers apart by a space, a comma or a minus.
  static func path(_ d: String) -> NSBezierPath? {
    let p = NSBezierPath(), scan = Scanner(string: d)
    scan.charactersToBeSkipped = CharacterSet(charactersIn: " ,\n")
    var command: Character?
    func point() -> NSPoint? {
      guard let x = scan.scanDouble(), let y = scan.scanDouble() else { return nil }
      return NSPoint(x: x, y: y)
    }
    while !scan.isAtEnd {
      if let c = scan.scanCharacter() {
        if c.isLetter { command = c } else { scan.currentIndex = d.index(before: scan.currentIndex) }
      }
      switch command {
      case "M"?:
        guard let a = point() else { return nil }
        p.move(to: a)
        command = "L"
      case "L"? where !p.isEmpty:
        guard let a = point() else { return nil }
        p.line(to: a)
      case "C"? where !p.isEmpty:
        guard let a = point(), let b = point(), let c = point() else { return nil }
        p.curve(to: c, controlPoint1: a, controlPoint2: b)
      case "Z"? where !p.isEmpty:
        p.close()
        command = nil
      default: return nil
      }
    }
    return p.isEmpty ? nil : p
  }
}

extension NSImage {
  /// In one colour.
  func draw(in r: NSRect, tinted c: NSColor, fraction: CGFloat = 1) {
    guard let g = NSGraphicsContext.current?.cgContext else { return }
    g.saveGState()
    g.setAlpha(fraction)
    g.beginTransparencyLayer(in: r.insetBy(dx: -1, dy: -1), auxiliaryInfo: nil)
    draw(in: r, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
    c.setFill()
    r.insetBy(dx: -1, dy: -1).fill(using: .sourceAtop)
    g.endTransparencyLayer()
    g.restoreGState()
  }
}
