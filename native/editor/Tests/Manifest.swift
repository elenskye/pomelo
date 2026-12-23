// What the parser found in a text, written as the list scripts/editor-parity.mjs holds against bear.ts's (what each entry
// has: that file's start). `editor-test -parity [texts.json]`: {name: text} in (default: every corpus/*.md), {name: list} out.
import Foundation

private typealias Entry = [String: Any]

/// The article's own files, in the samples (the page knows them by name; the parser doesn't): the same rule as in the script.
private func own(_ name: String) -> Bool {
  !name.contains("://") && [".png", ".jpg", ".pdf"].contains { name.hasSuffix($0) }
}

func manifest(_ p: ParsedText) -> [[String: Any]] {
  var out: [Entry] = []
  let doc = p.string
  let shut = Set(markedFolds(p))
  func span(_ a: Int, _ b: Int) -> [Int] { [a, b] }

  /// Constructs as drawn: a picture that isn't the article's is its source; a file's label is its name, nothing in it.
  func marks(_ x: Inline) -> [NSRange] {
    if case .image(let name) = x.kind, !own(name) { return [] }
    return x.marks
  }
  func children(_ x: Inline) -> [Inline] {
    if case .link(let href) = x.kind, own(decodeName(href)) { return [] }
    return x.children
  }
  /// A file's label is words with escapes.
  func labelEscapes(_ x: Inline, _ base: Int, _ cell: Bool) -> [NSRange] {
    guard case .link(let href) = x.kind, own(decodeName(href)) else { return [] }
    return escapes(doc.substring(with: NSRange(location: base, length: NSMaxRange(x.content))) as NSString, in: x.content, cell: cell)
  }
  func inline(_ x: Inline, _ base: Int, _ up: String, cell: Bool = false) {
    var e: Entry = [:]
    func abs(_ r: NSRange) -> [Int] { span(base + r.location, base + NSMaxRange(r)) }
    let kind: String
    switch x.kind {
    case _ where x.isEscape: kind = "escape"
    case .code: kind = "code"
    case .math: kind = "math"
    case .image(let name): kind = "image"; e["name"] = name
    case .wiki(let target, let alias):
      kind = "wiki"
      e["target"] = target
      if let alias { e["alias"] = alias } else { e["escapes"] = x.escapes.map(abs) }
    case .footnote(let id): kind = "footnote"; e["id"] = id
    case .link(let href):
      let name = decodeName(href)
      if own(name) { kind = "attachment"; e["name"] = name; let l = labelEscapes(x, base, cell); if !l.isEmpty { e["escapes"] = l.map(abs) } } else { kind = "link"; e["href"] = href }
    case .bold: kind = "bold"
    case .italic: kind = "italic"
    case .strike: kind = "strike"
    case .underline: kind = "underline"
    case .highlight(let tint): kind = "highlight"; if let tint { e["tint"] = tint }
    case .autolink(let href): kind = "autolink"; e["href"] = href
    case .icon(let name): kind = "icon"; e["name"] = name
    case .tag(let name): kind = "tag"; e["name"] = name
    case .url(let href): kind = "url"; e["href"] = href
    }
    e["kind"] = kind
    e["up"] = up
    e["range"] = abs(x.range)
    e["content"] = abs(x.isEscape ? NSRange(location: x.content.location, length: 1) : x.content)
    e["marks"] = marks(x).map(abs)
    out.append(e)
    for c in children(x) { inline(c, base, "\(kind)@\(base + x.range.location)", cell: cell) }
  }

  for (i, line) in p.lines.enumerated() {
    let base = p.starts[i]
    var up: String?
    if let b = line.block {
      let block = p.blocks[b]
      var e: Entry = [:]
      let kind: String
      switch block.kind {
      case .fence(let lang): kind = "fence"; e["lang"] = lang
      case .math: kind = "math"
      case .table:
        kind = "table"
        let rule = p.string.substring(with: p.lineRange(block.lines.lowerBound + 1)) as NSString
        e["cols"] = tableColumns(rule).map { c -> [String: Any] in
          let align: Any = c.align.map { $0 == .left ? "left" : $0 == .right ? "right" : "center" } ?? NSNull()
          return ["align": align, "w": c.width.map { $0 as Any } ?? NSNull()]
        }
      case .quote(let callout, let folded): kind = "quote"; if let callout { e["callout"] = callout; e["folded"] = folded }
      }
      up = "\(kind)@\(p.starts[block.lines.lowerBound])"
      if block.lines.lowerBound == i {
        e["kind"] = kind
        e["range"] = span(base, NSMaxRange(p.lineRange(block.lines.upperBound - 1)))
        out.append(e)
      }
    }

    var e: Entry = [:]
    if let up { e["up"] = up }
    var kind = "", marks = line.marks, inlines = line.inlines
    let from = [line.quote, line.callout].compactMap { $0 }.map(NSMaxRange).max() ?? 0
    let end = line.fold?.location ?? line.length
    var words: Int? = marks.last.map(NSMaxRange) ?? from
    switch line.kind {
    case .blank: kind = "blank"; words = nil
    case .paragraph: kind = "paragraph"
    case .heading(let level): kind = "heading"; e["level"] = level
    case .list(let l):
      kind = "list"
      e["indent"] = l.indent
      e["level"] = l.level
      e["marker"] = doc.substring(with: NSRange(location: base + l.marker.location, length: l.marker.length))
      if let n = l.number { e["number"] = n }
      if l.task != nil { e["done"] = l.done }
      marks.append(NSRange(location: l.marker.location, length: l.body - l.marker.location))
      words = l.body
    case .rule: kind = "rule"; words = nil
    case .footnote(let id):
      kind = "footnoteDef"
      e["id"] = id
      while words! < end, [0x20, 0x09].contains(doc.character(at: base + words!)) { words! += 1 }
    case .image(let alt, let name):
      if own(name) { kind = "image"; e["alt"] = alt; e["name"] = name; words = nil } else {
        // not the article's: a line of words with its source in it
        kind = "paragraph"
        marks = []
        words = from
        inlines = parseInline(doc.substring(with: p.lineRange(i)) as NSString, in: NSRange(location: from, length: end - from))
      }
    case .embed(let target): kind = "embed"; e["target"] = target; words = nil
    case .fence: kind = "fence"; words = nil
    case .code: kind = "code"
    case .math: kind = "math"; words = nil
    case .tableRow(let head): kind = "tableRow"; e["head"] = head; words = nil
    case .tableRule: kind = "tableRule"; words = nil
    }
    marks += [line.quote, line.callout, line.fold].compactMap { $0 }
    e["kind"] = kind
    e["range"] = span(base, base + line.length)
    e["marks"] = marks.sorted { $0.location < $1.location }.map { span(base + $0.location, base + NSMaxRange($0)) }
    if let words { e["content"] = span(base + words, base + end) }
    if let r = foldRange(p, line: i) { e["folds"] = span(p.starts[r.lowerBound], NSMaxRange(p.lineRange(r.upperBound - 1))) }
    if shut.contains(i) { e["shut"] = true }
    out.append(e)

    let me = "\(kind)@\(base)"
    guard case .tableRow = line.kind else { inlines.forEach { inline($0, base, me) }; continue }
    let row = doc.substring(with: p.lineRange(i)) as NSString
    for c in cellSpans(row) {
      let mine = inlines.filter { $0.range.location >= c.words.location && NSMaxRange($0.range) <= NSMaxRange(c.words) }
      out.append([
        "kind": "cell", "up": me, "range": span(base + c.outer.location, base + NSMaxRange(c.outer)),
        "content": span(base + c.words.location, base + NSMaxRange(c.words)), "marks": [],
        "text": reads(row, base, c.words, mine),
      ])
      mine.forEach { inline($0, base, "cell@\(base + c.outer.location)", cell: true) }
    }
  }
  return out

  /// A cell's words with the marks gone.
  func reads(_ row: NSString, _ base: Int, _ words: NSRange, _ xs: [Inline]) -> String {
    var hidden = IndexSet()
    func hide(_ x: Inline) {
      for m in marks(x) + x.escapes + labelEscapes(x, base, true) { if let r = Range(m) { hidden.insert(integersIn: r) } }
      children(x).forEach(hide)
    }
    xs.forEach(hide)
    let cell = CellText(row.substring(with: words))
    var units: [unichar] = []
    for (k, u) in cell.words.utf16.enumerated() {
      let a = words.location + cell.at[k], b = words.location + max(cell.at[k] + 1, cell.at[k + 1])
      if !hidden.contains(integersIn: a..<b) { units.append(u) }
    }
    return String(utf16CodeUnits: units, count: units.count)
  }
}

func printManifests(_ file: String?) throws {
  var texts: [String: String] = [:]
  if let file {
    texts = try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: file))) as! [String: String]
  } else {
    let dir = URL(fileURLWithPath: "native/editor/corpus")
    for f in try FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil) where f.pathExtension == "md" {
      texts[f.deletingPathExtension().lastPathComponent] = try String(contentsOf: f, encoding: .utf8)
    }
  }
  let lists = texts.mapValues { manifest(ParsedText($0)) }
  FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: lists, options: [.sortedKeys, .withoutEscapingSlashes]))
}
