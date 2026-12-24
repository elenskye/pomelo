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
    try b.act(1, ["act": "bar", "mode": "always", "assist": true])
    try expect(b.h.editor.bars.docked != nil && b.h.editor.assistOn && b.h.editor.contentInsets.bottom == 80, "no bar")
    // what links here is over the bar, not under it
    try b.act(1, ["act": "links", "items": [["module": "notes", "id": 3, "title": "一条", "date": "12-24"]]])
    try expect(b.h.editor.foot?.chips.first?.link == Backlink(module: "notes", id: 3, title: "一条", date: "12-24"), "no chip")
    try b.act(1, ["act": "bar", "mode": "none", "assist": false])
    try expect(b.h.editor.bars.docked == nil && !b.h.editor.assistOn && b.h.editor.contentInsets.bottom == 0, "the bar stays")
    // another article's
    try expect(try b.act(9, ["act": "sizes"]) == nil, "answered for one that isn't there")
  }
  check("tools: a short text with chips and the bar has the same room however often it is laid out") {
    for n in [1, 14, 17, 18, 19, 20, 22, 60] {
      let b = Bridge(), e = b.h.editor
      try b.show((1...n).map { "段 \($0)" }.joined(separator: "\n"), at: 1)
      try b.act(1, ["act": "bar", "mode": "always", "assist": true])
      try b.act(1, ["act": "links", "items": [["module": "notes", "id": 3, "title": "一条", "date": "12-24"]]])
      let once = (e.contentInsets.bottom, e.text.frame.height, e.foot!.frame)
      for _ in 0..<4 { e.placeFoot(); e.fit() }
      try expect(once.0 == e.contentInsets.bottom && once.1 == e.text.frame.height && once.2 == e.foot!.frame, "\(n) lines: \(once) → \(e.contentInsets.bottom), \(e.text.frame.height), \(e.foot!.frame)")
      try expect(e.text.frame.maxY + e.contentInsets.bottom >= e.foot!.frame.maxY + 80, "\(n) lines: the chips end under the bar")
    }
  }
  check("tools: a menu's row for the page says about which words, and what comes back goes there") {
    let b = Bridge()
    try b.show("甲乙丙丁", at: 1, 2)
    let e = b.h.editor
    for (a, name) in [(MenuAsk.clip, "clip"), (.link, "link"), (.polish, "polish"), (.more, "more"), (.icons, "icons"), (.siteIcons, "siteIcons")] {
      e.bars.menuAsked?(a)
      let t = b.told("ask")!
      try equal(t["what"] as? String, name)
      try equal(t["words"] as? String, "乙丙")
      try equal([t["from"] as? Int, t["to"] as? Int], [1, 3])
      try equal((t["before"] as? String), a == .more ? "甲乙丙" : nil)
      try equal((t["after"] as? String), a == .more ? "丁" : nil)
      let left = t["left"] as! Double, top = t["top"] as! Double, bottom = t["bottom"] as! Double
      try expect(left > 50 && left < 850 && top >= 60 && bottom > top && bottom < 200, "at \(left), \(top)–\(bottom)")
    }
    let rev = e.document.revision
    try equal(try b.act(1, ["act": "write", "from": 1, "to": 3, "rev": rev, "text": "新的字", "pick": true]), "true")
    try equal(e.document.string, "甲新的字丁")
    try equal(e.text.caret.selection, NSRange(location: 1, length: 3))
    e.text.undoManager?.undo()
    // asked at a text that isn't there any more
    let was = e.document.string
    try equal(try b.act(1, ["act": "write", "from": 1, "to": 3, "rev": rev - 1, "text": "别的", "pick": false]), "false")
    try equal(try b.act(1, ["act": "write", "from": 1, "to": 99, "rev": e.document.revision, "text": "别的", "pick": false]), "false")
    e.readOnly = true
    try equal(try b.act(1, ["act": "write", "from": 0, "to": 1, "rev": e.document.revision, "text": "别的", "pick": false]), "false")
    try equal(e.document.string, was)
  }
  check("tools: written into the cell it was asked in") {
    let b = Bridge(), text = "| 甲乙 | 丙 |\n| --- | --- |\n| 一 | 二 |"
    try b.show(text, at: 0)
    let e = b.h.editor
    e.text.go(Place(selection: NSRange(location: 2, length: 2), cell: CellPlace(table: 0, row: 0, column: 0)))
    e.bars.menuAsked?(.link)
    let t = b.told("ask")!
    try equal(t["words"] as? String, "甲乙")
    try equal(try b.act(1, ["act": "write", "from": 2, "to": 4, "rev": t["rev"] as! Int, "text": "[[题|甲乙]]", "pick": false]), "true")
    try expect(e.document.string.contains("题") && e.document.parsed.blocks.count == 1 && e.tables.active?.place.column == 0, e.document.string)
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
  check("tools: the pin is the page's") {
    let b = Bridge()
    try b.show("甲", at: 1)
    b.h.editor.bars.asked?(.pin)
    try expect(b.told("pin") != nil, "not told")
  }
}
