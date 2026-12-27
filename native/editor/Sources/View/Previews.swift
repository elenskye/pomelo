// Pictures, set-in notes, formulas and diagrams on lines of their own. Closed (the selection has no end in it) one is one
// character of the view, as large as what is drawn over it here; open, its source shows and what it draws stands under the
// last line, in room that line leaves (nothing of it is text). What isn't drawn yet takes the last picture's room, or a line's.
import AppKit

/// How a block looks, sizes with the room round it.
struct Preview {
  enum Look {
    case file(String), picture(Picture)
    case wait
    /// A note that isn't there.
    case gone(String)
    /// A diagram that can't be drawn.
    case failed(String)
  }
  var look: Look
  /// The whole of it, from the words' edge.
  var size: NSSize
  /// What is drawn, in that.
  var inside: NSRect
  /// Open: a line across its top.
  var ruled = false
}

extension EditorTextView {
  /// How wide the words are.
  var column: CGFloat { max(40, (textContainer!.size.width - styler.theme.gutter).rounded(.down)) }

  func renderKey(_ lines: Range<Int>) -> RenderKey? {
    let p = document.parsed, theme = styler.theme
    func text(_ r: Range<Int>) -> String { r.isEmpty ? "" : p.string.substring(with: NSRange(location: p.starts[r.lowerBound], length: NSMaxRange(p.lineRange(r.upperBound - 1)) - p.starts[r.lowerBound])) }
    switch p.lines[lines.lowerBound].kind {
    case .embed(let target): return RenderKey(kind: .note, source: target, size: theme.size, width: column, dark: drawings.dark, colour: "", version: drawings.versions[target] ?? "")
    case .math:
      var s = text(lines).trimmingCharacters(in: .whitespacesAndNewlines)
      if s.hasPrefix("$$") { s.removeFirst(2) }
      if s.hasSuffix("$$") { s.removeLast(2) }
      return RenderKey(kind: .math(display: true), source: s, size: theme.size, width: 0, dark: drawings.dark, colour: drawings.css(theme.text))
    case .fence: return RenderKey(kind: .diagram, source: text(lines.lowerBound + 1..<lines.upperBound - 1), size: theme.size, width: column, dark: drawings.dark, colour: "")
    default: return nil
    }
  }

  /// nil: nothing to draw (a formula that can't be, a picture that isn't there: the source is shown).
  func preview(_ lines: Range<Int>, open: Bool = false) -> Preview? {
    let theme = styler.theme, em = theme.size, w = column
    func boxed(_ look: Preview.Look, _ s: NSSize, over: CGFloat, under: CGFloat, x: CGFloat = 0, ruled: Bool = false) -> Preview {
      Preview(look: look, size: NSSize(width: w, height: (over + s.height + under).rounded(.up)), inside: NSRect(x: x, y: over, width: s.width, height: s.height), ruled: ruled)
    }
    func words(_ look: Preview.Look, _ s: String) -> Preview {
      let wide = (s as NSString).size(withAttributes: [.font: theme.body(em * 0.86)]).width
      return boxed(look, NSSize(width: min(w, wide + em * 1.6), height: (em * 2).rounded()), over: em * 0.35, under: em * 0.35)
    }
    if case .image(_, let name) = document.parsed.lines[lines.lowerBound].kind {
      guard let s = drawings.size(name) else { return nil }
      return boxed(.file(name), fitted(s, w), over: em * 0.3, under: em * 0.3)
    }
    guard let key = renderKey(lines) else { return nil }
    let at = document.parsed.starts[lines.lowerBound]
    var shown = drawings.get(key)
    if case .picture? = shown { recent[at] = key } else if shown == nil, let last = recent[at], last.kind == key.kind, case .picture(let p)? = drawings.renders.kept(last) {
      // (its places to click are of what it was)
      shown = .picture(Picture(image: p.image, size: p.size, descent: p.descent))
    }
    let note = key.kind == .note, ruled = open && !note
    let over = note ? em * 0.35 : em * 0.4 + (ruled ? em * 0.3 + 1 : 0), under = note ? em * 0.2 : em * 0.4
    switch shown {
    case .picture(let p)?:
      let k = min(1, w / p.size.width), s = NSSize(width: p.size.width * k, height: p.size.height * k)
      return boxed(.picture(p), s, over: over, under: under, x: note ? 0 : ((w - s.width) / 2).rounded(), ruled: ruled)
    case .gone?: return note ? words(.gone("这条笔记不在了"), "这条笔记不在了") : nil
    case .failed(let why)?:
      if case .math = key.kind { return nil }
      return boxed(.failed("画不出来：\(why.split(separator: "\n").first ?? "")"), NSSize(width: w, height: theme.lineHeight()), over: ruled ? em * 0.3 + 1 : 0, under: 0, ruled: ruled)
    default: return boxed(.wait, NSSize(width: w, height: theme.lineHeight()), over: over, under: under, ruled: ruled)
    }
  }
  /// A picture as large as its place lets it be.
  func fitted(_ s: NSSize, _ w: CGFloat, most: CGFloat = 520) -> NSSize {
    let k = min(1, w / s.width, most / s.height)
    return NSSize(width: max(1, (s.width * k).rounded()), height: max(1, (s.height * k).rounded()))
  }

  /// Formulas that can't be drawn, pictures that aren't there: they stay words.
  func broken(_ p: ParsedText) -> Set<Int> {
    var out = Set<Int>()
    for i in p.lines.indices { if case .image(_, let name) = p.lines[i].kind, p.lines[i].quote == nil, drawings.size(name) == nil { out.insert(i) } }
    for b in p.blocks where b.kind == .math && previewLines(p, b.lines.lowerBound) != nil {
      if case .failed? = renderKey(b.lines).flatMap(drawings.get) { out.insert(b.lines.lowerBound) }
    }
    return out
  }
  /// The colours of a code block. nil: nothing to colour.
  func codeKey(_ b: Block) -> RenderKey? {
    let p = document.parsed, last = b.lines.upperBound - 1
    // (one that nothing closes yet has code on its last line too)
    guard case .fence(let lang) = b.kind, !lang.isEmpty, lang != "mermaid", case let end = p.lines[last].kind == .fence ? last - 1 : last, end > b.lines.lowerBound else { return nil }
    let from = p.starts[b.lines.lowerBound + 1]
    return RenderKey(kind: .code(lang: lang), source: p.string.substring(with: NSRange(location: from, length: NSMaxRange(p.lineRange(end)) - from)), size: 0, width: 0, dark: false, colour: "")
  }

  /// The previews to be seen, each with its lines and its place in the view: the closed ones, and those under open ones.
  func previews(in chars: NSRange? = nil) -> [(lines: Range<Int>, open: Bool, frame: NSRect)] {
    var out: [(Range<Int>, Bool, NSRect)] = []
    let p = document.parsed
    for q in map.pieces where q.kind == .preview {
      let d = map.display(q.source.location)
      if let chars, d < chars.location || d >= NSMaxRange(chars) { continue }
      out.append((q.lines, false, tableFrame(q)))
    }
    for (i, h) in under {
      let d = map.display(NSMaxRange(p.lineRange(i)))
      if let chars, d < chars.location || d > NSMaxRange(chars) { continue }
      guard let lines = previewLines(p, i), let row = row(max(0, d - (d == length || p.lines[i].length > 0 ? 1 : 0))) else { continue }
      out.append((lines, true, NSRect(x: textContainerOrigin.x + styler.theme.gutter, y: row.maxY - h, width: column, height: h)))
    }
    return out
  }

  func drawPreviews(_ chars: NSRange) {
    for q in previews(in: chars) { if let v = preview(q.lines, open: q.open) { draw(v, q.frame) } }
    drawHits(chars)
  }
  private func draw(_ v: Preview, _ f: NSRect) {
    let theme = styler.theme, r = v.inside.offsetBy(dx: f.minX, dy: f.minY)
    if v.ruled {
      let l = NSBezierPath()
      l.move(to: NSPoint(x: f.minX, y: f.minY + theme.size * 0.3)); l.line(to: NSPoint(x: f.maxX, y: f.minY + theme.size * 0.3))
      l.setLineDash([3, 3], count: 2, phase: 0)
      theme.border.setStroke()
      l.stroke()
    }
    switch v.look {
    case .file(let name): drawings.draw(name, theme, r)
    case .picture(let p): p.image.draw(in: r, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
    case .wait:
      theme.code.withAlphaComponent(theme.code.alphaComponent * 0.5).setFill()
      NSBezierPath(roundedRect: r, xRadius: 10, yRadius: 10).fill()
    case .gone(let s):
      let b = NSBezierPath(roundedRect: r.insetBy(dx: 0.5, dy: 0.5), xRadius: 10, yRadius: 10)
      b.setLineDash([4, 3], count: 2, phase: 0)
      theme.border.setStroke()
      b.stroke()
      line(s, theme.body(theme.size * 0.86), theme.muted, r.insetBy(dx: theme.size * 0.8, dy: 0))
    case .failed(let s): line(s, theme.body(theme.size * 0.85), theme.destructive, r)
    }
  }
  private func line(_ s: String, _ f: NSFont, _ c: NSColor, _ r: NSRect) {
    let style = NSMutableParagraphStyle()
    style.lineBreakMode = .byTruncatingTail
    let a: [NSAttributedString.Key: Any] = [.font: f, .foregroundColor: c, .paragraphStyle: style]
    let h = (s as NSString).size(withAttributes: a).height
    (s as NSString).draw(in: NSRect(x: r.minX, y: r.midY - h / 2, width: r.width, height: h), withAttributes: a)
  }
  // MARK: clicks

  /// What a click there does: something in the picture, or (nil) its source.
  func previewHit(_ p: NSPoint) -> (lines: Range<Int>, opens: LinkTarget?)? {
    for q in previews() where q.frame.contains(p) {
      guard let v = preview(q.lines, open: q.open) else { return (q.lines, nil) }
      if case .picture(let pic) = v.look {
        let k = v.inside.width / max(1, pic.size.width)
        let at = NSPoint(x: (p.x - q.frame.minX - v.inside.minX) / k, y: (p.y - q.frame.minY - v.inside.minY) / k)
        for s in pic.spots where s.rect.insetBy(dx: -4, dy: -4).contains(at) {
          if s.action.hasPrefix("note/"), let id = Int(s.action.dropFirst(5)) { return (q.lines, .note(id)) }
        }
      }
      return (q.lines, nil)
    }
    return nil
  }
  /// True: it was on one. The caret goes to its source's end.
  func clickPreview(_ p: NSPoint) -> Bool {
    guard let hit = previewHit(p) else { return false }
    if let t = hit.opens { opened?(t); return true }
    guard tables?.cell.endComposing() != false else { return true }
    endComposing()
    guard !pending, let w = window else { return true }
    if w.firstResponder !== self, !w.makeFirstResponder(self) { return true }
    let t = document.parsed
    guard hit.lines.upperBound <= t.lines.count else { return true }
    document.history.cut()
    go(Place(selection: NSRange(location: NSMaxRange(t.lineRange(hit.lines.upperBound - 1)), length: 0)))
    return true
  }

  // MARK: what arrives

  func came(_ what: Drawings.Come) {
    if arrivals.isEmpty { DispatchQueue.main.async { [weak self] in self?.takeArrivals() } }
    arrivals.insert(what)
  }

  /// The lines drawn with any of these.
  func lines(with come: Set<Drawings.Come>) -> IndexSet {
    let p = document.parsed
    var maths = Set<String>(), marks = Set<String>(), files = Set<String>(), codes = Set<String>(), links = Set<NSString>()
    for c in come {
      switch c {
      case .file(let n): files.insert(n)
      case .link(let t): links.insert(t)
      case .render(let k):
        switch k.kind {
        case .math(false): maths.insert(k.source)
        case .mark(let n): marks.insert(n)
        case .code: codes.insert(k.source)
        default: break
        }
      }
    }
    var out = IndexSet()
    if !maths.isEmpty || !marks.isEmpty || !files.isEmpty || !links.isEmpty {
      func uses(_ x: Inline, _ at: Int) -> Bool {
        switch x.kind {
        case .math: return maths.contains(p.string.substring(with: NSRange(location: at + x.content.location, length: x.content.length)))
        case .icon(let n): return marks.contains("pm-\(n)")
        case .image(let n): return files.contains(n)
        case .wiki(let t, _) where !links.isEmpty && links.contains(linkKey(t)): return true
        case .wiki(let t, nil): return marks.contains("module/\(linkModule(t).key)")
        default: return x.children.contains { uses($0, at) }
        }
      }
      for i in p.lines.indices {
        if p.lines[i].inlines.contains(where: { uses($0, p.starts[i]) }) { out.insert(i) }
        if p.lines[i].quote != nil, case .image(_, let n) = p.lines[i].kind, files.contains(n) { out.insert(i) }
      }
    }
    if !codes.isEmpty {
      for b in p.blocks { if case .fence = b.kind, let k = codeKey(b), codes.contains(k.source) { out.insert(integersIn: b.lines) } }
    }
    return out
  }

  /// Everything the article is drawn with, what is in the window first: what nobody needs any more isn't drawn.
  func wantDrawings(scrolled: Bool = true) {
    guard !drawings.asked.isEmpty || !drawings.renders.fallen.isEmpty else { return }
    func chars(_ r: NSRect) -> NSRange { layout.characterRange(forGlyphRange: layout.glyphRange(forBoundingRect: r.offsetBy(dx: -textContainerOrigin.x, dy: -textContainerOrigin.y), in: textContainer!), actualGlyphRange: nil) }
    let round = visibleRect.insetBy(dx: 0, dy: -visibleRect.height), seen = chars(visibleRect), by = chars(round), p = document.parsed
    var first: [RenderKey] = [], rest: [RenderKey] = [], near: [RenderKey] = []
    func add(_ k: RenderKey, _ d: Int) {
      if NSLocationInRange(d, seen) { first.append(k) } else { rest.append(k) }
      if NSLocationInRange(d, by) { near.append(k) }
    }
    for q in map.pieces where q.kind == .preview { if let k = renderKey(q.lines) { add(k, map.display(q.source.location)) } }
    for i in under.keys { if let l = previewLines(p, i), let k = renderKey(l) { add(k, map.display(p.starts[i])) } }
    for b in p.blocks { if case .fence = b.kind, map.piece(line: b.lines.lowerBound) == nil, let k = codeKey(b) { add(k, map.display(p.starts[b.lines.lowerBound])) } }
    textStorage!.enumerateAttribute(.pmAtom, in: NSRange(location: 0, length: length)) { v, r, _ in
      if case .drawn(let k)? = (v as? AtomBox)?.kind { add(k, r.location) }
    }
    for b in p.blocks { if case .quote(let k?, _) = b.kind, let k = styler.theme.callouts[k].flatMap(layout.calloutKey) { add(k, map.display(p.starts[b.lines.lowerBound])) } }
    rest += (tables?.keys() ?? []) + (editor?.dressed?.suggests.wanted ?? [])
    drawings.bringBack(near + (tables?.keys(round) ?? []), scrolled: scrolled)
    drawings.want(first + (others?() ?? []) + rest)
  }
}

/// The module a `[[target]]` names, by its key, and how much of the target is that module's name (links.ts `targetOf`).
func linkModule(_ target: String) -> (key: String, prefix: Int) {
  for (key, label) in [("articles", "见字如面"), ("notes", "念念不忘"), ("books", "摸鱼读读"), ("films", "好奇看看"), ("games", "玩物有志")] {
    if target.hasPrefix(label + "/"), !target.dropFirst(label.count + 1).trimmingCharacters(in: .whitespaces).isEmpty { return (key, key == "articles" ? 0 : label.utf16.count + 1) }
  }
  return ("articles", 0)
}
