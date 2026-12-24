// 被链到: what links to this article, as a row of chips under its last line, scrolling with it. Not the text's: a view of its
// own in the clip view, so that no height of the text knows of it; what doesn't fit under the text is room at the scroll
// view's bottom (`EditorView.roomy`). The page has the list (NativeEditor.tsx) and opens what is clicked.
import AppKit

struct Backlink: Decodable, Equatable {
  /// links.ts `LinkModule`: the sticker it wears.
  var module: String
  var id: Int
  var title: String
  /// As it is to read.
  var date: String
}

final class Foot: NSView {
  final class Chip: NSView {
    let link: Backlink
    private weak var foot: Foot?
    private var over = false { didSet { needsDisplay = true } }
    private let words: NSAttributedString
    static let height: CGFloat = 27, mark: CGFloat = 16

    init(_ link: Backlink, _ foot: Foot, most: CGFloat) {
      (self.link, self.foot) = (link, foot)
      let t = foot.theme, cut = NSMutableParagraphStyle()
      cut.lineBreakMode = .byTruncatingTail
      let title = NSAttributedString(string: link.title.isEmpty ? "无标题" : link.title, attributes: [.font: t.body(14), .foregroundColor: t.pomelo, .paragraphStyle: cut])
      let date = NSAttributedString(string: link.date, attributes: [.font: t.body(12), .foregroundColor: t.muted])
      words = title
      self.date = date
      let w = 5 + Self.mark + 5 + min(288, ceil(title.size().width)) + (link.date.isEmpty ? 0 : 9 + ceil(date.size().width)) + 9
      super.init(frame: NSRect(x: 0, y: 0, width: min(w, most), height: Self.height))
      setAccessibilityElement(true)
      setAccessibilityRole(.link)
      setAccessibilityLabel(title.string)
    }
    private let date: NSAttributedString
    required init?(coder: NSCoder) { fatalError() }
    override var isFlipped: Bool { true }
    override func draw(_ dirty: NSRect) {
      guard let foot else { return }
      foot.theme.pomelo.withAlphaComponent(over ? 0.16 : 0.09).setFill()
      NSBezierPath(roundedRect: bounds, xRadius: 8, yRadius: 8).fill()
      let box = NSRect(x: 5, y: (bounds.height - Self.mark) / 2, width: Self.mark, height: Self.mark)
      if case .picture(let p)? = foot.drawings.get(foot.key(link.module)) {
        let k = min(box.width / p.size.width, box.height / p.size.height), s = NSSize(width: p.size.width * k, height: p.size.height * k)
        p.image.draw(in: NSRect(x: box.midX - s.width / 2, y: box.midY - s.height / 2, width: s.width, height: s.height), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
      }
      let d = date.size(), right = bounds.width - 9, h = words.size().height, end = date.length == 0 ? right : right - ceil(d.width) - 9
      words.draw(with: NSRect(x: box.maxX + 5, y: (bounds.height - h) / 2, width: end - box.maxX - 5, height: h), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
      date.draw(at: NSPoint(x: right - ceil(d.width), y: (bounds.height - d.height) / 2 + 0.5))
    }
    override func updateTrackingAreas() {
      super.updateTrackingAreas()
      trackingAreas.forEach(removeTrackingArea)
      addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInKeyWindow, .cursorUpdate], owner: self))
    }
    override func mouseEntered(with e: NSEvent) { over = true }
    override func mouseExited(with e: NSEvent) { over = false }
    override func cursorUpdate(with e: NSEvent) { NSCursor.pointingHand.set() }
    override func mouseDown(with e: NSEvent) {}
    override func mouseUp(with e: NSEvent) { if bounds.contains(convert(e.locationInWindow, from: nil)) { foot?.opened?(link) } }
    override func accessibilityPerformPress() -> Bool { foot?.opened?(link); return true }
  }

  let drawings: Drawings
  var opened: ((Backlink) -> Void)?
  private(set) var theme: Theme
  private(set) var items: [Backlink] = []
  private(set) var chips: [Chip] = []
  /// Over the chips: air, a dashed line, air.
  var top: CGFloat { (theme.size * 3).rounded() }

  init(_ drawings: Drawings, _ theme: Theme) {
    (self.drawings, self.theme) = (drawings, theme)
    super.init(frame: .zero)
  }
  required init?(coder: NSCoder) { fatalError() }
  override var isFlipped: Bool { true }
  // (the air is the text's to be clicked in)
  override func hitTest(_ p: NSPoint) -> NSView? { let v = super.hitTest(p); return v === self ? nil : v }

  fileprivate func key(_ module: String) -> RenderKey { RenderKey(kind: .mark("module/\(module)"), source: "", size: Chip.mark, width: 0, dark: drawings.dark, colour: drawings.css(theme.text)) }
  var keys: [RenderKey] { Array(Set(items.map(\.module))).sorted().map(key) }

  /// The chips in rows this wide; how tall it all is.
  func lay(_ items: [Backlink], _ theme: Theme, width: CGFloat) -> CGFloat {
    self.items = items
    self.theme = theme
    chips.forEach { $0.removeFromSuperview() }
    chips = items.map { Chip($0, self, most: width) }
    var x: CGFloat = 0, y = top
    for c in chips {
      if x > 0, x + c.frame.width > width { (x, y) = (0, y + Chip.height + 8) }
      c.setFrameOrigin(NSPoint(x: x, y: y))
      addSubview(c)
      x += c.frame.width + 8
    }
    needsDisplay = true
    return y + Chip.height
  }
  override func draw(_ dirty: NSRect) {
    let l = NSBezierPath(), y = top - (theme.size * 0.8).rounded()
    l.move(to: NSPoint(x: 0, y: y)); l.line(to: NSPoint(x: bounds.width, y: y))
    l.lineWidth = 1.5
    l.setLineDash([5, 4], count: 2, phase: 0)
    theme.border.setStroke()
    l.stroke()
  }
}

private var key = 0
extension EditorView {
  private(set) var foot: Foot? {
    get { objc_getAssociatedObject(self, &key) as? Foot }
    set { objc_setAssociatedObject(self, &key, newValue, .OBJC_ASSOCIATION_RETAIN) }
  }
  /// What links here now; none: nothing is there.
  func linked(from items: [Backlink], opened: ((Backlink) -> Void)? = nil) {
    if items.isEmpty {
      foot?.removeFromSuperview()
      foot = nil
      (text.others, text.came) = (nil, nil)
      return roomy()
    }
    let f = foot ?? Foot(text.drawings, theme)
    if foot == nil {
      foot = f
      contentView.addSubview(f, positioned: .above, relativeTo: text)
      text.others = { [weak f] in f?.keys ?? [] }
      text.came = { [weak f] in f?.chips.forEach { $0.needsDisplay = true } }
    }
    if let opened { f.opened = opened }
    guard f.items != items else { return }
    _ = f.lay(items, theme, width: text.column)
    placeFoot()
  }
  /// Under the last line, wherever that is by now.
  func placeFoot(anew: Bool = false) {
    guard let f = foot else { return }
    let wide = text.column, x = text.textContainerOrigin.x + theme.gutter
    var high = f.frame.height
    if anew || f.frame.width != wide { high = f.lay(f.items, theme, width: wide) } else if let c = f.chips.last { high = c.frame.maxY }
    // (a text shorter than the window: the view is as tall as that)
    let end = text.frame.height > contentSize.height ? text.frame.maxY - text.textContainerInset.height : text.textContainerOrigin.y + text.layout.reach
    let at = NSRect(x: x, y: end.rounded(), width: wide, height: high)
    if f.frame != at { f.frame = at }
    roomy()
  }
  /// So much is free under the text: the chips that don't fit beside it, and what the bar lies over. The scroll view's own
  /// inset: every scrolling to the caret keeps it clear, and no height of the text knows of it.
  func roomy() {
    let under = foot.map { max(0, $0.frame.maxY + 16 - text.frame.maxY) } ?? 0, h = under + barRoom
    guard contentInsets.bottom != h else { return }
    // (with less room the window's top moves: then nobody knows it was on its way any more)
    let line = stillShort
    contentInsets = NSEdgeInsets(top: 0, left: 0, bottom: h, right: 0)
    // (the scroller goes all the way down)
    scrollerInsets = NSEdgeInsets(top: 0, left: 0, bottom: -h, right: 0)
    fit()
    if let line { scroll(to: line) } else if h == 0 { text.scroll(contentView.constrainBoundsRect(contentView.bounds).origin) }
  }
}
