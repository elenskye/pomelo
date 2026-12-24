// Which lines are folded, by where they start in the text; they go with their line through every edit. A line whose words
// change stays folded; one that is gone, or has nothing to hide any more, is dropped, and is folded again when undo (or redo)
// takes the text back to where it was. The next line that comes to stand in its place never inherits it.
import Foundation

struct Folding {
  /// In order.
  var at: [Int] = []

  /// What was dropped by going forward or back through a step, where it was on the other side of it.
  private struct Way: Hashable { var step: Int; var forward: Bool }
  private var gone: [Way: [Int]] = [:]
  /// The step being written: where the lines folded now were when it began.
  private var run: (step: Int, from: [Int: Int]) = (0, [:])

  init(at: [Int] = []) { self.at = at }

  /// `oldest`: the first step that can still be taken back.
  mutating func apply(_ step: TextStep, _ p: ParsedText, oldest: Int = 0) {
    switch step {
    case .nothing: break
    case .load: self = Folding()
    case .edit(let changes, let id):
      if run.step != id { run = (id, Dictionary(uniqueKeysWithValues: at.map { ($0, $0) })) }
      var from: [Int: Int] = [:], lost: [Int] = []
      for f in at {
        let was = run.from[f] ?? f
        if let to = Self.moved(f, changes, p) { from[to] = was } else { lost.append(was) }
      }
      if !lost.isEmpty { gone[Way(step: id, forward: true), default: []] += lost }
      run.from = from
      // (what was taken back before this can't be done again)
      gone = gone.filter { $0.key.forward && $0.key.step >= oldest }
      at = from.keys.sorted()
    case .back(let changes, let id): travel(changes, id, false, p)
    case .again(let changes, let id): travel(changes, id, true, p)
    }
  }
  private mutating func travel(_ changes: [Change], _ id: Int, _ forward: Bool, _ p: ParsedText) {
    run = (0, [:])
    var next = Set<Int>(), lost: [Int] = []
    for f in at { if let to = Self.moved(f, changes, p) { next.insert(to) } else { lost.append(f) } }
    if !lost.isEmpty { gone[Way(step: id, forward: forward)] = lost }
    for f in gone.removeValue(forKey: Way(step: id, forward: !forward)) ?? [] where Self.hidden(p, f) != nil { next.insert(f) }
    at = next.sorted()
  }

  /// Where the line that started at `f` starts after these, if it can still be folded.
  private static func moved(_ f: Int, _ changes: [Change], _ p: ParsedText) -> Int? {
    var f = f
    for c in changes { if let to = moved(f, c) { f = to } else { return nil } }
    return hidden(p, f) != nil ? f : nil
  }
  private static func moved(_ f: Int, _ c: Change) -> Int? {
    let old = c.old as NSString, new = c.new as NSString, end = c.at + old.length
    if f < c.at { return f }
    // it starts right behind the change
    if f >= end, f > c.at || old.length == 0 {
      let to = f + new.length - old.length
      if f > end { return to }
      let last = new.range(of: "\n", options: .backwards)
      if last.location != NSNotFound { return c.at + NSMaxRange(last) }
      // (the break before it is gone: where the change began, if a line does — else it is a part of the line before now,
      // and nothing starts there: `hidden`)
      return c.at
    }
    // in it: the same line of as many
    let before = old.substring(to: f - c.at)
    let k = before.utf16.lazy.filter { $0 == 10 }.count
    let lines = new.components(separatedBy: "\n")
    guard f == c.at || before.hasSuffix("\n"), lines.count == old.components(separatedBy: "\n").count else { return nil }
    return c.at + lines.prefix(k).reduce(0) { $0 + $1.utf16.count + 1 }
  }

  /// What the line that starts at `f` hides when folded.
  static func hidden(_ p: ParsedText, _ f: Int) -> NSRange? {
    guard f >= 0, f <= p.string.length else { return nil }
    let i = p.lineIndex(at: f)
    guard p.starts[i] == f, let lines = hiddenLines(p, i) else { return nil }
    let from = NSMaxRange(p.lineRange(i))
    return NSRange(location: from, length: NSMaxRange(p.lineRange(lines.upperBound - 1)) - from)
  }
  /// Those a selection has an end in. (Not one all of whose hidden words it takes up to the article's end.)
  func around(_ s: NSRange, _ p: ParsedText) -> [Int] {
    at.filter { f in
      guard let q = Self.hidden(p, f) else { return false }
      let a = s.location, b = NSMaxRange(s)
      if a > q.location, a <= NSMaxRange(q) { return true }
      return b > q.location && b <= NSMaxRange(q) && !(a <= q.location && b == p.string.length)
    }
  }
  /// Those `r` takes something out of.
  func across(_ r: NSRange, _ p: ParsedText) -> [Int] { at.filter { Self.hidden(p, $0).map { NSIntersectionRange($0, r).length > 0 } ?? false } }
}
