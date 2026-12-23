// The little box of a link's title and address (the pencil, docs/editor/bear.md). Return takes them; Esc, a click outside it
// and the keyboard going elsewhere in the window change nothing, as does Return with nothing changed: done(nil). done is
// called once per open. The wiring places it (fittingSize), takes it away on done and gives the keyboard back; another app
// coming to the front leaves it open. The card and the boxes are FindBar.swift's.
import AppKit

final class LinkBox: BarCard {
  let title: BarField, address: BarField
  private var done: (((title: String, address: String)?) -> Void)?
  private var was = (title: "", address: "")
  private var monitor: Any?

  init(theme: Theme) {
    title = BarField("标题", theme: theme)
    address = BarField("地址", theme: theme)
    super.init(theme: theme, size: NSSize(width: 300, height: 70))
    let marks = [icon("textformat"), icon("link")]
    for (i, f) in [title, address].enumerated() {
      addSubview(f)
      marks[i].frame = NSRect(x: 8, y: 11 + 32 * CGFloat(i), width: 16, height: 16)
      marks[i].toolTip = i == 0 ? "标题" : "地址"
      f.editor.key = { [weak self, weak f] e in if let self, let f { return self.key(e, in: f) }; return false }
      // (asked a turn later: in the middle of a move the window has the keyboard for a moment)
      f.editor.left = { [weak self] in
        DispatchQueue.main.async { if let self, !self.holdsKeys { self.dismiss() } }
      }
    }
    arrange()
  }
  required init?(coder: NSCoder) { fatalError() }
  deinit { unwatch() }

  override var fittingSize: NSSize { NSSize(width: 300, height: 70) }
  override func setFrameSize(_ s: NSSize) {
    super.setFrameSize(s)
    if address.superview != nil { arrange() }
  }
  private func arrange() {
    let box = NSRect(x: 28, y: 6, width: max(0, bounds.width - 28 - 8), height: 26)
    boxes = [box, box.offsetBy(dx: 0, dy: 32)]
    place(title, in: boxes[0])
    place(address, in: boxes[1])
    needsDisplay = true
  }

  func open(title t: String, address a: String, done: @escaping ((title: String, address: String)?) -> Void) {
    dismiss()
    title.set(t)
    address.set(a)
    was = (title.value, address.value)
    self.done = done
    monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown]) { [weak self] e in
      self?.clicked(e)
      return e
    }
    title.focus()
  }

  /// Given up: nothing changes.
  func dismiss() { end(nil) }

  /// A click anywhere in the window (it still goes where it was aimed).
  func clicked(_ e: NSEvent) {
    guard e.window === window, !bounds.contains(convert(e.locationInWindow, from: nil)) else { return }
    dismiss()
  }

  private func unwatch() {
    if let monitor { NSEvent.removeMonitor(monitor) }
    monitor = nil
  }
  private func end(_ result: (title: String, address: String)?) {
    guard let done else { return }
    self.done = nil
    unwatch()
    for f in [title, address] where f.composing { f.editor.dropComposition() }
    done(result)
  }
  override func viewWillMove(toWindow w: NSWindow?) {
    super.viewWillMove(toWindow: w)
    if w == nil { dismiss() }
  }

  private func key(_ e: NSEvent, in field: BarField) -> Bool {
    switch e.keyCode {
    case 36, 76:
      let now = (title: title.value, address: address.value)
      end(now == was ? nil : now)
    case 53: dismiss()
    case 48: (field === title ? address : title).focus()
    default: return false
    }
    return true
  }

  override func performKeyEquivalent(with e: NSEvent) -> Bool {
    if done != nil, holdsKeys, e.modifierFlags.contains(.command), let f = [title, address].first(where: { window?.firstResponder === $0.editor }), f.editor.command(e) { return true }
    return super.performKeyEquivalent(with: e)
  }
}
