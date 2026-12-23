// The writing area: a scroll view with the article's text view in it, the column of words in the middle.
import AppKit

final class EditorView: NSScrollView {
  let document: EditorDocument
  let text: EditorTextView
  let tables: Tables
  let theme: Theme
  /// A ⌘ shortcut neither the menu nor the text knows: the page's (⌘K). It never reaches the IME, which would take the letter.
  var shortcut: ((NSEvent) -> Void)?

  init(_ document: EditorDocument, theme: Theme = Theme()) {
    self.document = document
    self.theme = theme
    text = EditorTextView(document, theme: theme)
    tables = Tables(text)
    super.init(frame: NSRect(x: 0, y: 0, width: theme.width + 120, height: 600))
    hasVerticalScroller = true
    drawsBackground = false
    // (the window's title bar is the page's business)
    automaticallyAdjustsContentInsets = false
    contentInsets = NSEdgeInsets()
    documentView = text
    fit()
  }
  required init?(coder: NSCoder) { fatalError() }

  override func setFrameSize(_ s: NSSize) {
    super.setFrameSize(s)
    fit()
  }
  /// What is being composed goes into the text, in the place it was typed in (another article, a dialog, a save comes next).
  func finish() {
    tables.cell.endComposing()
    text.endComposing()
  }

  /// Another article in the same view.
  func load(_ s: String) {
    finish()
    document.load(s)
  }

  /// True: it was one of those.
  func gaveAway(_ e: NSEvent) -> Bool {
    guard let shortcut, e.modifierFlags.contains(.command), let c = e.charactersIgnoringModifiers?.unicodeScalars.first, (0x21...0x7E).contains(c.value) else { return false }
    // the text's own, when they have nothing to do (their menu items are off then): not the page's either
    if "zxcva".contains(e.charactersIgnoringModifiers?.lowercased() ?? "") { return true }
    finish()
    shortcut(e)
    return true
  }

  /// The words' column keeps its width; the room left over is on both sides.
  private func fit() {
    let side = max(20, ((contentSize.width - theme.width - theme.gutter) / 2).rounded())
    if text.textContainerInset.width != side { text.textContainerInset = NSSize(width: side, height: 10) }
    // (put in before the view has its height, the text would hang above the top)
    if text.frame.origin != .zero { text.setFrameOrigin(.zero) }
    text.minSize = NSSize(width: 0, height: contentSize.height)
    if text.frame.width != contentSize.width { text.setFrameSize(NSSize(width: contentSize.width, height: max(text.frame.height, contentSize.height))) }
    tables.resize()
  }
}
