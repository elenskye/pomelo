// Bridge/Tools.swift and the page's acts for it (Does.swift): what the bar, the menus and the suggestions say to the page, and
// what comes back from it.
import AppKit

private extension Bridge {
  /// As the page asks: an object; what is answered, as JSON.
  @discardableResult func act(_ open: UInt64, _ v: [String: Any]) throws -> String? {
    let d = Array(try JSONSerialization.data(withJSONObject: v))
    guard let s = editorDo(p, open, d, d.count) else { return nil }
    defer { editorFree(s) }
    return String(cString: s)
  }
  /// What the page was told last, of this kind.
  func told(_ kind: String) -> [String: Any]? {
    for s in said.reversed() where s.hasPrefix("opened ") {
      let json = s.drop { $0 != "{" }
      if let v = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any], v["kind"] as? String == kind { return v }
    }
    return nil
  }
  func show(_ text: String, at: Int, _ len: Int = 0) throws {
    try expect(load(1, text), "load")
    editorFrame(p, 1, 50, 60, 800, 600)
    h.editor.text.go(Place(selection: NSRange(location: at, length: len)))
  }
}

func registerToolsTests() {
  check("tools: the page dresses the bar and says where it is") {
    let b = Bridge()
    try b.show("甲乙丙", at: 1)
    let sizes = try JSONDecoder().decode([[Double]].self, from: Data(try b.act(1, ["act": "sizes"])!.utf8))
    try equal(sizes.count, FormatBar.sizes.count)
    try b.act(1, ["act": "dress", "icons": ["bold": "<svg/>"], "edges": ["1x1": "<svg/>"]])
    try equal(b.h.editor.bars.dress.icons.count, 1)
    try b.act(1, ["act": "bar", "mode": "always"])
    try expect(b.h.editor.bars.docked != nil && b.h.editor.contentInsets.bottom == 80, "no bar")
    // what links here is over the bar, not under it
    try b.act(1, ["act": "links", "items": [["module": "notes", "id": 3, "title": "一条", "date": "12-24"]]])
    try expect(b.h.editor.foot?.chips.first?.link == Backlink(module: "notes", id: 3, title: "一条", date: "12-24"), "no chip")
    try b.act(1, ["act": "bar", "mode": "none"])
    try expect(b.h.editor.bars.docked == nil && b.h.editor.contentInsets.bottom == 0, "the bar stays")
    // another article's
    try expect(try b.act(9, ["act": "sizes"]) == nil, "answered for one that isn't there")
  }
  check("tools: a short text with chips and the bar has the same room however often it is laid out") {
    for n in [1, 14, 17, 18, 19, 20, 22, 60] {
      let b = Bridge(), e = b.h.editor
      try b.show((1...n).map { "段 \($0)" }.joined(separator: "\n"), at: 1)
      try b.act(1, ["act": "bar", "mode": "always"])
      try b.act(1, ["act": "links", "items": [["module": "notes", "id": 3, "title": "一条", "date": "12-24"]]])
      let once = (e.contentInsets.bottom, e.text.frame.height, e.foot!.frame)
      for _ in 0..<4 { e.placeFoot(); e.fit() }
      try expect(once.0 == e.contentInsets.bottom && once.1 == e.text.frame.height && once.2 == e.foot!.frame, "\(n) lines: \(once) → \(e.contentInsets.bottom), \(e.text.frame.height), \(e.foot!.frame)")
      try expect(e.text.frame.maxY + e.contentInsets.bottom >= e.foot!.frame.maxY + 80, "\(n) lines: the chips end under the bar")
    }
  }
  check("tools: the last code block's language is told at once, stays through other articles, languages are asked for") {
    let b = Bridge(), e = b.h.editor
    try b.show("", at: 0)
    let kept = Array("\"py\"".utf8)
    editorLang(b.p, kept, kept.count)
    e.format(.codeBlock)
    try equal(e.document.string, "```py\n\n```")
    try expect(b.told("lang") == nil, "told what it was given")
    e.document.undo()
    b.h.window?.makeFirstResponder(e.text)
    for c in "```js" { e.text.insertText(String(c), replacementRange: NSRange(location: NSNotFound, length: 0)); RunLoop.main.run(until: Date().addingTimeInterval(0.004)) }
    try equal(b.told("suggest")?["what"] as? String, "lang")
    try equal(b.told("suggest")?["query"] as? String, "js")
    e.text.doCommand(by: #selector(NSResponder.insertNewline(_:)))
    try equal(e.document.string, "```js\n\n```")
    try equal(b.told("lang")?["to"] as? String, "js")
    // written, and gone to another article before the caret left the line
    try expect(b.load(2, "```js\na\n```\n尾", caret: 5), "loaded")
    e.text.insertText("x", replacementRange: NSRange(location: NSNotFound, length: 0))
    try expect(b.load(3, "尾", caret: 0), "loaded")
    try equal(b.told("lang")?["to"] as? String, "jsx")
    e.format(.codeBlock)
    try expect(e.document.string.hasPrefix("```jsx\n"), "the next one's: \(e.document.string)")
  }
  check("tools: a menu's row for the page says about which words, and what comes back goes there") {
    let b = Bridge()
    try b.show("甲乙丙丁", at: 1, 2)
    let e = b.h.editor
    for (a, name) in [(MenuAsk.clip, "clip"), (.link, "link"), (.icons, "icons"), (.siteIcons, "siteIcons")] {
      e.bars.menuAsked?(a)
      let t = b.told("ask")!
      try equal(t["what"] as? String, name)
      try equal(t["words"] as? String, "乙丙")
      try equal([t["from"] as? Int, t["to"] as? Int], [1, 3])
      let left = t["left"] as! Double, top = t["top"] as! Double, bottom = t["bottom"] as! Double
      try expect(left > 50 && left < 850 && top >= 60 && bottom > top && bottom < 200, "at \(left), \(top)–\(bottom)")
    }
    let rev = e.document.revision
    try equal(try b.act(1, ["act": "write", "from": 1, "to": 3, "rev": rev, "text": "新的字"]), "true")
    try equal(e.document.string, "甲新的字丁")
    e.text.undoManager?.undo()
    // asked at a text that isn't there any more
    let was = e.document.string
    try equal(try b.act(1, ["act": "write", "from": 1, "to": 3, "rev": rev - 1, "text": "别的"]), "false")
    try equal(try b.act(1, ["act": "write", "from": 1, "to": 99, "rev": e.document.revision, "text": "别的"]), "false")
    e.readOnly = true
    try equal(try b.act(1, ["act": "write", "from": 0, "to": 1, "rev": e.document.revision, "text": "别的"]), "false")
    try equal(e.document.string, was)
  }
  check("tools: which one was taken from the list is said, and whose text it is goes with a note set in") {
    let b = Bridge(), e = b.h.editor
    try b.show("", at: 0)
    b.h.window?.makeFirstResponder(e.text)
    for c in "[[测" { e.text.insertText(String(c), replacementRange: NSRange(location: NSNotFound, length: 0)); RunLoop.main.run(until: Date().addingTimeInterval(0.004)) }
    let no = b.told("suggest")!["no"] as! Int
    try b.act(1, ["act": "suggested", "no": no, "items": [["title": "测试", "mark": "articles", "insert": "测试", "id": 4], ["title": "测试", "mark": "articles", "insert": "测试", "id": 9]]])
    let down = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil, characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: 125)!
    let enter = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36)!
    try expect(e.bars.suggests.key(down) && e.bars.suggests.key(enter), "the list's keys")
    try equal(e.document.string, "[[测试]]")
    let t = b.told("picked")!
    try equal([t["to"] as? String, t["module"] as? String], ["测试", "articles"])
    try equal(t["id"] as? Int, 9)
    e.document.load("![[念念不忘/一条]]\n\n尾")
    e.text.drawings.article = 7
    try equal(e.text.renderKey(0..<1)?.article, 7)
  }
  check("tools: written into the cell it was asked in") {
    let b = Bridge(), text = "| 甲乙 | 丙 |\n| --- | --- |\n| 一 | 二 |"
    try b.show(text, at: 0)
    let e = b.h.editor
    e.text.go(Place(selection: NSRange(location: 2, length: 2), cell: CellPlace(table: 0, row: 0, column: 0)))
    e.bars.menuAsked?(.link)
    let t = b.told("ask")!
    try equal(t["words"] as? String, "甲乙")
    try equal(try b.act(1, ["act": "write", "from": 2, "to": 4, "rev": t["rev"] as! Int, "text": "[[题|甲乙]]"]), "true")
    try expect(e.document.string.contains("题") && e.document.parsed.blocks.count == 1 && e.tables.active?.place.column == 0, e.document.string)
  }
  check("tools: what comes back goes to the cell it was asked in, wherever one is by then") {
    let text = "| 甲乙 | 丙 |\n| --- | --- |\n| 一 | 二 |\n\n后"
    for to in [Place(selection: NSRange(location: text.utf16.count, length: 0)), Place(selection: NSRange(location: 26, length: 0), cell: CellPlace(table: 0, row: 1, column: 0))] {
      let b = Bridge(), e = b.h.editor
      try b.show(text, at: 0)
      e.text.go(Place(selection: NSRange(location: 2, length: 2), cell: CellPlace(table: 0, row: 0, column: 0)))
      e.bars.menuAsked?(.link)
      let rev = b.told("ask")!["rev"] as! Int
      e.text.go(to)
      try expect(e.text.caret.cell != CellPlace(table: 0, row: 0, column: 0) && e.document.revision == rev, "elsewhere")
      try equal(try b.act(1, ["act": "write", "from": 2, "to": 4, "rev": rev, "text": "[[题|甲乙]]"]), "true")
      try equal(e.document.string, text.replacingOccurrences(of: "甲乙", with: "[[题\\|甲乙]]"))
    }
    // words nobody asked about
    let b = Bridge(), e = b.h.editor
    try b.show(text, at: 0)
    e.text.go(Place(selection: NSRange(location: 2, length: 2), cell: CellPlace(table: 0, row: 0, column: 0)))
    e.bars.menuAsked?(.link)
    try equal(try b.act(1, ["act": "write", "from": 7, "to": 8, "rev": b.told("ask")!["rev"] as! Int, "text": "别的"]), "false")
    try equal(e.document.string, text)
  }
  check("tools: what is being composed goes in before anything is written, and moves the words on") {
    let b = Bridge(), e = b.h.editor
    func compose(_ s: String) { e.text.setMarkedText(s, selectedRange: NSRange(location: s.utf16.count, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0)) }
    try b.show("甲乙丙丁", at: 2, 1)
    e.bars.menuAsked?(.link)
    let t = b.told("ask")!
    e.text.go(Place(selection: NSRange(location: 0, length: 0)))
    compose("ni")
    try expect(e.pending && e.document.revision == t["rev"] as! Int, "not composing")
    try equal(try b.act(1, ["act": "write", "from": 2, "to": 3, "rev": t["rev"] as! Int, "text": "新"]), "false")
    try equal(e.document.string, "ni甲乙丙丁")
    // asked while composing: about the text with that in it
    e.text.go(Place(selection: NSRange(location: 0, length: 0)))
    compose("hao")
    e.bars.menuAsked?(.icons)
    let u = b.told("ask")!
    try equal([u["from"] as? Int, u["rev"] as? Int], [3, e.document.revision])
    try equal(try b.act(1, ["act": "write", "from": 3, "to": 3, "rev": u["rev"] as! Int, "text": "新"]), "true")
    try equal(e.document.string, "hao新ni甲乙丙丁")
  }
  check("tools: the bar over the words isn't in the picture of a box that was asked for") {
    func look(_ mode: String) throws -> Bridge {
      let b = Bridge()
      try b.show("甲乙丙丁\n\n戊己\n\n庚", at: 6, 2)
      try b.act(1, ["act": "bar", "mode": mode])
      b.window.makeFirstResponder(b.h.editor.text)
      b.h.editor.bars.now()
      return b
    }
    func cover(_ b: Bridge) -> String { let s = editorCover(b.p, 1, true)!; defer { editorFree(s) }; return String(cString: s) }
    func turn() { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
    let plain = cover(try look("none"))
    for ask in [MenuAsk.link, .clip] {
      let b = try look("select"), bars = b.h.editor.bars
      try expect(bars.floating != nil, "no bar to begin with")
      bars.menuAsked?(ask)
      try expect(bars.floating == nil, "\(ask): still there")
      turn()
      try expect(bars.floating == nil, "\(ask): there again before the box is")
      try equal(cover(b) == plain, true, "\(ask): it is in the picture")
      editorHide(b.p, 1)
      // (the box takes the keyboard, and gives it back once it is gone)
      _ = editorFocus(b.p, 1, false)
      turn()
      try equal(cover(b) == plain, true, "\(ask): in the next one")
      _ = editorCover(b.p, 1, false)
      turn()
      try expect(bars.floating == nil, "\(ask): there without the keyboard")
      _ = editorFocus(b.p, 1, true)
      turn()
      try expect(bars.floating != nil, "\(ask): it doesn't come back")
    }
    // one nobody asked for from here (a shortcut's): neither
    let b = try look("select")
    try equal(cover(b) == plain, true, "a box of the page's own")
    _ = editorCover(b.p, 1, false)
    turn()
    try expect(b.h.editor.bars.floating != nil, "it doesn't come back")
    // nothing came of it: with the next words selected
    b.h.editor.bars.menuAsked?(.link)
    b.h.editor.text.go(Place(selection: NSRange(location: 0, length: 2)))
    turn()
    try expect(b.h.editor.bars.floating != nil, "none for other words")
    // the one that is pinned stays
    let k = try look("always")
    k.h.editor.bars.menuAsked?(.link)
    turn()
    let with = cover(k)
    try expect(k.h.editor.bars.docked?.isHidden == false && with != plain, "the pinned one is gone")
  }
  check("tools: the page answers what it was asked last, and nobody else's") {
    let b = Bridge()
    try b.show("甲", at: 1)
    var got: [[String]] = []
    b.h.editor.bars.suggests.ask?(.link, "一") { got.append($0.map(\.insert)) }
    let first = b.told("suggest")!["no"] as! Int
    b.h.editor.bars.suggests.ask?(.tag, "工") { got.append($0.map(\.insert)) }
    let t = b.told("suggest")!
    try equal([t["what"] as? String, t["query"] as? String], ["tag", "工"])
    try b.act(1, ["act": "suggested", "no": first, "items": [["title": "旧", "insert": "旧"]]])
    try equal(got, [])
    try b.act(1, ["act": "suggested", "no": t["no"] as! Int, "items": [["title": "#工作", "mark": NSNull(), "insert": "工作"]]])
    try b.act(1, ["act": "suggested", "no": t["no"] as! Int, "items": [["title": "#工作", "insert": "工作"]]])
    try equal(got, [["工作"]])
    // another article came in between
    b.h.editor.bars.suggests.ask?(.link, "二") { got.append($0.map(\.insert)) }
    let late = b.told("suggest")!["no"] as! Int
    try expect(b.load(2, "乙"), "load")
    try b.act(2, ["act": "suggested", "no": late, "items": [["title": "迟", "insert": "迟"]]])
    try equal(got, [["工作"]])
  }
  check("tools: the page is told what the links name, once for each, and again when it is something else") {
    let b = Bridge(), e = b.h.editor
    func turn(_ s: TimeInterval) { RunLoop.main.run(until: Date().addingTimeInterval(s)) }
    func times() -> Int { said.filter { $0.contains("\"targets\"") }.count }
    let text = "# 看 [[ 甲 ]]\n**重 [[念念不忘/a|那条]]** [[甲]]\n![[念念不忘/不算]]\n\n| [[乙]] | [[丙\\|字]] |\n| --- | --- |\n\n`[[不是]]`\n末"
    try b.show(text, at: text.utf16.count)
    let first = try JSONDecoder().decode([String].self, from: Data(try b.act(1, ["act": "targets"])!.utf8))
    try equal(first, ["甲", "念念不忘/a", "乙", "丙|字"])
    turn(0.5)
    try equal(times(), 0, "it has them already")
    func type(_ s: String) { for c in s { e.text.insertText(String(c), replacementRange: NSRange(location: NSNotFound, length: 0)); turn(0.02) } }
    type(" [[丁]]")
    try equal(times(), 0, "not with every letter")
    turn(0.5)
    try equal(times(), 1, "once they stop")
    try equal(b.told("targets")?["to"] as? [String], first + ["丁"])
    type("别的字")
    turn(0.5)
    try equal(times(), 1, "the same ones")
    // another article: nothing is known of its links
    try b.act(1, ["act": "things", "things": [["to": "甲", "gone": true]]])
    try expect(e.text.drawings.linked("甲")?.gone == true, "told")
    turn(0.05)
    func ink() -> NSColor? { let s = e.text.textStorage!; return s.attribute(.foregroundColor, at: (s.string as NSString).range(of: "甲").location, effectiveRange: nil) as? NSColor }
    try equal(ink(), e.theme.muted, "grey")
    try expect(b.load(2, "头\n[[甲]]"), "load")
    try expect(e.text.drawings.links.isEmpty, "the last one's")
    try equal(ink(), e.theme.pomelo, "as if it were there")
    turn(0.5)
    try equal(b.told("targets")?["to"] as? [String], ["甲"])
  }
  check("tools: files let go of beside the text go in at the caret") {
    let b = Bridge()
    try b.show("头\n尾", at: 1)
    said = []
    func asked() -> [String] { said.filter { $0.hasPrefix("attach ") } }
    try b.act(1, ["act": "files", "paths": ["/tmp/编的 一.pdf", "二.pdf"]])
    try equal(asked().count, 1, "as if let go of in it")
    try expect(asked()[0].contains("一.pdf") && !asked()[0].contains("二.pdf"), "only what is somewhere: \(asked())")
    try b.act(1, ["act": "files", "paths": ["三.pdf"]])
    try b.act(1, ["act": "files"])
    b.h.editor.readOnly = true
    try b.act(1, ["act": "files", "paths": ["/tmp/编的 一.pdf"]])
    try equal(asked().count, 1, "only read, or nothing: not taken")
    try equal(b.h.editor.document.string, "头\n尾")
  }
  check("tools: the pin is the page's") {
    let b = Bridge()
    try b.show("甲", at: 1)
    b.h.editor.bars.asked?(.pin)
    try expect(b.told("pin") != nil, "not told")
  }
}
