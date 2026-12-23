// The find bar and the link box in a window that is never shown, keys and composing replayed into their field editors.
// PM_SHOTS=<dir>: their pictures, light and dark, are written there.
import AppKit

private final class Asked: FindBarTarget {
  var log: [String] = []
  func findChanged(_ query: String) { log.append("changed \(query)") }
  func findStep(_ forward: Bool) { log.append(forward ? "next" : "previous") }
  func findReplace(_ with: String) { log.append("replace \(with)") }
  func findReplaceAll(_ with: String) { log.append("all \(with)") }
  func findClosed() { log.append("closed") }
  func take() -> [String] { defer { log = [] }; return log }
}

private final class Page: NSView {
  override var isFlipped: Bool { true }
  override func draw(_ r: NSRect) { NSColor.textBackgroundColor.setFill(); bounds.fill() }
}

private let none = NSRange(location: NSNotFound, length: 0)

/// An input method that keeps every key it is shown (with none, AppKit itself ends the composition on Return).
private final class Keeping: BarEditor {
  override func interpretKeyEvents(_ events: [NSEvent]) {}
}

private class Stage {
  let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 500, height: 300), styleMask: [.titled], backing: .buffered, defer: false)
  let page = Page(frame: NSRect(x: 0, y: 0, width: 500, height: 300))
  let other = NSTextView(frame: NSRect(x: 0, y: 200, width: 500, height: 100))
  let board = NSPasteboard.withUniqueName()
  init() {
    window.contentView = page
    page.addSubview(other)
  }
  var input: BarEditor? { window.firstResponder as? BarEditor }
  /// A key as the system sends it: a ⌘ one is offered to the views first.
  func press(_ code: UInt16, _ chars: String, _ flags: NSEvent.ModifierFlags = []) {
    let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: window.windowNumber, context: nil, characters: chars, charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code)!
    if flags.contains(.command), window.performKeyEquivalent(with: e) { return }
    window.firstResponder?.keyDown(with: e)
  }
  func enter(_ flags: NSEvent.ModifierFlags = []) { press(36, "\r", flags) }
  func esc() { press(53, "\u{1b}") }
  func tab() { press(48, "\t") }
  func command(_ c: String, _ more: NSEvent.ModifierFlags = []) { press(0, c, more.union(.command)) }
  func type(_ s: String) { for c in s { press(0, String(c)) } }
  func compose(_ s: String) { input!.setMarkedText(s, selectedRange: NSRange(location: s.utf16.count, length: 0), replacementRange: none) }
  func commit(_ s: String) { input!.insertText(s, replacementRange: none) }
  /// From here on the keys of a composition reach an input method (object_setClass: the box makes its own editor).
  func keep() { object_setClass(input!, Keeping.self) }
  /// Until what was put off for a turn is done, however much there is to do before it.
  func spin() {
    var done = false
    DispatchQueue.main.async { done = true }
    repeat { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) } while !done
  }

  func shot(_ view: NSView, _ name: String) throws {
    for (look, suffix) in [(NSAppearance.Name.aqua, "light"), (.darkAqua, "dark")] {
      window.appearance = NSAppearance(named: look)
      let area = view.frame.insetBy(dx: -14, dy: -14)
      let rep = page.bitmapImageRepForCachingDisplay(in: area)!
      page.cacheDisplay(in: area, to: rep)
      let png = rep.representation(using: .png, properties: [:])!
      try expect(png.count > 500, "a picture of \(name)")
      if let dir = ProcessInfo.processInfo.environment["PM_SHOTS"] { try png.write(to: URL(fileURLWithPath: "\(dir)/\(name)-\(suffix).png")) }
    }
    window.appearance = nil
  }
}

private final class Finding: Stage {
  let target = Asked()
  lazy var bar = FindBar(theme: Theme(), target: target)
  init(replace: Bool = false) {
    super.init()
    page.addSubview(bar)
    bar.setFrameOrigin(NSPoint(x: 20, y: 20))
    bar.open(query: nil, replace: replace)
    for f in [bar.query, bar.replacement] { f.editor.board = board }
  }
}

private final class Linking: Stage {
  let box = LinkBox(theme: Theme())
  var got: [String] = []
  init(_ title: String = "标题", _ address: String = "https://a.com") {
    super.init()
    page.addSubview(box)
    box.setFrameOrigin(NSPoint(x: 20, y: 20))
    box.open(title: title, address: address) { [weak self] r in self?.got.append(r.map { "\($0.title) | \($0.address)" } ?? "nil") }
    for f in [box.title, box.address] { f.editor.board = board }
  }
}

func registerBarTests() {
  check("find bar: typing looks at once, return steps, esc closes") {
    let s = Finding()
    try expect(s.input === s.bar.query.editor, "the query has the keyboard")
    try equal(s.target.take(), [])
    s.type("ab")
    try equal(s.target.take(), ["changed a", "changed ab"])
    s.enter(); s.enter(.shift); s.command("g"); s.command("g", .shift)
    try equal(s.target.take(), ["next", "previous", "next", "previous"])
    s.esc()
    try equal(s.target.take(), ["closed"])
    try expect(s.input === s.bar.query.editor, "still editing: the target moves the keyboard")
  }
  check("find bar: open selects the query and looks for it again") {
    let s = Finding()
    s.bar.open(query: "甲乙", replace: false)
    try equal(s.target.take(), ["changed 甲乙"])
    try equal(s.input!.selectedRange(), NSRange(location: 0, length: 2))
    s.window.makeFirstResponder(s.other)
    s.bar.open(query: nil, replace: false)
    try equal(s.target.take(), ["changed 甲乙"])
    try equal(s.input!.selectedRange(), NSRange(location: 0, length: 2))
    s.type("丙")
    try equal(s.target.take(), ["changed 丙"])
  }
  check("find bar: composing is the input method's until the words are in") {
    let s = Finding()
    s.keep()
    s.compose("z"); s.compose("zhong")
    s.enter(); s.esc(); s.press(49, " "); s.command("g")
    try equal(s.target.take(), [])
    try expect(s.input === s.bar.query.editor, "the editing goes on")
    s.compose("zhong")
    s.commit("中")
    try equal(s.target.take(), ["changed 中"])
    s.compose("guo")
    s.input!.unmarkText()
    try equal(s.target.take(), ["changed \(s.bar.query.value)"])
  }
  check("find bar: ⌘Z is the box's own, ⌘A ⌘X ⌘V ⌘C use its board") {
    let s = Finding()
    s.type("abc")
    _ = s.target.take()
    s.command("a"); s.command("x")
    try equal(s.bar.query.value, "")
    try equal(s.board.string(forType: .string), "abc")
    s.command("v"); s.command("v")
    try equal(s.bar.query.value, "abcabc")
    s.command("a"); s.command("c")
    try equal(s.board.string(forType: .string), "abcabc")
    _ = s.target.take()
    s.command("z")
    try expect(s.bar.query.value != "abcabc", "undone: \(s.bar.query.value)")
    try equal(s.target.take().last, "changed \(s.bar.query.value)")
    s.command("z", .shift)
    try equal(s.bar.query.value, "abcabc")
    s.compose("ni")
    s.command("z")
    try equal(s.bar.query.value, "abcabc")
    try expect(!s.input!.hasMarkedText(), "given up")
  }
  check("find bar: ⌥⌘F, tab, return and ⌥⌘return replace") {
    let s = Finding()
    let top = s.bar.frame.minY
    s.tab()
    try expect(s.input === s.bar.query.editor, "nowhere to tab to")
    s.command("f", .option)
    try expect(s.bar.expanded && !s.bar.replacement.isHidden, "expanded")
    try equal(s.bar.frame.height, 70)
    try equal(s.bar.fittingSize.height, 70)
    try equal(s.bar.frame.minY, top)
    s.tab()
    try expect(s.input === s.bar.replacement.editor, "in the replacement")
    s.type("x")
    try equal(s.target.take(), [])
    s.enter(); s.enter([.command, .option])
    try equal(s.target.take(), ["replace x", "all x"])
    s.keep()
    s.compose("ni")
    s.enter(); s.enter([.command, .option]); s.esc()
    try equal(s.target.take(), [])
    s.commit("你")
    s.command("g")
    try equal(s.target.take(), ["next"])
    s.tab()
    try expect(s.input === s.bar.query.editor, "back")
  }
  check("find bar: the buttons, and no replacing when read-only") {
    let s = Finding()
    s.bar.previous.performClick(nil); s.bar.next.performClick(nil); s.bar.close.performClick(nil)
    try equal(s.target.take(), ["previous", "next", "closed"])
    s.bar.more.performClick(nil)
    s.tab()
    s.type("y")
    s.bar.one.performClick(nil); s.bar.all.performClick(nil)
    try equal(s.target.take(), ["replace y", "all y"])
    s.bar.more.performClick(nil)
    try expect(!s.bar.expanded && s.input === s.bar.query.editor, "folded, the keyboard back in the query")
    for b in [s.bar.previous!, s.bar.next!, s.bar.more!, s.bar.close!, s.bar.one!, s.bar.all!] { try expect(b.toolTip?.isEmpty == false && b.accessibilityLabel() == b.toolTip && b.image != nil, "named: \(b.toolTip ?? "?")") }
    s.bar.readOnly = true
    s.command("f", .option)
    s.bar.open(query: nil, replace: true)
    try expect(!s.bar.expanded && s.bar.more.isHidden && s.bar.replacement.isHidden, "read-only")
  }
  check("find bar: ⌘ keys are left alone while the keyboard is elsewhere") {
    let s = Finding()
    s.window.makeFirstResponder(s.other)
    let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: s.window.windowNumber, context: nil, characters: "g", charactersIgnoringModifiers: "g", isARepeat: false, keyCode: 5)!
    try expect(!s.bar.performKeyEquivalent(with: e), "not the bar's")
    try equal(s.target.take(), [])
  }
  check("find bar: the number, narrow windows, refused") {
    let s = Finding()
    s.type("a")
    s.bar.show(count: 12, current: 3)
    try equal(s.bar.counter.stringValue, "3/12")
    try expect(s.bar.counter.textColor != .systemRed, "not red")
    try expect(s.bar.query.frame.maxX <= s.bar.counter.frame.minX, "the number is right of the words")
    s.bar.show(count: 0, current: nil)
    try equal(s.bar.counter.stringValue, "0/0")
    try equal(s.bar.counter.textColor, .systemRed)
    s.bar.setFrameSize(NSSize(width: 220, height: 38))
    s.bar.show(count: 999, current: 999)
    try expect(s.bar.query.frame.width >= 30 && s.bar.close.frame.maxX <= 220 && s.bar.counter.frame.maxX <= s.bar.previous.frame.minX, "fits: \(s.bar.query.frame)")
    s.bar.refused()
    try expect(s.bar.layer?.animation(forKey: "refused") != nil, "shaking")
    s.command("a"); s.command("x")
    try equal(s.bar.counter.stringValue, "")
    try equal(s.target.take().last, "changed ")
  }
  check("find bar, link box: closed with words that could be undone, nothing of their boxes stays") {
    let boxes = NSHashTable<AnyObject>.weakObjects(), histories = NSHashTable<AnyObject>.weakObjects()
    var opened = true
    func note(_ e: BarEditor) { boxes.add(e); histories.add(e.history) }
    for i in 0..<12 { autoreleasepool {
      let r = Rig("甲 [乙](https://a.b)", at: 3)
      if i % 2 == 0 { r.editor.find(replace: true) } else { r.editor.askLink(linkRange(r.d.parsed, 8)!) }
      for _ in 0..<2 {
        guard let e = r.window.firstResponder as? BarEditor else { opened = false; return }
        note(e)
        e.insertText("字", replacementRange: NSRange(location: NSNotFound, length: 0))
        r.window.selectNextKeyView(nil)
      }
      // (as the app does: the editor leaves the window)
      r.window.contentView = NSView()
    } }
    try expect(opened, "no box has the keyboard")
    let end = Date().addingTimeInterval(5)
    // (counting them takes hold of them)
    var left = [0, 0]
    repeat {
      autoreleasepool { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
      left = autoreleasepool { [boxes.allObjects.count, histories.allObjects.count] }
    } while left[0] + left[1] > 0 && Date() < end
    try equal(left, [0, 0], "boxes and their histories that are still there")
    // (`NSTextView.init(frame:)` goes by way of its other init: what is made while it is set up is made twice, the first never let go)
    let made = Mirror(reflecting: BarEditor(frame: .zero)).children.filter { $0.label?.contains("history") == true }
    try expect(made.count == 1 && made.allSatisfy { ($0.value as? UndoManager) == nil }, "a box begins with an undo manager: \(made)")
  }
  check("find bar: pictures") {
    let s = Finding()
    s.type("柚子")
    s.bar.show(count: 12, current: 3)
    try s.shot(s.bar, "find")
    s.command("f", .option); s.tab(); s.type("橙子")
    try s.shot(s.bar, "replace")
    s.bar.show(count: 0, current: nil)
    s.bar.setFrameSize(NSSize(width: 220, height: 70))
    try s.shot(s.bar, "narrow")
  }

  check("link box: the title selected, tab, return takes both once") {
    let s = Linking()
    try expect(s.input === s.box.title.editor, "title")
    try equal(s.input!.selectedRange(), NSRange(location: 0, length: 2))
    s.type("新")
    s.tab()
    try expect(s.input === s.box.address.editor, "address")
    s.type("b.com")
    s.spin()
    try equal(s.got, [])
    s.enter()
    try equal(s.got, ["新 | b.com"])
    s.enter(); s.esc(); s.box.dismiss()
    s.window.makeFirstResponder(s.other); s.spin()
    try equal(s.got, ["新 | b.com"])
  }
  check("link box: every way out that changes nothing says nil once") {
    let unchanged = Linking()
    unchanged.enter()
    try equal(unchanged.got, ["nil"])
    let esc = Linking()
    esc.type("改"); esc.esc(); esc.esc()
    try equal(esc.got, ["nil"])
    let gone = Linking()
    gone.type("改")
    gone.window.makeFirstResponder(gone.other)
    gone.spin()
    try equal(gone.got, ["nil"])
    let outside = Linking()
    outside.type("改")
    func click(_ p: NSPoint) -> NSEvent { NSEvent.mouseEvent(with: .leftMouseDown, location: outside.page.convert(p, to: nil), modifierFlags: [], timestamp: 0, windowNumber: outside.window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)! }
    outside.box.clicked(click(NSPoint(x: 30, y: 30)))
    try equal(outside.got, [])
    outside.box.clicked(click(NSPoint(x: 400, y: 150)))
    outside.box.clicked(click(NSPoint(x: 400, y: 150)))
    try equal(outside.got, ["nil"])
    let removed = Linking()
    removed.box.removeFromSuperview()
    removed.spin()
    try equal(removed.got, ["nil"])
    let again = Linking()
    again.box.open(title: "二", address: "2") { _ in }
    again.spin()
    try equal(again.got, ["nil"])
  }
  check("link box: composing keeps return, esc and tab") {
    let s = Linking()
    s.keep()
    s.compose("zhong")
    s.enter(); s.esc(); s.tab(); s.press(49, " ")
    try equal(s.got, [])
    try expect(s.input === s.box.title.editor, "still in the title")
    s.compose("zhong")
    s.commit("中")
    s.enter()
    try equal(s.got, ["中 | https://a.com"])
  }
  check("link box: newlines become spaces, ⌘Z stays in the box") {
    let s = Linking("一\n二\r\n三")
    try equal(s.box.title.value, "一 二 三")
    s.board.clearContents(); s.board.setString("甲\n乙", forType: .string)
    s.command("v")
    try equal(s.box.title.value, "甲 乙")
    s.command("z")
    try equal(s.box.title.value, "一 二 三")
    s.enter()
    try equal(s.got, ["nil"])
  }
  check("link box: pictures") {
    let s = Linking("柚子的百科", "https://example.com/wiki/pomelo?from=notes&page=12")
    try equal(s.box.fittingSize, NSSize(width: 300, height: 70))
    try s.shot(s.box, "link")
  }
}
