// Two fingers over the article: up and down it scrolls, sideways the page folds a column away or brings one back. Whose a
// gesture is gets settled once, by where its first point goes; its momentum is the same one's, and folds nothing. (The page's
// own swipe.ts has to guess all that from events without phases; here nothing reaches it.)
import AppKit

struct Swipes {
  enum Whose { case unknown, text, columns }
  private(set) var whose = Whose.unknown
  private var x: CGFloat = 0, y: CGFloat = 0
  private var done = false
  /// How far folds a column (swipe.ts's).
  static let far: CGFloat = 50

  /// `x`, `y`: to the right, down, as the fingers go. `room`: a table under them can go on that way. → a column: 1 fold one more, -1 one less.
  mutating func feed(x dx: CGFloat, y dy: CGFloat, phase: NSEvent.Phase, momentum: NSEvent.Phase, room: (CGFloat) -> Bool) -> Int? {
    // (a wheel, or fingers only lying there)
    if phase.isEmpty && momentum.isEmpty || phase == .mayBegin { whose = .text; return nil }
    if phase == .began { (whose, x, y, done) = (.unknown, 0, 0, false) }
    guard !phase.isEmpty else { return nil }
    if whose == .unknown {
      (x, y) = (x + dx, y + dy)
      if abs(x) + abs(y) >= 1 || phase == .ended || phase == .cancelled { whose = abs(x) > abs(y) * 1.2 && !room(x) ? .columns : .text }
      if whose != .columns { return nil }
    } else {
      guard whose == .columns else { return nil }
      // (turning back is another swipe)
      if dx * x < 0, abs(dx) > 1.5 { (x, done) = (0, false) }
      x += dx
    }
    guard !done, abs(x) >= Self.far else { return nil }
    done = true
    return x < 0 ? 1 : -1
  }
}
