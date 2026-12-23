// The article being written: the only copy of its Markdown that can be saved, its revision and its undo history. Views show
// it and hand it edits; what they show is rebuilt from it. What an IME is composing is not in it until it is committed.
import Foundation

/// How the text became what it is, for what a view keeps by place in it (its folds): the changes in the order they were
/// made (taking a step back they are its own, turned round), and which step they are.
enum TextStep {
  case nothing
  case edit([Change], Int)
  case back([Change], Int)
  case again([Change], Int)
  /// Another text.
  case load
}

protocol DocumentView: AnyObject {
  /// The text changed: `lines` are the new numbers of the lines parsed again (those outside only moved), `place` where the
  /// caret belongs now (nil: where it is).
  func documentChanged(_ lines: Range<Int>, place: Place?, by step: TextStep)
}

final class EditorDocument {
  private(set) var parsed: ParsedText
  private(set) var revision = 0
  var history = History()
  weak var view: DocumentView?
  /// Nothing may change it now (it is being saved to be left, or only read); the views refuse input themselves, this is for all else.
  var locked = false
  /// The tests turn it by hand.
  var clock: () -> TimeInterval = { ProcessInfo.processInfo.systemUptime }

  init(_ text: String) { parsed = ParsedText(text) }

  var text: NSString { parsed.string }
  var string: String { text as String }

  func keyStart() { history.keyStart(clock()) }

  /// One edit of the user's, `before` where the caret was. The ordered lists it touched are renumbered in the same step.
  func edit(_ e: TextEdit, _ kind: EditKind, before: Place, cell: CellPlace? = nil, backward: Bool = false) {
    guard !locked else { return }
    var changes = [Change(at: e.range.location, old: text.substring(with: e.range), new: e.text)]
    if same(changes[0].old, e.text) {
      history.cut()
      view?.documentChanged(0..<0, place: Place(selection: e.selection, backward: backward, cell: cell), by: .nothing)
      return
    }
    var lines = parsed.replace(e.range, with: e.text)
    var sel = e.selection
    // a cell's text is one line of its table: no list is touched
    let numbers = cell == nil ? renumbering(text, changed: NSRange(location: e.range.location, length: e.text.utf16.count)) { at in
      if case .math = self.parsed.lines[self.parsed.lineIndex(at: at)].kind { return true }
      return false
    } : []
    // (from the end, so the earlier ones' offsets hold; undone in the opposite order)
    for n in numbers.reversed() {
      changes.append(Change(at: n.range.location, old: text.substring(with: n.range), new: n.text))
      lines = replace(n.range, n.text, and: lines)
    }
    if !numbers.isEmpty {
      let a = moved(sel.location, by: numbers), b = moved(NSMaxRange(sel), by: numbers)
      sel = NSRange(location: a, length: b - a)
    }
    let after = Place(selection: sel, backward: backward, cell: cell)
    history.record(changes, kind, before: before, after: after, dot: e.range.location > 0 && text.character(at: e.range.location - 1) == 0x2E, now: clock())
    revision += 1
    view?.documentChanged(lines, place: after, by: .edit(changes, history.past.last?.id ?? 0))
  }

  func undo() { if !locked { travel(history.undo(), back: true) } }
  func redo() { if !locked { travel(history.redo(), back: false) } }

  private func travel(_ step: Step?, back: Bool) {
    guard let step else { return }
    var lines: Range<Int>?
    let changes = back ? step.changes.reversed().map { Change(at: $0.at, old: $0.new, new: $0.old) } : step.changes
    for c in changes { lines = replace(NSRange(location: c.at, length: c.old.utf16.count), c.new, and: lines) }
    revision += 1
    view?.documentChanged(lines ?? 0..<0, place: back ? step.before : step.after, by: back ? .back(changes, step.id) : .again(changes, step.id))
  }

  /// Another text altogether (another article, one changed outside): the history starts afresh.
  func load(_ text: String) {
    parsed = ParsedText(text)
    history.clear()
    revision += 1
    view?.documentChanged(0..<parsed.lines.count, place: Place(selection: NSRange(location: 0, length: 0)), by: .load)
  }

  /// One replacement; the lines parsed again, together with `before` (those of the step's earlier ones, counted as the lines
  /// were then: what comes after this one moves with how many lines it adds or takes).
  private func replace(_ r: NSRange, _ text: String, and before: Range<Int>?) -> Range<Int> {
    let count = parsed.lines.count
    let l = parsed.replace(r, with: text)
    guard let b = before else { return l }
    return min(b.lowerBound, l.lowerBound)..<max(l.upperBound, min(parsed.lines.count, b.upperBound + parsed.lines.count - count))
  }
}

extension EditorDocument {
  func edit(_ c: TableChange, before: Place) {
    guard !locked else { return }
    var changes: [Change] = []
    var lines: Range<Int>?
    for q in c.pieces.reversed() {
      let old = text.substring(with: q.range)
      if same(old, q.text) { continue }
      changes.append(Change(at: q.range.location, old: old, new: q.text))
      lines = replace(q.range, q.text, and: lines)
    }
    guard let lines else {
      history.cut()
      view?.documentChanged(0..<0, place: c.place, by: .nothing)
      return
    }
    history.record(changes, .other, before: before, after: c.place, now: clock())
    revision += 1
    view?.documentChanged(lines, place: c.place, by: .edit(changes, history.past.last?.id ?? 0))
  }
}
