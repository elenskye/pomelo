// The document's one undo history: every edit (typing, a table cell, list numbers, a format) goes through EditorDocument,
// which records what was replaced by what; nothing here knows a view. Where a run of typing is cut into steps is finer
// than Bear's on purpose (docs/requirements.md「文章「见字如面」」); shared/editor/history.ts is the same rules for the web box — change both.
// A step ends: around ↩; after 。！？!? and `. `; after a pause of 2 s (from the last write to the next key going down — an
// IME's first letter, so composing doesn't count); between typing and deleting; when the caret was moved; around everything
// that isn't typing; once it holds 20 visible characters. What an IME commits at once is never split.
import Foundation

/// Where the caret is, in the text: the body's selection, or one table cell's.
struct Place: Equatable {
  /// In the source text (a cell's: the ends of what is picked in it, in the source too).
  var selection: NSRange
  /// The end that moves is the lower one.
  var backward = false
  var cell: CellPlace?
}
/// A cell, found again from the text: the table that starts at this offset, then its row (the head is 0) and column.
struct CellPlace: Equatable {
  var table: Int
  var row: Int
  var column: Int
}

/// `old` at `at` became `new`; a step's changes apply in order.
struct Change: Equatable {
  var at: Int
  var old: String
  var new: String
}

struct Step {
  /// Its number: a run of typing stays one step.
  var id: Int
  var changes: [Change]
  var before: Place
  var after: Place
}

enum EditKind { case type, delete, other }

struct History {
  static let pause: TimeInterval = 2
  static let full = 20
  static let limit = 1000

  private(set) var past: [Step] = []
  private(set) var future: [Step] = []
  private var made = 0
  /// The run still being written: past.last while it is open.
  private var open: (kind: EditKind, count: Int, at: TimeInterval)?
  private var keyAt: TimeInterval?

  var canUndo: Bool { !past.isEmpty }
  var canRedo: Bool { !future.isEmpty }

  /// A key went down with nothing being composed: the next write began here.
  mutating func keyStart(_ now: TimeInterval) { keyAt = now }
  /// The caret was moved by hand (or anything else that ends the run).
  mutating func cut() { _ = stop() }

  mutating func record(_ changes: [Change], _ kind: EditKind, before: Place, after: Place, dot: Bool = false, now: TimeInterval) {
    let first = changes[0]
    let began = keyAt ?? now
    keyAt = nil
    future = []
    // (as it reads: a cell's break is written `<br>`)
    let seen = { (s: String) in after.cell == nil ? s : CellText(s).words }
    let written = seen(kind == .delete ? first.old : first.new)
    let newline = kind == .type && written.contains("\n")
    if let run = open, kind != .other, !newline, run.kind == kind, run.count < Self.full, began - run.at <= Self.pause, var last = past.last, last.after == before {
      last.changes = Self.joined(last.changes, changes)
      last.after = after
      past[past.count - 1] = last
      open = (kind, run.count + written.count, now)
    } else {
      made += 1
      past.append(Step(id: made, changes: changes, before: before, after: after))
      if past.count > Self.limit { past.removeFirst() }
      open = kind == .other || newline ? nil : (kind, written.count, now)
    }
    if kind == .type, ends(first, dot: dot) { open = nil }
  }

  /// The run ends with what was just written: 。！？!? or the space of `. ` (`dot`: right before it).
  private func ends(_ c: Change, dot: Bool) -> Bool {
    guard let last = c.new.last else { return false }
    if "。！？!?".contains(last) { return true }
    return last == " " && (c.new.count > 1 ? c.new.hasSuffix(". ") : dot)
  }

  /// Typing on where the last change ended (or deleting back from where it began) grows it; else one more change.
  private static func joined(_ a: [Change], _ b: [Change]) -> [Change] {
    guard var last = a.last, let first = b.first else { return a + b }
    if first.old.isEmpty, first.at == last.at + last.new.utf16.count {
      last.new += first.new
    } else if first.new.isEmpty, last.new.isEmpty, first.at + first.old.utf16.count == last.at {
      last = Change(at: first.at, old: first.old + last.old, new: "")
    } else if first.new.isEmpty, last.new.isEmpty, first.at == last.at {
      last.old += first.old
    } else {
      return a + b
    }
    return a.dropLast() + [last] + b.dropFirst()
  }

  mutating func undo() -> Step? {
    guard let s = past.popLast() else { return stop() }
    future.append(s)
    _ = stop()
    return s
  }
  mutating func redo() -> Step? {
    guard let s = future.popLast() else { return stop() }
    past.append(s)
    _ = stop()
    return s
  }
  private mutating func stop() -> Step? {
    open = nil
    keyAt = nil
    return nil
  }

  mutating func clear() { self = History() }
}
