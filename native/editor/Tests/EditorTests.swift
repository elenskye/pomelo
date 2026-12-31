// The document, its history and the text view, driven the way the system drives it (insertText, setMarkedText, unmarkText,
// the commands of keys) in a window that is never shown. What only a real IME does is gate 2's (scripts/native-lab.mjs).
import AppKit

// No actual drag session or system pasteboard is needed: what one would say when it drops.
final class Drop: NSObject, NSDraggingInfo {
  let draggingPasteboard: NSPasteboard
  let draggingLocation: NSPoint, draggingSource: Any?, draggingSourceOperationMask: NSDragOperation
  /// `at`: in the window.
  init(_ board: NSPasteboard, at: NSPoint = .zero, from: Any? = nil, _ mask: NSDragOperation = .copy) { (draggingPasteboard, draggingLocation, draggingSource, draggingSourceOperationMask) = (board, at, from, mask) }
  var draggingDestinationWindow: NSWindow? { nil }
  var draggedImageLocation: NSPoint { .zero }
  var draggedImage: NSImage? { nil }
  var draggingSequenceNumber: Int { 1 }
  var draggingFormation: NSDraggingFormation = .none
  var animatesToDestination = false
  var numberOfValidItemsForDrop = 1
  var springLoadingHighlight: NSSpringLoadingHighlight { .none }
  func slideDraggedImage(to screenPoint: NSPoint) {}
  override func namesOfPromisedFilesDropped(atDestination dropDestination: URL) -> [String]? { nil }
  func enumerateDraggingItems(options: NSDraggingItemEnumerationOptions, for view: NSView?, classes classArray: [AnyClass], searchOptions: [NSPasteboard.ReadingOptionKey: Any], using block: (NSDraggingItem, Int, UnsafeMutablePointer<ObjCBool>) -> Void) {}
  func resetSpringLoading() {}
}

extension NSString {
  /// Half of a surrogate pair stands alone somewhere (String's own units don't say: they come mended).
  var halved: Bool { (0..<length).contains { i in
    let c = character(at: i) & 0xFC00
    return c == 0xD800 && (i + 1 == length || character(at: i + 1) & 0xFC00 != 0xDC00) || c == 0xDC00 && (i == 0 || character(at: i - 1) & 0xFC00 != 0xD800)
  } }
}

final class Rig {
  private static let board = NSPasteboard.withUniqueName()
  /// (marks and blocks only open in the window that has the keyboard)
  private final class Key: NSWindow { override var isKeyWindow: Bool { true } }
  let window: NSWindow = Key(contentRect: NSRect(x: 0, y: 0, width: 860, height: 700), styleMask: [.titled], backing: .buffered, defer: true)
  let editor: EditorView
  var now: TimeInterval = 100
  var t: EditorTextView { editor.text }
  var d: EditorDocument { editor.document }
  var cell: CellTextView { editor.tables.cell }

  /// `document`: that one, in another view.
  init(_ text: String, at: Int? = nil, document: EditorDocument? = nil, theme: Theme = Theme()) {
    editor = EditorView(document ?? EditorDocument(text), theme: theme)
    editor.text.board = Self.board
    editor.tables.cell.board = Self.board
    window.contentView = editor
    window.makeFirstResponder(editor.text)
    editor.document.clock = { [unowned self] in self.now }
    if let at { go(at) }
  }
  func go(_ at: Int, _ len: Int = 0) {
    t.go(Place(selection: NSRange(location: at, length: len)))
    d.history.cut()
  }
  /// With a source that draws grey boxes, and pictures of these sizes.
  @discardableResult func drawing(_ files: [String: NSSize] = [:], delay: TimeInterval = 0) -> FakeRenderer {
    let source = FakeRenderer(delay: delay)
    editor.renders = Renders(source)
    editor.files = Dictionary(uniqueKeysWithValues: files.map { ($0 as NSString, Self.png($1)) })
    return source
  }
  private static let folder = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("pm-editor-\(getpid())")
  static func png(_ s: NSSize) -> URL {
    let url = folder.appendingPathComponent("\(Int(s.width))x\(Int(s.height)).png")
    if FileManager.default.fileExists(atPath: url.path) { return url }
    try! FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(s.width), pixelsHigh: Int(s.height), bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    NSGradient(starting: .systemTeal, ending: .systemIndigo)!.draw(in: NSRect(origin: .zero, size: s), angle: 60)
    NSGraphicsContext.restoreGraphicsState()
    try! rep.representation(using: .png, properties: [:])!.write(to: url)
    return url
  }
  /// Everything asked for is there and taken in.
  func settle(_ most: TimeInterval = 5) {
    let end = Date().addingTimeInterval(most)
    repeat { RunLoop.main.run(until: Date().addingTimeInterval(0.002)) } while (!t.drawings.asked.isEmpty || !t.arrivals.isEmpty) && Date() < end
  }
  /// How far under the window's top the line of this place in the text is.
  func y(_ at: Int) -> CGFloat {
    t.layout.ensureLayout(for: t.textContainer!)
    return t.row(t.map.display(at))!.minY - editor.contentView.bounds.minY
  }
  var none: NSRange { NSRange(location: NSNotFound, length: 0) }
  var input: NSTextView { window.firstResponder === cell ? cell : t }
  /// The first letter that didn't end up right before the caret, where the next one goes: `check` tells.
  private var astray: String?
  func type(_ s: String, wait: TimeInterval = 0.1) {
    for c in s {
      let v = input, plain = v.selectedRange().length == 0, was = d.string
      now += wait; d.keyStart(); v.insertText(String(c), replacementRange: none)
      // (a number may be another by now; what makes a table is in it, the caret behind)
      guard plain, astray == nil, input === v, !c.isNumber else { continue }
      let shows = v.string as NSString, at = v.selectedRange().location
      if at > 0, shows.character(at: at - 1) == 0xFFFC { continue }
      if !shows.substring(to: at).hasSuffix(String(c)) { astray = "\(c.debugDescription) of \(s.debugDescription) isn't before the caret: \(was.debugDescription) → \(d.string.debugDescription), at \(at)" }
    }
  }
  func compose(_ letters: String) {
    now += 0.1
    d.keyStart()
    for i in 1...letters.count {
      now += 0.1
      let s = String(letters.prefix(i))
      input.setMarkedText(s, selectedRange: NSRange(location: s.utf16.count, length: 0), replacementRange: none)
    }
  }
  /// 拼音 and its words, as 简体拼音 does it: marked text, then insertText over it.
  func word(_ letters: String, _ word: String) {
    compose(letters)
    input.insertText(word, replacementRange: none)
  }
  func key(_ s: Selector) { now += 0.1; d.keyStart(); input.doCommand(by: s) }
  func undo() { input === cell ? cell.undo(nil) : t.undo(nil) }
  func redo() { input === cell ? cell.redo(nil) : t.redo(nil) }

  /// Every table: the letters before it, its columns, its rows.
  var shapes: String { t.map.tables.map { q in let s = editor.tables.shape(d.parsed.lines[q.lines.lowerBound].block!); return "\(q.source.location): \(s.widths) \(s.heights)" }.joined(separator: ", ") }
  /// What the view has must be what a view made afresh from the same text has.
  func check(_ what: String) throws {
    // (moved along with every change, not looked for again)
    if editor.finding { try equal(editor.search.hits, find(editor.search.query, in: d.parsed), "\(what): the hits") }
    try expect(!d.text.halved, "\(what): half a letter in \(d.string.debugDescription)")
    if let astray { throw Failure(what: "\(what): \(astray)") }
    let caret = t.selectedRange()
    // (only an edit may leave it in an atom)
    if window.firstResponder === t, !t.pending, t.resting == nil { try expect(t.textStorage!.outside(caret.location) == caret.location && t.textStorage!.outside(NSMaxRange(caret)) == NSMaxRange(caret), "\(what): \(caret) ends in an atom of \(d.string.debugDescription)") }
    if let e = strayCaret() { throw Failure(what: "\(what): \(e) in \(d.string.debugDescription)") }
    let p = d.parsed
    try expect(p == ParsedText(d.string), "\(what): the parsed text isn't the text's")
    var want = "", at = 0
    let open = Set(t.reveal.ends.compactMap { previewLines(p, p.lineIndex(at: $0))?.lowerBound }).union(t.broken(p))
    let map = DisplayMap(p, folds: editor.folds.map { p.lineIndex(at: $0) }, open: open)
    for q in map.pieces { want += d.text.substring(with: NSRange(location: at, length: q.source.location - at)) + (q.kind == .fold ? "" : "\u{FFFC}"); at = NSMaxRange(q.source) }
    want += d.text.substring(from: at)
    try equal(t.string, want, "\(what): what is shown")
    try equal(t.map, map, "\(what): the map")
    try equal(editor.tables.body.subviews.filter { $0 is TableGrid }.count, map.tables.count, "\(what): the grids")
    let fresh = Rig(d.string, theme: editor.theme)
    // (worn, it is dark or light whatever the system is)
    fresh.window.appearance = window.appearance ?? NSAppearance(named: t.drawings.dark ? .darkAqua : .aqua)
    fresh.editor.setFrameSize(editor.frame.size)
    let told = editor.renders.arrived
    // (it must not say later what the shared source is still to draw)
    defer { fresh.editor.renders = Renders(nil); editor.renders.arrived = told }
    fresh.editor.files = editor.files
    fresh.editor.missing = editor.missing
    fresh.editor.renders = editor.renders
    editor.renders.arrived = told
    if !t.drawings.links.isEmpty { fresh.t.drawings.learn(t.drawings.links); fresh.t.takeArrivals() }
    fresh.editor.folds = editor.folds
    if let l = t.looking, window.firstResponder !== t { fresh.window.makeFirstResponder(nil); fresh.t.look(l) }
    // (looking opened what was folded again afterwards)
    if fresh.editor.folds != editor.folds { fresh.editor.folds = editor.folds }
    try equal(fresh.editor.folds, editor.folds, "\(what): the folds")
    if window.firstResponder === t { t.showMarks(); fresh.t.go(t.place, stay: t.resting != nil) } else if window.firstResponder === cell, !cell.pending { fresh.t.go(Place(selection: cell.span, cell: cell.at)); fresh.t.go(cell.place); fresh.t.showMarks(); t.showMarks() } else { fresh.window.makeFirstResponder(nil); fresh.t.showMarks(); t.showMarks() }
    try equal(t.reveal, fresh.t.reveal, "\(what): which marks show")
    let mine = rows, theirs = fresh.rows
    if let i = zip(mine, theirs).enumerated().first(where: { $0.element.0 != $0.element.1 })?.offset { throw Failure(what: "\(what): the lines\n    tables, here and made afresh: \(shapes)\n                               \(fresh.shapes)\n    got  \(mine[max(0, i - 1)...i])\n    want \(theirs[max(0, i - 1)...i])\n    of   \(t.string.debugDescription)") }
    // (TextKit has no line for a last one that is hidden altogether, or keeps the one it had)
    let tail = (t.string as NSString).range(of: "\n", options: .backwards), from = tail.location == NSNotFound ? 0 : NSMaxRange(tail)
    let gone = from < t.length && (from..<t.length).allSatisfy { t.textStorage!.attribute(.pmHidden, at: $0, effectiveRange: nil) != nil }
    if !gone { try equal(mine.count, theirs.count, "\(what): how many lines of \(t.string.debugDescription): \(mine.suffix(3)) \(theirs.suffix(2))") }
    for (a, b) in zip(editor.tables.grids, fresh.editor.tables.grids) {
      try equal(a.shape, b.shape, "\(what): table dimensions and words")
      // (heights added up in another order: the last digits differ)
      try expect(zip([a.frame.minX, a.frame.minY, a.frame.width, a.frame.height], [b.frame.minX, b.frame.minY, b.frame.width, b.frame.height]).allSatisfy { abs($0 - $1) < 1e-6 }, "\(what): table frame \(a.frame), \(b.frame)")
    }
    let a = t.textStorage!, b = fresh.t.textStorage!
    var i = 0
    while i < a.length {
      var r = NSRange(), s = NSRange()
      let whole = NSRange(location: 0, length: a.length)
      let x = look(a.attributes(at: i, longestEffectiveRange: &r, in: whole)), y = look(b.attributes(at: i, longestEffectiveRange: &s, in: whole))
      guard x == y else { throw Failure(what: "\(what): the look at \(i) of \(d.string.debugDescription)\n    got  \(x)\n    want \(y)") }
      i = min(NSMaxRange(r), NSMaxRange(s))
    }
  }
  /// The caret that shows isn't where the IME is told it is, or isn't as tall as it should be there.
  func strayCaret() -> String? {
    let v = input, at = v.selectedRange()
    guard at.length == 0, let i = v.subviews.first(where: { $0 is NSTextInsertionIndicator }), !i.isHidden else { return nil }
    let line = v.convert(window.convertFromScreen(v.firstRect(forCharacterRange: at, actualRange: nil)), from: nil), want = Caret.frame(line, v)
    // (told of nothing, or of a part, where the line is out of the window)
    guard line.height >= 17, v.visibleRect.insetBy(dx: 0, dy: 1).contains(NSPoint(x: line.midX, y: line.minY)), v.visibleRect.insetBy(dx: 0, dy: 1).contains(NSPoint(x: line.midX, y: line.maxY)) else { return nil }
    return abs(i.frame.minX - want.minX) < 1.5 && abs(i.frame.minY - want.minY) < 0.6 && i.frame.height == want.height ? nil : "the caret at \(at.location) is \(i.frame), not \(want) (line \(line))"
  }
  /// Every visual line: its box and its baseline (which glyph is its first depends on what was laid out before), to a millionth
  /// of a point: a line that was moved has added up other numbers than one laid out there. The baseline is that of the first
  /// glyph that shows: a hidden one is said to stand now here, now there.
  var rows: [String] {
    let l = t.layout
    l.ensureLayout(for: t.textContainer!)
    var out: [String] = [], g = 0
    while g < l.numberOfGlyphs {
      var r = NSRange()
      let f = l.lineFragmentRect(forGlyphAt: g, effectiveRange: &r)
      let shown = (g..<NSMaxRange(r)).first { l.propertyForGlyph(at: $0) != .null } ?? g
      out.append(([f.minX, f.minY, f.width, f.height, l.location(forGlyphAt: shown).y] as [CGFloat]).map { String(format: "%.6f", ($0 * 1e6).rounded() / 1e6 + 0) }.joined(separator: " ")) // (+ 0: no −0)
      g = NSMaxRange(r)
    }
    return out
  }
  private func look(_ a: [NSAttributedString.Key: Any]) -> NSDictionary {
    var a = a
    if let c = a[.attachment] as? NSTextAttachment { a[.attachment] = NSStringFromSize(c.attachmentCell?.cellSize() ?? .zero) }
    // (which unit is told by where it starts and ends; its number is only a name)
    if a[.pmUnit] != nil { a[.pmUnit] = 1 }
    return a as NSDictionary
  }
}

private let mixed = "# 标题\n\n甲 **乙丙** 丁 ~~戊~~ [己](https://e.com/a) `庚`\n8. 八\n9. 九\n  - 子\n- [ ] 任务\n\n| 甲 | 乙 |\n| --- | --- |\n| A2 | B2 |\n\n> 引用 **粗**\n```\n代码 **x**\n```\n尾👩🏽‍💻"

func registerEditorTests() {
  registerTableViewTests()
  check("undo: 20 characters, then the next run") {
    let r = Rig("")
    r.type(String(repeating: "a", count: 60))
    var left: [Int] = []
    while r.d.history.canUndo { r.undo(); left.append(r.d.text.length) }
    try equal(left, [40, 20, 0])
    for _ in left { r.redo() }
    try equal(r.d.text.length, 60)
    // a full run that ends in a full stop: its space still ends the sentence
    let q = Rig("")
    q.type(String(repeating: "a", count: 19) + ". b")
    q.undo()
    try equal(q.d.string, String(repeating: "a", count: 19) + ". ")
  }
  check("undo: 60 characters of 拼音, words never split") {
    let r = Rig("")
    for _ in 0..<20 { r.word("zhongguo", "中国人") }
    var left: [Int] = []
    while r.d.history.canUndo { r.undo(); left.append(r.d.text.length) }
    try equal(left, [42, 21, 0])
  }
  check("undo: a pause, composing not counted") {
    let r = Rig("")
    r.word("wo", "我")
    r.now += 1.7
    r.compose("ni")
    r.now += 5
    r.t.insertText("你", replacementRange: r.none)
    r.undo()
    try equal(r.d.string, "")
    r.word("wo", "我")
    r.now += 2.5
    r.word("ni", "你")
    r.undo()
    try equal(r.d.string, "我")
  }
  check("undo: sentences, ↩, delete after typing, a moved caret") {
    let r = Rig("")
    r.type("一句。二句")
    r.undo()
    try equal(r.d.string, "一句。")
    r.redo()
    r.key(#selector(NSResponder.insertNewline(_:)))
    r.type("三")
    r.undo(); try equal(r.d.string, "一句。二句\n")
    r.undo(); try equal(r.d.string, "一句。二句")
    r.key(#selector(NSResponder.deleteBackward(_:))); r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, "一句。")
    r.undo(); try equal(r.d.string, "一句。二句")
    let q = Rig("")
    q.type("ab"); q.key(#selector(NSResponder.moveLeft(_:))); q.type("c")
    try equal(q.d.string, "acb")
    q.undo(); try equal(q.d.string, "ab"); try equal(q.t.place.selection.location, 1)
    q.undo(); try equal(q.d.string, "")
    let e = Rig("")
    e.type("Hi. Yo")
    e.undo(); try equal(e.d.string, "Hi. ")
  }
  check("IME: nothing reaches the document before it is committed") {
    let r = Rig("甲 **乙丙** 丁", at: 6)
    r.compose("zhongwen")
    try equal(r.d.string, "甲 **乙丙** 丁"); try equal(r.d.revision, 0)
    r.t.insertText("中文", replacementRange: r.none)
    try equal(r.d.string, "甲 **乙丙中文** 丁"); try equal(r.t.place.selection.location, 8); try equal(r.d.revision, 1)
    try r.check("after 中文")
    r.undo()
    try equal(r.d.string, "甲 **乙丙** 丁"); try equal(r.t.place.selection.location, 6)
    try r.check("after ⌘Z")
  }
  check("IME: given up (emptied) leaves no step") {
    for text in ["", "- 上\n- \n尾", "8. 甲\n9. 乙", mixed] {
      let r = Rig(text, at: min(6, text.utf16.count))
      r.compose("shuru")
      r.t.setMarkedText("", selectedRange: NSRange(location: 0, length: 0), replacementRange: r.none)
      r.t.unmarkText()
      try equal(r.d.string, text); try expect(!r.d.history.canUndo, "an empty step in \(text.debugDescription)")
      try r.check("after Esc")
    }
  }
  check("IME: over a selection; ⌘Z while composing puts all of it back") {
    let r = Rig("甲乙丙", at: 0)
    r.go(1, 1)
    r.compose("ni")
    r.undo()
    try equal(r.d.string, "甲乙丙"); try equal(r.t.place.selection, NSRange(location: 1, length: 1)); try expect(!r.d.history.canUndo, "a step")
    try r.check("dropped")
    r.word("ni", "你")
    try equal(r.d.string, "甲你丙")
    r.undo()
    try equal(r.d.string, "甲乙丙"); try equal(r.t.place.selection, NSRange(location: 1, length: 1))
  }
  check("IME: emptied and begun again (微信输入法) stays one run; given up over a selection puts it back") {
    let r = Rig("", at: 0)
    for _ in 0..<8 {
      r.compose("w")
      r.t.setMarkedText("", selectedRange: NSRange(location: 0, length: 0), replacementRange: r.none)
      r.word("wo", "我")
    }
    r.undo()
    try equal(r.d.string, "")
    let table = "| 甲 | 乙 |\n| --- | --- |\n| A2 | B2 |"
    for text in ["甲乙丙", table] {
      let q = Rig(text)
      if text == table { q.editor.tables.go(CellPlace(table: 0, row: 1, column: 1)) } else { q.go(1, 1) }
      let was = q.input.selectedRange()
      q.compose("w")
      q.input.setMarkedText("", selectedRange: NSRange(location: 0, length: 0), replacementRange: q.none)
      try equal(q.d.string, text); try equal(q.input.selectedRange(), was); try expect(!q.d.history.canUndo, "a step")
      try equal(q.input.string.contains("w"), false)
      q.word("wo", "我")
      q.undo()
      try equal(q.d.string, text)
    }
  }
  check("IME: the keyboard goes elsewhere mid-word: what was typed is in the text, once") {
    let r = Rig("甲乙", at: 1)
    r.compose("hao")
    r.window.makeFirstResponder(nil)
    r.editor.finish()
    try equal(r.d.string, "甲hao乙"); try equal(r.t.string, "甲hao乙")
    r.window.makeFirstResponder(r.t)
    r.type("a")
    try r.check("typed on")
    // (AppKit may only drop the marking, telling nobody)
    let q = Rig("| 甲 | 乙 |\n| --- | --- |\n| A2 | B2 |")
    q.editor.tables.go(CellPlace(table: 0, row: 1, column: 1), all: false)
    q.cell.setSelectedRange(NSRange(location: 2, length: 0))
    q.compose("hao")
    q.window.makeFirstResponder(nil)
    q.editor.finish()
    try equal(q.d.string, "| 甲 | 乙 |\n| --- | --- |\n| A2 | B2hao |")
  }
  check("lists: ↩ goes on and renumbers in one step") {
    let r = Rig("8. 甲\n9. 乙\n10. 丙", at: 4)
    r.key(#selector(NSResponder.insertNewline(_:)))
    try equal(r.d.string, "8. 甲\n9. \n10. 乙\n11. 丙"); try equal(r.t.place.selection.location, 8)
    r.type("新")
    r.undo(); r.undo()
    try equal(r.d.string, "8. 甲\n9. 乙\n10. 丙"); try equal(r.t.place.selection.location, 4)
    r.redo()
    r.key(#selector(NSResponder.insertNewline(_:)))
    try equal(r.d.string, "8. 甲\n\n9. 乙\n10. 丙".replacingOccurrences(of: "\n\n9", with: "\n\n9"), "an empty item ends")
    try r.check("ended")
  }
  check("beside a table: a line of its own, the table untouched") {
    let table = "| 甲 | 乙 |\n| --- | --- |\n| A | B |"
    for (at, want) in [(0, "我\n\(table)"), (table.utf16.count, "\(table)\n我")] {
      let r = Rig(table, at: at)
      r.word("wo", "我")
      try equal(r.d.string, want)
      try r.check("at \(at)")
      r.undo()
      try equal(r.d.string, table)
      try expect(!r.d.history.canUndo, "one step")
    }
  }
  check("a cell and the body share one history") {
    let r = Rig("前\n| 甲 | 乙 |\n| --- | --- |\n| A2 | B2 |\n后")
    let start = r.d.string
    r.editor.tables.go(CellPlace(table: 2, row: 1, column: 1), all: false)
    try expect(r.window.firstResponder === r.cell, "the cell has no focus")
    r.cell.setSelectedRange(NSRange(location: 2, length: 0))
    r.word("zhong", "中|文")
    let one = start.replacingOccurrences(of: "B2", with: "B2中\\|文")
    try equal(r.d.string, one)
    r.editor.tables.tab(false)
    let two = one.replacingOccurrences(of: "文 |\n", with: "文 |\n|  |  |\n")
    try equal(r.d.string, two)
    try equal(r.cell.at, CellPlace(table: 2, row: 2, column: 0))
    r.editor.tables.out(two.utf16.count)
    r.word("ni", "你")
    let three = r.d.string
    try equal(three, two + "你")
    r.undo(); try equal(r.d.string, two)
    r.undo(); try equal(r.d.string, one); try equal(r.cell.at?.row, 1)
    r.undo(); try equal(r.d.string, start)
    for w in [one, two, three] { r.redo(); try equal(r.d.string, w) }
  }
  check("leaving a cell mid-word keeps it once, in its own cell") {
    let r = Rig("| 甲 | 乙 |\n| --- | --- |\n| A2 | B2 |")
    r.editor.tables.go(CellPlace(table: 0, row: 1, column: 0), all: false)
    r.cell.setSelectedRange(NSRange(location: 2, length: 0))
    r.compose("wen")
    r.editor.tables.go(CellPlace(table: 0, row: 1, column: 1))
    try equal(r.d.string, "| 甲 | 乙 |\n| --- | --- |\n| A2wen | B2 |")
    try equal(r.cell.at?.column, 1); try equal(r.cell.string, "B2")
  }
  // ---------- what the two architecture reviews found (2026-12-23), each once a way to lose or spoil words ----------
  check("another article in the same view: a cell being written in the last one is let go") {
    let r = Rig("| abc | x |\n| --- | --- |\n| A | B |")
    r.editor.tables.go(CellPlace(table: 0, row: 0, column: 0), all: false)
    r.cell.setSelectedRange(NSRange(location: 3, length: 0))
    let next = "|Q|hello|\n|---|---|\n|1|2|"
    r.editor.load(next)
    try expect(r.window.firstResponder === r.t, "the keyboard stays in a cell of the last article")
    try expect(r.editor.tables.active == nil && r.cell.superview == nil, "the cell is still there")
    r.cell.insertText("x", replacementRange: r.none)
    try equal(r.d.string, next)
  }
  check("a cell: the last one without a closing pipe, emptied and written again") {
    for tail in ["", "\n正文"] {
      let r = Rig("|甲|乙|\n|---|---|\n|A|B" + tail)
      r.editor.tables.go(CellPlace(table: 0, row: 1, column: 1))
      r.key(#selector(NSResponder.deleteBackward(_:)))
      try expect(r.d.string.hasSuffix(tail) && r.cell.at == CellPlace(table: 0, row: 1, column: 1) && r.cell.string == "", "emptied: \(r.d.string.debugDescription)")
      r.type("X")
      let line = r.d.string.components(separatedBy: "\n")[2]
      try equal(cellSpans(line as NSString).map { (line as NSString).substring(with: $0.words) }, ["A", "X"])
      try expect(r.d.string.hasSuffix(tail), "after it: \(r.d.string.debugDescription)")
      while r.d.history.canUndo { r.undo() }
      try equal(r.d.string, "|甲|乙|\n|---|---|\n|A|B" + tail)
    }
  }
  check("a cell: English with its spaces, backslashes, backticks, pipes; its neighbours stay") {
    for (words, reads) in [("hello world  again ", "hello world  again "), ("a\\", "a\\"), ("a\\b", "a\\b"), ("`", "`"), ("`x|y` z", "`x|y` z"), ("a`b", "a`b"), ("a | b", "a | b"), ("\\|", "\\|"), (" x", " x"), ("<br>`", "\n`"), ("`<br>`", "`\n`")] {
      for table in ["| 甲 | 乙 |\n| --- | --- |\n| A | B |", "|甲|乙|\n|---|---|\n|A|B|", "|甲|乙|\n|---|---|\n|A|`B` c|", "|甲|乙|\n|---|---|\n|A|B"] {
        for c in 0...1 {
          let r = Rig(table)
          let kept = cellSpans(table.components(separatedBy: "\n")[2] as NSString)
          let other = (table.components(separatedBy: "\n")[2] as NSString).substring(with: kept[1 - c].words)
          r.editor.tables.go(CellPlace(table: 0, row: 1, column: c))
          r.type(words)
          let line = r.d.string.components(separatedBy: "\n")[2] as NSString
          let spans = cellSpans(line)
          let what = "\(words.debugDescription) into column \(c) of \(table.debugDescription): \(line)"
          try equal(spans.count, 2, what)
          try equal(line.substring(with: spans[1 - c].words), other, what)
          if !words.contains("<br>") { try equal(r.cell.string, reads, what) }
          try equal(CellText(line.substring(with: spans[c].words)).words.trimmingCharacters(in: .whitespaces), reads.trimmingCharacters(in: .whitespaces), what)
          try equal(r.d.parsed.blocks.filter { $0.kind == .table }.count, 1, what)
          while r.d.history.canUndo { r.undo() }
          try equal(r.d.string, table, what)
        }
      }
    }
  }
  check("a cell: after ⌘Z the next letter goes where the caret was, spaces and all") {
    let r = Rig("| 甲 | 乙 |\n| --- | --- |\n| A | B |")
    r.editor.tables.go(CellPlace(table: 0, row: 1, column: 0))
    r.type("hello ")
    r.now += 5
    r.type("world")
    r.undo()
    r.type("x")
    try equal(r.d.string, "| 甲 | 乙 |\n| --- | --- |\n| hello x | B |")
  }
  check("a row short of cells: the missing one is written where it is drawn") {
    for (row, want) in [("|A|B|", "|A|B| X |"), ("|A|B", "|A|B| X |"), ("|A|B  ", "|A|B  | X |"), ("|A|", "|A|  | X |")] {
      let r = Rig("|甲|乙|丙|\n|---|---|---|\n\(row)\n后")
      r.editor.tables.go(CellPlace(table: 0, row: 1, column: 2))
      try equal(r.cell.at?.column, 2)
      r.type("X")
      try equal(r.d.string, "|甲|乙|丙|\n|---|---|---|\n\(want)\n后")
      r.undo()
      try equal(r.d.string, "|甲|乙|丙|\n|---|---|---|\n\(row)\n后")
    }
  }
  check("read only rejects custom body edits") {
    let r = Rig("甲", at: 1)
    r.t.isEditable = false
    r.t.insertNewline(nil)
    r.t.deleteBackward(nil)
    try equal(r.d.string, "甲")
  }
  check("freeze settles confirmed text, rejects edits of body and cell, leaves responder") {
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    for cell in [false, true] {
      let r = Rig(cell ? "|甲|乙|\n|---|---|\n|A|B|" : "甲", at: 0)
      r.t.board = board
      r.cell.board = board
      if cell { r.editor.tables.go(CellPlace(table: 0, row: 1, column: 1)) }
      r.type("X")
      r.compose("ni")
      let responder = r.window.firstResponder
      try expect(r.editor.freeze(), "freeze")
      let text = r.d.string, rev = r.d.revision
      let input = r.input
      try expect(r.window.firstResponder === responder, "focus moved")
      try expect(!input.shouldChangeText(in: input.selectedRange(), replacementString: "Z"), "system change accepted")
      input.insertText("Z", replacementRange: r.none)
      input.setMarkedText("zhong", selectedRange: NSRange(location: 0, length: 0), replacementRange: r.none)
      input.deleteBackward(nil)
      input.insertNewline(nil)
      input.insertTab(nil)
      input.insertBacktab(nil)
      input.paste(nil)
      input.pasteAsPlainText(nil)
      input.cut(nil)
      try expect(!input.performDragOperation(Drop(board)), "drop accepted")
      if cell { r.cell.undo(nil); r.cell.redo(nil) } else { r.t.undo(nil); r.t.redo(nil) }
      try equal(r.d.string, text)
      try equal(r.d.revision, rev)
      try expect(!input.hasMarkedText(), "marked text appeared")
      try expect(r.window.firstResponder === responder, "focus moved")
      r.editor.frozen = false
      r.type("Z")
      try expect(r.d.string != text, "thaw did not restore editing")
    }
  }
  check("due follows confirmed revision, blur, freeze and read-only") {
    let r = Rig("甲", at: 1)
    var calls = 0
    r.editor.due = { calls += 1 }
    r.type("X")
    r.type("Y")
    try equal(calls, 0)
    r.editor.saveDue()
    try equal(calls, 1)
    try expect(r.editor.freeze(), "freeze")
    r.editor.saveDue()
    try equal(calls, 1)
    r.editor.frozen = false
    r.editor.readOnly = true
    r.type("Z")
    r.editor.saveDue()
    try equal(calls, 1)
    try equal(r.d.string, "甲XY")
  }
  check("due restarts at 0.6 seconds and immediately on window blur") {
    let r = Rig("甲", at: 1)
    var calls = 0
    r.editor.due = { calls += 1 }
    r.type("X")
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    r.type("Y")
    RunLoop.main.run(until: Date().addingTimeInterval(0.4))
    try equal(calls, 0)
    RunLoop.main.run(until: Date().addingTimeInterval(0.3))
    try equal(calls, 1)
    r.type("Z")
    NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: r.window)
    try equal(calls, 2)
    try expect(r.editor.freeze(), "freeze")
    NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: r.window)
    try equal(calls, 2)
  }
  check("bridge only changes the current open and adopts without undo reset") {
    let parent = NSView(frame: NSRect(x: 0, y: 0, width: 700, height: 500))
    let web = NSView(frame: parent.bounds)
    parent.addSubview(web)
    guard let pointer = editorAttach(Unmanaged.passUnretained(web).toOpaque(), { _ in }, { _ in }, { _, _, _ in }, { _, _, _, _, _ in }, {}) else { throw Failure(what: "attach") }
    let h = Unmanaged<EditorHost>.fromOpaque(pointer).takeRetainedValue()
    defer { h.removeFromSuperview() }
    let a = Array("甲".utf8), b = Array("乙".utf8)
    try expect(a.withUnsafeBufferPointer { editorLoad(pointer, 1, 0, $0.baseAddress!, $0.count, false, 1, nil, 0, false, nil, 0, 0) }, "first load")
    try expect(!b.withUnsafeBufferPointer { editorLoad(pointer, 2, 1, $0.baseAddress!, $0.count, false, -1, nil, 0, false, nil, 0, 0) }, "unfrozen load")
    editorFrame(pointer, 1, 0, 0, 300, 200)
    editorFrame(pointer, 2, 0, 0, 0, 0)
    try expect(!h.away, "stale frame hid current")
    h.editor.text.insertText("X", replacementRange: NSRange(location: NSNotFound, length: 0))
    try expect(h.editor.document.history.canUndo, "typed undo")
    h.covered = true
    _ = editorCover(pointer, 2, false)
    try expect(h.covered, "stale cover")
    try expect(!editorFocus(pointer, 2, true), "stale focus")
    // covered: it stays until the page has its picture up, and gives another one while it is hidden
    _ = editorCover(pointer, 1, false)
    func picture() -> NSBitmapImageRep? {
      guard let s = editorCover(pointer, 1, true) else { return nil }
      defer { editorFree(s) }
      return Data(base64Encoded: String(cString: s)).flatMap(NSBitmapImageRep.init(data:))
    }
    func inked(_ p: NSBitmapImageRep?) -> Bool { p.map { p in (0..<p.pixelsHigh).contains { y in (0..<p.pixelsWide).contains { x in (p.colorAt(x: x, y: y)?.alphaComponent ?? 0) > 0.5 } } } == true }
    try expect(inked(picture()) && !h.isHidden, "a picture, still there")
    editorHide(pointer, 1)
    try expect(h.isHidden && inked(picture()) && h.isHidden, "hidden, another picture")
    _ = editorCover(pointer, 1, false)
    editorHide(pointer, 1)
    try expect(!h.isHidden, "a late word hid what is back")
    editorForget(pointer, 2)
    try equal(h.editor.document.string, "甲X")
    try expect(editorAdopt(pointer, 3, 1), "adopt")
    try expect(!h.covered && h.held == nil && h.gave == nil, "adopt kept cover")
    try expect(h.editor.document.history.canUndo, "adopt cleared undo")
    editorPark(pointer, 3)
    editorFrame(pointer, 3, 0, 0, 400, 400)
    try expect(h.away, "parked frame returned")
    try expect(b.withUnsafeBufferPointer { editorLoad(pointer, 4, 3, $0.baseAddress!, $0.count, true, -1, nil, 0, false, nil, 0, 0) }, "frozen load")
    try equal(h.editor.document.string, "乙")
    try expect(!h.editor.document.history.canUndo && !h.editor.text.isEditable, "load history or read-only")
    editorForget(pointer, 4)
    try equal(h.editor.document.string, "")
    try equal(h.open, 0)
  }
  check("menu commands while composing: what stands is taken first") {
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    for (name, run) in [("paste", { (r: Rig) in r.t.paste(nil) }), ("cut", { $0.t.cut(nil) }), ("select all", { $0.t.selectAll(nil) }), ("⌫", { $0.t.doCommand(by: #selector(NSResponder.deleteBackward(_:))) }), ("↩", { $0.t.doCommand(by: #selector(NSResponder.insertNewline(_:))) })] {
      let r = Rig("甲", at: 1)
      r.t.board = board
      r.compose("zhongwen")
      board.clearContents(); board.setString("贴", forType: .string)
      run(r)
      let want = ["paste": "甲zhongwen贴", "⌫": "甲zhongwe", "↩": "甲zhongwen\n"][name] ?? "甲zhongwen"
      try equal(r.d.string, want, name)
      try r.check(name)
    }
  }
  check("one system edit around a table leaves the table") {
    let table = "| 甲 | 乙 |\n| --- | --- |\n| A | B |"
    let r = Rig("甲\n\(table)\n乙")
    let s = r.t.textStorage!
    r.t.shouldChangeText(in: NSRange(location: 0, length: s.length), replacementString: nil)
    s.replaceCharacters(in: NSRange(location: 0, length: 1), with: "丁")
    s.replaceCharacters(in: NSRange(location: s.length - 1, length: 1), with: "戊己")
    r.t.didChangeText()
    try equal(r.d.string, "丁\n\(table)\n戊己")
    try r.check("both sides")
  }
  check("beside a table: given up is as if never begun; deleting never joins a line to it") {
    let table = "| 甲 | 乙 |\n| --- | --- |\n| A | B |"
    for at in [0, table.utf16.count] {
      let r = Rig(table, at: at)
      let was = r.d.revision
      r.compose("wo")
      r.undo()
      try equal(r.d.string, table); try equal(r.d.revision, was); try expect(!r.d.history.canUndo, "a step is left")
      try equal(r.t.place.selection.location, at)
      try r.check("given up at \(at)")
    }
    let all = "前\n\(table)\n后"
    let end = (all as NSString).range(of: "\n后").location
    var r = Rig(all, at: end + 1)
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, all); try equal(r.t.place.selection.location, end)
    r = Rig(all, at: 1)
    r.key(#selector(NSResponder.deleteForward(_:)))
    try equal(r.d.string, all)
    r = Rig(all); r.go(0, 2)
    r.type("新")
    try equal(r.d.string, "新\n\(table)\n后")
    for (at, key) in [(end + 1, "deleteWordBackward:"), (1, "deleteWordForward:")] {
      r = Rig(all, at: at)
      r.key(Selector(key))
      try equal(r.d.string, all, key)
    }
    r = Rig("前\n\(table)\n\n后", at: end + 1)
    r.key(#selector(NSResponder.deleteBackward(_:)))
    try equal(r.d.string, all, "an empty line under it goes")
  }
  check("the same letter written another way, half an emoji: no unit is lost") {
    let r = Rig("e\u{301}x", at: 0)
    r.d.edit(TextEdit(range: NSRange(location: 0, length: 2), text: "\u{E9}", selection: NSRange(location: 1, length: 0)), .other, before: r.t.place)
    try equal(Array(r.d.string.utf16), Array("\u{E9}x".utf16))
    try equal(Array(r.t.string.utf16), Array("\u{E9}x".utf16))
    let e = Rig("a😀b")
    e.go(1, 2)
    e.type("😁")
    e.undo()
    try equal(e.t.string, "a😀b")
    let q = Rig("| 甲 |\n| --- |\n| 😀 |")
    q.editor.tables.go(CellPlace(table: 0, row: 1, column: 0))
    q.type("😁")
    try equal(q.d.string, "| 甲 |\n| --- |\n| 😁 |")
  }
  check("a break in a cell is a step of its own; numbers inside a formula stay") {
    let r = Rig("| 甲 |\n| --- |\n| A |")
    r.editor.tables.go(CellPlace(table: 0, row: 1, column: 0))
    r.type("甲"); r.input.insertText("\n", replacementRange: r.none); r.type("乙")
    r.undo(); try equal(r.cell.string, "甲\n")
    r.undo(); try equal(r.cell.string, "甲")
    let m = Rig("", at: 0)
    m.d.edit(TextEdit(range: NSRange(), text: "$$\n1. a\n9. b\n$$", selection: NSRange()), .other, before: m.t.place)
    try equal(m.d.string, "$$\n1. a\n9. b\n$$")
  }
  for part in 0..<4 { check("random, in cells \(part + 1)/4: 240 × 60 inputs; only the cell written in changes") {
    let bits = ["a", "字", " ", "|", "\\", "`", "<br>", "\n", "*", "👩🏽‍💻", "é", "- ", "b"]
    let table = ["| 甲 | 乙 | 丙 |", "| --- | :-: | --- |", "| A2 | B2 | C2 |", "|A|`b|c`", "|a\\|b||", "| 1 | 2 | 3 | 4 |", "|x"]
    for seed in stride(from: part, to: 240, by: 4) {
      var g = Seeded(UInt64(seed + 1000))
      let r = Rig("前\n" + table.joined(separator: "\n") + (seed % 2 == 0 ? "\n后" : ""))
      let start = r.d.string
      var trail: [String] = [], refused: String?
      r.cell.log = { refused = $0 }
      func cellsNow() -> [[String]] { r.d.string.components(separatedBy: "\n").filter { $0.hasPrefix("|") }.map { l in cells(l as NSString).map { (l as NSString).substring(with: $0) } } }
      for _ in 0..<60 {
        r.now += Double.random(in: 0...1.2, using: &g)
        if r.cell.at == nil || Int.random(in: 0..<6, using: &g) == 0 {
          let c = CellPlace(table: 2, row: [0, 1, 2, 3, 4, 5].randomElement(using: &g)!, column: Int.random(in: 0..<4, using: &g))
          trail.append("go \(c.row),\(c.column)"); r.editor.tables.go(c, all: Bool.random(using: &g)); continue
        }
        let at = r.cell.at!, was = cellsNow(), i = at.row == 0 ? 0 : at.row + 1
        switch Int.random(in: 0..<10, using: &g) {
        case 0..<5: let s = bits.randomElement(using: &g)!; trail.append("type \(s.debugDescription)"); r.cell.insertText(s, replacementRange: r.none)
        case 5: trail.append("word"); r.word("wen", "文")
        case 6: trail.append("drop"); r.compose("wen"); r.undo()
        case 7: trail.append("⌫"); r.key(#selector(NSResponder.deleteBackward(_:)))
        case 8: trail.append("←"); r.key(#selector(NSResponder.moveLeft(_:)))
        default: trail.append("undo, redo"); r.undo(); r.redo(); continue
        }
        let now = cellsNow(), what = "seed \(seed) after \(trail.suffix(6)): \(r.d.string.debugDescription)"
        try expect(refused == nil, "\(refused ?? "") \(what)")
        try equal(now.count, was.count, what)
        for (y, row) in now.enumerated() {
          if y != i { try equal(row, was[y], what); continue }
          for (x, c) in row.enumerated() where x != at.column { if x < was[y].count { try equal(c, was[y][x], what) } else { try expect(c.allSatisfy(\.isWhitespace), what) } }
        }
        try expect(r.d.string.hasPrefix("前\n|") && r.d.string.hasSuffix(seed % 2 == 0 ? "\n后" : ""), what)
      }
      let end = r.d.string
      while r.d.history.canUndo { r.undo() }
      try equal(r.d.string, start, "seed \(seed): all undone")
      while r.d.history.canRedo { r.redo() }
      try equal(r.d.string, end, "seed \(seed): all redone")
    }
  } }
  for (kind, start) in [("the body", mixed + "\n\n    1. 字\n> [!note] 题\n> 里\n\n---\n # 一\n[ ] 二"), ("a cell", "| 甲 **乙** | `丙` 丁 |\n| --- | --- |\n| [戊](https://e.com) | 己 |")] {
    check("random runs in \(kind): letters typed one after the other stay in that order") {
      let bits = Array("ab字#-*+>.) [x]`~_|!$=:/（。").map(String.init) + ["1", "2", "- ", "1. ", "# ", "> ", "- [ ] ", "```", "---", "👩🏽‍💻"]
      let keys: [Selector] = ["moveLeft:", "moveRight:", "moveUp:", "moveDown:", "moveToBeginningOfLine:", "moveToBeginningOfLine:", "moveToEndOfLine:", "deleteBackward:", "deleteForward:"].map { Selector($0) }
      // (lists are numbered anew under the hand)
      func masked(_ s: String) -> String { s.replacingOccurrences(of: "[0-9]+", with: "0", options: .regularExpression) }
      var runs = 0
      for seed in 0..<25 { try autoreleasepool {
        var g = Seeded(UInt64(7000 + seed))
        let r = Rig(start, at: 0)
        for turn in 0..<40 {
          if kind == "the body" {
            if r.input !== r.t || Int.random(in: 0..<3, using: &g) == 0 { r.window.makeFirstResponder(r.t); r.go(r.d.parsed.starts.randomElement(using: &g)!) }
          } else if r.input !== r.cell || Int.random(in: 0..<4, using: &g) == 0 {
            r.editor.tables.go(CellPlace(table: 0, row: Int.random(in: 0...1, using: &g), column: Int.random(in: 0...1, using: &g)))
            r.cell.setSelectedRange(NSRange(location: Int.random(in: 0...r.cell.string.utf16.count, using: &g), length: 0))
          }
          switch Int.random(in: 0..<8, using: &g) { case 0: r.undo(); case 1: r.undo(); r.redo(); case 2: r.compose("wen"); r.undo(); case 3, 4: r.key(keys.randomElement(using: &g)!); default: break }
          let v = r.input
          if v.selectedRange().length > 0 { v.setSelectedRange(NSRange(location: v.selectedRange().location, length: 0)) }
          let was = r.d.string, at = v.selectedRange().location
          // (what becomes a table or a row of one is in it, the caret behind)
          func blocks() -> [Int] { [r.t.map.pieces.count] + r.t.map.tables.map(\.lines.count) }
          let had = blocks()
          var typed = ""
          for _ in 0..<Int.random(in: 2...5, using: &g) {
            let s = bits.randomElement(using: &g)!
            typed += s
            if Int.random(in: 0..<5, using: &g) == 0 { r.word("wen", s) } else { r.type(s) }
          }
          guard r.input === v, blocks() == had else { continue }
          let head = (v.string as NSString).substring(to: v.selectedRange().location)
          runs += 1
          try expect(masked(head).hasSuffix(masked(typed)), "seed \(seed), \(turn): \(typed.debugDescription) at \(at) of \(was.debugDescription)\n    → \(r.d.string.debugDescription)")
          // (words a cell can't be written with, a space at their ends stand only in it: its row may be higher)
          func asWritten() -> Bool { !r.editor.pending && (v !== r.cell || r.cell.string == r.cell.string.trimmingCharacters(in: .whitespaces)) }
          if turn % 8 == 0, asWritten() { try r.check("seed \(seed), \(turn)") }
        }
        r.window.makeFirstResponder(r.t)
        if !r.editor.pending { try r.check("seed \(seed)") }
      } }
      try expect(runs > 750, "only \(runs) runs")
    }
  }
  for part in 0..<4 { check("random \(part + 1)/4: 60 × 80 inputs, what shows as a fresh view would show it, all of it undone and redone") {
    let keys: [Selector] = ["moveLeft:", "moveRight:", "moveUp:", "moveDown:", "moveRightAndModifySelection:", "moveLeftAndModifySelection:", "moveDownAndModifySelection:", "moveToBeginningOfLine:", "moveToEndOfLine:"].map { Selector($0) }
    let edits: [Selector] = ["insertNewline:", "insertLineBreak:", "insertTab:", "insertBacktab:", "deleteBackward:", "deleteBackward:", "deleteForward:"].map { Selector($0) }
    let bits = ["a", " ", "*", "**", "`", "|", "[", "](u)", "#", "- ", "1. ", "~~", "。", "字", "👩🏽‍💻", "| x | y |", "> ", "---", "\t"]
    for seed in stride(from: part, to: 60, by: 4) {
      var g = Seeded(UInt64(seed))
      let r = Rig(seed % 3 == 0 ? "" : mixed)
      let start = r.d.string
      var trail: [String] = []
      for turn in 0..<80 {
        let n = Int.random(in: 0..<100, using: &g)
        r.now += Double.random(in: 0...1.2, using: &g)
        switch n {
        case 0..<30:
          let s = bits.randomElement(using: &g)!
          trail.append("type \(s)"); r.t.insertText(s, replacementRange: r.none)
        case 30..<45:
          trail.append("word"); r.word("wen", ["文", "文字"].randomElement(using: &g)!)
        case 45..<50:
          trail.append("compose, drop"); r.compose("wen"); r.undo()
        case 50..<70:
          let k = edits.randomElement(using: &g)!
          trail.append(NSStringFromSelector(k)); r.key(k)
        case 70..<76:
          let to = Int.random(in: 0...r.d.text.length, using: &g)
          trail.append("go \(to)"); r.go(to)
        case 76..<82: trail.append("undo"); r.undo()
        case 82..<85: trail.append("redo"); r.redo()
        default:
          let k = keys.randomElement(using: &g)!
          trail.append(NSStringFromSelector(k)); r.key(k)
        }
        if r.window.firstResponder !== r.t { r.window.makeFirstResponder(r.t) }
        // (a fresh view each time is the slow part: every input of some, now and then for the others)
        if seed % 6 != 0, turn % 16 != 0 { continue }
        do { try r.check("seed \(seed)") } catch let f as Failure { throw Failure(what: f.what + "\n    after \(trail.suffix(6))") }
      }
      while r.d.history.canRedo { r.redo() }
      let end = r.d.string
      while r.d.history.canUndo { r.undo() }
      try equal(r.d.string, start, "seed \(seed): all undone")
      while r.d.history.canRedo { r.redo() }
      try equal(r.d.string, end, "seed \(seed): all redone")
      try r.check("seed \(seed), redone")
    }
  } }
}
