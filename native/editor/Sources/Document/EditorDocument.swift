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

  /// One edit of the user's, `before` where the caret was. The ordered lists it touched are renumbered in the same step, Bear's
  /// marks stay at the ends of their lines.
  func edit(_ e: TextEdit, _ kind: EditKind, before: Place, cell: CellPlace? = nil, backward: Bool = false) {
    guard !locked else { return }
    let e = whole(e)
    var changes = [Change(at: e.range.location, old: text.substring(with: e.range), new: e.text)]
    if same(changes[0].old, e.text) {
      history.cut()
      view?.documentChanged(0..<0, place: Place(selection: e.selection, backward: backward, cell: cell), by: .nothing)
      return
    }
    let was = parsed
    var lines = parsed.replace(e.range, with: e.text)
    let dot = e.range.location > 0 && text.character(at: e.range.location - 1) == 0x2E
    let tails = tailsKept(was, [TableChange.Piece(range: e.range, text: e.text)], parsed)
    for t in tails.reversed() {
      changes.append(Change(at: t.range.location, old: text.substring(with: t.range), new: t.text))
      lines = replace(t.range, t.text, and: lines)
    }
    var sel = moved(e.selection, by: tails)
    // a cell's text is one line of its table: no list is touched
    let changed = moved(NSRange(location: e.range.location, length: e.text.utf16.count), by: tails)
    let numbers = cell == nil ? renumbering(text, changed: changed) { at in
      if case .math = self.parsed.lines[self.parsed.lineIndex(at: at)].kind { return true }
      return false
    }.filter { !inNumber($0.range, changed) } : []
    // (from the end, so the earlier ones' offsets hold; undone in the opposite order)
    for n in numbers.reversed() {
      changes.append(Change(at: n.range.location, old: text.substring(with: n.range), new: n.text))
      lines = replace(n.range, n.text, and: lines)
    }
    sel = moved(sel, by: numbers)
    let after = Place(selection: sel, backward: backward, cell: cell)
    history.record(changes, kind, before: before, after: after, dot: dot, now: clock())
    revision += 1
    view?.documentChanged(lines, place: after, by: .edit(changes, history.past.last?.id ?? 0))
  }

  /// Several places at once, one step (`pieces` in order, in the text as it is; `selection` in the text they make). Only the
  /// lists they touch are renumbered.
  func edit(_ pieces: [TableChange.Piece], selection: NSRange, before: Place) {
    guard !locked, !pieces.isEmpty else { return }
    let given = pieces, pieces = whole(given), was = parsed
    var changes: [Change] = [], lines: Range<Int>?, spots: [NSRange] = [], by = 0
    for q in pieces {
      spots.append(NSRange(location: q.range.location + by, length: q.text.utf16.count))
      by += q.text.utf16.count - q.range.length
    }
    func put(_ r: NSRange, _ s: String) {
      changes.append(Change(at: r.location, old: text.substring(with: r), new: s))
      lines = replace(r, s, and: lines)
    }
    for q in pieces.reversed() { put(q.range, q.text) }
    let tails = tailsKept(was, pieces, parsed)
    for t in tails.reversed() { put(t.range, t.text) }
    var sel = moved(carried(selection, given, pieces), by: tails)
    spots = spots.map { moved($0, by: tails) }
    for i in spots.indices.reversed() {
      let numbers = renumbering(text, changed: spots[i]) { at in
        if case .math = self.parsed.lines[self.parsed.lineIndex(at: at)].kind { return true }
        return false
      }.filter { n in !spots.contains { inNumber(n.range, $0) } }
      for n in numbers.reversed() { put(n.range, n.text) }
      sel = moved(sel, by: numbers)
      for j in 0..<i { spots[j] = moved(spots[j], by: numbers) }
    }
    let after = Place(selection: sel)
    history.record(changes, .other, before: before, after: after, now: clock())
    revision += 1
    view?.documentChanged(lines!, place: after, by: .edit(changes, history.past.last?.id ?? 0))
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

/// Where `new` differs from `old`, by lines: what stands between two such places was not written.
func rewritten(_ old: String, _ new: String) -> [TableChange.Piece] {
  let a = old.components(separatedBy: "\n"), b = new.components(separatedBy: "\n")
  // (unit by unit: Swift's == takes é for e and an accent)
  let diff = b.difference(from: a) { same($0, $1) }
  let gone = Set(diff.removals.map { if case .remove(let i, _, _) = $0 { return i }; return -1 }), come = Set(diff.insertions.map { if case .insert(let i, _, _) = $0 { return i }; return -1 })
  var out: [TableChange.Piece] = [], i = 0, j = 0, at = 0
  while i < a.count || j < b.count {
    if i < a.count, j < b.count, !gone.contains(i), !come.contains(j) { at += a[i].utf16.count + 1; i += 1; j += 1; continue }
    let from = at, x = i, y = j
    while gone.contains(i) { at += a[i].utf16.count + 1; i += 1 }
    while come.contains(j) { j += 1 }
    // whole lines with their breaks; at the very end the break before them
    var was = a[x..<i].map { $0 + "\n" }.joined(), now = b[y..<j].map { $0 + "\n" }.joined(), start = from
    if i == a.count {
      if !was.isEmpty { was.removeLast() }
      if !now.isEmpty { now.removeLast() }
      if x == i { now = "\n" + now; start -= 1 } else if y == j, x > 0 { was = "\n" + was; start -= 1 }
    }
    let (p, q) = common(was as NSString, now as NSString)
    out.append(.init(range: NSRange(location: start + p, length: was.utf16.count - p - q), text: (now as NSString).substring(with: NSRange(location: p, length: now.utf16.count - p - q))))
  }
  return out
}

// No half of a surrogate pair ever is in the text: laying one out may never end (TextKit's own doing), and it can't be saved. Whoever
// makes an edit goes by whole letters; this is for what comes from outside, and the last word.
extension NSString {
  /// `r` without an end between the halves of a pair: empty it goes before it, else it takes both.
  func whole(_ r: NSRange) -> NSRange {
    func cuts(_ i: Int) -> Bool { i > 0 && i < length && character(at: i) & 0xFC00 == 0xDC00 && character(at: i - 1) & 0xFC00 == 0xD800 }
    let a = cuts(r.location) ? r.location - 1 : r.location
    return NSRange(location: a, length: r.length == 0 ? 0 : NSMaxRange(r) + (cuts(NSMaxRange(r)) ? 1 : 0) - a)
  }
}
/// Each half that stands alone is a `�`.
func mended(_ s: String) -> String {
  let n = s as NSString
  var u = [unichar](repeating: 0, count: n.length)
  n.getCharacters(&u, range: NSRange(location: 0, length: n.length))
  return u.contains { $0 & 0xF800 == 0xD800 } ? String(decoding: u, as: UTF16.self) : s
}

extension EditorDocument {
  fileprivate func whole(_ e: TextEdit) -> TextEdit {
    let q = [TableChange.Piece(range: e.range, text: e.text)], w = whole(q)
    return TextEdit(range: w[0].range, text: w[0].text, selection: carried(e.selection, q, w))
  }
  /// (What stands between an empty pair of marks goes with them, whoever takes it out.)
  fileprivate func whole(_ pieces: [TableChange.Piece]) -> [TableChange.Piece] {
    var end = 0
    return pieces.map { q in
      let r = (q.text.isEmpty ? hollowed(parsed, q.range) : nil) ?? text.whole(q.range), a = max(end, r.location)
      end = max(a, NSMaxRange(r))
      return TableChange.Piece(range: NSRange(location: a, length: end - a), text: mended(q.text))
    }
  }
  /// A place in the text `pieces` would have made, in the one they make as `wider` ones.
  private func carried(_ at: Int, _ pieces: [TableChange.Piece], _ wider: [TableChange.Piece]) -> Int {
    var by = 0, now = 0, end = 0
    for (q, w) in zip(pieces, wider) {
      let n = w.text.utf16.count, from = q.range.location + by
      if at < from { return min(max(at - by, end), w.range.location) + now }
      if at <= from + n { return w.range.location + now + at - from }
      (by, now, end) = (by + n - q.range.length, now + n - w.range.length, NSMaxRange(w.range))
    }
    return max(at - by, end) + now
  }
  private func carried(_ r: NSRange, _ pieces: [TableChange.Piece], _ wider: [TableChange.Piece]) -> NSRange {
    let a = carried(r.location, pieces, wider)
    return NSRange(location: a, length: carried(NSMaxRange(r), pieces, wider) - a)
  }
  func edit(_ c: TableChange, before: Place) {
    guard !locked else { return }
    var c = c
    let given = c.pieces
    c.pieces = whole(given)
    c.place.selection = carried(c.place.selection, given, c.pieces)
    if let t = c.place.cell?.table { c.place.cell!.table = carried(t, given, c.pieces) }
    var changes: [Change] = []
    var lines: Range<Int>?
    let was = parsed
    for q in c.pieces.reversed() {
      let old = text.substring(with: q.range)
      if same(old, q.text) { continue }
      changes.append(Change(at: q.range.location, old: old, new: q.text))
      lines = replace(q.range, q.text, and: lines)
    }
    let tails = tailsKept(was, c.pieces, parsed)
    for t in tails.reversed() {
      changes.append(Change(at: t.range.location, old: text.substring(with: t.range), new: t.text))
      lines = replace(t.range, t.text, and: lines)
    }
    c.place.selection = moved(c.place.selection, by: tails)
    if let t = c.place.cell?.table { c.place.cell!.table = moved(t, by: tails) }
    let s = text.whole(c.place.selection), at = min(s.location, text.length)
    c.place.selection = NSRange(location: at, length: min(NSMaxRange(s), text.length) - at)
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
