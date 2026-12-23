// What is shown is a function of the text, the folds, the caret and what has been drawn so far: after any row of edits,
// folds, moves, undos and pictures coming late, a view made afresh shows the same.
import AppKit

private let sample = "# 一\n甲 **乙** `丙`\n![](a.png)\n- 子 [字](https://e.com)\n  - 孙\n  $$\n  x^2\n  $$\n  - 孙二\n## 二\n| 甲 | 乙 |\n| --- | --- |\n| **A** 甲 `c` | [字](u) $x$ |\n\n```mermaid\ngraph TD\nA-->B\n```\n# 三\n> [!TIP]\n> 提示\n![[念念不忘/一条]]\n```js\nlet a = 1\n```\n段 $y$ 落 ![](b.png) 尾 :pm-star:\n# 四\n![](没有.png)"

func registerViewTests() {
  for part in 0..<4 { check("random view \(part + 1)/4: edits, folds, blocks opening and closing, undo, pictures late") {
    let keys: [Selector] = ["moveLeft:", "moveRight:", "moveUp:", "moveDown:", "moveRightAndModifySelection:", "moveDownAndModifySelection:", "moveWordRight:", "moveToEndOfLine:", "insertNewline:", "deleteBackward:", "deleteForward:", "insertTab:"].map { Selector($0) }
    let bits = ["a", "字", "\n", "# ", "- ", "$$", "```", "![](a.png)", "> ", "**"]
    for seed in stride(from: part, to: 40, by: 4) {
      var g = Seeded(UInt64(seed + 7000))
      let r = Rig(sample, at: 0)
      let source = r.drawing(["a.png": NSSize(width: 300, height: 120), "b.png": NSSize(width: 60, height: 80)], delay: 0.003)
      source.instead = { k in k.source.contains("文") ? .failed("不行") : nil }
      var trail: [String] = []
      let start = r.d.string
      for turn in 0..<70 {
        r.now += Double.random(in: 0...1.2, using: &g)
        if r.window.firstResponder !== r.t, Bool.random(using: &g) { r.editor.tables.out(0) }
        let text = r.d.string, folds = r.editor.folds
        var still = false
        switch Int.random(in: 0..<100, using: &g) {
        case 0..<22: let b = bits.randomElement(using: &g)!; trail.append("type \(b.debugDescription)"); r.input.insertText(b, replacementRange: r.none)
        case 22..<30: trail.append("word"); r.word("wen", "文")
        case 30..<55: let k = keys.randomElement(using: &g)!; trail.append("\(k)"); r.key(k)
        case 55..<65: let to = Int.random(in: 0...r.d.text.length, using: &g); trail.append("go \(to)"); r.go(to); still = true
        case 65..<70:
          let a = Int.random(in: 0...r.d.text.length, using: &g), b = Int.random(in: a...r.d.text.length, using: &g)
          trail.append("select \(a)..<\(b)"); r.go(a, b - a); still = true
        case 70..<84:
          let at = Int.random(in: 0...r.d.text.length, using: &g)
          trail.append("fold \(at)"); r.editor.toggleFold(at: at); still = true
        case 84..<86: trail.append("fold all"); r.editor.foldAll(); still = true
        case 86..<95: trail.append("undo"); r.undo()
        default: trail.append("redo"); r.redo()
        }
        let what = "seed \(seed), \(turn): \(trail.suffix(6)), folds \(folds) → \(r.editor.folds)"
        if still { try equal(r.d.string, text, what) }
        for f in r.editor.folds { try expect(Folding.hidden(r.d.parsed, f) != nil, "\(what): nothing to hide at \(f)") }
        let s = r.t.place.selection
        for q in r.t.map.pieces where r.window.firstResponder === r.t {
          for e in [s.location, NSMaxRange(s)] where !(q.kind == .fold && e == r.d.text.length && s.length > 0) { try expect(e <= q.source.location || e >= NSMaxRange(q.source) + (q.kind == .fold ? 1 : 0), "\(what): \(s) in \(q)") }
        }
        if Int.random(in: 0..<3, using: &g) == 0 { RunLoop.main.run(until: Date().addingTimeInterval(0.004)) }
        if turn % 4 != 0 { continue }
        r.settle()
        do { try r.check("seed \(seed)") } catch let f as Failure { throw Failure(what: f.what + "\n    after \(what)") }
      }
      while r.d.history.canRedo { r.redo() }
      let end = r.d.string
      while r.d.history.canUndo { r.undo() }
      try equal(r.d.string, start, "seed \(seed): all undone")
      r.settle()
      try r.check("seed \(seed), undone")
      while r.d.history.canRedo { r.redo() }
      try equal(r.d.string, end, "seed \(seed): all redone")
      r.settle()
      try r.check("seed \(seed), redone")
    }
  } }
}
