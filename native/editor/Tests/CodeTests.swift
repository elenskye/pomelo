// Blocks of code: ↩ behind a first line writes the last one too (Document/Code.swift), the next one is in the last one's language
// (View/CodeLang.swift), languages are suggested, and the colours go with the language at once.
import AppKit

/// `|` is the caret.
private func open(_ s: String) -> Rig {
  let r = Rig(s.replacingOccurrences(of: "|", with: ""), at: 0)
  r.go((s as NSString).range(of: "|").location)
  return r
}
private func shown(_ r: Rig) -> String { (r.d.string as NSString).replacingCharacters(in: r.t.place.selection, with: "|") }
private func enter(_ r: Rig) { r.key(#selector(NSResponder.insertNewline(_:))) }

func registerCodeTests() {
  check("code: ↩ behind a new first line ends the block too, one step") {
    for (from, to) in [
      ("```|", "```\n|\n```"), ("甲\n```js|", "甲\n```js\n|\n```"), ("~~~|", "~~~\n|\n~~~"), ("````md|", "````md\n|\n````"), ("  ```js|", "  ```js\n|\n  ```"), ("\t~~~~|\n尾", "\t~~~~\n|\n\t~~~~\n尾"),
      ("```C++|", "```C++\n|\n```"), ("```js 标题|", "```js 标题\n|\n```"), ("```mermaid|", "```mermaid\n|\n```"),
      // what follows stays outside
      ("```|\n下面\n还有", "```\n|\n```\n下面\n还有"),
      // over and under others that are whole, or aren't
      ("```|\n\n```js\na\n```", "```\n|\n```\n\n```js\na\n```"), ("```js|\n\n```\na\n```\n\n```\nb\n```", "```js\n|\n```\n\n```\na\n```\n\n```\nb\n```"), ("```\na\n```\n```py|", "```\na\n```\n```py\n|\n```"),
      ("```|\n\n~~~\na\n~~~", "```\n|\n```\n\n~~~\na\n~~~"), ("```|\n\n````md\n```js\na\n```\n````", "```\n|\n```\n\n````md\n```js\na\n```\n````"), ("```sh|\n\n```js\na", "```sh\n|\n```\n\n```js\na"),
      // plain: a block that has its end, not the line's end, the last line, in code, in a quote, behind an item's mark
      ("```js|\na\n```", "```js\n|\na\n```"), ("```|\na\n```\n\n```js\nb\n```", "```\n|\na\n```\n\n```js\nb\n```"), ("```js|\na\n```\n\n```\nb\n```", "```js\n|\na\n```\n\n```\nb\n```"), ("```j|s", "```j\n|s"),
      ("```\na\n```|", "```\na\n```\n|"), ("````\n```|\n````", "````\n```\n|\n````"), ("> ```js|", "> ```js\n> |"), ("- ```js|", "- ```js\n- |"), ("``|", "``\n|"),
    ] {
      let r = open(from)
      enter(r)
      try equal(shown(r), to, from.debugDescription)
      try r.check(from.debugDescription)
      r.undo()
      try equal(shown(r), from, "\(from.debugDescription): one step back")
      r.redo()
      try equal(shown(r), to, "\(from.debugDescription): and again")
    }
    let r = open("```js|")
    r.key(#selector(NSResponder.insertLineBreak(_:)))
    try equal(shown(r), "```js\n|", "⇧↩")
    // typed, then written in
    let t = open("|")
    t.type("```js")
    enter(t)
    t.type("let a")
    try equal(shown(t), "```js\nlet a|\n```")
  }
  check("code: a new block is in the last one's language") {
    var said: [String] = []
    func start(_ s: String, last: String = "") -> Rig {
      let r = open(s)
      said = []
      r.t.lang.last = last
      r.t.lang.told = { said.append($0) }
      return r
    }
    // ↩, and leaving the line by any way
    var r = start("|\n尾")
    r.type("```js"); enter(r)
    try equal(said, ["js"], "↩")
    r.go(r.d.text.length); enter(r)
    r.type("```"); enter(r)
    try equal(shown(r), "```js\n\n```\n尾\n```js\n|\n```")
    r.undo()
    try equal(shown(r), "```js\n\n```\n尾\n```|", "what was there")
    try equal(said, ["js"], "told once")
    r = start("|\n尾"); r.type("~~~C++"); r.go(r.d.text.length)
    try equal(said, ["C++"], "as it is written")
    r = start("```js|\na\n```", last: "js"); r.type("x"); r.key(#selector(NSResponder.moveDown(_:)))
    try equal(said, ["jsx"], "changed")
    r = start("```js|\na\n```"); r.type("x"); r.window.makeFirstResponder(nil)
    try equal(said, ["jsx"], "the keyboard goes")
    // taken away: none
    r = start("```js|\na\n```", last: "js")
    for _ in 0..<2 { r.key(#selector(NSResponder.deleteBackward(_:))) }
    r.go(r.d.text.length)
    try equal(said, [""], "none")
    // not: a bare one left, a diagram, one only come by, one taken back, pasted, from outside, a line of code that looks so
    for (what, text, act) in [
      ("bare", "|\n尾", { $0.type("```") }), ("a diagram", "|\n尾", { $0.type("```mermaid") }), ("come by", "```py|\na\n```\n尾", { _ in }), ("undone", "```py|\na\n```\n尾", { $0.type("x"); $0.undo() }),
      ("redone", "```py|\na\n```\n尾", { $0.type("x"); $0.undo(); $0.redo() }), ("pasted", "```|\na\n```\n尾", { $0.t.board.clearContents(); $0.t.board.setString("py", forType: .string); $0.t.paste(nil) }),
      ("another article", "```|\na\n```\n尾", { $0.type("py"); $0.d.load("```rb\na\n```\n尾") }), ("in code", "~~~\n|\n~~~\n尾", { $0.type("```py") }), ("in a quote", "> |\n尾", { $0.type("```py") }),
    ] as [(String, String, (Rig) -> Void)] {
      r = start(text, last: "go"); act(r); r.go(r.d.text.length)
      try expect(said.isEmpty && r.t.lang.last == "go", "\(what): \(said)")
    }
    // the bar's: an empty one, words made one; never asked for nothing
    for (from, lang, to) in [
      ("|", "js", "```js\n|\n```"), ("甲|", "js", "```js\n甲|\n```"), ("| 尾", "js", "```js\n 尾|\n```"), ("|", "", "```\n|\n```"), ("|", "C++", "```C++\n|\n```"),
    ] {
      r = start(from, last: lang)
      r.editor.format(.codeBlock)
      try equal(shown(r), to, "\(from), \(lang)")
      r.undo()
      try equal(shown(r), from, "\(from), \(lang): undone")
    }
    r = start("|甲\n乙", last: "js")
    r.go(0, 3)
    r.editor.format(.codeBlock)
    try equal(r.d.string, "```js\n甲\n乙\n```")
    try equal(r.t.place.selection, NSRange(location: 9, length: 0), "at the end of the words, as without")
    r.undo()
    try expect(r.d.string == "甲\n乙" && r.t.place.selection == NSRange(location: 0, length: 3) && said.isEmpty, "undone")
    // what can't be one is none
    r.t.lang.last = "a b"
    try equal(r.t.lang.last, "")
  }
  check("code: the colours go with the language, the caret still in it") {
    for (what, end) in [("closed", "\n```\n尾"), ("open", ""), ("open, a line under it", "\nlet b = 2")] {
      let r = Rig("头\n```\nlet a = 1" + end, at: 5), theme = r.t.styler.theme
      r.drawing()
      func colour() -> NSColor? { r.t.textStorage!.attribute(.foregroundColor, at: (r.t.string as NSString).range(of: "let", options: .backwards).location, effectiveRange: nil) as? NSColor }
      r.settle()
      try equal(colour(), theme.text, "\(what): no language")
      r.type("swift"); r.settle()
      try equal(colour(), theme.tone[.keyword], "\(what): written")
      try r.check("\(what): written")
      for _ in 0..<5 { r.key(#selector(NSResponder.deleteBackward(_:))) }
      try equal(colour(), theme.text, "\(what): taken away, at once")
      try r.check("\(what): taken away")
      r.type("unknown"); r.settle()
      try equal(colour(), theme.text, "\(what): one nobody knows")
      try r.check("\(what): unknown")
      r.undo(); r.type("js"); r.settle()
      try r.check("\(what): another")
    }
    // the only line of an open one, written now
    let r = Rig("```js\n", at: 6)
    r.drawing()
    r.type("let a"); r.settle()
    try equal(r.t.textStorage!.attribute(.foregroundColor, at: 6, effectiveRange: nil) as? NSColor, r.t.styler.theme.tone[.keyword])
  }
  check("suggestions: a block's language") {
    var asked: [String] = []
    let known = ["python", "php", "perl", "js", "json"]
    func start(_ s: String, _ made: Rig? = nil) -> Rig {
      let r = made ?? open(s)
      asked = []
      r.editor.bars.suggests.ask = { kind, q, done in asked.append("\(kind) \(q)"); done(known.filter { $0.hasPrefix(q.lowercased()) }.map { Suggestion(title: $0, insert: $0) }) }
      turn()
      return r
    }
    func turn() { RunLoop.main.run(until: Date().addingTimeInterval(0.004)) }
    func type(_ r: Rig, _ s: String) { for c in s { r.type(String(c)); turn() } }
    func press(_ r: Rig, _ code: UInt16, _ s: String) {
      r.window.firstResponder!.keyDown(with: NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: r.window.windowNumber, context: nil, characters: s, charactersIgnoringModifiers: s, isARepeat: false, keyCode: code)!)
      turn()
    }
    func list(_ r: Rig) -> [String]? { r.editor.bars.suggests.list?.rows.map(\.title) }
    var r = start("|\n尾")
    type(r, "```")
    try expect(list(r) == nil && asked.isEmpty, "nothing for a bare one")
    type(r, "p")
    try equal(list(r), ["python", "php", "perl"])
    let l = r.editor.bars.suggests.list!, word = r.editor.rect(NSRange(location: r.t.map.display(3), length: 1), r.t)!
    try expect(l.frame.minY == (word.maxY + 4).rounded() && l.frame.minX == (word.minX - 4).rounded(), "under it: \(l.frame) \(word)")
    press(r, 125, "\u{F701}")
    press(r, 36, "\r")
    try equal(shown(r), "```php\n|\n```\n尾", "↩ goes on")
    try expect(list(r) == nil && r.t.lang.last == "php", "remembered")
    r.undo()
    try equal(shown(r), "```p|\n尾", "one step")
    // Tab only writes it; written in full ↩ is the text's
    r = start("|")
    type(r, "~~~js")
    try expect(list(r) == nil && asked == ["lang j", "lang js"], "it is all there: \(asked)")
    type(r, "o")
    press(r, 48, "\t")
    try equal(shown(r), "~~~json|", "Tab")
    try expect(list(r) == nil, "gone")
    press(r, 36, "\r")
    try equal(shown(r), "~~~json\n|\n~~~")
    // in a block that was there only the name; a click; Esc
    r = start("```|\na\n```")
    type(r, "PE")
    try equal(list(r), ["perl"], "whatever its case")
    press(r, 36, "\r")
    try equal(shown(r), "```perl|\na\n```")
    r = start("|")
    type(r, "```py")
    r.editor.bars.suggests.list!.picked!(r.editor.bars.suggests.list!.rows[0]); turn()
    try equal(shown(r), "```python\n|\n```", "clicked")
    r = start("|")
    type(r, "```p")
    press(r, 53, "\u{1b}")
    type(r, "y")
    try expect(list(r) == nil, "Esc")
    press(r, 36, "\r")
    try equal(shown(r), "```py\n|\n```")
    // elsewhere none: a last line, code, a title behind it, among the letters, a quote, a cell
    for s in ["```\na\n```|", "````\n```|\n````", "```js |", "```js 甲|", "```|son", "> ```|", "``|"] {
      r = start(s)
      type(r, "p")
      try expect(list(r) == nil && asked.isEmpty, "\(s.debugDescription): \(asked)")
    }
    r = start("", Rig("|  | 乙 |\n| --- | --- |", at: 0))
    r.t.go(Place(selection: NSRange(location: 2, length: 0), cell: CellPlace(table: 0, row: 0, column: 0))); turn()
    type(r, "```p")
    try expect(asked.isEmpty, "a cell: \(asked)")
  }
}
