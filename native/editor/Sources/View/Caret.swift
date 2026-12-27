// The caret: as tall as the letters beside it, in the page's pen colour, whatever its line has over and under them (AppKit's own is
// as tall as the line). On macOS 27 a text view shows an `NSTextInsertionIndicator`, a view of its own over the text that blinks,
// hides while one types and glows for dictation by itself; AppKit gives it a new frame every time it may stand elsewhere, and that
// is put right here at once. Nobody may override `drawInsertionPoint`: AppKit then draws a thin caret of its own into the text, the
// old way. The place told to an IME (`firstRect`) is another matter and stays the line's.
import AppKit

final class Caret {
  private weak var text: NSTextView?
  private weak var shown: NSTextInsertionIndicator?
  private var watch: NSObjectProtocol?
  /// Where AppKit put it last: the line, in the view.
  private(set) var line = NSRect.zero
  private var ours = false
  /// Where we put it last.
  private var put: NSRect?

  init(_ t: NSTextView) { text = t }
  deinit { if let watch { NotificationCenter.default.removeObserver(watch) } }

  /// (from `didAddSubview`)
  func came(_ v: NSView) {
    guard let i = v as? NSTextInsertionIndicator, i !== shown else { return }
    if let watch { NotificationCenter.default.removeObserver(watch) }
    (shown, line, put) = (i, i.frame, nil)
    i.postsFrameChangedNotifications = true
    watch = NotificationCenter.default.addObserver(forName: NSView.frameDidChangeNotification, object: i, queue: nil) { [weak self] _ in
      guard let self, !self.ours, let i = self.shown else { return }
      // (a new frame comes in two: its place, then, where we have moved it meanwhile, its size)
      if i.frame.origin == self.put?.origin { self.line.size = i.frame.size } else { self.line = i.frame }
      self.fit()
    }
    fit()
  }
  /// Another text: AppKit says anew where it is (looked for down there, all of the new one over it would be laid out).
  func forget() { (line, put) = (.zero, nil) }
  /// What stands around it changed: AppKit doesn't look again by itself when only looks did (marks that show move it along).
  func again() {
    if let text, let w = text.window, w.firstResponder === text { text.updateInsertionPointStateAndRestartTimer(false) }
    fit()
  }
  /// The line stays where it is, its letters may be others now.
  func fit() {
    guard let i = shown, let text, line.height > 0 else { return }
    var to = NSRect.zero, at: NSRect
    // (asking for the letters may lay them out, and AppKit moves it then)
    repeat {
      at = line
      to = Self.frame(at, text)
    } while at != line
    put = to
    if i.frame == to { return }
    ours = true
    i.frame = to
    ours = false
  }
  /// `line`: as tall as that, where AppKit would have it. (Its row is looked for near its top: its height may still be that of a table.)
  static func frame(_ line: NSRect, _ t: NSTextView) -> NSRect {
    let o = t.textContainerOrigin
    guard let l = (t.layoutManager as? EditorLayout)?.letters(at: line.minY + min(line.height / 2, 10) - o.y, t.selectedRange().location) else { return line }
    // (for 17 pt 21: a little over the tallest letter, a little under the baseline, the middle of a Chinese character its middle)
    let high = (l.size * 1.25).rounded()
    return NSRect(x: line.minX, y: ((l.baseline - l.size * 0.36 - high / 2 + o.y) * 2).rounded() / 2, width: line.width, height: high)
  }
}
