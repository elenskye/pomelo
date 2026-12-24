// The format bar (articles/Editor.tsx `bar()`, articles.css `.ar-bar`): what stands on it, how it looks, where it goes. It
// knows nothing of the text: it is told what is lit and what can be done, and says what was pressed (Bars.swift). A press on
// it never takes the keyboard.
import AppKit

/// Who changes the text, and knows what holds where the caret is.
protocol FormatTarget: AnyObject {
  func format(_ f: Format)
  func canFormat(_ f: Format) -> Bool
  func isOn(_ f: Format) -> Bool
  func foldAll(_ shut: Bool)
}

enum BarAction: Equatable {
  case format(Format), attach, foldAll(Bool), pin, pastePlain, pasteAsCode
}

struct BarItem: Equatable {
  enum Does: Equatable { case format(Format), headings, highlights, more, attach, pin }
  var does: Does, name: String, keys = "", icon: String
  var tip: String { keys.isEmpty ? name : "\(name) \(keys)" }
  var menu: Bool { [.headings, .highlights, .more].contains(does) }
  var width: CGFloat { does == .headings ? 38 : 30 }
}

final class FormatBar: NSView {
  enum Shape: Hashable {
    /// Fixed at the bottom; `narrow`: how much is only in 「更多」 (0, 1, 2).
    case docked(narrow: Int)
    /// Over what is selected.
    case floating
  }
  static func narrow(_ width: CGFloat) -> Int { width < 520 ? 2 : width < 700 ? 1 : 0 }

  /// What stands together; a line between.
  static func groups(_ s: Shape) -> [[BarItem]] {
    let narrow: Int, docked: Bool
    switch s {
    case .docked(let n): (narrow, docked) = (n, true)
    case .floating: (narrow, docked) = (0, false)
    }
    let quote = BarItem(does: .format(.quote), name: "引用", icon: "quote"), code = BarItem(does: .format(.code), name: "代码", keys: "⌘⇧C", icon: "code")
    let link = BarItem(does: .format(.link), name: "链接", keys: "⌘⇧K", icon: "link-2"), wiki = BarItem(does: .format(.wiki), name: "柚子链接", keys: "[[", icon: "wikilink")
    var out: [[BarItem]] = docked ? [[BarItem(does: .headings, name: "标题", icon: "heading")]] : []
    out.append([
      BarItem(does: .format(.bold), name: "加粗", keys: "⌘B", icon: "bold"), BarItem(does: .format(.italic), name: "斜体", keys: "⌘I", icon: "italic"),
      BarItem(does: .format(.underline), name: "下划线", keys: "⌘U", icon: "underline"), BarItem(does: .format(.strike), name: "删除线", keys: "⌘⇧E", icon: "strikethrough"),
      BarItem(does: .highlights, name: "高亮", keys: "⌘⇧H", icon: "highlighter"),
    ])
    if docked, narrow < 2 { out.append([BarItem(does: .format(.list), name: "列表", icon: "list"), BarItem(does: .format(.ordered), name: "编号", icon: "list-ordered"), BarItem(does: .format(.task), name: "待办", keys: "⌘⇧L", icon: "list-checks")]) }
    out.append(narrow > 0 ? [link] : docked ? [quote, code, link, wiki] : [code, link, wiki])
    out.append((docked ? [BarItem(does: .attach, name: "图片和附件", icon: "paperclip")] : []) + [
      BarItem(does: .more, name: "更多格式", icon: "ellipsis"),
      BarItem(does: .pin, name: docked ? "取消钉住" : "钉住", icon: docked ? "pin" : "pin-off"),
    ])
    return out
  }

  private static func pad(_ s: Shape) -> NSSize { s == .floating ? NSSize(width: 6, height: 4) : NSSize(width: 7, height: 5) }
  /// (one point between any two, 1 + 4 + 4 for a line)
  static func size(_ s: Shape) -> NSSize {
    let g = groups(s), n = g.reduce(0) { $0 + $1.count } + g.count - 1
    return NSSize(width: g.joined().reduce(0) { $0 + $1.width } + CGFloat(g.count - 1) * 9 + CGFloat(n - 1) + pad(s).width * 2, height: 30 + pad(s).height * 2)
  }
  /// Every size it can have where there is room: what the page is to draw an edge for (`Dress.edges`).
  static let sizes: [NSSize] = [.docked(narrow: 0), .docked(narrow: 1), .docked(narrow: 2), .floating].map(size)

  // MARK: where it goes (y down)

  /// In the middle, 16 over the bottom, 12 free on both sides.
  static func dock(_ size: NSSize, in area: NSSize) -> NSRect {
    let w = max(0, min(size.width, area.width - 24))
    return NSRect(x: ((area.width - w) / 2).rounded(), y: area.height - 16 - size.height, width: w, height: size.height)
  }
  /// Over what is selected, under it when there is no room, at the window's top when there is none there either; never on
  /// `avoid`. nil: nothing of it is in the window.
  static func float(_ size: NSSize, over s: NSRect, in seen: NSRect, avoid: [NSRect] = []) -> NSRect? {
    guard s.maxY > seen.minY, s.minY < seen.maxY else { return nil }
    let w = max(0, min(size.width, seen.width - 16))
    let x = max(seen.minX + 8, min((s.midX - w / 2).rounded(), seen.maxX - w - 8))
    func at(_ y: CGFloat) -> NSRect { NSRect(x: x, y: y.rounded(), width: w, height: size.height) }
    let free = { (r: NSRect) in r.minY >= seen.minY + 4 && r.maxY <= seen.maxY - 4 && !avoid.contains { $0.insetBy(dx: -4, dy: -4).intersects(r) } }
    for r in [at(s.minY - 12 - size.height), at(s.maxY + 8), at(seen.minY + 4)] where free(r) { return r }
    // (under what is in the way up there)
    return at(avoid.map { $0.maxY + 6 }.filter { $0 < seen.midY }.max() ?? seen.minY + 4)
  }

  // MARK: the view

  let shape: Shape
  private(set) var theme: Theme
  let dress: Dress
  var pressed: ((BarItem, NSView) -> Void)?
  let buttons: [BarButton]
  private var lines: [CGFloat] = []

  init(_ shape: Shape, theme: Theme, dress: Dress) {
    (self.shape, self.theme, self.dress) = (shape, theme, dress)
    buttons = Self.groups(shape).joined().map { BarButton($0) }
    super.init(frame: NSRect(origin: .zero, size: Self.size(shape)))
    wantsLayer = true
    let s = NSShadow()
    s.shadowColor = NSColor.black.withAlphaComponent(0.2)
    s.shadowBlurRadius = 9
    // (a flipped view's layer: this is down)
    s.shadowOffset = NSSize(width: 0, height: 4)
    shadow = s
    for b in buttons {
      b.bar = self
      addSubview(b)
    }
    setAccessibilityElement(true)
    setAccessibilityRole(.toolbar)
    setAccessibilityLabel("格式条")
    arrange()
  }
  required init?(coder: NSCoder) { fatalError() }
  override var isFlipped: Bool { true }
  override var intrinsicContentSize: NSSize { Self.size(shape) }
  override func setFrameSize(_ s: NSSize) {
    super.setFrameSize(s)
    arrange()
    needsDisplay = true
  }
  // a press beside the buttons is not one on the article under it
  override func mouseDown(with e: NSEvent) {}
  override func rightMouseDown(with e: NSEvent) {}

  /// Narrower than it should be, every button gives up some.
  private func arrange() {
    let pad = Self.pad(shape), short = max(0, Self.size(shape).width - bounds.width) / CGFloat(buttons.count)
    var x = pad.width, i = 0
    lines = []
    for (k, g) in Self.groups(shape).enumerated() {
      if k > 0 { lines.append(x + 4); x += 10 }
      for item in g {
        buttons[i].frame = NSRect(x: x, y: pad.height, width: max(0, item.width - short), height: 30)
        x += item.width - short + 1
        i += 1
      }
    }
  }

  func restyle(_ t: Theme) {
    theme = t
    needsDisplay = true
    for b in buttons { b.needsDisplay = true }
  }

  /// What holds where the caret is, and what can be done there.
  func show(on: (BarItem) -> Bool, can: (BarItem) -> Bool) {
    for b in buttons { (b.on, b.can) = (on(b.item), can(b.item)) }
  }

  override func draw(_ dirty: NSRect) {
    if let e = dress.edge(bounds.size) {
      theme.card.setFill()
      e.fill.fill()
      theme.pen.setStroke()
      e.stroke.stroke()
    } else {
      let card = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 12, yRadius: 12)
      theme.card.setFill()
      card.fill()
      theme.muted.withAlphaComponent(0.3).setStroke()
      card.stroke()
    }
    theme.border.setFill()
    for x in lines { NSRect(x: x, y: (bounds.height - 18) / 2, width: 1, height: 18).fill() }
  }
}

final class BarButton: NSView {
  let item: BarItem
  fileprivate weak var bar: FormatBar?
  var on = false { didSet { if on != oldValue { needsDisplay = true } } }
  var can = true { didSet { if can != oldValue { needsDisplay = true } } }
  private var over = false { didSet { if over != oldValue { needsDisplay = true } } }
  private var down = false { didSet { if down != oldValue { needsDisplay = true } } }

  init(_ item: BarItem) {
    self.item = item
    super.init(frame: .zero)
    toolTip = item.tip
    setAccessibilityElement(true)
    setAccessibilityRole(item.menu ? .menuButton : .button)
    setAccessibilityLabel(item.name)
  }
  required init?(coder: NSCoder) { fatalError() }
  override var isFlipped: Bool { true }
  override func accessibilityValue() -> Any? { on ? 1 : 0 }
  override func isAccessibilityEnabled() -> Bool { can }
  override func accessibilityPerformPress() -> Bool {
    guard can else { return false }
    press()
    return true
  }
  private func press() { bar?.pressed?(item, self) }

  override func updateTrackingAreas() {
    super.updateTrackingAreas()
    trackingAreas.forEach(removeTrackingArea)
    addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
  }
  override func mouseEntered(with e: NSEvent) { over = true }
  override func mouseExited(with e: NSEvent) { over = false }
  override func viewDidMoveToWindow() { (over, down) = (false, false) }

  /// A menu opens on the press, as the system's do; all else is done when the button is let go on it.
  override func mouseDown(with e: NSEvent) {
    guard can else { return }
    down = true
    if item.menu {
      press()
      (down, over) = (false, false)
    }
  }
  override func mouseDragged(with e: NSEvent) { if can, !item.menu { down = bounds.contains(convert(e.locationInWindow, from: nil)) } }
  override func mouseUp(with e: NSEvent) {
    guard down else { return }
    down = false
    if bounds.contains(convert(e.locationInWindow, from: nil)) { press() }
  }
  override func rightMouseDown(with e: NSEvent) {}

  override func draw(_ dirty: NSRect) {
    guard let bar else { return }
    let t = bar.theme
    if on || can && (over || down) {
      (on ? t.chosen : t.code).setFill()
      NSBezierPath(roundedRect: bounds, xRadius: 8, yRadius: 8).fill()
    }
    let parts: [(String, CGFloat)] = item.does == .headings ? [(item.icon, 18), ("chevron-down", 11)] : [(item.icon, 18)]
    var x = (bounds.width - parts.reduce(0) { $0 + $1.1 } - CGFloat(parts.count - 1)) / 2
    let faint: CGFloat = can ? down ? 0.7 : 1 : 0.35
    for (name, size) in parts {
      let box = NSRect(x: x, y: (bounds.height - size) / 2, width: size, height: size)
      if let i = bar.dress.icon(name, size) {
        // (a symbol has its own shape)
        let k = min(1, size / max(i.size.width, i.size.height)), w = i.size.width * k, h = i.size.height * k
        i.draw(in: NSRect(x: box.midX - w / 2, y: box.midY - h / 2, width: w, height: h), tinted: t.pen, fraction: faint)
      }
      x += size + 1
    }
    if item.does == .highlights {
      t.marker.withAlphaComponent(faint).setFill()
      NSBezierPath(ovalIn: NSRect(x: bounds.width - 9, y: bounds.height - 10, width: 6, height: 6)).fill()
    }
  }
}
