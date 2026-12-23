// How the text looks: sizes against the body's, colours as given (the page hands its own in Phase 6; the lab uses these).
// Numbers are articles.css's, so the two ways of drawing an article look alike.
import AppKit

struct Theme {
  var size: CGFloat = 17
  var leading: CGFloat = 1.75
  /// After every line, in em.
  var paragraph: CGFloat = 0
  /// How wide the column of words is.
  var width: CGFloat = 640
  var text = NSColor.textColor
  var muted = NSColor.secondaryLabelColor
  var pen = NSColor.secondaryLabelColor
  var link = NSColor.linkColor
  /// Behind code and whatever waits.
  var code = NSColor.quaternaryLabelColor
  var border = NSColor.separatorColor
  var destructive = NSColor.systemRed
  var marker = NSColor.systemYellow.withAlphaComponent(0.45)
  var tints: [String: NSColor] = [
    "mint": NSColor.systemGreen.withAlphaComponent(0.3), "pink": NSColor.systemPink.withAlphaComponent(0.3), "sky": NSColor.systemBlue.withAlphaComponent(0.3),
    "yuzu": NSColor.systemYellow.withAlphaComponent(0.4), "grape": NSColor.systemPurple.withAlphaComponent(0.3), "orange": NSColor.systemOrange.withAlphaComponent(0.3),
  ]

  /// The room left of the words: a heading's level sits in it.
  var gutter: CGFloat { (size * 2.6).rounded() }
  static let headings: [CGFloat] = [1.62, 1.36, 1.18, 1.06, 1, 1]

  func body(_ size: CGFloat? = nil, bold: Bool = false) -> NSFont {
    NSFont(name: bold ? "PingFangSC-Semibold" : "PingFangSC-Regular", size: size ?? self.size) ?? .systemFont(ofSize: size ?? self.size, weight: bold ? .semibold : .regular)
  }
  func heading(_ level: Int) -> NSFont {
    let s = size * Self.headings[level - 1]
    return NSFont(name: "HannotateSC-W7", size: s) ?? body(s, bold: true)
  }
  /// The marks that show: narrow (苹方's asterisk is half as wide again), so words move no more than in Bear when they do.
  func marks(_ size: CGFloat) -> NSFont { NSFont(name: "HelveticaNeue", size: size) ?? .systemFont(ofSize: size) }
  func mono(_ scale: CGFloat = 0.86) -> NSFont { .monospacedSystemFont(ofSize: size * scale, weight: .regular) }
  func lineHeight(heading level: Int? = nil) -> CGFloat {
    guard let level else { return (size * leading).rounded() }
    return (size * Self.headings[level - 1] * max(1.35, leading * 0.74)).rounded()
  }
}
