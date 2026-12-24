// An hour of writing in one article, by a fixed seed: everything that can be done to it, one after the other, with what comes
// late from outside. After every step: no half letters, the selection in the text, and what the step had nothing to do with is
// there to the letter (`Touch`). Every hundred: a view made afresh from the text shows the same, and the hundred undone and
// done again are what they were. Then the same for minutes on end, the article closed and opened now and then: nothing of a
// closed one may stay alive.
// The daily checks run a little of it; `scripts/native.sh long` and `soak` all of it. A failure says its seed, its step and the
// last twelve; `native.sh long <seed> -every 1` looks after every step. Nothing goes by the clock: what is drawn is handed out
// by the seed too (`ByHand`), so a seed is the same run every time.
import AppKit

// MARK: what can be judged of a step

/// What a step may have changed; places are in the text before it.
private enum Touch {
  case nothing
  /// Nothing, or a line break at the text's end (↓ out of a table that ends it).
  case end
  /// All of the text is known.
  case whole(String)
  /// This much reads like this now (nil: something), all else stays.
  case put(NSRange, String?)
  /// Something at or beside this went, in one piece.
  case gone(NSRange)
  /// ↩, Tab: marks and spaces of these lines (and of the list they are in); `cut`: what was selected goes.
  case marks(NSRange, cut: Bool)
  /// Only these cells of the table that starts there.
  case cells(Int, (Int, Int) -> Bool)
  /// Rows of that table without words came or went (or it was left: a line under it).
  case rows(Int)
  /// Judged where it was done.
  case judged
}

private func lines(_ s: String) -> [String] { s.components(separatedBy: "\n") }
/// Without its number, a list's line.
private func numberless(_ s: String) -> String {
  let u = Array(s.utf16)
  var i = 0
  while i < u.count, u[i] == 32 || u[i] == 9 || u[i] == 62 { i += 1 }
  var j = i
  while j < u.count, u[j] >= 48, u[j] <= 57 { j += 1 }
  guard j > i, j < u.count, u[j] == 46 || u[j] == 41 else { return s }
  return String(decoding: u[..<i] + [35] + u[j...], as: UTF16.self)
}
/// Without what ↩ and Tab write at a line's start.
private func markless(_ s: String) -> String { String(numberless(s.trimmingCharacters(in: .whitespaces)).drop { " \t>#.)-*+".contains($0) }) }
/// A list goes on over it.
private func listy(_ s: String) -> Bool { s.first?.isWhitespace != false || s.first == ">" || !same(numberless(s), s) || ["- ", "* ", "+ "].contains { s.hasPrefix($0) } }
/// Letters only: no marks, numbers, white space.
private func letters(_ s: String) -> [UInt32] { String(s.unicodeScalars.filter { !$0.properties.isWhitespace }.map(Character.init)).replacingOccurrences(of: "<br>", with: "").unicodeScalars.filter { $0.properties.isAlphabetic && $0.properties.numericType == nil }.map(\.value) }
/// What line breaks, white space, numbers and pipes put in or taken out can't change.
private func bare(_ s: String) -> [UInt16] { s.utf16.filter { !($0 <= 32 || $0 == 0x7C || $0 == 0x3000 || $0 == 0xA0 || $0 >= 48 && $0 <= 57) } }
/// `long` is `short` with one piece put in.
private func onePiece(_ short: [UInt16], _ long: [UInt16]) -> Bool {
  guard long.count >= short.count else { return false }
  var a = 0, b = 0
  while a < short.count, short[a] == long[a] { a += 1 }
  while b < short.count - a, short[short.count - 1 - b] == long[long.count - 1 - b] { b += 1 }
  return a + b == short.count
}
/// The first `head` and the last `tail` lines are the same, but for the numbers (`plain`: what may differ) of the list that
/// reaches them.
private func outside(_ was: [String], _ now: [String], head: Int, tail: Int, _ plain: (String) -> String = numberless) -> String? {
  guard now.count >= head + tail else { return "lines are gone: \(was.count) → \(now.count), \(head) before and \(tail) behind should stay" }
  var list = true
  for i in stride(from: head - 1, through: 0, by: -1) {
    if !same(was[i], now[i]), !list || !same(plain(was[i]), plain(now[i])) { return "line \(i), not touched\n    was \(was[i].debugDescription)\n    now \(now[i].debugDescription)" }
    list = list && listy(was[i])
  }
  list = true
  for k in stride(from: tail, to: 0, by: -1) {
    let a = was[was.count - k], b = now[now.count - k]
    if !same(a, b), !list || !same(plain(a), plain(b)) { return "line \(was.count - k), not touched\n    was \(a.debugDescription)\n    now \(b.debugDescription)" }
    list = list && listy(a)
  }
  return nil
}
private func hash(_ s: NSString) -> Int {
  var u = [unichar](repeating: 0, count: s.length)
  s.getCharacters(&u, range: NSRange(location: 0, length: s.length))
  var h: UInt64 = 0xCBF2_9CE4_8422_2325
  for c in u { h = (h ^ UInt64(c)) &* 0x100_0000_01B3 }
  return Int(truncatingIfNeeded: h)
}

// MARK: what is drawn, when we say so

/// Everything asked is kept until it is handed out: late, or after whoever asked stopped waiting.
private final class ByHand: RenderSource {
  var lost: ((RenderKey) -> Void)?
  private var jobs: [(key: RenderKey, done: (Rendered) -> Void)] = []
  var isEmpty: Bool { jobs.isEmpty }
  var count: Int { jobs.count }
  func render(_ key: RenderKey, done: @escaping (Rendered) -> Void) { jobs.append((key, done)) }
  func hand(_ i: Int) {
    let j = jobs.remove(at: i)
    j.done(j.key.source.contains("坏") ? .failed("不行") : FakeRenderer.draw(j.key))
  }
  func lose() { if let k = jobs.last?.key { lost?(k) } }
}

// MARK: the articles

private let words = "柚子 果园 清晨 雾气 木桌 茶杯 远山 溪水 旧书 灯光 窗台 小路 云影 海风 石阶 纸页 铅笔 雨声 花架 院墙 竹椅 信封 钟楼 渡口 麦田 炉火 风铃 棋盘 帆布 月色".components(separatedBy: " ")
private let verbs = "慢慢靠近 轻轻落在 一直通向 悄悄绕过 正好对着 重新照亮 安静地等着 顺手收好 反复提到 刚刚离开".components(separatedBy: " ")
private struct Author {
  var g: Seeded
  mutating func rnd(_ n: Int) -> Int { Int.random(in: 0..<n, using: &g) }
  mutating func word() -> String { words[rnd(words.count)] }
  mutating func clause() -> String { word() + verbs[rnd(verbs.count)] + word() }
  mutating func sentence() -> String { "\(clause())，\(clause())\(rnd(3) == 0 ? "，\(clause())" : "")。" }
  mutating func styled() -> String {
    let w = word()
    return ["**\(w)**", "*\(w)*", "==\(w)==", "~~\(w)~~", "`code_\(rnd(99))`", "[\(w)](https://example.com/p/\(rnd(999)))", "#\(w)", "[[念念不忘/\(w)]]", "$x_\(rnd(9))$", "\\*\(w)\\*", "👨‍👩‍👧é"][rnd(11)]
  }
  mutating func para() -> String { (0..<2 + rnd(4)).map { _ in rnd(4) > 0 ? sentence() : "\(clause()) \(styled()) \(clause())。" }.joined() }
  mutating func table(_ rows: Int) -> String {
    "| \(word()) | \(word()) | \(word()) | \(word()) |\n| --- | :---: | ---------- | ---: |\n" + (0..<rows).map { r in
      "| \(rnd(9) > 0 ? "\(word())\(r)" : "") | \(rnd(4) > 0 ? word() : styled()) | \(rnd(3) > 0 ? clause() : "") | \(r)\(rnd(7) == 0 ? "<br>\(word())\\|" : "") |"
    }.joined(separator: "\n")
  }
}
/// As scripts/long-sample.mjs writes one, with what else an article can have in front.
private func article(_ chars: Int, _ seed: UInt64) -> String {
  var a = Author(g: Seeded(seed &* 77 &+ 5))
  var out = """
  # 长测 #长测/样本

  \(a.para())

  ## 一 折叠
  \(a.para())
  ### 一之一
  \(a.sentence())
  - 外 \(a.sentence())
    - 中 **\(a.word())**
      - 里 \(a.sentence())
      - [x] 做完的 \(a.word())
    - [ ] 没做的 #\(a.word())
  #### 一之一之一
  1. \(a.sentence())
  2. \(a.clause())
     1. \(a.clause())
     2. \(a.clause())
  3. \(a.sentence())
  ### 一之二
  \(a.para())
  ![](a.png)
  \(a.sentence())![小图](b.png)\(a.sentence())
  ![](晚到.png)
  ![](没有.png)
  ![](云端.png)

  ## 二 表
  | 甲 | 乙 | 丙 |
  | --- | :---: | ---------- |
  | **A** 甲 `c` | [字](https://e.com/u) $x$ | 👩🏽‍💻 é |
  |一|二\\|三<br>四||

  > \(a.sentence())
  > \(a.sentence())

  > [!TIP] 提示
  > \(a.para())
  > - 项

  ```js
  const 甲 = "1"; // \(a.word())
  function next(x) { return x + 甲 }
  ```

  $$
  x^2 + \\frac{1}{2}
  $$
  \(a.sentence())
  $$y^2$$

  ```mermaid
  graph TD
  A-->B
  ```
  ![[念念不忘/\(a.word())]]
  \(a.clause()) [[见字如面/题|别名]] :pm-star: [^1] \\# 不是 \\[标记\\] \(a.clause())

  ---

  ## 三 长表
  \(a.table(45))

  8. 八
  9. 九
  10. 十

  [^1]: 脚注 \(a.sentence())
  """
  var i = 1
  while out.utf16.count < chars {
    if i % 12 == 1 { out += "\n\n\(String(repeating: "#", count: 2 + a.rnd(3))) 第 \(i) 节 \(a.word())" }
    out += "\n\n"
    switch a.rnd(14) {
    case 0: out += (0..<4).map { "\($0 == 2 ? "  " : "")- \(a.sentence())" }.joined(separator: "\n")
    case 1: out += (0..<3).map { "\(8 + $0). \(a.sentence())" }.joined(separator: "\n")
    case 2: out += (0..<3).map { "- [\($0 > 0 ? " " : "x")] \(a.clause())" }.joined(separator: "\n")
    case 3: out += "> \(a.sentence())\n> \(a.sentence())"
    case 4 where i % 3 == 0: out += a.table(3)
    case 5 where i % 3 == 0: out += "```js\nconst a = 1;\nfunction next(x) {\n  return x + a; // 下一个\n}\n```"
    default: out += a.para()
    }
    i += 1
  }
  return out + "\n"
}
private let other = "# 另一篇\n字 **粗**\n\n| 子 | 丑 |\n| --- | --- |\n| 1 | 2 |\n\n尾"
let clipboards: [(String, String?)] = [
  ("新", nil), ("一\n二\n", nil), ("| 子 | 丑 |\n| --- | --- |\n| 1 | 2 |", nil), ("- 项\n  - 子项\n\n1. 数\n2. 数", nil), ("```js\nlet i = 1\n```", nil), ("# 题\n\n段 **粗** `码`\n\n> 引", nil), ("https://a.com/b|c", nil), ("a|b *c* \\", nil), ("👨‍👩‍👧e\u{301}\r\n二", nil), ("$$\nz^2\n$$", nil),
  ("粗 一 二", "<p>粗 <b>字</b> a*b</p><ol><li>一</li><li>二</li></ol>"), ("格", "<table><tr><th>甲</th><th>乙</th></tr><tr><td>a|b</td><td><b>c</b></td></tr></table>"), ("链", "<p>去 <a href=\"https://e.com/a_b\">链</a>，<i>斜</i></p>"),
]

// MARK: one article being written

/// Said when the program ends under it.
private var lastWords = ""

private final class Long {
  let seed: UInt64, start: String
  var r: Rig, g: Seeded, turn = 0
  let source = ByHand()
  let renders: Renders
  var trail: [String] = []
  var done: [String: Int] = [:]
  /// Every text there was since it was opened.
  var seen = Set<Int>()
  /// Files being kept: what answers, and whether nothing was selected where they go.
  var kept: [(answer: ([AttachedFile]) -> Void, clean: Bool, name: String)] = []
  /// The next step takes this one back.
  var owed = false
  /// Where the last hundred began.
  var base = (id: 0, text: "")
  var census: Census?
  var refused = 0, late = 0

  init(_ seed: UInt64, _ chars: Int) {
    (self.seed, start, g) = (seed, article(chars, seed), Seeded(seed &+ 31000))
    renders = Renders(source, patience: 1e6, pause: 1e6)
    r = Rig(start, at: 0)
    dress()
    base.text = start
    seen = [hash(r.d.text)]
  }
  /// What a view is given when it is made.
  private func dress() {
    r.editor.missing = ["云端.png"]
    r.editor.renders = renders
    if r.editor.files.isEmpty { r.editor.files = files }
    r.editor.attach = { [weak self] _, answer in self?.kept.append((answer, (self?.sel.length ?? 0) == 0, "放\(self?.turn ?? 0).png")) }
    let was = r.t.changed
    r.t.changed = { [weak self] in
      was?()
      if let self { self.seen.insert(hash(self.r.d.text)) }
    }
    census?.note(r)
  }
  private var files: [NSString: URL] = ["a.png": Rig.png(NSSize(width: 300, height: 120)), "b.png": Rig.png(NSSize(width: 60, height: 80))]

  func pick(_ n: Int) -> Int { Int.random(in: 0..<n, using: &g) }
  func chance(_ n: Int) -> Bool { pick(n) == 0 }
  func one<T>(_ a: [T]) -> T { a[pick(a.count)] }
  func say(_ s: String) {
    trail.append("\(turn): \(s)")
    if trail.count > 12 { trail.removeFirst() }
    lastWords = "seed \(seed), step \(turn), the last steps:\n      \(trail.joined(separator: "\n      "))\n    again: scripts/native.sh long \(seed) -steps \(turn)"
  }

  var text: NSString { r.d.text }
  var caret: Place { r.t.caret }
  var sel: NSRange { caret.selection }
  var cell: CellPlace? { r.input === r.cell ? r.cell.at : nil }
  var clip: NSClipView { r.editor.contentView }
  func whole(_ at: Int) -> Int { at >= text.length ? text.length : text.rangeOfComposedCharacterSequence(at: at).location }
  func anywhere() -> Int { whole(pick(text.length + 1)) }
  func aCell() -> CellPlace? {
    guard let q = r.t.map.tables.randomElement(using: &g) else { return nil }
    let n = r.editor.tables.size(of: q.source.location)
    return CellPlace(table: q.source.location, row: pick(n.rows), column: pick(n.columns))
  }
  /// The keyboard is the text's (it was clicked).
  func focus() {
    guard r.window.firstResponder !== r.t, r.window.firstResponder !== r.cell else { return }
    r.window.makeFirstResponder(r.editor.tables.active == nil ? r.t : r.cell)
    // (a key is an event of its own: what is put off for a turn is done by then, a formula the caret is in shows as written)
    var done = false
    DispatchQueue.main.async { done = true }
    while !done { RunLoop.main.run(until: Date()) }
  }
  /// What the view put off for a moment is done now or later as the seed has it, not as fast as the machine is.
  private func clock() {
    NSObject.cancelPreviousPerformRequests(withTarget: r.editor)
    if chance(2) { r.t.wantDrawings() }
    guard let t = r.editor.search.later, t.isValid else { return }
    t.fireDate = .distantFuture
    if chance(2) { t.fire() }
  }
  func spin(_ s: TimeInterval = 0.001) { RunLoop.main.run(until: Date().addingTimeInterval(s)) }

  // MARK: the steps

  private lazy var steps: [(Int, String, () throws -> Touch?)] = [
    (190, "type", type), (110, "word", word), (22, "given up", givenUp), (30, "meanwhile", meanwhile), (10, "composing, elsewhere", leaving), (110, "delete", delete), (60, "↩ Tab", keys), (75, "move", move),
    (45, "go", go), (25, "select", select), (4, "⌘A", all), (60, "cell", enter), (35, "table", table), (8, "cells picked", picked), (5, "column dragged", column), (32, "paste", paste), (22, "drag", drag),
    (12, "find", find), (8, "replace", replace), (6, "replace all", replaceAllOfThem), (25, "fold", fold), (4, "fold all", foldAll), (35, "scroll", scroll), (10, "width", width), (6, "light, dark", appearance), (4, "size", size),
    (40, "drawn late", drawn), (5, "drawn too late", lost), (5, "files", filesCome), (8, "attach", attach), (9, "attached", attached), (45, "undo", undo), (25, "redo", redo), (5, "away", away), (15, "wait", wait),
  ]
  private lazy var weight = steps.reduce(0) { $0 + $1.0 }

  func step() throws {
    var name = "undo", run: () throws -> Touch? = undo
    if owed { owed = false } else {
      while true {
        var n = pick(weight), k = 0
        while n >= steps[k].0 { n -= steps[k].0; k += 1 }
        (name, run) = (steps[k].1, steps[k].2)
        // (a third of its words is all that is left: the article is opened anew)
        if text.length < start.utf16.count / 3 || text.length > start.utf16.count * 2 { (name, run) = ("again", again) }
        r.now += Double.random(in: 0...1.2, using: &g)
        if chance(40) { r.now += 3 }
        let was = r.d.parsed, had = r.d.string, folded = !r.t.map.folds(in: around(sel)).isEmpty
        guard let touch = try run() else { continue }
        done[name, default: 0] += 1
        writes = ["type", "word", "meanwhile", "composing, elsewhere"].contains(name)
        try judge(touch, was, had, folded)
        clock()
        try tablesStand()
        break
      }
      census?.note(r)
      return
    }
    let was = r.d.parsed, had = r.d.string
    if let touch = try run() { try judge(touch, was, had, false) }
    done["taken back", default: 0] += 1
  }
  private func around(_ s: NSRange) -> NSRange { let a = max(0, s.location - 1); return NSRange(location: a, length: min(text.length, NSMaxRange(s) + 1) - a) }

  private func type() -> Touch? {
    focus()
    let s = one(["a", "the quick ", "字", "写几个字，", "句子。", "👩🏽‍💻", "e\u{301}", " ", "**", "*", "`", "$", "[", "](u)", "[[", "|", "#", "- ", "1. ", "~~", "==", "\\", "> ", "x", "```", "$$", "\u{3000}", "🇨🇳"])
    say("type \(s.debugDescription)")
    owed = ["```", "$$", "**", "`", "|"].contains(s) && !chance(3)
    let at = sel, c = cell, wraps = at.length > 0
    let t = touched(at, wraps ? nil : s)
    r.type(s, wait: chance(3) ? 0.6 : 0.1)
    // (over a selection marks go round it)
    if !wraps, let bad = behind(s) { return fail(bad) }
    return c == nil ? t : cells(c!)
  }
  /// The caret is right behind what was just written: what comes next goes there. (A number may be another one by now.)
  private func behind(_ s: String) -> String? {
    if s.contains(where: \.isNumber) { return nil }
    let v = r.input, there = (v.string as NSString).substring(to: v.selectedRange().location)
    // (what makes a table is in it)
    if there.hasSuffix("\u{FFFC}") || there.hasSuffix(s) { return nil }
    return "the caret isn't behind \(s.debugDescription): \(there.suffix(20).debugDescription) | \((v.string as NSString).substring(from: v.selectedRange().location).prefix(20).debugDescription)"
  }
  /// Something written at the caret.
  private func touched(_ at: NSRange, _ s: String?) -> Touch { cell.map(cells) ?? .put(at, s) }
  private func cells(_ c: CellPlace) -> Touch {
    if let p = r.editor.tables.picked ?? pickedBefore { return .cells(c.table) { p.rows.contains($0) && p.columns.contains($1) } }
    return .cells(c.table) { $0 == c.row && $1 == c.column }
  }
  private var pickedBefore: CellPick?

  private func word() -> Touch? {
    focus()
    let (p, w) = one([("wen", "文"), ("zhongguo", "中国"), ("yiduanzi", "一段字"), ("hello", "hello"), ("biaoqing", "😀")])
    say("word \(w)")
    let t = touched(sel, w)
    r.word(p, w)
    if let bad = behind(w) { return fail(bad) }
    return t
  }
  private func givenUp() -> Touch? {
    focus()
    let at = caret, esc = chance(2)
    say(esc ? "compose, emptied" : "compose, ⌘Z")
    pickedBefore = r.editor.tables.picked
    defer { pickedBefore = nil }
    r.compose("wenzi")
    if esc { r.input.setMarkedText("", selectedRange: NSRange(location: 0, length: 0), replacementRange: r.none); r.input.unmarkText() } else { r.undo() }
    if caret != at, r.t.map.folds(in: at.selection).isEmpty { return fail("the caret was \(at), is \(caret)") }
    return .nothing
  }
  private func fail(_ s: String) -> Touch? { wrong = s; return .judged }
  private var wrong: String?

  /// Composing, and something comes in between.
  private func meanwhile() -> Touch? {
    focus()
    let t = touched(sel, "拼好")
    let what = pick(5)
    r.compose("pin")
    say("compose, meanwhile \(["drawn", "scrolled", "light, dark", "lost", "files"][what])")
    switch what {
    case 0: _ = drawn()
    case 1: r.t.scroll(NSPoint(x: 0, y: CGFloat(pick(2000))))
    case 2: r.window.appearance = NSAppearance(named: r.t.drawings.dark ? .aqua : .darkAqua)
    case 3: source.lose()
    default: _ = filesCome()
    }
    spin()
    r.input.setMarkedText("pinhao", selectedRange: NSRange(location: 6, length: 0), replacementRange: r.none)
    r.input.insertText("拼好", replacementRange: r.none)
    return t
  }
  /// Composing, and a click elsewhere: the letters stay where they were typed.
  private func leaving() -> Touch? {
    focus()
    let t = touched(sel, "pin")
    r.compose("pin")
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    if chance(2), let grid = r.editor.tables.grids.randomElement(using: &g) {
      let p = NSPoint(x: CGFloat(pick(Int(grid.bounds.width))), y: CGFloat(pick(Int(grid.bounds.height))))
      say("compose, click in a table at \(p)")
      grid.begin(p)
      grid.finish()
    } else {
      // (far from the tasks' boxes)
      let v = r.t.visibleRect, p = NSPoint(x: v.maxX - 80, y: v.minY + CGFloat(pick(Int(v.height))))
      say("compose, click at \(p)")
      r.t.click(p)
    }
    return t
  }

  private static let deletes = ["deleteBackward:", "deleteBackward:", "deleteBackward:", "deleteForward:", "deleteForward:", "deleteWordBackward:", "deleteWordForward:", "deleteToBeginningOfLine:", "deleteToEndOfParagraph:"].map { Selector($0) }
  private func delete() -> Touch? {
    focus()
    let k = one(Self.deletes), at = sel, c = cell
    say("\(k) at \(at)")
    owed = at.length > 200 && !chance(4)
    // (what a word is, is the system's: blank lines and a divider before it go with it)
    var most = at
    if c == nil, at.length == 0, k.description.hasPrefix("deleteWord") { most = NSUnionRange(at, NSRange(location: NSAttributedString(string: r.d.string).nextWord(from: at.location, forward: k.description.hasSuffix("Forward:")), length: 0)) }
    let t = c.map(cells) ?? .gone(most)
    r.key(k)
    return t
  }
  private func keys() -> Touch? {
    focus()
    let k = Selector(one(["insertNewline:", "insertNewline:", "insertNewline:", "insertTab:", "insertTab:", "insertBacktab:", "insertLineBreak:"])), at = sel, c = cell
    say("\(k) at \(at)")
    owed = at.length > 200
    if let c {
      let own = cells(c)
      r.key(k)
      return k == #selector(NSResponder.insertLineBreak(_:)) ? own : .rows(c.table)
    }
    r.key(k)
    return .marks(at, cut: k == #selector(NSResponder.insertNewline(_:)) || k == #selector(NSResponder.insertLineBreak(_:)))
  }
  private static let moves = ["moveLeft:", "moveRight:", "moveUp:", "moveDown:", "moveUp:", "moveDown:", "moveLeftAndModifySelection:", "moveRightAndModifySelection:", "moveUpAndModifySelection:", "moveDownAndModifySelection:", "moveWordLeft:", "moveWordRight:", "moveWordRightAndModifySelection:", "moveToBeginningOfLine:", "moveToEndOfLine:", "moveToEndOfLineAndModifySelection:", "moveToEndOfParagraph:", "moveToBeginningOfDocument:", "moveToEndOfDocument:", "pageDown:", "pageUp:"].map { Selector($0) }
  private func move() -> Touch? {
    focus()
    let k = one(Self.moves), n = 1 + pick(3)
    say("\(n) × \(k)")
    for _ in 0..<n { r.key(k) }
    return .end
  }
  private func go() -> Touch? {
    focus()
    let to = anywhere()
    say("go \(to)")
    r.go(to)
    return .nothing
  }
  private func select() -> Touch? {
    focus()
    let a = anywhere(), b = whole(min(text.length, a + (chance(6) ? pick(text.length) : pick(120)))), back = chance(2)
    say("select \(a)..<\(b)\(back ? " back" : "")")
    r.t.go(Place(selection: NSRange(location: min(a, b), length: abs(b - a)), backward: back && a != b))
    return .nothing
  }
  private func all() -> Touch? {
    focus()
    if cell != nil { r.editor.tables.out(0) }
    say("⌘A, type")
    r.t.selectAll(nil)
    // (the code it was in first)
    if sel != NSRange(location: 0, length: text.length) { r.t.selectAll(nil) }
    if sel != NSRange(location: 0, length: text.length) { return fail("not all is selected: \(sel) of \(text.length)") }
    r.type("新")
    owed = !chance(8)
    return .whole("新")
  }

  // MARK: tables

  private func enter() -> Touch? {
    guard let c = aCell() else { return nil }
    say("\(c)")
    r.editor.tables.go(c, all: chance(2))
    if !chance(3), cell == c { let n = r.cell.string as NSString; r.cell.setSelectedRange(NSRange(location: n.length == 0 ? 0 : n.rangeOfComposedCharacterSequence(at: min(pick(n.length + 1), n.length - 1)).location, length: 0)) }
    return .nothing
  }
  /// A table's lines, its rule apart.
  private func rows(_ p: ParsedText, _ table: Int) -> (at: Range<Int>, rows: [String], rule: String)? {
    let i = p.lineIndex(at: table)
    guard p.starts[i] == table, let b = p.lines[i].block, p.blocks[b].kind == .table, p.blocks[b].lines.lowerBound == i else { return nil }
    let all = p.blocks[b].lines.map { p.string.substring(with: p.lineRange($0)) }
    return (p.blocks[b].lines, [all[0]] + all.dropFirst(2), all[1])
  }
  private func inCells(_ row: String) -> [String] { cells(row as NSString).map { (row as NSString).substring(with: $0).trimmingCharacters(in: .whitespaces) } }
  private func cells(_ l: NSString) -> [NSRange] { PomeloEditor.cells(l) }
  private func empty(_ row: String) -> Bool { inCells(row).allSatisfy(\.isEmpty) }
  private func trimmed(_ a: [String]) -> [String] { var a = a; while a.last?.isEmpty == true { a.removeLast() }; return a }

  private func table() -> Touch? {
    guard let c = aCell() else { return nil }
    let op = one([TableOp.rowAbove, .rowBelow, .rowBelow, .columnLeft, .columnRight, .deleteRow, .deleteRow, .deleteColumn, .moveRow(-1), .moveRow(1), .moveColumn(-1), .moveColumn(1), .deleteTable, .align(.center), .align(.right), .width(12), .width(nil), .autoWidths])
    guard chance(2) || cell == nil else { return nil }
    say("\(op) at \(c)")
    let was = r.d.parsed, old = rows(was, c.table)!, before = lines(r.d.string), n = r.d.revision
    r.editor.tables.change(c, op)
    if op == .deleteTable {
      owed = !chance(4)
      return .whole((before[..<old.at.lowerBound] + before[old.at.upperBound...]).joined(separator: "\n"))
    }
    if n == r.d.revision { return .nothing }
    guard let new = rows(r.d.parsed, c.table) else { return fail("no table any more") }
    if let bad = outside(before, lines(r.d.string), head: old.at.lowerBound, tail: before.count - old.at.upperBound, { $0 }) { return fail(bad) }
    if new.at.upperBound - old.at.upperBound != new.rows.count - old.rows.count { return fail("lines beside it") }
    func column(_ row: String, _ k: Int) -> [String] { var x = inCells(row); if k < x.count { x.remove(at: k) }; return trimmed(x) }
    switch op {
    case .rowAbove, .rowBelow:
      var left = new.rows
      let at = c.row + (op == .rowAbove ? 0 : 1)
      if !empty(left[at]) { return fail("the new row isn't empty: \(left[at])") }
      left.remove(at: at)
      if left != old.rows || !same(new.rule, old.rule) { return fail("other rows: \(left) \(old.rows)") }
    case .deleteRow:
      var want = old.rows
      want.remove(at: c.row)
      if want != new.rows || !same(new.rule, old.rule) { return fail("other rows: \(new.rows)") }
    case .columnLeft, .columnRight:
      let k = c.column + (op == .columnRight ? 1 : 0)
      if new.rows.map({ column($0, k) }) != old.rows.map({ trimmed(inCells($0)) }) { return fail("other columns: \(new.rows)\n    of \(old.rows)") }
    case .deleteColumn:
      if new.rows.map({ trimmed(inCells($0)) }) != old.rows.map({ column($0, c.column) }) { return fail("other columns: \(new.rows)\n    of \(old.rows)") }
    case .moveRow(let by):
      var want = old.rows
      want.swapAt(c.row, c.row + by)
      if want != new.rows || !same(new.rule, old.rule) { return fail("other rows: \(new.rows)") }
    case .moveColumn(let by):
      func swapped(_ row: String) -> [String] { var x = inCells(row); while x.count <= max(c.column, c.column + by) { x.append("") }; x.swapAt(c.column, c.column + by); return trimmed(x) }
      func reads(_ x: [String]) -> [String] { x.map { CellText($0).words } }
      if new.rows.map({ reads(trimmed(inCells($0))) }) != old.rows.map({ reads(swapped($0)) }) { return fail("other columns: \(new.rows)\n    of \(old.rows)") }
    default: if new.rows != old.rows { return fail("rows: \(new.rows)") }
    }
    return .judged
  }
  private func picked() -> Touch? {
    guard let a = aCell() else { return nil }
    r.editor.tables.go(a)
    guard cell == a else { return .nothing }
    let n = r.editor.tables.size(of: a.table), b = CellPlace(table: a.table, row: pick(n.rows), column: pick(n.columns))
    guard a != b else { return .nothing }
    r.editor.tables.pick(from: a, to: b)
    let t = cells(a), what = pick(3)
    say("pick \(a)…\(b), \(["⌫", "type", "copy, paste"][what])")
    switch what {
    case 0: r.key(#selector(NSResponder.deleteBackward(_:)))
    case 1: r.type("格")
    default: r.input.copy(nil); r.input.paste(nil)
    }
    owed = chance(2)
    return t
  }
  /// A column's edge, by hand.
  private func column() -> Touch? {
    guard let c = aCell(), let grid = r.editor.tables.grids.first(where: { $0.table == c.table }), let b = grid.rect(c.row, c.column) else { return nil }
    let by = CGFloat(pick(200) - 80), old = rows(r.d.parsed, c.table)!, before = lines(r.d.string)
    say("column \(c) by \(by)")
    grid.begin(NSPoint(x: b.maxX, y: b.midY))
    grid.stretch(NSPoint(x: b.maxX + by, y: b.midY))
    if chance(4) { _ = drawn(); spin() }
    grid.finish()
    if grid.table == c.table, let new = rows(r.d.parsed, c.table), new.rows != old.rows { return fail("rows: \(new.rows)") }
    return .put(r.lastLine(old.at.lowerBound + 1, before), nil)
  }

  // MARK: pasted, dragged, replaced

  private func paste() -> Touch? {
    focus()
    let (words, html) = one(clipboards), plain = chance(3), at = sel, c = cell
    say("paste \(words.debugDescription)\(plain ? " plain" : "") over \(at)")
    r.board(words, html: html)
    owed = words.contains("```") && !chance(3)
    let into = r.d.parsed.into(at)
    var t = c.map(cells)
    if t == nil {
      let link = !plain && words.hasPrefix("http") && at.length > 0
      let text = pasteText(pasted(from: r.t.board, plain: plain || into.plain)!, into: into)
      if link || plain || into != .body { t = .put(at, link ? nil : text) } else {
        // (it stands before the line, in it or behind it, as the marks there want it; all that wasn't selected is there)
        let p = r.d.parsed, was = r.d.string, a = p.lineIndex(at: at.location), b = p.lineIndex(at: NSMaxRange(at))
        r.input.paste(nil)
        if !stands(text, in: r.d.string, was, at) { return fail("something else is gone: \(difference(was, r.d.string))") }
        return .put(NSRange(location: p.starts[a], length: p.starts[b] + p.lines[b].length - p.starts[a]), nil)
      }
    }
    if plain { r.input.pasteAsPlainText(nil) } else { r.input.paste(nil) }
    return t
  }
  private func drag() -> Touch? {
    focus()
    let s = sel, from = cell
    guard s.length > 0, s.length < 2000, r.editor.tables.picked == nil else { return nil }
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    var p = NSPoint(x: CGFloat(60 + pick(max(1, Int(r.t.bounds.width) - 120))), y: CGFloat(pick(Int(r.t.bounds.height))))
    if chance(3), let q = r.editor.tables.grids.randomElement(using: &g)?.frame { p = NSPoint(x: q.minX + CGFloat(pick(Int(q.width))), y: q.minY + CGFloat(pick(Int(q.height)))) }
    guard let to = r.t.landing(p) else { return nil }
    let copy = chance(4), was = r.d.parsed, had = r.d.string, own = copied(s, was), exact = same(own, text.substring(with: s))
    say("drag \(s)\(from == nil ? "" : " of a cell") → \(to.at)\(to.cell == nil ? "" : " in a cell")\(copy ? ", a copy" : "")")
    let did = r.drag(to: p, copy: copy)
    owed = chance(3)
    if !did { return .nothing }
    if same(had, r.d.string) { owed = false; return .nothing }
    // the words are all there
    if from == nil, to.cell == nil, exact {
      let bag = (bare(had) + (copy ? bare(own) : [])).sorted()
      if bare(r.d.string).sorted() != bag { return fail("words came or went") }
    } else if exact {
      // (a line break is `<br>` in a cell, and one may be taken apart)
      func bag(_ s: String) -> [UInt16] { s.utf16.filter { $0 > 0xFF && $0 != 0x3000 || $0 >= 65 && $0 != 98 && $0 != 114 && $0 != 92 && $0 != 124 }.sorted() }
      // (into a cell go the words of blocks, without their fences)
      let left = copy ? had : (had as NSString).replacingCharacters(in: s, with: "")
      if bag(r.d.string) != bag(left + (to.cell == nil ? own : cellPaste(own))), to.cell == nil || bag(r.d.string) != bag(left + own) { return fail("letters came or went: \(difference(had, r.d.string))") }
    }
    // and so are the lines on both sides
    let a = was.lineIndex(at: s.location), b = was.lineIndex(at: NSMaxRange(s)), l = was.lineIndex(at: to.at), all = lines(had), now = lines(r.d.string)
    let (x, y) = wide(was, min(a, l), max(b, l))
    if let bad = outside(all, now, head: x, tail: all.count - y - 1) { return fail(bad) }
    return .judged
  }
  private func ask(_ s: String) {
    let q = r.editor.bar!.query
    q.focus()
    q.editor.selectAll(nil)
    q.editor.insertText(s, replacementRange: r.none)
  }
  private func find() -> Touch? {
    if r.editor.finding, chance(2) { say("close the find bar"); r.editor.closeFind(); return .nothing }
    let s = one(["柚子", "茶", "a", "甲", "e", "。", "没有这样的字", "的"])
    say("find \(s)")
    r.editor.find()
    ask(s)
    if !r.editor.search.hits.isEmpty { for _ in 0..<pick(4) { r.editor.findNext(!chance(3)) } }
    if chance(2) { focus(); r.t.showMarks() }
    return .nothing
  }
  private func replace() -> Touch? {
    let (s, w) = one([("柚子", "橙子"), ("字", "**字**"), ("a", "b|c"), ("甲", ""), ("。", "！")])
    r.editor.find(replace: true)
    ask(s)
    guard let i = r.editor.search.current else { say("nothing of \(s)"); return .nothing }
    say("replace \(s) by \(w.debugDescription) at \(r.editor.search.hits[i].range)")
    let hit = r.editor.search.hits[i], t = replacing([hit], w, PomeloEditor.replace(hit, with: w, in: r.d.parsed))
    r.editor.findReplace(w)
    return t
  }
  /// The text it should make: what the hits are put in for, and beside them only marks may come, go or have a space move across
  /// (`** 乙**` is no bold).
  private func replacing(_ hits: [FindHit], _ w: String, _ c: TableChange?) -> Touch? {
    guard let c else { return .nothing }
    let now = NSMutableString(string: r.d.string), plain = NSMutableString(string: r.d.string)
    for q in c.pieces.reversed() { now.replaceCharacters(in: q.range, with: q.text) }
    let put = hits.flatMap { h in h.pieces.enumerated().map { k, q -> (NSRange, String) in
      if case .address = h.site { return (q, k == 0 ? encodedAddress(w) : "") }
      return (q, k == 0 ? w : "")
    } }
    for (q, s) in put.sorted(by: { $0.0.location > $1.0.location }) { plain.replaceCharacters(in: q, with: s) }
    // (where no letter is left the code, the link's brackets go too, an emptied cell gets its space)
    let marks = Set((w.isEmpty ? "*_~=\\`[] " : "*_~=\\").utf16)
    func bare(_ s: NSString) -> [unichar] { (s as String).utf16.filter { !marks.contains($0) } }
    // (an emptied last cell with no bar behind it would be gone: it gets one)
    let a = plain.components(separatedBy: "\n"), b = now.components(separatedBy: "\n")
    let barred = w.isEmpty && a.count == b.count && zip(a, b).allSatisfy { x, y in
      let (x, y) = (bare(x as NSString), bare(y as NSString))
      return x == y || x.contains(0x7C) && y == x + [0x7C]
    }
    if bare(plain) != bare(now), !barred { return fail("replacing took or moved something else: \(difference(plain as String, now as String))") }
    return .whole(now as String)
  }
  private func replaceAllOfThem() -> Touch? {
    let (s, w) = one([("柚子", "橙子"), ("橙子", "柚子"), ("茶", "**茶**"), ("甲", "a|b"), ("x", "")])
    say("replace all \(s) by \(w.debugDescription)")
    r.editor.find(replace: true)
    ask(s)
    let t = replacing(PomeloEditor.find(s, in: r.d.parsed), w, PomeloEditor.replaceAll(s, with: w, in: r.d.parsed))
    r.editor.findReplaceAll(w)
    if chance(2) { r.editor.closeFind() } else { focus(); r.t.showMarks() }
    return t
  }

  // MARK: what doesn't touch the text

  private func fold() -> Touch? {
    focus()
    let p = r.d.parsed, heads = p.lines.indices.filter { hiddenLines(p, $0) != nil }
    guard let i = heads.randomElement(using: &g) else { return nil }
    say("fold \(p.starts[i])")
    r.editor.toggleFold(at: p.starts[i])
    return .nothing
  }
  private func foldAll() -> Touch? {
    focus()
    say("fold all")
    r.editor.foldAll(r.editor.folds.isEmpty)
    return .nothing
  }
  private func scroll() -> Touch? {
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    let y = CGFloat(chance(3) ? pick(max(1, Int(r.t.frame.height) - 600)) : max(0, Int(clip.bounds.minY) + pick(1200) - 600))
    say("scroll \(y)")
    clip.scroll(to: NSPoint(x: 0, y: min(y, max(0, r.t.frame.height - clip.bounds.height))))
    r.editor.reflectScrolledClipView(clip)
    // (as it is drawn)
    if chance(4) { let v = r.t.visibleRect; if let rep = r.t.bitmapImageRepForCachingDisplay(in: v) { r.t.cacheDisplay(in: v, to: rep) } }
    return .nothing
  }
  private func width() -> Touch? {
    let w = one([860, 859, 760, 700, 500, 330, 1200])
    say("\(w) wide")
    r.editor.setFrameSize(NSSize(width: w, height: 700))
    return .nothing
  }
  private func appearance() -> Touch? {
    let dark = !r.t.drawings.dark
    say(dark ? "dark" : "light")
    r.window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
    return r.t.drawings.dark == dark ? .nothing : fail("the view doesn't know")
  }
  /// Other letters: a view's are for good, the document goes to another one with its history.
  private func size() -> Touch? {
    let t = Theme(size: one([14, 17, 20]))
    say("size \(t.size)")
    focus()
    land()
    r.editor.finish()
    let at = r.editor.spot(), place = caret, inCell = cell, now = r.now, look = r.window.appearance, had = r.editor.frame.size
    files = r.editor.files
    r.editor.renders = Renders(nil)
    // (the app has one view for good: what this one put off would read a text it doesn't show)
    r.editor.frozen = true
    NSObject.cancelPreviousPerformRequests(withTarget: r.editor)
    let rests = cell == nil && r.t.resting != nil
    r = Rig("", document: r.d, theme: t)
    r.d.locked = false
    r.now = now
    r.window.appearance = look
    r.editor.setFrameSize(had)
    dress()
    r.editor.files = files
    r.editor.restore(at)
    if rests { r.t.go(place, stay: true) }
    if caret != place || cell != inCell { return fail("the place was \(place), is \(caret)") }
    return .nothing
  }
  private func wait() -> Touch? { say("wait"); spin(0.004); return .nothing }

  // MARK: from outside

  private func drawn() -> Touch? {
    if source.isEmpty { return nil }
    let n = 1 + pick(6)
    say("\(n) drawn")
    for _ in 0..<n where !source.isEmpty { late += 1; source.hand(pick(source.count)) }
    if chance(2) { spin() }
    return .nothing
  }
  private func lost() -> Touch? {
    if source.isEmpty { return nil }
    say("no answer")
    source.lose()
    return .nothing
  }
  private func filesCome() -> Touch? {
    var f = r.editor.files
    let there = f["晚到.png"] != nil
    say(there ? "晚到.png goes" : "晚到.png comes")
    f["晚到.png"] = there ? nil : Rig.png(NSSize(width: 420, height: 200))
    r.editor.files = f
    return .nothing
  }
  private func attach() -> Touch? {
    focus()
    if kept.count > 3 { return nil }
    if sel.length > 0, !chance(5) { cell == nil ? r.go(sel.location) : r.cell.setSelectedRange(NSRange(location: r.cell.selectedRange().location, length: 0)) }
    say("attach at \(sel)")
    let n = kept.count
    r.editor.add(.files([]))
    return kept.count == n + 1 ? .nothing : fail("nobody was asked")
  }
  private func attached() -> Touch? {
    if kept.isEmpty { return nil }
    let k = kept.remove(at: pick(kept.count)), given = chance(5)
    say(given ? "\(k.name) refused" : "\(k.name) is kept")
    let had = bare(r.d.string)
    k.answer(given ? [] : [AttachedFile(name: k.name, image: true)])
    k.answer([AttachedFile(name: "再.png", image: true)])
    if given { return .nothing }
    let now = bare(r.d.string)
    if !r.d.string.contains("![](\(k.name))") { return fail("\(k.name) isn't there") }
    if k.clean, now.count != had.count + bare("![](\(k.name))").count || !onePiece(had, now) { return fail("more than the file came") }
    return .judged
  }
  /// Nothing is still being kept.
  private func land() {
    r.editor.arrivals.clear()
    kept = []
  }

  // MARK: back and forth

  private func undo() -> Touch? {
    focus()
    say("undo")
    let had = r.d.string, could = r.d.history.canUndo
    r.undo()
    if !could { return .nothing }
    if !seen.contains(hash(text)) { return fail("undone to what never was") }
    let was = r.d.string
    r.redo()
    if !same(r.d.string, had) { return fail("undone and done again it is another text") }
    r.undo()
    return same(r.d.string, was) ? .judged : fail("undone twice it is another text")
  }
  private func redo() -> Touch? {
    focus()
    say("redo")
    let could = r.d.history.canRedo
    r.redo()
    return !could ? .nothing : seen.contains(hash(text)) ? .judged : fail("done again to what never was")
  }

  // MARK: another article

  /// As the bridge does it: what is composed ends, nothing may change, the other one is put in the same view.
  private func load(_ s: String, _ at: Spot?) -> String? {
    if kept.isEmpty == false { land() }
    guard r.editor.freeze() else { return "it can't be left" }
    let own = !same(s, other)
    if own { r.editor.files = files } else { files = r.editor.files; r.editor.files = [:] }
    r.editor.load(s)
    r.editor.frozen = false
    r.editor.restore(at ?? Spot(), same: at != nil)
    return nil
  }
  private func near(_ a: Spot, _ b: Spot) -> Bool {
    guard abs(a.part - b.part) < 0.05, abs(a.x - b.x) < 1 else { return false }
    var a = a
    (a.part, a.x) = (b.part, b.x)
    // (a formula that is read as it is written, then drawn: anywhere in it)
    let p = r.d.parsed, x = previewLines(p, p.lineIndex(at: min(a.top, p.string.length)))
    if x != nil, x == previewLines(p, p.lineIndex(at: min(b.top, p.string.length))) { a.top = b.top }
    return a == b
  }
  private func away() -> Touch? {
    // (coming back a caret that rests in a mark goes to its end)
    if cell == nil, r.t.resting != nil { return nil }
    say("away and back")
    focus()
    r.editor.finish()
    r.t.showMarks()
    settle()
    warm()
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    let was = r.d.string, spot = r.editor.spot(), y = r.editor.contentView.bounds.minY, hit = r.t.looking
    if let bad = load(other, nil) { return fail(bad) }
    if !same(r.d.string, other) { return fail("the other one isn't there") }
    r.go(4)
    r.type("在别处")
    if let q = r.t.map.tables.first { r.editor.tables.go(CellPlace(table: q.source.location, row: 1, column: 1)); if chance(2) { r.type("格") } }
    if chance(2) { r.compose("pin") }
    if let bad = load(was, spot) { return fail(bad) }
    let now = r.editor.spot()
    // (a line with hidden marks in it is told by one of its letters or another, as it was laid out)
    let still = abs(r.editor.contentView.bounds.minY - y) <= 1 && now.at == spot.at && now.len == spot.len && now.cell == spot.cell && now.folds == spot.folds && abs(now.x - spot.x) < 1
    if !near(now, spot), !still, !(hit.map { rowed(now, spot, $0) } ?? false) { return fail("it was left at \(spot), is at \(now)") }
    opened(was)
    return .nothing
  }
  /// The marks round a hit showed when it was left, and don't now: its paragraph's rows begin elsewhere, and the one with what was
  /// at the top is there.
  private func rowed(_ now: Spot, _ spot: Spot, _ hit: NSRange) -> Bool {
    let p = r.d.parsed, l = r.t.layout
    guard now.at == spot.at, now.len == spot.len, now.cell == spot.cell, now.folds == spot.folds, abs(now.part - spot.part) < 0.04,
      p.lineIndex(at: spot.top) == p.lineIndex(at: hit.location), p.lineIndex(at: now.top) == p.lineIndex(at: hit.location) else { return false }
    var row = NSRange()
    _ = l.lineFragmentRect(forGlyphAt: l.glyphIndexForCharacter(at: r.t.map.display(spot.top)), effectiveRange: &row)
    return NSLocationInRange(l.glyphIndexForCharacter(at: r.t.map.display(now.top)), row)
  }
  /// The article as it began.
  private func again() -> Touch? {
    say("opened anew")
    focus()
    if let bad = load(start, nil) { return fail(bad) }
    opened(start)
    return .whole(start)
  }
  /// After something went wrong.
  func anew() {
    (wrong, owed, trail) = (nil, false, [])
    land()
    r.editor.finish()
    _ = load(start, nil)
    opened(start)
  }
  private func opened(_ s: String) {
    seen = [hash(s as NSString)]
    base = (0, s)
  }

  // MARK: what must be so

  /// From `a` to `b`, with a line on both sides, empty ones and all of a block they are in.
  private func wide(_ p: ParsedText, _ a: Int, _ b: Int) -> (Int, Int) {
    func blank(_ i: Int) -> Bool { p.string.substring(with: p.lineRange(i)).allSatisfy(\.isWhitespace) }
    func block(_ i: Int) -> Range<Int> { p.lines[i].block.map { p.blocks[$0].lines } ?? i..<i + 1 }
    var a = block(a).lowerBound, b = block(b).upperBound - 1
    while a > 0 { a -= 1; if !blank(a) { a = block(a).lowerBound; break } }
    while b < p.lines.count - 1 { b += 1; if !blank(b) { b = block(b).upperBound - 1; break } }
    return (a, b)
  }
  private func judge(_ t: Touch, _ was: ParsedText, _ had: String, _ folded: Bool) throws {
    let now = r.d.string, unchanged = same(had, now)
    if let wrong { throw Failure(what: wrong) }
    try expect(!text.halved, "half a letter in the text")
    let s = r.t.caret.selection
    try expect(s.location >= 0 && NSMaxRange(s) <= text.length, "\(s) is selected, the text ends at \(text.length)")
    for e in [s.location, NSMaxRange(s)] where e > 0 && e < text.length { try expect(text.character(at: e) & 0xFC00 != 0xDC00 || text.character(at: e - 1) & 0xFC00 != 0xD800, "the selection ends in a letter: \(s)") }
    try expect(NSMaxRange(r.input.selectedRange()) <= (r.input.string as NSString).length, "the view's selection")
    try expect(!r.input.hasMarkedText() && !r.editor.pending, "something is left of composing")
    // (nothing is deleted out of a fold unseen: it only opens)
    if unchanged, folded, !writes { refused += 1; return }
    func check(_ bad: String?) throws { if let bad { throw Failure(what: "\(bad)\n    all that changed: \(difference(had, now))") } }
    let a = lines(had), b = lines(now)
    switch t {
    case .judged: break
    case .nothing: try expect(unchanged, "the text changed: \(difference(had, now))")
    case .end: try expect(unchanged || same(now, had + "\n"), "the text changed: \(difference(had, now))")
    case .whole(let want): try expect(same(now, want), "another text: \(difference(want, now))")
    case .put(let at, let words):
      let head = was.lineIndex(at: at.location), last = was.lineIndex(at: NSMaxRange(at)), first = (had as NSString).substring(with: NSRange(location: was.starts[head], length: at.location - was.starts[head]))
      let rest = (had as NSString).substring(with: NSRange(location: NSMaxRange(at), length: NSMaxRange(was.lineRange(last)) - NSMaxRange(at)))
      try check(outside(a, b, head: head, tail: a.count - last - 1))
      let mid = b[head..<b.count - (a.count - last - 1)].joined(separator: "\n")
      if let words {
        // (beside a table on a line of its own)
        let want = [words, "\n" + words, words + "\n", "\n" + words + "\n"].map { first + $0 + rest }
        try expect(want.contains { let x = lines($0), y = lines(mid); return x.count == y.count && zip(x, y).allSatisfy { same($0, $1) || same(numberless($0), numberless($1)) } }, "\(words.debugDescription) was put in at \(at)\n    want \(want[0].debugDescription)\n    got  \(mid.debugDescription)")
      } else {
        // (the first of the letters can make the line a row of the table over it: the others go behind that)
        let row = r.d.parsed.lines[head].kind == .tableRow(head: false) && was.lines[head].kind != .tableRow(head: false) && mid.contains(rest)
        try expect(mid.utf16.count >= first.utf16.count + rest.utf16.count && (mid.hasPrefix(first) || numberless(mid).hasPrefix(numberless(first))) && (row || mid.hasSuffix(rest)), "beside \(at)\n    want \(first.debugDescription) … \(rest.debugDescription)\n    got  \(mid.debugDescription)")
      }
    case .gone(let at):
      let (x, y) = wide(was, was.lineIndex(at: at.location), was.lineIndex(at: NSMaxRange(at)))
      try check(outside(a, b, head: x, tail: a.count - y - 1))
      try expect(onePiece(bare(now), bare(had)), "more than one piece went: \(difference(had, now))")
    case .marks(let at, let cut):
      let x = was.lineIndex(at: at.location), y = was.lineIndex(at: NSMaxRange(at))
      try check(outside(a, b, head: x, tail: a.count - y - 1, markless))
      let left = cut ? (had as NSString).replacingCharacters(in: at, with: "") : had
      try expect(letters(left) == letters(now) || !cut && letters((had as NSString).replacingCharacters(in: at, with: "")) == letters(now), "letters came or went: \(difference(had, now))")
    case .cells(let table, _) where r.d.parsed.lines[r.d.parsed.lineIndex(at: table)].kind == .math:
      // (`$` written in a cell shut a formula that was open over the table)
      let at = rows(was, table)!.at
      try check(outside(a, b, head: at.lowerBound, tail: a.count - at.upperBound) { $0 })
      try expect(a.count == b.count, "lines came or went: \(difference(had, now))")
    case .cells(let table, let may):
      guard let old = rows(was, table), let new = rows(r.d.parsed, table) else { throw Failure(what: "no table any more: \(difference(had, now))") }
      try check(outside(a, b, head: old.at.lowerBound, tail: a.count - old.at.upperBound) { $0 })
      try expect(old.rows.count == new.rows.count && same(old.rule, new.rule) && a.count == b.count, "the table's rows: \(difference(had, now))")
      for (i, (x, y)) in zip(old.rows, new.rows).enumerated() where !same(x, y) {
        let x = inCells(x), y = inCells(y)
        for k in 0..<max(x.count, y.count) where !may(i, k) { try expect(same(k < x.count ? x[k] : "", k < y.count ? y[k] : ""), "the cell in row \(i), column \(k): \(difference(had, now))") }
      }
    case .rows(let table):
      if unchanged { break }
      guard let old = rows(was, table), let new = rows(r.d.parsed, table) else { throw Failure(what: "no table any more: \(difference(had, now))") }
      let under = a.count - old.at.upperBound, more = b.count - new.at.upperBound - under
      try expect(more == 0 || more == 1 && b[new.at.upperBound].isEmpty, "under the table: \(difference(had, now))")
      try check(outside(a, b, head: old.at.lowerBound, tail: under) { $0 })
      try expect(same(old.rule, new.rule) && old.rows.filter { !empty($0) } == new.rows.filter { !empty($0) }, "the table's rows: \(difference(had, now))")
    }
  }
  /// Every table is as wide and as tall as one measured afresh (and as the cell being written makes it), and has that room.
  private func tablesStand() throws {
    let t = r.editor.tables, p = r.d.parsed
    guard !r.editor.pending, r.t.arrivals.isEmpty, !t.busy else { return }
    for (g, q) in zip(t.grids, r.t.map.tables) {
      var want = TableMeasure().measure(p, p.lines[q.lines.lowerBound].block!, r.t.styler)
      if let a = t.active, a.grid === g {
        if r.cell.string.first?.isWhitespace == true { continue }
        // (as one laid out in one go has it, not as it came to be)
        let own = TableMeasure.Laid(r.cell.textStorage!, width: want.widths[a.place.column] - TableGrid.pad * 2, r.t.styler).height
        want.heights[a.place.row] = max(want.heights[a.place.row], ceil(max(r.editor.theme.lineHeight(), own) + 6))
      }
      try expect(g.shape.widths == want.widths && g.shape.heights == want.heights, "the table at \(q.source.location), cell \(String(describing: t.active?.place)):\n    \(g.shape.widths) \(g.shape.heights)\n    afresh \(want.widths) \(want.heights)\n    \(p.string.substring(with: q.source).debugDescription)")
      let room = r.t.roomSize(q), high = want.heights.reduce(0, +) + 1
      try expect(room.map { abs($0.height - high) < 1e-6 } == true, "the table at \(q.source.location) is \(high) high, its room \(String(describing: room))")
    }
  }
  private func difference(_ a: String, _ b: String) -> String {
    let (x, y) = common(a as NSString, b as NSString), n = a as NSString, m = b as NSString
    func cut(_ s: String) -> String { s.count > 300 ? "\(s.prefix(150)) … \(s.suffix(100))".debugDescription : s.debugDescription }
    return "at \(x)\n    was \(cut(n.substring(with: NSRange(location: x, length: n.length - x - y))))\n    now \(cut(m.substring(with: NSRange(location: x, length: m.length - x - y))))"
  }

  /// Everything asked for is there.
  func settle() {
    r.editor.search.later?.fire()
    for _ in 0..<50 {
      while !source.isEmpty { source.hand(0) }
      // (given up after two that got lost: a minute passes)
      var silent: [RenderKey] = []
      renders.forget { k in renders.kept(k) == nil && { silent.append(k); return true }() }
      silent.forEach { _ = renders.get($0) }
      r.settle()
      if source.isEmpty, r.t.drawings.asked.isEmpty { break }
    }
  }
  /// What had to make room for others is drawn again: one of two views may have the picture
  /// still, the other has to ask for it.
  private func warm() {
    guard !renders.fallen.isEmpty else { return }
    let t = r.t, p = t.document.parsed
    var keys = Set(r.editor.tables.keys())
    for q in t.map.pieces where q.kind == .preview { if let k = t.renderKey(q.lines) { keys.insert(k) } }
    for i in t.under.keys { if let l = previewLines(p, i), let k = t.renderKey(l) { keys.insert(k) } }
    for b in p.blocks { if let k = t.codeKey(b) { keys.insert(k) } }
    t.textStorage!.enumerateAttribute(.pmAtom, in: NSRange(location: 0, length: t.length)) { v, _, _ in if case .drawn(let k)? = (v as? AtomBox)?.kind { keys.insert(k) } }
    // (first those that are there: they were used last then)
    for k in keys.filter({ renders.kept($0) == nil }) { _ = renders.get(k) }
    while !source.isEmpty { source.hand(0) }
    r.settle()
  }
  func look(_ what: String) throws {
    settle()
    warm()
    try r.check(what)
    try r.laidOut(what)
    // opened there again, it is in the same place
    guard r.window.firstResponder === r.t || r.window.firstResponder === r.cell else { return }
    // (what the find bar holds open is shut then)
    if r.t.looking != nil { return }
    let q = Rig(r.d.string, theme: r.editor.theme), told = renders.arrived
    q.window.appearance = r.window.appearance
    q.editor.setFrameSize(r.editor.frame.size)
    (q.editor.files, q.editor.missing) = (r.editor.files, r.editor.missing)
    // (once it is on the screen AppKit lets a view go 6 pt past its end)
    q.editor.contentView.contentInsets = clip.contentInsets
    q.editor.renders = renders
    defer { q.editor.renders = Renders(nil); renders.arrived = told }
    let spot = r.editor.spot()
    q.editor.restore(spot)
    // (at the end, a picture over it not kept any more: it gets there when that is drawn again)
    if q.editor.stillShort != nil { while !source.isEmpty { source.hand(0) }; q.settle() }
    if cell == nil, r.t.resting != nil { q.t.go(r.t.place, stay: true) }
    try expect(near(q.editor.spot(), spot), "\(what): opened again at \(q.editor.spot()), was at \(spot)")
    // (scrolled into the margin over the first line only: at the start)
    if spot.top == 0, spot.part == 0, clip.bounds.minY <= r.t.textContainerOrigin.y { return }
    try expect(abs(q.editor.contentView.bounds.minY - clip.bounds.minY) <= 2, "\(what): the window at \(q.editor.contentView.bounds.minY), was at \(clip.bounds.minY)")
  }
  /// What was done since the last time taken back and done again; every text on the way is the one it was.
  func backAndForth(_ look: Bool = true) throws {
    focus()
    r.editor.finish()
    r.d.history.cut()
    var way = [hash(text)]
    let end = r.d.string
    func top() -> Int { r.d.history.past.last?.id ?? 0 }
    while top() > base.id {
      let n = r.d.history.past.count
      r.undo()
      try expect(r.d.history.past.count == n - 1, "a step can't be undone")
      try expect(seen.contains(hash(text)), "undone to what never was, \(way.count) back")
      way.append(hash(text))
    }
    if top() == base.id { try expect(same(r.d.string, base.text), "undone to where the hundred began it is another text: \(difference(base.text, r.d.string))") }
    if look, way.count > 1 { settle(); try r.check("undone") }
    for h in way.dropLast().reversed() {
      r.redo()
      try expect(hash(text) == h, "done again it is another text")
    }
    try expect(same(r.d.string, end), "all done again: \(difference(end, r.d.string))")
    r.d.history.cut()
    base = (top(), end)
    undone += way.count - 1
  }
  private(set) var undone = 0
  /// Letters were typed: they must be there.
  private var writes = false

  /// Closed, and opened again in another view.
  func reopen(_ rest: TimeInterval = 0.2) throws {
    focus()
    if let bad = load(r.d.string, r.editor.spot()) { throw Failure(what: bad) }
    let was = r.d.string, spot = r.editor.spot(), look = r.window.appearance, size = r.editor.frame.size, now = r.now, theme = r.editor.theme
    files = r.editor.files
    r.editor.renders = Renders(nil)
    r = Rig("")
    spin(rest)
    r = Rig(was, theme: theme)
    r.now = now
    r.window.appearance = look
    r.editor.setFrameSize(size)
    dress()
    r.editor.files = files
    r.editor.restore(spot)
    opened(was)
    spin(rest)
    try expect(same(r.d.string, was), "opened again it is another text")
  }

  /// A step and what must be so after it; said with what was done before when it isn't.
  func on(_ every: Int) throws {
    turn += 1
    do {
      try autoreleasepool {
        try step()
        if turn % every == 0 || turn % 100 == 0 { try look("fresh") }
        if turn % 100 == 0 { try backAndForth(); try look("done again") }
      }
    } catch let f as Failure { throw Failure(what: "seed \(seed), step \(turn): \(f.what)\n    the last steps:\n      \(trail.joined(separator: "\n      "))\n    again: scripts/native.sh long \(seed) -steps \(turn)") }
  }
  var sum: String { "\(text.length) letters, \(r.t.map.tables.count) tables, \(undone) steps undone and redone, \(late) pictures late, \(refused) times a fold opened instead" }
}
private extension Rig {
  /// Line `i` of the text as it is.
  func lastLine(_ i: Int, _ all: [String]) -> NSRange { NSRange(location: all[..<i].reduce(0) { $0 + $1.utf16.count + 1 }, length: all[i].utf16.count) }
}

// MARK: what is still alive

/// Weakly, everything views are made of; whoever is still there is counted.
private final class Census {
  private var kinds: [(String, NSHashTable<AnyObject>)] = ["EditorView", "EditorTextView", "CellTextView", "TableGrid", "Room", "BarCard", "EditorLayout", "EditorDocument", "Timer"].map { ($0, .weakObjects()) }
  func note(_ r: Rig) {
    autoreleasepool {
      func add(_ k: Int, _ o: AnyObject?) { if let o { kinds[k].1.add(o) } }
      add(0, r.editor); add(1, r.t); add(2, r.cell)
      r.editor.tables.grids.forEach { add(3, $0) }
      for q in r.t.map.pieces { add(4, r.t.room(r.t.map.display(q.source.location))) }
      add(5, r.editor.bar); add(5, r.editor.linkBox); add(5, r.t.dropMark)
      add(6, r.t.layout); add(6, r.cell.layoutManager); add(7, r.d)
      for o in [r.editor, r.editor.arrivals, r.editor.places] as [AnyObject] { for c in Mirror(reflecting: o).children { add(8, (c.value as? Timer)) } }
      add(8, r.editor.search.later)
    }
  }
  /// (a timer that has gone off is only waiting to be let go)
  var alive: [(String, Int)] { autoreleasepool { kinds.map { ($0.0, $0.1.allObjects.filter { ($0 as? Timer)?.isValid != false }.count) } } }
  /// No more than `n` views, `n` documents.
  func only(_ n: Int) -> Bool { alive.allSatisfy { !["EditorView", "EditorTextView", "CellTextView", "EditorDocument"].contains($0.0) || $0.1 <= n } }
  var line: String { alive.map { "\($0.0) \($0.1)" }.joined(separator: ", ") }
}
private func footprint() -> Double {
  var i = task_vm_info_data_t(), n = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
  let ok = withUnsafeMutablePointer(to: &i) { $0.withMemoryRebound(to: integer_t.self, capacity: Int(n)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &n) } }
  return ok == KERN_SUCCESS ? Double(i.phys_footprint) / 1_048_576 : 0
}

// MARK: running it

/// Ten articles of six thousand letters, the eleventh of sixty thousand.
private let seeds = Array(UInt64(1)...11)
private func one(_ seed: UInt64, _ steps: Int, _ every: Int) throws -> Long {
  let l = Long(seed, seed == 11 ? 60000 : 6000)
  for _ in 0..<steps { try l.on(every) }
  return l
}

/// `-long [seeds] [-steps n] [-every n]`, `-soak <minutes> [seed] [-reopen <seconds>]`.
func runLong(_ args: [String]) -> Int32 {
  var plain: [Double] = [], after: [String: Double] = [:], i = 0
  while i < args.count {
    if ["-steps", "-every", "-reopen"].contains(args[i]), i + 1 < args.count { after[args[i]] = Double(args[i + 1]); i += 2; continue }
    if let n = Double(args[i]) { plain.append(n) }
    i += 1
  }
  setvbuf(stdout, nil, _IOLBF, 0)
  for s in [SIGABRT, SIGTRAP, SIGSEGV, SIGBUS, SIGILL] { signal(s) { n in print("✗ crashed: \(lastWords)"); fflush(stdout); signal(n, SIG_DFL); raise(n) } }
  if args.contains("-soak") { return soak(minutes: plain.first ?? 45, seed: UInt64(plain.dropFirst().first ?? 1), reopen: after["-reopen"] ?? 300) }
  var bad: Int32 = 0
  for s in plain.isEmpty ? seeds : plain.map({ UInt64($0) }) {
    let began = Date(), steps = Int(after["-steps"] ?? 1000)
    do {
      let l = try one(s, steps, Int(after["-every"] ?? 100))
      print("✓ seed \(s): \(steps) steps, \(Int(Date().timeIntervalSince(began))) s; \(l.sum)\n    \(l.done.sorted { $0.value > $1.value }.map { "\($0.key) \($0.value)" }.joined(separator: ", "))")
    } catch { bad = 1; print("✗ \((error as? Failure)?.what ?? "\(error)")") }
  }
  return bad
}
private func soak(minutes: Double, seed: UInt64, reopen: Double) -> Int32 {
  let began = Date(), end = began.addingTimeInterval(minutes * 60), c = Census()
  // (AppKit autoreleases what a window is made of: without a pool of its own the first view stays to the end)
  let l = autoreleasepool { Long(seed, 6000) }
  l.census = c
  c.note(l.r)
  var next = began.addingTimeInterval(reopen), opened = 0
  func say() { print("\(String(format: "%5.1f", Date().timeIntervalSince(began) / 60)) min, \(l.turn) steps, opened again \(opened) ×: \(c.line); tables \(l.r.t.map.tables.count), \(String(format: "%.0f", footprint())) MB") }
  say()
  // (what goes wrong is said, and the article begun anew: the counting goes on to the end)
  var bad = 0
  func trying(_ run: () throws -> Void) {
    do { try autoreleasepool { try run() } } catch {
      bad += 1
      print("✗ step \(l.turn): \((error as? Failure)?.what ?? "\(error)")\n    \(l.trail.joined(separator: "\n    "))\n    the article: \(l.r.d.string.debugDescription)\n    \(l.r.editor.spot()), \(l.r.editor.frame.size), \(l.r.editor.theme.size) pt")
      autoreleasepool { l.anew() }
    }
  }
  // (a pool each time: whatever only asks a view something leaves it in the one outside, till the end)
  while Date() < end, bad < 20 { autoreleasepool {
    l.turn += 1
    trying { try l.step() }
    // (a look now and then: the rest is writing)
    if l.turn % 1000 == 0 { trying { try l.look("fresh"); try l.backAndForth(false) } }
    if Date() >= next {
      trying { try l.reopen() }
      opened += 1
      // (AppKit lets go of what was closed a few seconds later: then there is one of each)
      let by = Date().addingTimeInterval(10)
      while !c.only(1), Date() < by { autoreleasepool { l.spin(0.1) } }
      if !c.only(1) { bad += 1; print("✗ step \(l.turn): something closed is still there: \(c.line)") }
      say()
      next = Date().addingTimeInterval(reopen)
    }
  } }
  print("\(bad == 0 ? "✓" : "✗") \(l.turn) steps, \(bad) went wrong")
  return bad == 0 ? 0 : 1
}

func registerLongTests() {
  check("long: 300 steps of anything in two articles (all of it: scripts/native.sh long)") {
    for s in [1, 2] as [UInt64] { _ = try one(s, 150, 75) }
  }
  check("long: closed and opened thirty times, nothing of it stays") {
    let l = autoreleasepool { Long(3, 1500) }, c = Census()
    l.census = c
    c.note(l.r)
    for _ in 0..<30 {
      l.turn += 1
      try autoreleasepool { try l.step() }
      try autoreleasepool { try l.reopen(0.01) }
    }
    // (AppKit lets go of the last few some seconds later; one left behind each time would be thirty)
    let by = Date().addingTimeInterval(10)
    while !c.only(3), Date() < by { autoreleasepool { l.spin(0.05) } }
    try expect(c.only(3), "still there: \(c.line)")
  }
}
