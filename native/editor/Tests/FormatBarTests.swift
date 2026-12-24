// The format bar, the menus, the suggestions (View/Dress, FormatBar, FormatMenus, Bars, SuggestList), with a made-up
// `FormatTarget`: what is on them, where they stand, what they send, whose the keys are. PM_SHOTS=<dir>: pictures of them.
import AppKit
import JavaScriptCore

private final class Told: FormatTarget {
  var done: [String] = []
  var lit: [Format] = [], cannot: [Format] = []
  func format(_ f: Format) { done.append("\(f)") }
  func canFormat(_ f: Format) -> Bool { !cannot.contains(f) }
  func isOn(_ f: Format) -> Bool { lit.contains(f) }
  func foldAll(_ shut: Bool) { done.append("foldAll \(shut)") }
}

private final class Bench {
  let r: Rig, told = Told()
  var menus: [NSMenu] = [], at: [NSPoint] = [], asked: [MenuAsk] = []
  var queries: [String] = [], answers: [([Suggestion]) -> Void] = []
  /// Answered at once with these; nil: `answers` wait.
  var found: [Suggestion]? = [Suggestion(title: "#工作", insert: "工作"), Suggestion(title: "#工作/周报", insert: "工作/周报"), Suggestion(title: "#生活", insert: "生活")]
  var e: EditorView { r.editor }
  var b: Bars { e.bars }
  var list: SuggestList? { b.suggests.list }
  init(_ text: String, _ mode: BarMode = .none, at: Int? = nil) {
    r = Rig(text, at: at)
    b.target = told
    b.asked = { [unowned self] in told.done.append("\($0)") }
    b.menuAsked = { [unowned self] in asked.append($0) }
    b.open = { [unowned self] m, p, _ in menus.append(m); self.at.append(p) }
    b.suggests.ask = { [unowned self] kind, q, answer in
      queries.append("\(kind) \(q)")
      if let found { answer(found) } else { answers.append(answer) }
    }
    b.mode = mode
    turn()
  }
  /// What was put off to the next turn.
  func turn() { RunLoop.main.run(until: Date().addingTimeInterval(0.004)) }
  func go(_ at: Int, _ len: Int = 0) { r.go(at, len); turn() }
  func type(_ s: String) { for c in s { r.type(String(c)); turn() } }
  func mouse(_ t: NSEvent.EventType, _ p: NSPoint, _ v: NSView, _ flags: NSEvent.ModifierFlags = []) -> NSEvent {
    NSEvent.mouseEvent(with: t, location: v.convert(p, to: nil), modifierFlags: flags, timestamp: 0, windowNumber: r.window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
  }
  /// Pressed and let go, as the window hands it out.
  func click(_ name: String) throws {
    guard let x = (b.docked ?? b.floating)?.buttons.first(where: { $0.item.name == name }) else { throw Failure(what: "no \(name)") }
    let p = NSPoint(x: x.bounds.midX, y: x.bounds.midY)
    try expect(hit(p, x) === x, "\(name) is under the mouse")
    x.mouseDown(with: mouse(.leftMouseDown, p, x))
    x.mouseUp(with: mouse(.leftMouseUp, p, x))
    turn()
  }
  func hit(_ p: NSPoint, _ v: NSView) -> NSView? { e.hitTest(e.superview!.convert(p, from: v)) }
  func press(_ code: UInt16, _ chars: String, _ flags: NSEvent.ModifierFlags = []) {
    r.window.firstResponder!.keyDown(with: NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: r.window.windowNumber, context: nil, characters: chars, charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code)!)
    turn()
  }
  func down() { press(125, "\u{F701}", [.function, .numericPad]) }
  func up() { press(126, "\u{F700}", [.function, .numericPad]) }
  func enter() { press(36, "\r") }
  func tab() { press(48, "\t") }
  func esc() { press(53, "\u{1b}") }
  func right(_ at: Int, _ dy: CGFloat = 0) {
    let d = r.t.map.display(at), q = e.rect(NSRange(location: d, length: 1), r.t)!
    e.text.rightMouseDown(with: mouse(.rightMouseDown, NSPoint(x: q.minX + 3, y: q.midY + dy), e))
    turn()
  }
  func shot(_ name: String) throws {
    guard let dir = ProcessInfo.processInfo.environment["PM_SHOTS"] else { return }
    for (look, suffix) in [(NSAppearance.Name.aqua, "light"), (.darkAqua, "dark")] {
      r.window.appearance = NSAppearance(named: look)
      r.settle()
      _ = list.map { l in l.rows.compactMap(\.mark).map { l.sticker?($0) } }
      r.settle()
      let v = r.window.contentView!, rep = v.bitmapImageRepForCachingDisplay(in: v.bounds)!
      v.effectiveAppearance.performAsCurrentDrawingAppearance {
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        (look == .aqua ? NSColor(white: 0.98, alpha: 1) : NSColor(white: 0.11, alpha: 1)).setFill()
        v.bounds.fill()
        NSGraphicsContext.restoreGraphicsState()
      }
      v.cacheDisplay(in: v.bounds, to: rep)
      try rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: "\(dir)/\(name)-\(suffix).png"))
    }
    r.window.appearance = nil
  }
}

/// The page's own files and its own function.
private let vendor = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../src/vendor/pomelo").standardizedFileURL
private func dress(_ d: Dress) throws {
  d.icons = try Dictionary(uniqueKeysWithValues: Dress.symbols.keys.map { ($0, try String(contentsOf: vendor.appendingPathComponent("marks/icons/\($0).svg"), encoding: .utf8)) })
  let c = JSContext()!
  c.evaluateScript("var window = this")
  c.evaluateScript(try String(contentsOf: vendor.appendingPathComponent("handmade.js"), encoding: .utf8))
  for (i, s) in FormatBar.sizes.enumerated() {
    d.edges[Dress.key(s)] = c.evaluateScript("Pomelo.hand.wob(\(Int(s.width)), \(Int(s.height)), { r: 12, amp: 0.6, sw: 1.6, pad: 4, seed: \(i == 3 ? 1871 : 1870), fill: 'currentColor' })").toString()
  }
}
private func names(_ s: FormatBar.Shape) -> String { FormatBar.groups(s).map { $0.map(\.name).joined(separator: " ") }.joined(separator: " | ") }
/// A row a line: `✓` lit, `(…)` grey, keys behind, a group's rows after it.
private func rows(_ m: NSMenu) -> [String] {
  m.items.map { i in
    if i.isSeparatorItem { return "-" }
    let f = i.keyEquivalentModifierMask, keys = i.keyEquivalent.isEmpty ? "" : " " + (f.contains(.option) ? "⌥" : "") + (f.contains(.command) ? "⌘" : "") + (f.contains(.shift) ? "⇧" : "") + i.keyEquivalent.uppercased()
    let s = (i.state == .on ? "✓" : "") + i.title + keys + (i.badge?.stringValue.map { " \($0)" } ?? "") + (i.submenu.map { ": " + rows($0).joined(separator: ", ") } ?? "")
    return i.isEnabled ? s : "(\(s))"
  }
}
private func choose(_ m: NSMenu, _ title: String) throws {
  for i in m.items {
    if let s = i.submenu, s.items.contains(where: { $0.title == title }) { return try choose(s, title) }
    if i.title == title, i.isEnabled, let a = i.action { _ = (i.target as AnyObject).perform(a, with: i); return }
  }
  throw Failure(what: "no \(title) to choose")
}

func registerFormatBarTests() {
  // MARK: drawings

  check("format bar: the page's icons are vectors, without them the system's") {
    let d = Dress()
    for n in Dress.symbols.keys { try expect(d.icon(n, 18) != nil, "a symbol for \(n)") }
    try dress(d)
    for n in Dress.symbols.keys {
      guard let i = d.icon(n, 18) else { throw Failure(what: n) }
      try expect(i.isTemplate && i.size == NSSize(width: 18, height: 18), "\(n): \(i.size)")
      // (pixels made once would leave as wide a soft rim however large it is drawn)
      func soft(_ px: Int) -> Double {
        let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        i.draw(in: NSRect(x: 0, y: 0, width: px, height: px))
        NSGraphicsContext.restoreGraphicsState()
        var full = 0, part = 0
        for x in 0..<px { for y in 0..<px { let a = rep.colorAt(x: x, y: y)!.alphaComponent; if a > 0.95 { full += 1 } else if a > 0.05 { part += 1 } } }
        return Double(part) / Double(max(1, full))
      }
      let k = soft(360)
      try expect(k < 0.12, "\(n) is sharp at twenty times its size: \(k)")
    }
    try expect(d.icon("bold", 18) === d.icon("bold", 18), "kept")
    let was = d.icon("bold", 18)
    d.icons["bold"] = d.icons["italic"]
    try expect(d.icon("bold", 18) !== was, "until others come")
    d.icons = ["bold": "<svg"]
    try expect(d.icon("bold", 18) != nil, "nonsense: the symbol")
    try expect(d.icon("nothing", 18) == nil, "an unknown name")
  }
  check("format bar: the hand-drawn edge as the page's function draws it") {
    try equal(FormatBar.sizes, [NSSize(width: 557, height: 40), NSSize(width: 464, height: 40), NSSize(width: 361, height: 40), NSSize(width: 341, height: 38)], "the sizes the page draws for")
    let d = Dress()
    try dress(d)
    for s in FormatBar.sizes {
      guard let e = d.edge(s) else { throw Failure(what: "an edge for \(s)") }
      for (p, what) in [(e.fill, "fill"), (e.stroke, "stroke")] {
        let b = p.bounds
        try expect(abs(b.minX) < 3 && abs(b.minY) < 3 && abs(b.maxX - s.width) < 3 && abs(b.maxY - s.height) < 3, "\(what) of \(s): \(b)")
      }
    }
    try expect(d.edge(NSSize(width: 300, height: 40)) == nil, "another size has none")
    let p = Dress.path("M4-4C1 2 3.5 4,5 6L7 8Z")!
    try equal(p.elementCount, 5, "M C L Z and where it is back")
    try equal(p.bounds.minY, -4, "a minus parts two numbers")
    for s in ["", "C1 2 3 4 5 6", "M1", "M1 2 Q1 2 3 4", "M1 2 C1 2 3", "x"] { try expect(Dress.path(s) == nil, "not a path: \(s)") }
    try expect(Dress.edge("<svg></svg>") == nil, "not an edge")
  }

  // MARK: the bar

  check("format bar: what is on it, by how wide the window is") {
    try equal([519, 520, 699, 700].map { FormatBar.narrow($0) }, [2, 1, 1, 0], "narrow")
    try equal(names(.docked(narrow: 0)), "标题 | 加粗 斜体 下划线 删除线 高亮 | 列表 编号 待办 | 引用 代码 链接 柚子链接 | 图片和附件 更多格式 取消钉住", "wide")
    try equal(names(.docked(narrow: 1)), "标题 | 加粗 斜体 下划线 删除线 高亮 | 列表 编号 待办 | 链接 | 图片和附件 更多格式 取消钉住", "narrower")
    try equal(names(.docked(narrow: 2)), "标题 | 加粗 斜体 下划线 删除线 高亮 | 链接 | 图片和附件 更多格式 取消钉住", "narrow")
    try equal(names(.floating), "加粗 斜体 下划线 删除线 高亮 | 代码 链接 柚子链接 | 更多格式 钉住", "floating")
    let k = Bench("甲", .always)
    let tips = k.b.docked!.buttons.map { $0.toolTip ?? "" }
    try equal(tips, ["标题", "加粗 ⌘B", "斜体 ⌘I", "下划线 ⌘U", "删除线 ⌘⇧E", "高亮 ⌘⇧H", "列表", "编号", "待办 ⌘⇧L", "引用", "代码 ⌘⇧C", "链接 ⌘⇧K", "柚子链接 [[", "图片和附件", "更多格式", "取消钉住"], "tips")
    try equal(k.b.docked!.buttons.map { $0.accessibilityLabel() ?? "" }.prefix(2), ["标题", "加粗"], "said")
    for (w, n) in [(690.0, 1), (500, 2), (860, 0), (300, 2)] {
      k.e.setFrameSize(NSSize(width: w, height: 700))
      try equal(k.b.docked!.shape, .docked(narrow: n), "\(w)")
      let f = k.b.docked!.frame
      try expect(f.minX >= 12 && f.maxX <= w - 12 && f.maxY == 684, "\(w): \(f)")
      let last = k.b.docked!.buttons.last!.frame
      try expect(abs(last.maxX - (f.width - 7)) < 0.01, "\(w): the last button ends at \(last.maxX) of \(f.width)")
    }
  }
  check("format bar: where it stands") {
    let s = NSSize(width: 361, height: 40)
    try equal(FormatBar.dock(s, in: NSSize(width: 861, height: 700)), NSRect(x: 250, y: 644, width: 361, height: 40), "in the middle, 16 over the bottom")
    try equal(FormatBar.dock(s, in: NSSize(width: 300, height: 700)), NSRect(x: 12, y: 644, width: 276, height: 40), "12 left on both sides")
    let f = NSSize(width: 341, height: 38), seen = NSRect(x: 0, y: 0, width: 860, height: 700)
    func at(_ r: NSRect, _ avoid: [NSRect] = []) -> NSRect? { FormatBar.float(f, over: r, in: seen, avoid: avoid) }
    try equal(at(NSRect(x: 400, y: 300, width: 60, height: 30)), NSRect(x: 260, y: 250, width: 341, height: 38), "over the words, in their middle")
    try equal(at(NSRect(x: 2, y: 300, width: 10, height: 30))?.minX, 8, "at the left")
    try equal(at(NSRect(x: 850, y: 300, width: 10, height: 30))?.maxX, 852, "at the right")
    try equal(at(NSRect(x: 400, y: 20, width: 60, height: 30)), NSRect(x: 260, y: 58, width: 341, height: 38), "no room over them")
    try equal(at(NSRect(x: 400, y: -500, width: 60, height: 3000)), NSRect(x: 260, y: 4, width: 341, height: 38), "neither over nor under")
    try expect(at(NSRect(x: 400, y: -60, width: 60, height: 30)) == nil, "scrolled out at the top")
    try expect(at(NSRect(x: 400, y: 701, width: 60, height: 30)) == nil, "at the bottom")
    let find = NSRect(x: 540, y: 10, width: 300, height: 38)
    for r in [NSRect(x: 600, y: 90, width: 60, height: 30), NSRect(x: 600, y: -20, width: 60, height: 900), NSRect(x: 600, y: 20, width: 60, height: 30)] {
      guard let got = at(r, [find]) else { throw Failure(what: "\(r)") }
      try expect(!got.intersects(find) && seen.contains(got), "beside the find bar: \(got)")
    }
  }
  check("format bar: lit, grey, pressed; the keyboard stays in the text") {
    let k = Bench("甲乙丙丁", .always, at: 2)
    k.told.lit = [.bold, .heading(3), .highlight("🔴")]
    k.told.cannot = [.quote]
    k.go(1, 2)
    try equal(k.b.docked!.buttons.filter(\.on).map(\.item.name), ["标题", "加粗", "高亮", "取消钉住"], "lit")
    try equal(k.b.docked!.buttons.filter { !$0.can }.map(\.item.name), ["引用"], "grey")
    for n in ["加粗", "引用", "柚子链接", "图片和附件", "取消钉住"] { try k.click(n) }
    try equal(k.told.done, ["bold", "wiki", "attach", "pin"], "what is sent")
    try expect(k.r.window.firstResponder === k.r.t && k.r.t.selectedRange() == NSRange(location: 1, length: 2), "the text has the keyboard and its selection")
    // let go beside it
    let x = k.b.docked!.buttons[1]
    x.mouseDown(with: k.mouse(.leftMouseDown, NSPoint(x: 5, y: 5), x))
    x.mouseDragged(with: k.mouse(.leftMouseDragged, NSPoint(x: 5, y: -50), x))
    x.mouseUp(with: k.mouse(.leftMouseUp, NSPoint(x: 5, y: -50), x))
    try equal(k.told.done.count, 4, "let go elsewhere is nothing")
    k.told.lit = []
    k.go(0)
    try equal(k.b.docked!.buttons.filter(\.on).map(\.item.name), ["取消钉住"], "the caret elsewhere")
    // what is being composed goes in first
    k.r.compose("ni")
    k.turn()
    try k.click("加粗")
    try expect(!k.e.pending && k.told.done.last == "bold", "composed, then bold")
    try equal(k.r.d.string, "ni甲乙丙丁", "in the text")
  }
  check("format bar: the last line can come over it, and the caret never is behind it") {
    let k = Bench((1...80).map { "第 \($0) 行" }.joined(separator: "\n"), .always, at: 0)
    let end = k.r.d.text.length, bar = k.b.docked!.frame
    func bottom() -> CGFloat { k.e.rect(NSRange(location: k.r.t.selectedRange().location - 1, length: 1), k.r.t)!.maxY }
    var low: CGFloat = 0
    while k.r.t.selectedRange().location < end {
      let was = k.r.t.selectedRange().location
      k.r.key(#selector(NSResponder.moveDown(_:)))
      k.r.key(#selector(NSResponder.moveToEndOfLine(_:)))
      if k.r.t.selectedRange().location == was { break }
      low = max(low, bottom())
    }
    try equal(k.r.t.selectedRange().location, end, "down to the end")
    try expect(low <= bar.minY, "a line at \(low), the bar at \(bar.minY)")
    k.type("x\ny")
    try expect(bottom() <= bar.minY, "typed at the end: \(bottom())")
    k.r.t.scroll(NSPoint(x: 0, y: 1e6))
    try equal(k.e.contentView.bounds.maxY - k.r.t.frame.height, Bars.room, "so much is free")
    // where it was is found again
    let spot = k.e.spot(), y = k.e.contentView.bounds.minY
    k.r.t.scroll(.zero)
    k.e.scroll(to: spot)
    try equal(k.e.contentView.bounds.minY, y, "back at the very end")
    k.e.barMode = .none
    // (6 of its own the clip view has whenever a scroll view was laid out again)
    try expect(k.b.docked == nil && k.e.contentView.bounds.maxY <= k.r.t.frame.height + 6, "without the bar no room under the text")
    k.e.barMode = .always
    k.e.readOnly = true
    try expect(k.b.docked == nil && k.e.contentInsets.bottom == 0, "none where one only reads")
    k.e.readOnly = false
    try expect(k.b.docked != nil, "and back")
    try k.r.check("after all that")
    // a short text doesn't scroll, and is clicked in under its last line too
    let s = Bench("短", .always)
    s.r.t.scroll(NSPoint(x: 0, y: 500))
    try equal(s.e.contentView.bounds.minY, 0, "short")
    try expect(s.hit(NSPoint(x: 100, y: 695), s.e) === s.r.t && s.hit(NSPoint(x: 400, y: 660), s.e) is BarButton, "the text's to its bottom")
  }
  check("format bar: over what is selected") {
    let k = Bench((1...80).map { "第 \($0) 行有几个字" }.joined(separator: "\n") + "\n\n| 甲 | 乙 |\n| --- | --- |\n| 丙丁 | 戊 |", .select, at: 0)
    try expect(k.b.docked == nil && k.b.floating == nil && k.e.contentInsets.bottom == 0, "nothing is selected")
    let at = k.r.d.text.range(of: "第 8 行").location
    k.go(at, 5)
    guard let f = k.b.floating else { throw Failure(what: "not there") }
    let words = k.e.rect(k.r.t.selectedRange(), k.r.t)!
    try expect(abs(f.frame.maxY + 12 - words.minY) <= 1, "over them: \(f.frame), \(words)")
    k.r.t.scroll(NSPoint(x: 0, y: 60))
    try expect(abs(f.frame.maxY + 12 - k.e.rect(k.r.t.selectedRange(), k.r.t)!.minY) <= 1, "it goes along at once")
    k.r.t.scroll(NSPoint(x: 0, y: 900))
    try expect(f.isHidden, "out of the window")
    k.r.t.scroll(.zero)
    try expect(!f.isHidden, "and back")
    try k.click("更多格式")
    try expect(k.menus.count == 1 && k.b.floating === f, "its menu doesn't close it")
    try k.click("钉住")
    try equal(k.told.done, ["pin"], "pinned")
    k.go(at)
    try expect(k.b.floating == nil, "no selection")
    // dragged over: only once the button is up
    let from = k.e.rect(NSRange(location: at, length: 1), k.r.t)!, to = k.e.rect(NSRange(location: at + 5, length: 1), k.r.t)!
    var during: [Bool] = []
    let look = Timer(timeInterval: 0.01, repeats: true) { _ in if k.r.t.tracking { k.b.now(); during.append(k.b.floating != nil) } }
    RunLoop.main.add(look, forMode: .common)
    k.r.window.postEvent(k.mouse(.leftMouseDragged, NSPoint(x: to.midX, y: to.midY), k.e), atStart: false)
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.08) { k.r.window.postEvent(k.mouse(.leftMouseUp, NSPoint(x: to.midX, y: to.midY), k.e), atStart: false) }
    k.r.t.mouseDown(with: k.mouse(.leftMouseDown, NSPoint(x: from.minX, y: from.midY), k.e))
    look.invalidate()
    k.turn()
    try expect(k.r.t.selectedRange().length > 0 && k.b.floating != nil, "let go: \(k.r.t.selectedRange())")
    try expect(!during.isEmpty && !during.contains(true), "not while dragging: \(during.count)")
    // the keyboard elsewhere, a find bar, a cell, only reading
    k.e.find()
    k.turn()
    try expect(k.b.floating == nil, "the find bar has the keyboard")
    k.r.window.makeFirstResponder(k.r.t)
    k.turn()
    try expect(k.b.floating.map { !$0.frame.intersects(k.e.bar!.frame) } == true, "beside the find bar")
    k.e.findClosed()
    let cell = k.r.d.text.range(of: "丙丁")
    k.r.t.go(Place(selection: cell, cell: CellPlace(table: k.r.d.text.range(of: "| 甲").location, row: 1, column: 0)))
    k.r.cell.scrollRangeToVisible(NSRange(location: 0, length: 0))
    k.turn()
    try expect(k.r.window.firstResponder === k.r.cell && k.b.floating != nil, "in a cell")
    k.go(at, 5)
    k.e.readOnly = true
    try expect(k.b.floating == nil, "only reading")
    k.e.readOnly = false
    k.turn()
    try expect(k.e.freeze() && k.b.floating == nil, "being left")
  }
  check("format bar: another article, frozen, let go of") {
    weak var view: EditorView?
    weak var bars: Bars?
    weak var bar: FormatBar?
    weak var list: SuggestList?
    try autoreleasepool {
      let k = Bench("甲 #", .always, at: 3)
      k.type("a")
      (view, bars, bar, list) = (k.e, k.b, k.b.docked, k.list)
      try expect(list != nil, "a list")
      try k.click("更多格式")
      let old = k.menus[0]
      try expect(k.e.freeze(), "frozen")
      try k.click("加粗")
      try choose(old, "代码块")
      try expect(k.told.done.isEmpty && k.b.docked != nil && k.list == nil, "frozen: the bar stays, does nothing: \(k.told.done)")
      k.e.load("别的")
      k.e.frozen = false
      try choose(old, "代码块")
      try expect(k.told.done.isEmpty, "a menu from the article before")
      try k.click("加粗")
      try equal(k.told.done, ["bold"], "the new one's")
      k.menus = []
      k.r.window.contentView = nil
      k.turn()
    }
    let end = Date().addingTimeInterval(3)
    while view != nil || bars != nil || bar != nil || list != nil, Date() < end { autoreleasepool { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) } }
    try expect(view == nil && bars == nil && bar == nil && list == nil, "nothing is held: \([view != nil, bars != nil, bar != nil, list != nil])")
  }

  // MARK: menus

  check("format menus: their rows") {
    let k = Bench("甲乙", .always, at: 1)
    k.told.lit = [.heading(2), .highlight("🟢")]
    k.told.cannot = [.table]
    try k.click("标题")
    try equal(rows(k.menus.last!), ["标题 1 ⌥⌘1", "✓标题 2 ⌥⌘2", "标题 3 ⌥⌘3", "标题 4 ⌥⌘4", "标题 5 ⌥⌘5", "标题 6 ⌥⌘6", "-", "正文 ⌥⌘0"], "headings")
    let b = k.b.docked!.frame
    try expect(k.at.last!.y + k.menus.last!.size.height < b.minY + 5, "it opens over the bar")
    try k.click("高亮")
    try equal(rows(k.menus.last!), ["默认 ⌘⇧H", "✓绿", "红", "蓝", "黄", "紫"], "colours")
    try expect(k.menus.last!.items.allSatisfy { $0.image?.isTemplate == false }, "with their dots")
    let boxes = "提示框: 备注, 提示, 重要, 注意, 小心", rest = ["代码块", "(表格 ⌥⌘T)", boxes, "分隔线", "公式", "流程图", "脚注", "-", "全部折起来", "全部展开"]
    try k.click("更多格式")
    try equal(rows(k.menus.last!), rest, "more")
    try expect(k.menus.last!.items[2].submenu!.items.allSatisfy { $0.image != nil }, "boxes have icons")
    let some = ["引用", "行内代码 ⌘⇧C", "柚子链接 [[", "-"], lists = ["列表", "编号列表", "待办 ⌘⇧L"]
    k.e.setFrameSize(NSSize(width: 600, height: 700))
    try k.click("更多格式")
    try equal(rows(k.menus.last!), some + rest, "narrower")
    k.e.setFrameSize(NSSize(width: 500, height: 700))
    try k.click("更多格式")
    try equal(rows(k.menus.last!), lists + some + rest, "narrow")
    for n in ["编号列表", "柚子链接", "小心", "全部折起来", "全部展开"] { try choose(k.menus.last!, n) }
    try choose(k.menus[1], "蓝")
    try choose(k.menus[0], "正文")
    try equal(k.told.done, ["ordered", "wiki", "callout(\"caution\")", "foldAll true", "foldAll false", "highlight(\"🔵\")", "heading(0)"], "what they send")
    try equal(FormatMenus.origin(NSSize(width: 100, height: 90), button: NSRect(x: 10, y: 20, width: 30, height: 30), in: NSSize(width: 800, height: 700)), NSPoint(x: 10, y: 58), "under a button at the top")
  }
  check("format menus: the right click") {
    let text = "甲乙丙丁戊己\n第二行也有字\n\n$$\nx^2\n$$\n\n末行"
    let k = Bench(text, at: 0)
    k.r.board("x")
    k.r.drawing()
    k.r.settle()
    k.go(1, 3)
    k.right(2)
    try equal(k.r.t.selectedRange(), NSRange(location: 1, length: 3), "on the selection: it stays")
    let words = "文字: 加粗 ⌘B, 斜体 ⌘I, 下划线 ⌘U, 删除线 ⌘⇧E, 高亮 ⌘⇧H, 行内代码 ⌘⇧C, 链接 ⌘⇧K", lines = "段落: 大标题 ⌥⌘1, 中标题 ⌥⌘2, 小标题 ⌥⌘3, 列表, 编号列表, 待办 ⌘⇧L, 引用"
    let head = ["记到念念不忘", "柚子链接…", "-", words, lines, "插入: 代码块, 表格 ⌥⌘T, 分隔线, 公式, 流程图, 脚注", "提示框: 备注, 提示, 重要, 注意, 小心", "-", "粘贴为纯文本 ⌥⌘⇧V", "粘贴为代码块"], tail = ["-", "柚儿园图标…", "网站图标…"]
    try equal(rows(k.menus.last!), head + ["-", "柚子润色", "柚子续写"] + tail, "with words selected")
    for n in ["记到念念不忘", "柚子链接…", "柚子润色", "柚子续写", "柚儿园图标…", "网站图标…"] { try choose(k.menus.last!, n) }
    try equal(k.asked, MenuAsk.allCases, "asked for")
    let second = (text as NSString).range(of: "二行").location
    k.right(second)
    try equal(k.e.text.caret.selection, NSRange(location: second, length: 0), "elsewhere: the caret goes there")
    try equal(rows(k.menus.last!), head + ["-", "(柚子润色)", "柚子续写"] + tail, "nothing selected")
    k.e.assistOn = false
    k.right(0)
    try equal(rows(k.menus.last!), head + tail, "without 柚子")
    // a formula: behind its source, as a click; a second time the caret stays
    let q = k.r.t.previews()[0].frame, p = k.e.convert(NSPoint(x: q.midX, y: q.midY), from: k.r.t), end = (text as NSString).range(of: "$$\n\n末").location + 2, n = k.menus.count
    k.r.t.rightMouseDown(with: k.mouse(.rightMouseDown, p, k.e))
    try equal(k.e.text.caret.selection, NSRange(location: end, length: 0), "a preview")
    k.go(end - 5)
    let again = k.r.t.previews()[0].frame
    k.r.t.rightMouseDown(with: k.mouse(.rightMouseDown, k.e.convert(NSPoint(x: again.midX, y: again.midY), from: k.r.t), k.e))
    try equal(k.e.text.caret.selection, NSRange(location: end - 5, length: 0), "already in it")
    try equal(k.menus.count, n + 2, "both with a menu")
    // with ⌃; while composing; only reading; being left
    k.go(0)
    try expect(k.r.t.menu(for: k.mouse(.leftMouseDown, p, k.e, .control)) == nil && k.menus.count == n + 3, "⌃ and a click: ours, not the system's")
    k.go(0)
    k.r.compose("ni")
    k.right(4)
    try expect(!k.e.pending && k.r.d.string.hasPrefix("ni甲"), "composed first")
    k.e.readOnly = true
    k.right(second + 2)
    try equal(rows(k.menus.last!), ["(拷贝 ⌘C)"], "only reading")
    k.go(3, 2)
    k.right(4)
    try equal(rows(k.menus.last!), ["拷贝 ⌘C"], "with words")
    try choose(k.menus.last!, "拷贝")
    try equal(k.r.t.board.string(forType: .string), "乙丙", "copied")
    k.e.readOnly = false
    let before = k.menus.count
    try expect(k.e.freeze(), "frozen")
    k.right(0)
    try equal(k.menus.count, before, "being left: none")
    try expect(k.menus.allSatisfy { !$0.allowsContextMenuPlugIns && !$0.automaticallyInsertsWritingToolsItems }, "nothing of the system's in them")
  }
  check("format menus: the kind of box it is in is marked") {
    let k = Bench("甲\n> [!TIP]\n> 乙丙", at: 0)
    k.b.target = k.e
    k.right(14)
    try expect(rows(k.menus.last!).contains("提示框: 备注, ✓提示, 重要, 注意, 小心"), "\(rows(k.menus.last!))")
    try choose(k.menus.last!, "小心")
    try equal(k.r.d.string, "甲\n> [!CAUTION]\n> 乙丙")
    k.right(0)
    try expect(rows(k.menus.last!).contains("提示框: 备注, 提示, 重要, 注意, 小心"), "in none")
  }
  check("format menus: what is copied, pasted as code") {
    let text = "甲乙\n```\n码码\n```\n$$\nx\n$$\n`丙丙`丁", k = Bench(text, at: 0)
    func row(_ at: String) -> String { k.right((k.r.d.string as NSString).range(of: at).location); return rows(k.menus.last!).first { $0.contains("粘贴为代码块") } ?? "" }
    k.r.board("let a = 1")
    for (at, want) in [("乙", "粘贴为代码块"), ("码", "(粘贴为代码块)"), ("丙丙", "(粘贴为代码块)"), ("丁", "粘贴为代码块")] { try equal(row(at), want, at) }
    k.r.board(png: Data([1]))
    try equal(row("乙"), "(粘贴为代码块)", "a picture")
    k.r.t.board.clearContents()
    try equal(row("乙"), "(粘贴为代码块)", "nothing")
    k.r.board("**a**")
    _ = row("乙")
    try choose(k.menus.last!, "粘贴为纯文本")
    try expect(k.r.d.string.hasPrefix("甲**a**乙") || k.r.d.string.hasPrefix("**a**"), "as plain text: \(k.r.d.string)")
    k.r.t.undo(nil)
    try equal(k.r.d.string, text, "taken back")
    k.r.board("let a = 1")
    k.go(1, 1)
    _ = row("乙")
    try choose(k.menus.last!, "粘贴为代码块")
    try expect(k.r.d.string.hasPrefix("甲\n```\nlet a = 1\n```\n\n```\n码码"), k.r.d.string)
    // a menu from before: for nobody
    let now = k.r.d.string
    try choose(k.menus.last!, "粘贴为代码块")
    try equal(k.r.d.string, now, "an old menu")
  }
  check("format menus: a table keeps its own") {
    let k = Bench("甲\n\n| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁 |\n\n乙", at: 0)
    let g = k.e.tables.grids[0]
    try expect(g.menu(at: NSPoint(x: 20, y: 10))!.items.allSatisfy { !($0 is MenuRow) }, "the table's rows")
    try expect(k.menus.isEmpty, "none of ours")
    // only read: as the words round it, and no column can be dragged
    let line = NSPoint(x: g.rect(0, 0)!.maxX, y: 10)
    try expect(g.pointer(at: line) == .resizeLeftRight, "a column's line")
    k.e.readOnly = true
    try expect(g.pointer(at: line) == .iBeam, "no column to drag")
    let e = k.mouse(.rightMouseDown, k.e.convert(NSPoint(x: 20, y: 10), from: g), k.e)
    k.e.hitTest(k.e.superview!.convert(e.locationInWindow, from: nil))!.rightMouseDown(with: e)
    try equal(k.menus.last.map(rows), ["(拷贝 ⌘C)"], "on a table")
    k.go(0, k.r.d.text.length)
    k.e.hitTest(k.e.superview!.convert(e.locationInWindow, from: nil))!.rightMouseDown(with: e)
    try equal(k.menus.last.map(rows), ["拷贝 ⌘C"], "on a table that is selected")
  }

  // MARK: suggestions

  check("suggestions: what is being typed") {
    // the text up to the caret → kind, from where, the query
    let table: [(String, String)] = [
      ("", ""), ("甲", ""), ("[", ""), ("[[", "link 0 "), ("甲 [[乙", "link 2 乙"), ("甲[[念念不忘/买", "link 1 念念不忘/买"), ("![[甲", "link 1 甲"), ("[[甲]]", ""), ("[[甲]", ""), ("[[甲|乙", ""), ("[[[甲", "link 1 甲"),
      ("[[甲\n乙", ""), ("[[甲]] [[乙", "link 6 乙"), ("[[ 甲 乙", "link 0  甲 乙"),
      ("#", ""), ("##", ""), ("  ###", ""), ("######", ""), ("#######", ""), ("# ", ""), ("#甲", "tag 0 甲"), ("甲 #", "tag 2 "), ("甲#", ""), ("甲#乙", ""), ("甲 #乙/丙", "tag 2 乙/丙"), ("甲 #乙 ", ""), ("甲 #乙#", ""),
      ("甲\n#", ""), ("甲\n#乙", "tag 2 乙"), ("甲\u{3000}#乙", "tag 2 乙"), ("[[甲 #乙", "link 0 甲 #乙"), ("- #甲", "tag 2 甲"), ("## 甲 #", "tag 5 "), ("https://a.b/#c", ""), ("😀 #乙", "tag 3 乙"),
    ]
    for (s, want) in table { try equal(Typing(s).map { "\($0.kind) \($0.start) \($0.query)" } ?? "", want, s.debugDescription) }
    let link = Typing("[[甲")!, tag = Typing("甲 #乙")!
    try expect(link.written("念念不忘/a", before: "") == ("[[念念不忘/a]]", 0) && link.written("a", before: "]] b") == ("[[a", 2) && link.written("a", before: "] b") == ("[[a]]", 0), "a link's end once")
    try expect(tag.written("乙丙", before: "") == ("#乙丙 ", 0) && tag.written("乙丙", before: " x") == ("#乙丙", 0) && tag.written("乙丙", before: "x") == ("#乙丙 ", 0), "a space behind a tag")
  }
  check("suggestions: they come for what is typed, and go") {
    let k = Bench("甲 `乙 ` 丙 #丁\n末", at: 0)
    let end = (k.r.d.text).range(of: "\n末").location
    k.go(end)
    try expect(k.list == nil && k.queries.isEmpty, "a caret that only comes by")
    k.type("戊")
    try expect(k.list != nil && k.queries == ["tag 丁戊"], "typed: \(k.queries)")
    let l = k.list!, word = k.e.rect(NSRange(location: k.r.t.map.display(end - 2), length: 1), k.r.t)!
    try expect(l.frame.minY == (word.maxY + 4).rounded() && l.frame.minX == (word.minX - 4).rounded(), "under its first letter: \(l.frame) \(word)")
    k.r.key(#selector(NSResponder.moveLeft(_:)))
    k.turn()
    try expect(k.list != nil && k.queries.last == "tag 丁", "the caret in the same word")
    k.go(0)
    try expect(k.list == nil, "elsewhere")
    // in code none, in a formula none
    k.go(5)
    k.type("#a")
    try expect(k.list == nil && k.queries.count == 2, "in code")
    k.undoAll()
    k.go(end)
    k.found = []
    k.type("己")
    try expect(k.list == nil, "nothing fits")
    k.found = [Suggestion(title: "#丁", insert: "丁")]
    k.r.key(#selector(NSResponder.deleteBackward(_:)))
    k.turn()
    try expect(k.list == nil && k.queries.last == "tag 丁", "it is all there already")
    // composing: only once the words are in
    k.found = [Suggestion(title: "#x", insert: "x")]
    k.type(" #")
    try expect(k.list != nil, "#")
    let n = k.queries.count
    k.r.compose("gong")
    k.turn()
    try expect(k.list == nil && k.queries.count == n, "not while composing")
    k.r.input.insertText("工", replacementRange: k.r.none)
    k.turn()
    try expect(k.list != nil && k.queries.last == "tag 工", "the words are in: \(k.queries.last ?? "")")
    for (what, act) in [
      ("the keyboard goes", { k.r.window.makeFirstResponder(nil); k.turn(); k.r.window.makeFirstResponder(k.r.t) }), ("another article", { k.e.load("别的 #工作"); k.turn() }),
      ("frozen", { k.e.frozen = true; k.e.frozen = false }), ("only reading", { k.e.readOnly = true; k.e.readOnly = false }),
      ("the window goes behind", { k.e.bars.suggests.close() }), ("scrolled away", { k.e.load(String(repeating: "行\n", count: 80) + "\n\n"); k.go(0); k.type("丁 #a"); k.r.t.scroll(NSPoint(x: 0, y: 2000)) }),
    ] as [(String, () -> Void)] {
      k.go(0)
      k.type("甲 #b")
      try expect(k.list != nil, "there before: \(what)")
      act()
      try expect(k.list == nil, what)
      k.turn()
      try expect(k.list == nil, "\(what): stays away")
    }
  }
  check("suggestions: their keys") {
    let k = Bench("甲\n乙", at: 1)
    k.type(" #")
    k.down(); k.down()
    try equal(k.list?.active, 2, "↓")
    k.down()
    try equal(k.list?.active, 0, "round")
    k.up(); k.up()
    try equal(k.list?.active, 1, "↑")
    try expect(k.e.text.caret.selection.location == 3 && k.r.d.string == "甲 #\n乙", "the text has none of them")
    k.enter()
    try equal(k.r.d.string, "甲 #工作/周报 \n乙", "↩")
    try equal(k.e.text.caret.selection, NSRange(location: 9, length: 0), "the caret behind it")
    try expect(k.list == nil, "gone")
    k.r.undo()
    k.turn()
    try expect(k.r.d.string == "甲 #\n乙" && k.list == nil, "one step back: \(k.r.d.string.debugDescription)")
    k.type("工")
    k.r.undo()
    k.turn()
    try expect(k.r.d.string == "甲 #\n乙" || k.r.d.string == "甲\n乙", "⌘Z with a list is the text's")
    // Esc: not again for this word, but for the next
    let e = Bench("甲", at: 1)
    e.type(" #a")
    e.esc()
    try expect(e.list == nil && e.r.d.string == "甲 #a", "Esc")
    e.type("bc")
    try expect(e.list == nil, "the same word")
    e.r.t.go(Place(selection: NSRange(location: 0, length: 0)))
    e.type("前面")
    e.go(e.r.d.text.length)
    e.type("d")
    try expect(e.list == nil, "still the same word, moved along")
    e.type(" #e")
    try expect(e.list != nil, "another")
    e.tab()
    try equal(e.r.d.string, "前面甲 #abcd #工作 ", "Tab")
    // closed, they are the text's again
    e.enter()
    try expect(e.r.d.string.hasSuffix("\n"), "↩ is a new line")
    // with ⇧ too
    e.type("甲 #")
    e.press(36, "\r", .shift)
    try expect(e.r.d.string.hasSuffix("#\n"), "⇧↩: \(e.r.d.string.debugDescription)")
    // a link, its end there already; the mouse
    let l = Bench("甲 ]] 乙", at: 2)
    l.found = [Suggestion(title: "买菜", mark: "notes", insert: "念念不忘/买菜"), Suggestion(title: "小样", mark: "articles", insert: "小样")]
    l.type("[[")
    try equal(l.queries.last, "link ", "all of them")
    let v = l.list!
    v.mouseMoved(with: l.mouse(.mouseMoved, NSPoint(x: 30, y: 45), v))
    try equal(v.active, 1, "under the mouse")
    v.mouseDown(with: l.mouse(.leftMouseDown, NSPoint(x: 30, y: 45), v))
    l.turn()
    try equal(l.r.d.string, "甲 [[小样]] 乙", "clicked")
    try expect(l.e.text.caret.selection.location == 8 && l.list == nil && l.r.window.firstResponder === l.r.t, "behind the link")
    try l.r.check("after it")
  }
  check("suggestions: a soft line under the name, what is typed marked in it") {
    let k = Bench("甲 ", at: 2), theme = k.e.theme
    let one = Suggestion(title: "一本 Notes 书", mark: "books", insert: "摸鱼读读/一本 Notes 书", meta: "某某"), none = Suggestion(title: "别的", mark: "games", insert: "玩物有志/别的")
    k.found = [Suggestion(title: "小样", mark: "articles", insert: "小样")]
    k.type("[[")
    let low = k.list!.frame.height
    k.found = [one, none]
    k.type("n")
    let l = k.list!
    try expect(l.frame.height > low * 2 + 10, "higher rows: \(l.frame.height), \(low)")
    try equal(l.hit(one).map { (one.title as NSString).substring(with: $0) }, "N", "whatever its case")
    try expect(l.hit(none) == nil, "not in its name")
    // pressed low in the second row: that one
    k.type("otes")
    try equal(l.hit(one).map { (one.title as NSString).substring(with: $0) }, "Notes", "with every letter")
    let p = NSPoint(x: 40, y: l.bounds.height - 8)
    l.mouseMoved(with: k.mouse(.mouseMoved, p, l))
    try equal(l.active, 1)
    // drawn in the page's colours
    let far = k.far(l, theme.marker)
    l.set(l.rows, "没有")
    let bare = k.far(l, theme.marker)
    try expect(far < 0.3 && bare > far + 0.3, "the marker: \(far), without it \(bare)")
    l.set(l.rows, "notes")
    l.step(1)
    let said = l.accessibilityChildren()!.map { ($0 as! NSAccessibilityElement).accessibilityLabel() }
    try equal(said, ["一本 Notes 书，某某", "别的"])
    // tags: one line, nothing marked
    let t = Bench("甲 ", at: 2)
    t.type("#工")
    try expect(t.list!.rows.count == 3 && t.list!.frame.height < low * 3 && t.list!.rows.allSatisfy { t.list!.hit($0) == nil }, "as they were: \(t.list!.frame.height)")
  }
  check("suggestions: in a cell") {
    let k = Bench("| 甲 | 乙 |\n| --- | --- |\n| 丙 \\| 丁 | 戊 |", at: 0)
    k.r.t.go(Place(selection: NSRange(location: k.r.d.text.range(of: " | 戊").location, length: 0), cell: CellPlace(table: 0, row: 1, column: 0)))
    k.turn()
    try expect(k.r.window.firstResponder === k.r.cell, "in the cell")
    k.type(" #")
    try expect(k.list != nil && k.queries == ["tag "], "a list: \(k.queries)")
    let word = k.e.rect(NSRange(location: k.r.cell.selectedRange().location - 1, length: 1), k.r.cell)!
    try expect(abs(k.list!.frame.minX - word.minX + 4) <= 1 && k.list!.frame.minY > word.minY, "under the word: \(k.list!.frame), \(word)")
    k.down()
    k.enter()
    try equal(k.r.d.string, "| 甲 | 乙 |\n| --- | --- |\n| 丙 \\| 丁 #工作/周报  | 戊 |", "written")
    try expect(k.r.window.firstResponder === k.r.cell && k.list == nil, "still there")
    k.type("[[a")
    k.found = [Suggestion(title: "小样", mark: "articles", insert: "小样")]
    k.type("b")
    k.tab()
    try expect(k.r.d.string.contains("[[小样]] | 戊"), "Tab takes it, not the next cell: \(k.r.d.string)")
    try k.r.check("in a cell")
  }
  check("suggestions: late answers, and only eight") {
    let k = Bench("甲 ", at: 2)
    k.found = nil
    k.type("#ab")
    try equal(k.queries, ["tag ", "tag a", "tag ab"], "asked")
    k.answers[1]([Suggestion(title: "#old", insert: "old")])
    try expect(k.list == nil, "an old one is dropped")
    k.answers[2]((1...12).map { Suggestion(title: "#\($0)", insert: "\($0)") })
    try equal(k.list?.rows.count, 8, "eight")
    k.answers[0]([Suggestion(title: "#old", insert: "old")])
    try equal(k.list?.rows.first?.title, "#1", "still these")
    k.go(0)
    k.answers[2]([Suggestion(title: "#late", insert: "late")])
    try expect(k.list == nil, "the caret is gone")
    let size = NSSize(width: 200, height: 234), seen = NSRect(x: 0, y: 0, width: 600, height: 400)
    try equal(SuggestList.frame(size, word: NSRect(x: 100, y: 50, width: 10, height: 30), in: seen, row: 28), NSRect(x: 96, y: 84, width: 200, height: 234), "under")
    try equal(SuggestList.frame(size, word: NSRect(x: 100, y: 330, width: 10, height: 30), in: seen, row: 28), NSRect(x: 96, y: 92, width: 200, height: 234), "over")
    try equal(SuggestList.frame(size, word: NSRect(x: 550, y: 180, width: 10, height: 30), in: seen, row: 28), NSRect(x: 392, y: 214, width: 200, height: 178), "as many as fit, not out at the side")
  }
  check("suggestions: a list for what was typed before can't be taken") {
    for table in [false, true] {
      for how in ["enter", "tab", "click"] {
        let k = table ? Bench("| 甲 | 乙 |\n| --- | --- |", at: 0) : Bench("甲 ", at: 2), what = "\(how), \(table ? "a cell" : "the body")"
        if table { k.r.t.go(Place(selection: NSRange(location: 3, length: 0), cell: CellPlace(table: 0, row: 0, column: 0))); k.turn(); k.type(" ") }
        k.found = nil
        k.type("#a")
        k.answers.last!([Suggestion(title: "#abc", insert: "abc")])
        let l = k.list!
        k.type("x")
        try expect(k.list === l, "\(what): it goes at once")
        switch how {
        case "enter": k.enter()
        case "tab": k.tab()
        default: l.picked?(l.rows[0])
        }
        try expect(k.r.d.string.contains("#ax") && !k.r.d.string.contains("abc"), "\(what): \(k.r.d.string.debugDescription)")
        // (a click there does nothing, the keys what they do without a list)
        if how == "click" {
          k.answers.last!([Suggestion(title: "#axe", insert: "axe")])
          try expect(k.list === l && l.rows.first?.insert == "axe", "\(what): the new ones")
          k.enter()
          try expect(k.r.d.string.contains("#axe"), "\(what): \(k.r.d.string.debugDescription)")
        } else {
          try expect(k.list == nil, "\(what): still there")
          if !table, how == "enter" { try equal(k.r.d.string, "甲 #ax\n") }
          k.answers.last!([Suggestion(title: "#axe", insert: "axe")])
          try expect(k.list == nil, "\(what): it comes late")
        }
        try k.r.check(what)
      }
    }
    // an answer that comes in the middle of composing
    let k = Bench("甲 ", at: 2)
    k.found = nil
    k.type("#a")
    let late = k.answers.last!
    k.r.input.setMarkedText("gong", selectedRange: NSRange(location: 4, length: 0), replacementRange: k.r.none)
    late([Suggestion(title: "#abc", insert: "abc")])
    try expect(k.list == nil, "over what is composed")
    k.r.input.insertText("工", replacementRange: k.r.none)
    k.turn()
    k.answers.last!([Suggestion(title: "#a工", insert: "a工作")])
    k.enter()
    try equal(k.r.d.string, "甲 #a工作 ")
  }
  check("suggestions: the stickers come when they are drawn") {
    let k = Bench("甲 ", at: 2)
    let source = k.r.drawing(delay: 0.03)
    k.found = [Suggestion(title: "小样", mark: "articles", insert: "小样"), Suggestion(title: "买菜", mark: "notes", insert: "念念不忘/买菜")]
    k.type("[[")
    let l = k.list!
    try expect(["articles", "notes"].allSatisfy { l.sticker?($0) == nil }, "not there yet")
    k.r.t.wantDrawings()
    k.r.settle()
    try expect(l.sticker?("articles") != nil && l.sticker?("notes") != nil && k.list === l, "there: \(source.asked.map(\.kind))")
  }

  // MARK: pictures

  check("format bar: pictures") {
    let text = "# 小样\n\n甲乙丙丁，这里再写一些字，好让这一行够长，折到下一行去看看。\n\n" + (1...30).map { "第 \($0) 行有几个字" }.joined(separator: "\n") + "\n"
    let k = Bench(text, .always, at: 0)
    k.r.drawing()
    k.told.lit = [.bold]
    k.told.cannot = [.quote]
    k.go(text.utf16.count)
    try k.shot("bar-plain")
    try dress(k.b.dress)
    k.b.restyle(k.e.theme)
    try k.shot("bar-docked")
    k.found = [Suggestion(title: "小样", mark: "articles", insert: "小样", meta: "12 月 3 日"), Suggestion(title: "买菜，小样两份", mark: "notes", insert: "念念不忘/买菜", meta: "11 月 20 日"), Suggestion(title: String(repeating: "很长的名字", count: 8) + "小样", mark: "books", insert: "摸鱼读读/一本书", meta: "某某"), Suggestion(title: "无标题", mark: "games", insert: "玩物有志/别的")]
    k.type("甲 [[小样")
    k.r.settle()
    try k.shot("bar-suggest")
    k.r.t.scroll(.zero)
    k.go(7, 4)
    k.b.mode = .select
    k.turn()
    try k.shot("bar-floating")
  }
}
private extension Bench {
  /// How far from that colour the nearest there is in it.
  func far(_ v: NSView, _ c: NSColor) -> CGFloat {
    let b = v.bitmapImageRepForCachingDisplay(in: v.bounds)!
    v.cacheDisplay(in: v.bounds, to: b)
    var w = NSColor.clear
    v.effectiveAppearance.performAsCurrentDrawingAppearance { w = c.usingColorSpace(.sRGB)! }
    var out: CGFloat = 3
    for y in 0..<b.pixelsHigh { for x in 0..<b.pixelsWide {
      guard let q = b.colorAt(x: x, y: y)?.usingColorSpace(.sRGB), q.alphaComponent > 0.9 else { continue }
      out = min(out, abs(q.redComponent - w.redComponent) + abs(q.greenComponent - w.greenComponent) + abs(q.blueComponent - w.blueComponent))
    } }
    return out
  }
  func undoAll() { while !r.d.history.past.isEmpty { r.undo() }; turn() }
}
