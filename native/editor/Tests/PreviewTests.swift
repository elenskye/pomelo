// Pictures, notes, formulas and diagrams: closed one character as large as what is drawn, open their source with that under
// it; and what comes late never moves what is being read.
import AppKit

private func at(_ r: Rig, _ s: String) -> Int { r.d.text.range(of: s).location }
private let four = "甲\n![图](a.png)\n乙\n![[念念不忘/一条]]\n丙\n$$\nx^2\n$$\n丁\n```mermaid\ngraph TD\nA-->B\n```\n戊"

/// Draws when it is told to.
private final class Held: RenderSource {
  var lost: ((RenderKey) -> Void)?
  private(set) var job: (key: RenderKey, done: (Rendered) -> Void)?
  func render(_ key: RenderKey, done: @escaping (Rendered) -> Void) { job = (key, done) }
  func answer() { if let j = job { job = nil; j.done(FakeRenderer.draw(j.key)) } }
}

func registerPreviewTests() {
  check("previews: one character each, open where the caret touches them") {
    let r = Rig(four, at: 0)
    r.drawing(["a.png": NSSize(width: 400, height: 200)])
    r.settle()
    let shut = "甲\n\u{FFFC}\n乙\n\u{FFFC}\n丙\n\u{FFFC}\n丁\n\u{FFFC}\n戊"
    try equal(r.t.string, shut)
    try r.check("closed")
    for (what, source) in [("![图]", "![图](a.png)"), ("![[", "![[念念不忘/一条]]"), ("$$", "$$\nx^2\n$$"), ("```m", "```mermaid\ngraph TD\nA-->B\n```")] {
      let a = at(r, what), b = a + source.utf16.count
      for e in [a, a + 2, b] {
        r.go(e)
        r.settle()
        try expect(r.t.string.contains(source), "\(what) open at \(e - a)")
        try equal(r.t.place.selection, NSRange(location: e, length: 0))
        try equal(r.t.under.count, 1, "\(what): its preview is under it")
        try r.check("open \(what)")
      }
      r.go(a - 1)
      try equal(r.t.string, shut, "closed again")
      r.go(b + 1)
      try equal(r.t.string, shut, "closed from behind")
      // a selection over it: closed; one that ends at it: open
      r.go(a - 1, b - a + 2)
      try equal(r.t.string, shut)
      r.go(a - 1, 1)
      try expect(r.t.string.contains(source), "an end at it")
    }
    r.window.makeFirstResponder(nil)
    r.t.showMarks()
    try equal(r.t.string, shut, "no keyboard: closed")
    try expect(!r.d.history.canUndo && r.d.revision == 0, "nothing is written")
  }
  check("previews: ↓ ← → through one") {
    let r = Rig("甲\n![](a.png)\n乙", at: 0)
    r.drawing(["a.png": NSSize(width: 40, height: 40)])
    r.go(1)
    r.key(#selector(NSResponder.moveRight(_:)))
    try equal(r.t.place.selection.location, 2)
    try equal(r.t.string, r.d.string)
    for i in 3...13 { r.key(#selector(NSResponder.moveRight(_:))); if i < 13 { try expect(r.t.place.selection.location > 2 && r.t.string == r.d.string, "\(i)") }; if r.t.place.selection.location == 12 { break } }
    r.key(#selector(NSResponder.moveRight(_:)))
    try equal(r.t.place.selection.location, 13)
    try equal(r.t.string, "甲\n\u{FFFC}\n乙")
    r.key(#selector(NSResponder.moveLeft(_:)))
    try equal(r.t.place.selection.location, 12)
    r.go(0)
    r.key(#selector(NSResponder.moveDown(_:)))
    try equal(r.t.place.selection.location, 2)
    r.key(#selector(NSResponder.moveDown(_:)))
    try equal(r.t.place.selection.location, 13)
    r.key(#selector(NSResponder.moveUp(_:)))
    try expect((2...12).contains(r.t.place.selection.location), "\(r.t.place)")
  }
  check("previews: sizes") {
    let r = Rig("![](small.png)\n![](wide.png)\n![](tall.png)\n![](gone.png)\n$$\nx\n$$\n尾", at: 0)
    r.go(r.d.text.length)
    r.drawing(["small.png": NSSize(width: 100, height: 50), "wide.png": NSSize(width: 1280, height: 640), "tall.png": NSSize(width: 520, height: 1040)])
    r.settle()
    func inside(_ i: Int) -> NSSize { r.t.preview(i..<i + 1)!.inside.size }
    try equal(inside(0), NSSize(width: 100, height: 50))
    try equal(inside(1), NSSize(width: 640, height: 320), "no wider than the words")
    try equal(inside(2), NSSize(width: 260, height: 520), "no taller than 520")
    try expect(r.t.preview(3..<4) == nil && r.t.string.contains("![](gone.png)"), "a missing file is only its source")
    let f = r.t.preview(4..<7)!
    try expect(abs(f.inside.midX - 320) <= 1, "a formula is in the middle: \(f.inside)")
    r.editor.setFrameSize(NSSize(width: 460, height: 700))
    r.settle()
    try expect(inside(1).width < 420 && inside(1).width == r.t.column, "a narrower window: \(inside(1))")
    try r.check("narrow")
  }
  check("previews: a picture's place is right before it is drawn; another file, another size") {
    let r = Rig("甲\n![](a.png)\n乙", at: 0)
    r.drawing(["a.png": NSSize(width: 100, height: 70)])
    let y = r.y(at(r, "乙"))
    r.settle()
    try equal(r.y(at(r, "乙")), y)
    r.editor.files = ["a.png": Rig.png(NSSize(width: 100, height: 170))]
    try equal(r.y(at(r, "乙")), y + 100)
    r.editor.files = [:]
    try r.check("gone")
  }
  check("previews: what can't be drawn") {
    let r = Rig("甲\n$$\n\\frac{\n$$\n乙\n```mermaid\nx\n```\n丙 $\\bad$ 丁\n![[念念不忘/没了]]\n尾", at: 0)
    let source = r.drawing()
    source.instead = { k in
      switch k.kind {
      case .math: return .failed(k.source)
      case .diagram: return .failed("Parse error on line 1")
      case .note: return .gone
      default: return nil
      }
    }
    r.editor.renders = Renders(source)
    r.settle()
    try equal(r.t.string, "甲\n$$\n\\frac{\n$$\n乙\n\u{FFFC}\n丙 $\\bad$ 丁\n\u{FFFC}\n尾", "the formula's source stays")
    try equal(r.t.textStorage!.attribute(.pmHidden, at: at(r, "$$"), effectiveRange: nil) == nil, true)
    try equal(r.t.textStorage!.attribute(.pmHidden, at: r.t.map.display(at(r, "$\\bad")), effectiveRange: nil) == nil, true)
    if case .failed(let s) = r.t.preview(5..<8)!.look { try equal(s, "画不出来：Parse error on line 1") } else { throw Failure(what: "the diagram") }
    if case .gone(let s) = r.t.preview(9..<10)!.look { try equal(s, "这条笔记不在了") } else { throw Failure(what: "the note") }
    try r.check("failed")
    r.go(at(r, "frac"))
    try equal(r.t.under, [:])
    try r.check("in it")
  }
  check("previews: a formula being written keeps the picture it had until the next one is there") {
    let r = Rig("$$\nx\n$$\n尾", at: 4)
    let source = r.drawing()
    r.settle()
    let h = r.t.under[2]!
    source.delay = 0.05
    r.type("+")
    try equal(r.t.under[2], h)
    if case .picture(let p) = r.t.preview(0..<3, open: true)!.look { try equal(p.spots.count, 0) } else { throw Failure(what: "no picture meanwhile") }
    r.settle()
    try r.check("drawn")
  }
  check("previews: the last line's, with no line break after it") {
    let r = Rig("甲\n$$\nx\n$$", at: 0)
    r.drawing()
    r.settle()
    let shut = r.t.frame.height
    r.t.minSize = .zero
    r.go(r.d.text.length)
    let q = r.t.previews().first { $0.open }!
    let row = r.t.row(r.t.length - 1)!
    try expect(abs(q.frame.maxY - row.maxY) < 1 && q.frame.height > 20, "in its line: \(q.frame) \(row)")
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    try expect(r.t.frame.height >= q.frame.maxY, "the view reaches under it: \(r.t.frame) \(q.frame) \(shut)")
  }
  check("previews: a click opens the source at its end, a note's button the note") {
    let r = Rig(four, at: 0)
    r.drawing(["a.png": NSSize(width: 400, height: 200)])
    r.settle()
    var opened: [LinkTarget] = []
    r.editor.opened = { opened.append($0) }
    let note = r.t.previews().first { r.d.parsed.lines[$0.lines.lowerBound].kind == .embed(target: "念念不忘/一条") }!
    try expect(r.t.clickPreview(NSPoint(x: note.frame.maxX - 24, y: note.frame.minY + 26)), "the button")
    try equal(opened, [.note(1)])
    try equal(r.t.place.selection.location, 0, "the caret stays")
    try expect(r.t.clickPreview(NSPoint(x: note.frame.minX + 40, y: note.frame.midY)), "the card")
    try equal(opened.count, 1)
    try equal(r.t.place.selection.location, at(r, "![[") + "![[念念不忘/一条]]".utf16.count)
    // the one under its source too
    let under = r.t.previews().first { $0.open }!
    r.go(at(r, "![[") + 3)
    try expect(r.t.clickPreview(NSPoint(x: under.frame.minX + 40, y: under.frame.midY)), "under it")
    try equal(r.t.place.selection.location, at(r, "![[") + "![[念念不忘/一条]]".utf16.count)
    try expect(!r.t.clickPreview(NSPoint(x: 200, y: 12)), "words")
  }
  check("previews: among words a line grows as tall as what is in it") {
    let r = Rig("甲\n落 ![](b.png) 尾 $x$ 与 :pm-star:\n乙", at: 0)
    r.drawing(["b.png": NSSize(width: 120, height: 90)])
    r.settle()
    let line = r.t.row(3)!
    try expect(line.height > 90 && line.height < 125, "\(line)")
    let boxes = r.t.textStorage!
    var kinds: [String] = []
    boxes.enumerateAttribute(.pmAtom, in: NSRange(location: 0, length: boxes.length)) { v, _, _ in
      switch (v as? AtomBox)?.kind { case .file(let n)?: kinds.append(n); case .drawn(let k)?: kinds.append("\(k.kind)"); default: break }
    }
    try equal(kinds.count, 3, "\(kinds)")
    try r.check("closed")
    r.go(at(r, "b.png"))
    try equal(r.t.row(3)!.height, r.t.styler.theme.lineHeight(), "open: words again")
    try r.check("open")
    r.go(at(r, "$x"))
    try r.check("in the formula")
    // the caret passes one in one step
    r.go(at(r, ":pm-star") - 1)
    let q = Rig("a:pm-star:b", at: 0)
    q.drawing()
    q.settle()
    q.window.makeFirstResponder(nil); q.t.showMarks()
    try equal(q.t.step(1, true), 10)
  }
  check("previews: one above comes late, what is read stays where it is") {
    let body = (1...60).map { "第 \($0) 行" }.joined(separator: "\n")
    let r = Rig("头\n```mermaid\ngraph TD\nA-->B\nB-->C\nC-->D\n```\n$$\nx\n$$\n段 $y$ 尾\n\(body)", at: 0)
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    let words = at(r, "第 20 行")
    r.t.scroll(NSPoint(x: 0, y: r.t.row(r.t.map.display(words))!.minY - 11))
    let was = r.y(words), top = r.editor.contentView.bounds.minY
    r.drawing(delay: 0.02)
    r.settle()
    try expect(abs(r.y(words) - was) <= 2, "\(was) → \(r.y(words))")
    try expect(r.editor.contentView.bounds.minY > top + 50, "something did grow above")
    try equal(r.t.place.selection.location, 0, "the caret stays")
    // at the very top nothing is scrolled away
    let q = Rig("```mermaid\ngraph TD\nA-->B\n```\n\(body)")
    q.drawing(delay: 0.02)
    q.settle()
    try equal(q.editor.contentView.bounds.minY, 0)
  }
  check("previews: scrolled to a line, those over it come before, meanwhile and after, one by one or many at once") {
    // (the lab's V1, whatever the machine is doing)
    let text = (0..<40).map { "$$\nx_{\($0)}\n$$\n\n第 \($0) 段的字在这里。" }.joined(separator: "\n\n"), line = (text as NSString).range(of: "第 22 段").location
    var g = Seeded(22)
    for before in [0, 1, 7, 22, 23, 24, 39, 40] {
      for most in [1, 2, 5, 40] {
        let source = Held(), r = Rig(text, at: 0), clip = r.editor.contentView, what = "\(before) before, \(most) at once"
        r.editor.renders = Renders(source)
        /// `n` more are there, in whatever order, and in the view.
        func come(_ n: Int) {
          for _ in 0..<n where source.job != nil {
            r.t.drawings.want(r.t.drawings.asked.sorted { $0.source < $1.source }.shuffled(using: &g))
            source.answer()
          }
          for _ in 0..<3 { RunLoop.main.run(until: Date()) }
        }
        come(before)
        r.t.scroll(NSPoint(x: 0, y: (r.y(line) + clip.bounds.minY).rounded()))
        let was = r.y(line)
        try expect(abs(was) <= 0.5, "\(what): scrolled there, it is at \(was)")
        while source.job != nil {
          come(Int.random(in: 1...most, using: &g))
          try expect(abs(r.y(line) - was) <= 0.5, "\(what): \(was) → \(r.y(line)), \(r.t.drawings.asked.count) to come")
        }
        try expect(r.t.drawings.asked.isEmpty && r.t.arrivals.isEmpty, "\(what): all there")
        // drawn with something else, all of them are gone and come again
        r.editor.renders = Renders(source)
        for _ in 0..<3 { RunLoop.main.run(until: Date()) }
        try expect(abs(r.y(line) - was) <= 0.5, "\(what), anew: \(was) → \(r.y(line))")
        while source.job != nil {
          come(Int.random(in: 1...most, using: &g))
          try expect(abs(r.y(line) - was) <= 0.5, "\(what), again: \(was) → \(r.y(line))")
        }
      }
    }
    // measured before one over it is there and gone to after: that is where it was, one picture (69 pt) higher
    let source = Held(), r = Rig(text, at: 0), clip = r.editor.contentView
    r.editor.renders = Renders(source)
    let y = r.y(line)
    source.answer()
    for _ in 0..<3 { RunLoop.main.run(until: Date()) }
    r.t.scroll(NSPoint(x: 0, y: y))
    try equal(clip.bounds.minY, y)
    try equal(r.y(line), 69)
  }
  check("previews: nothing comes in while composing, or frozen") {
    let r = Rig("甲\n\n$$\nx\n$$\n尾", at: 2)
    r.drawing(delay: 0.05)
    r.compose("ni")
    let shown = r.t.string, version = r.t.displayVersion
    for _ in 0..<10 { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
    try equal(r.t.string, shown)
    try equal(r.t.displayVersion, version)
    try expect(!r.t.arrivals.isEmpty, "waiting")
    r.input.insertText("你", replacementRange: r.none)
    r.settle()
    try expect(r.t.arrivals.isEmpty, "taken in")
    try r.check("composed")
    r.go(r.d.text.length)
    r.type("y")
    r.go(at(r, "x"))
    r.type("2")
    try expect(r.editor.freeze(), "freeze")
    let frozen = r.t.displayVersion
    for _ in 0..<10 { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) }
    try equal(r.t.displayVersion, frozen)
    r.editor.frozen = false
    r.settle()
    try r.check("thawed")
  }
  check("previews: what is in the window is drawn first, what is gone never") {
    let r = Rig((0..<60).map { "$$\nx_{\($0)}\n$$\n行" }.joined(separator: "\n"), at: 0)
    r.window.makeFirstResponder(nil)
    let source = r.drawing(delay: 0.002)
    r.t.layout.ensureLayout(for: r.t.textContainer!)
    r.t.scrollRangeToVisible(NSRange(location: r.t.length, length: 0))
    r.t.wantDrawings()
    r.settle()
    let order = source.asked.map(\.source)
    // (those above grow as they come and the words seen stay where they are: the last ones may leave the window meanwhile)
    try expect(order.firstIndex(of: "\nx_{54}\n")! < order.firstIndex(of: "\nx_{30}\n")!, "\(order.prefix(12))")
  }
}
