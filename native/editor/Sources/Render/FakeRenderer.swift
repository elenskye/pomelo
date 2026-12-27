// A source without a web page, for the lab and the tests: grey boxes whose size follows from the source, code coloured by
// a few rules. How long it takes and what goes wrong are set from outside.
import AppKit

final class FakeRenderer: RenderSource {
  var lost: ((RenderKey) -> Void)?
  var delay: TimeInterval
  /// An answer in place of the drawn one (`.failed`, `.gone`); nil: draw it.
  var instead: (RenderKey) -> Rendered? = { _ in nil }
  /// Never answers these.
  var mute: (RenderKey) -> Bool = { _ in false }
  /// Everything asked, in order.
  private(set) var asked: [RenderKey] = []
  private(set) var dropped: [RenderKey] = []

  init(delay: TimeInterval = 0) { self.delay = delay }

  func render(_ key: RenderKey, done: @escaping (Rendered) -> Void) {
    asked.append(key)
    if mute(key) { return }
    let value = instead(key) ?? Self.draw(key)
    // (as the web does, it answers while something is being dragged too)
    let t = Timer(timeInterval: delay, repeats: false) { _ in done(value) }
    RunLoop.main.add(t, forMode: .common)
  }
  func drop(_ key: RenderKey) { dropped.append(key) }

  static func draw(_ key: RenderKey) -> Rendered {
    let lines = CGFloat(key.source.split(separator: "\n", omittingEmptySubsequences: false).count)
    let letters = CGFloat(key.source.utf16.count)
    let room = key.width > 0 ? key.width : 640
    switch key.kind {
    // (one nobody knows has no colours)
    case .code(let lang): return .spans(lang == "unknown" ? [] : spans(key.source))
    case .math(false): return box(key, max(key.size, letters * key.size * 0.4), key.size * 1.3, key.size * 0.3)
    case .math(true): return box(key, min(room, max(key.size * 4, letters * key.size * 0.5)), key.size * 1.6 * lines + key.size, 0)
    case .diagram: return box(key, min(room, 320), 40 + 30 * lines, 0)
    case .note: return box(key, room, 90 + letters.truncatingRemainder(dividingBy: 5) * 26, 0, [(NSRect(x: room - 31, y: 12, width: 15, height: 15), "note/1")])
    case .mark: return box(key, key.size * 1.2, key.size * 1.2, key.size * 0.27)
    }
  }

  private static func box(_ key: RenderKey, _ w: CGFloat, _ h: CGFloat, _ descent: CGFloat, _ spots: [(rect: NSRect, action: String)] = []) -> Rendered {
    let size = NSSize(width: w.rounded(.up), height: h.rounded(.up))
    let image = NSImage(size: size, flipped: false) { r in
      NSColor(white: key.dark ? 0.35 : 0.8, alpha: 1).setFill()
      r.fill()
      return true
    }
    return .picture(Picture(image: image, size: size, descent: descent, spots: spots, bytes: Int(size.width * size.height)))
  }

  private static let rules = try! NSRegularExpression(pattern: #"(//[^\n]*|/\*[\s\S]*?\*/)|("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*')|\b(func|function|let|const|var|return|if|else|for|while|import|class|struct|def|fn|pub)\b|\b(\d[\d.]*)\b"#)
  private static func spans(_ code: String) -> [(range: NSRange, tone: CodeTone)] {
    let tones: [CodeTone] = [.comment, .string, .keyword, .number]
    return rules.matches(in: code, range: NSRange(location: 0, length: code.utf16.count)).map { m in
      (m.range, tones[(1...4).first { m.range(at: $0).length > 0 }! - 1])
    }
  }
}
