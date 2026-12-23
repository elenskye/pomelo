// What stands for a block in the view (an attachment each): the system may write back whatever it likes round them, the
// Markdown behind one is never lost, doubled or guessed at.
import AppKit

private let table = "| 甲 | 乙 |\n| --- | --- |\n| A | B |"
/// As a service or dictation does it: asks, changes the storage in one or more places, says it is done.
private func system(_ r: Rig, _ edits: [(NSRange, NSAttributedString)]) {
  let s = r.t.textStorage!
  r.t.shouldChangeText(in: NSRange(location: 0, length: s.length), replacementString: nil)
  for (at, with) in edits { s.replaceCharacters(in: at, with: with) }
  r.t.didChangeText()
}
private func plain(_ s: String) -> NSAttributedString { NSAttributedString(string: s) }

func registerRoomTests() {
  check("rooms: the selection written back as bare text: nothing is written, the table is shown again") {
    let text = "丁\n\(table)\n戊"
    let r = Rig(text), n = r.t.textStorage!.length
    system(r, [(NSRange(location: 0, length: n), plain("丁\n\u{FFFC}\n己"))])
    try equal(r.d.string, text)
    try expect(!r.d.history.canUndo, "a step is left")
    try r.check("restored")
    r.go(0)
    r.type("新")
    try equal(r.d.string, "新" + text)
  }
  check("rooms: a table drawn anew in another size is still that table") {
    let r = Rig("甲\n\(table)\n乙")
    r.editor.setFrameSize(NSSize(width: 160, height: 700))
    r.editor.setFrameSize(NSSize(width: 400, height: 700))
    let n = r.t.textStorage!.length
    system(r, [(NSRange(location: 0, length: 1), plain("丁")), (NSRange(location: n - 1, length: 1), plain("戊己"))])
    try equal(r.d.string, "丁\n\(table)\n戊己")
    r.undo()
    try equal(r.d.string, "甲\n\(table)\n乙")
    r.redo()
    try equal(r.d.string, "丁\n\(table)\n戊己")
    r.editor.setFrameSize(NSSize(width: 860, height: 700))
    try r.check("redone")
  }
  check("rooms: the character itself in the text is a character") {
    let text = "甲\u{FFFC}乙\n\(table)\n丙\u{FFFC}"
    let r = Rig(text)
    try r.check("shown")
    let n = r.t.textStorage!.length
    system(r, [(NSRange(location: 1, length: 1), plain("\u{FFFC}\u{FFFC}"))])
    try equal(r.d.string, "甲\u{FFFC}\u{FFFC}乙\n\(table)\n丙\u{FFFC}", "no table near: whatever is written")
    system(r, [(NSRange(location: 0, length: 1), plain("丁")), (NSRange(location: n, length: 1), plain("\u{FFFC}尾"))])
    try equal(r.d.string, "丁\u{FFFC}\u{FFFC}乙\n\(table)\n丙\u{FFFC}尾", "the table is there: the others are characters")
    try r.check("typed round")
    // bare text over all of it: which one is the table can't be told
    let was = r.d.string
    system(r, [(NSRange(location: 0, length: r.t.textStorage!.length), plain("丁\u{FFFC}乙\n\u{FFFC}\n丙"))])
    try equal(r.d.string, was)
    try r.check("restored")
  }
  check("rooms: a table written back twice, or gone with the words round it") {
    let text = "甲\n\(table)\n乙"
    let r = Rig(text), s = r.t.textStorage!
    let all = s.attributedSubstring(from: NSRange(location: 0, length: s.length))
    let twice = NSMutableAttributedString(attributedString: all)
    twice.append(plain("\n"))
    twice.append(all)
    system(r, [(NSRange(location: 0, length: s.length), twice)])
    try equal(r.d.string, text, "twice")
    try r.check("restored")
    system(r, [(NSRange(location: 0, length: r.t.textStorage!.length), plain("都换掉"))])
    try equal(r.d.string, "都换掉")
    r.undo()
    try equal(r.d.string, text)
  }
}
