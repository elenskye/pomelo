// How the text looks: sizes against the body's, colours as given (Wear.swift: the page's; without a page these are
// 柚儿园's own, light and dark). Numbers are articles.css's, so the two ways of drawing an article look alike.
import AppKit

struct Theme {
  var size: CGFloat = 17
  var leading: CGFloat = 1.75
  /// After every line, in em.
  var paragraph: CGFloat = 0
  /// How wide the column of words is.
  var width: CGFloat = 640

  // (one object each: a colour made anew is another colour to everything that compares looks)
  private static func pair(_ light: Int, _ dark: Int, _ alpha: CGFloat = 1) -> NSColor {
    func c(_ x: Int) -> NSColor { NSColor(srgbRed: CGFloat(x >> 16 & 255) / 255, green: CGFloat(x >> 8 & 255) / 255, blue: CGFloat(x & 255) / 255, alpha: alpha) }
    let (l, d) = (c(light), c(dark))
    return NSColor(name: nil) { $0.isDark ? d : l }
  }
  private static let ink = pair(0x1F2328, 0xECEEF3), soft = pair(0x5D626A, 0xB8BECC), penInk = pair(0x2340A8, 0x9EB5FF), blue = pair(0x2B4BC0, 0xA6B8FF), brown = pair(0xA85210, 0xFFB870)
  private static let ground = pair(0xECEDE5, 0x13151B), edge = pair(0xDCDDD2, 0x3A404D), sheet = pair(0xFFFFFF, 0x232731), picked = pair(0xE1E7FF, 0x28315C), red = pair(0xC8322A, 0xFFA291), marking = pair(0xFFD23F, 0x745C00)
  private static let patches = ["mint": pair(0xD4F1E5, 0x2B544C), "pink": pair(0xFDE6EE, 0x634658), "sky": pair(0xD7ECFA, 0x2F4E68), "yuzu": pair(0xFFD23F, 0xFFD23F, 0.45), "grape": pair(0xE9E5FD, 0x47446C)]
  private static let boxes = [
    "note": Callout(tint: pair(0xE2EFF3, 0x233647), bar: pair(0x4AA8E8, 0x4AA8E8), icon: "pen-line"),
    "tip": Callout(tint: pair(0xE0F2E6, 0x203A37), bar: pair(0x3DBE8B, 0x3DBE8B), icon: "lightbulb"),
    "important": Callout(tint: pair(0xEEEBF5, 0x31304A), bar: pair(0x9B87F5, 0x9B87F5), icon: "star"),
    "warning": Callout(tint: pair(0xFCEDDB, 0x433428), bar: pair(0xFF9A3C, 0xFF9A3C), icon: "triangle-alert"),
    "caution": Callout(tint: pair(0xFAECEC, 0x42323E), bar: pair(0xF78FB3, 0xF78FB3), icon: "flame"),
  ]
  private static let tones: [CodeTone: NSColor] = [.comment: soft, .keyword: pair(0xF78FB3, 0xF78FB3), .string: pair(0x1D7A4F, 0x6FD6A0), .number: pair(0x3DBE8B, 0x3DBE8B), .title: blue, .meta: pair(0xFF9A3C, 0xFF9A3C), .deletion: red]

  var text = ink
  var muted = soft
  var pen = penInk
  var link = blue
  /// 柚子链接's.
  var pomelo = brown
  /// Behind code and whatever waits.
  var code = ground
  var border = edge
  var destructive = red
  var marker = marking
  /// What floats over the words.
  var card = sheet
  /// Behind what is on, or chosen.
  var chosen = picked
  /// `==🟢…==`.
  var tints = patches
  struct Callout { var tint: NSColor; var bar: NSColor; var icon: String }
  var callouts = boxes
  var tone = tones

  /// The room left of the words: a heading's level sits in it.
  var gutter: CGFloat { (size * 2.6).rounded() }
  /// From a quote's bar to its words, the bar with it.
  var quote: CGFloat { (size * 0.9 + 3).rounded() }
  static let headings: [CGFloat] = [1.62, 1.36, 1.18, 1.06, 1, 1]
  /// A block of code: its letters, their line, the room beside them.
  static let block: CGFloat = 0.82
  var codeHeight: CGFloat { (size * Self.block * 1.65).rounded() }
  var codePad: CGFloat { (size * Self.block).rounded() }

  func body(_ size: CGFloat? = nil, bold: Bool = false) -> NSFont {
    NSFont(name: bold ? "PingFangSC-Semibold" : "PingFangSC-Regular", size: size ?? self.size) ?? .systemFont(ofSize: size ?? self.size, weight: bold ? .semibold : .regular)
  }
  func heading(_ level: Int) -> NSFont {
    let s = size * Self.headings[level - 1]
    return NSFont(name: "HannotateSC-W7", size: s) ?? body(s, bold: true)
  }
  /// The marks that show: narrow (苹方's asterisk is half as wide again), so words move no more than in Bear when they do.
  func marks(_ size: CGFloat) -> NSFont { NSFont(name: "HelveticaNeue", size: size) ?? .systemFont(ofSize: size) }
  /// (Among words always with `.kern` 0: the system puts an eighth of its size between a Chinese character and this font's letters, but
  /// only where what is set in one go begins with a Chinese one: the same line came out one way or the other.)
  func mono(_ scale: CGFloat = 0.86) -> NSFont { .monospacedSystemFont(ofSize: size * scale, weight: .regular) }
  func lineHeight(heading level: Int? = nil) -> CGFloat {
    guard let level else { return (size * leading).rounded() }
    return (size * Self.headings[level - 1] * max(1.35, leading * 0.74)).rounded()
  }
}
