// What the system writes by itself (a service, dictation, the accessibility tools, a replacement for a range it names) and
// what comes while a hand is on the article: taken as it was meant or not at all, never guessed; where it isn't, the text,
// what is shown, the selection and the history are as they were before.
import AppKit

private let table = "| 甲 | 乙 |\n| --- | --- |\n| A | B |"
private let mark = "\u{FFFC}"
private func plain(_ s: String) -> NSAttributedString { NSAttributedString(string: s) }
/// As a service does it: asks, writes in one or more places (`at once`: told of in one go), may move the caret, says it is done.
private func system(_ r: Rig, _ edits: [(NSRange, NSAttributedString)], once: Bool = false, caret: Int? = nil) {
  let s = r.t.textStorage!
  r.t.shouldChangeText(in: NSRange(location: 0, length: s.length), replacementString: nil)
  if once { s.beginEditing() }
  for (at, with) in edits { s.replaceCharacters(in: at, with: with) }
  if once { s.endEditing() }
  if let caret { r.t.setSelectedRange(NSRange(location: min(caret, s.length), length: 0)) }
  r.t.didChangeText()
}
private func span(_ a: Int, _ n: Int) -> NSRange { NSRange(location: a, length: n) }
/// The text, the caret and the history are what they were; what is shown is what the text says.
private func untouched(_ r: Rig, _ what: String = "", _ run: () -> Void) throws {
  let text = r.d.string, place = r.input === r.cell ? r.cell.place : r.t.place, steps = (r.d.history.past.count, r.d.history.future.count)
  run()
  try equal(r.d.string, text, what)
  try equal(r.input === r.cell ? r.cell.place : r.t.place, place, what)
  try expect(steps == (r.d.history.past.count, r.d.history.future.count), "\(what): the history")
  try expect(!r.t.pending, "\(what): something is left")
  try r.check(what)
}

func registerSystemTests() {
  check("system: a range it names is the text's, whatever opens or is put in before it") {
    for (at, want) in [(NSRange(location: 3, length: 1), "a\n\(table)\nXbc"), (NSRange(location: 4, length: 1), "a\n\(table)\nXc"), (NSRange(location: 1, length: 1), "aX\n\(table)\nbc"), (NSRange(location: 5, length: 0), "a\n\(table)\nbXc")] {
      for caret in [2, 2 + table.utf16.count, 0] {
        let r = Rig("a\n\(table)\nbc", at: caret)
        r.t.insertText("X", replacementRange: at)
        try equal(r.d.string, want, "\(at), the caret at \(caret)")
        try r.check("\(at)")
        r.undo()
        try equal(r.d.string, "a\n\(table)\nbc")
        try equal(r.t.place.selection, NSRange(location: caret, length: 0))
        r.go(caret)
        r.t.setMarkedText("x", selectedRange: NSRange(location: 1, length: 0), replacementRange: at)
        r.t.insertText("X", replacementRange: r.none)
        try equal(r.d.string, want, "composed over \(at), the caret at \(caret)")
        try r.check("composed over \(at)")
      }
    }
    // the preview opens as the keyboard comes back
    let r = Rig("$$x$$\nabc", at: 2)
    r.window.makeFirstResponder(nil)
    r.t.showMarks()
    try equal(r.t.string, "\(mark)\nabc")
    r.window.makeFirstResponder(r.t)
    r.t.insertText("X", replacementRange: (r.t.string as NSString).range(of: "b"))
    try equal(r.d.string, "$$x$$\naXc")
    try r.check("behind a preview")
    // a range there isn't
    try untouched(r) { r.t.insertText("X", replacementRange: NSRange(location: 90, length: 2)) }
  }
  check("system: what it takes that must stay is put back, and is no step") {
    for (text, at) in [("a\n\(table)\nb", 1), ("a\n\(table)\nb", 3)] {
      let r = Rig(text, at: 0)
      try untouched(r, "the break at \(at)") { system(r, [(NSRange(location: at, length: 1), plain(""))]) }
      try equal(r.t.string, "a\n\(mark)\nb")
      r.type("前")
      try equal(r.d.string, "前" + text)
    }
    // the same over the same: only the caret is where it left it
    let r = Rig("a\n\(table)\nb", at: 0), n = r.t.length
    system(r, [(NSRange(location: 0, length: 1), plain("a")), (NSRange(location: n - 1, length: 1), plain("b"))], caret: 1)
    try equal(r.d.string, "a\n\(table)\nb")
    try expect(!r.d.history.canUndo && !r.t.pending && r.t.place.selection == NSRange(location: 1, length: 0), "\(r.t.place)")
    try r.check("the same")
  }
  check("system: the selection is the one from before it wrote, not taken or taken back") {
    let text = "丁\n\(table)\n乙"
    let r = Rig(text, at: 0)
    r.t.selectAll(nil)
    let n = r.t.length, before = r.t.place
    try untouched(r, "not taken") { system(r, [(NSRange(location: 0, length: n), plain("丁\n\(mark)\n后面"))], caret: 99) }
    system(r, [(NSRange(location: 0, length: n), plain("new"))], caret: 99)
    try equal(r.d.string, "new")
    r.undo()
    try equal(r.t.place, before)
    try r.check("taken back")
    // (a question nothing came of is forgotten)
    r.t.shouldChangeText(in: NSRange(location: 0, length: 1), replacementString: "x")
    r.go(1)
    r.t.textStorage!.replaceCharacters(in: NSRange(location: 0, length: 1), with: "戊")
    r.t.didChangeText()
    r.undo()
    try equal(r.t.place.selection, NSRange(location: 1, length: 0))
  }
}
