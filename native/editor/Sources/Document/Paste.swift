// What is on the clipboard, as 见字如面's Markdown (src/modules/articles/bear.ts): HTML first, then RTF, then plain text; files
// and pictures are only told apart here. HTML and RTF are read into the same few blocks, which are then written.
// - What has no formatting beyond paragraphs is pasted as its plain text, so Markdown copied as words stays Markdown; so is
//   code out of an editor (one `<pre>`, or nothing but monospaced divs).
// - A letter that would be a mark gets a `\` (`\# 1`, `\*a*`), no other does: each line is parsed again after it is written
//   and corrected until it reads as meant.
// - Dropped: bold in a heading or in a table's head, underlines in links and on or next to what is struck through, a background
//   behind a whole paragraph, white backgrounds, pictures without an address (`data:`, those in RTF).
// - A list's numbers are what shared/editor/lists.ts would make them: as they were at the top, from 1 further in (a
//   number an item says itself, `<li value>`, counts at the top; pasted, EditorDocument numbers them all on from the first).
import AppKit

enum Pasted: Equatable {
  /// Markdown (or the plain text).
  case text(String)
  case files([URL])
  case image(Data, NSPasteboard.PasteboardType)
}

/// Where it is pasted.
enum PasteInto: Equatable {
  case body, cell, code, formula, inlineCode
  /// Only the plain text goes there: ask `pasted` for that.
  var plain: Bool { self != .body && self != .cell }
}

func pasted(from board: NSPasteboard, plain: Bool) -> Pasted? {
  let words = board.string(forType: .string).map(cleaned).flatMap { $0.isEmpty ? nil : $0 }
  if plain { return words.map(Pasted.text) }
  let files = (board.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL]) ?? []
  if !files.isEmpty { return .files(files) }
  var picture: Pasted? {
    for name in ["public.png", "com.compuserve.gif", "public.jpeg", "public.heic", "public.tiff"] {
      let t = NSPasteboard.PasteboardType(name)
      if let d = board.data(forType: t), !d.isEmpty { return .image(d, t) }
    }
    return nil
  }
  if let html = board.string(forType: .html) ?? board.data(forType: .html).map({ String(decoding: $0, as: UTF8.self) }) {
    let read = Rich(html: html)
    // 「拷贝图像」 in a browser: the picture itself, not where it came from
    if read.onlyPicture, let picture { return picture }
    if let m = read.markdown { return .text(m) }
    if let words = words ?? read.anyway { return .text(words) }
  }
  let rtf = board.data(forType: .rtfd).flatMap { NSAttributedString(rtfd: $0, documentAttributes: nil) }
    ?? board.data(forType: .rtf).flatMap { NSAttributedString(rtf: $0, documentAttributes: nil) }
  if let rtf {
    let read = Rich(rtf)
    if let m = read.markdown { return .text(m) }
    if let words = words ?? read.anyway { return .text(words) }
  }
  return words.map(Pasted.text) ?? picture
}

/// nil: nothing to it that the plain text hasn't got.
func markdown(fromHTML html: String) -> String? { Rich(html: html).markdown }
func markdown(from text: NSAttributedString) -> String? { Rich(text).markdown }

/// What to write there, in the source text. Files and pictures aren't text: "".
func pasteText(_ p: Pasted, into: PasteInto) -> String {
  guard case .text(let s) = p else { return "" }
  switch into {
  case .body: return s
  case .cell: return cellPaste(s)
  case .code, .formula: return cleaned(s)
  case .inlineCode: return cleaned(s).split(whereSeparator: \.isNewline).joined(separator: " ")
  }
}

/// Markdown as one table cell's source: a line each, blocks' marks left out, `|` escaped.
func cellPaste(_ markdown: String) -> String {
  let p = ParsedText(CellText.lines(markdown))
  var out: [String] = [], formula: [String] = []
  for (i, l) in p.lines.enumerated() {
    let s = p.string.substring(with: p.lineRange(i)) as NSString
    var a = (l.callout ?? l.quote).map(NSMaxRange) ?? 0
    switch l.kind {
    case .blank, .rule, .fence, .tableRule: continue
    case .heading: a = l.marks.first.map(NSMaxRange) ?? a
    case .code:
      out.append(codeSpan(s as String) ?? s as String)
      continue
    case .math:
      formula.append(trimJSSpace(s.replacingOccurrences(of: "$$", with: "")))
      if let b = l.block, p.blocks[b].lines.upperBound == i + 1 {
        out.append("$" + formula.filter { !$0.isEmpty }.joined(separator: " ") + "$")
        formula = []
      }
      continue
    case .tableRow:
      out.append(cellSpans(s).map { trimJSSpace(CellText(s.substring(with: $0.words)).words) }.filter { !$0.isEmpty }.joined(separator: " "))
      continue
    default: break
    }
    // (a heading or a quote of nothing but its fold: that begins at the space before it, which is the mark's)
    out.append(trimJSSpace(s.substring(with: NSRange(location: a, length: max(0, (l.fold?.location ?? s.length) - a)))))
  }
  return CellText.whole(out.filter { !$0.isEmpty }.joined(separator: "\n"))
}

/// The words selected made a link to the address on the clipboard; nil when it is none, or they can't be a link's.
func linked(_ url: String, over: String) -> String? {
  var url = trimJSSpace(url)
  if url.lowercased().hasPrefix("www.") { url = "https://" + url }
  guard !url.contains(where: \.isWhitespace), url.range(of: "^(https?://.|mailto:.)", options: [.regularExpression, .caseInsensitive]) != nil, let to = address(url) else { return nil }
  let words = trimJSSpace(over)
  guard !words.isEmpty, !over.contains(where: \.isNewline) else { return nil }
  let out = "[\(words)](\(to))"
  let p = ParsedText(out)
  guard p.lines[0].inlines.count == 1, case .link = p.lines[0].inlines[0].kind, p.lines[0].inlines[0].range.length == out.utf16.count,
    !p.lines[0].inlines[0].children.contains(where: { if case .url = $0.kind { return true }; return false }) else { return nil }
  let at = (over as NSString).range(of: words)
  return (over as NSString).replacingCharacters(in: at, with: out)
}

/// `s` written so that none of it is a mark: plain words of a line (or in a cell's source).
func plainWords(_ s: String, cell: Bool = false) -> String {
  if isAllJSSpace(s as NSString, in: NSRange(location: 0, length: s.utf16.count)) { return s }
  var ink = Ink()
  for c in s.utf16 { ink.add(c, []) }
  return LineWriter(hrefs: []).written(ink, .init(prefix: "", kind: cell ? .cell : .words))
}

// ---------- characters ----------

/// Line breaks as LF, no-break spaces as spaces, nothing that can't be seen.
func cleaned(_ s: String) -> String { seenOnly(CellText.lines(s)).replacingOccurrences(of: "\u{A0}", with: " ") }

/// Without what can't be seen: zero-width and direction marks, soft hyphens, control characters. A joiner stays where it
/// makes something: an emoji of several, the scripts that join their letters.
private func seenOnly(_ s: String) -> String {
  func odd(_ v: UInt32) -> Bool {
    switch v {
    case 0..<9, 0xB..<0x20, 0x7F..<0xA0, 0xAD, 0x180E, 0x200B...0x200F, 0x2028...0x202E, 0x2060...0x206F, 0xFEFF, 0xFFF9...0xFFFC, 0xFFFE, 0xFFFF: return true
    default: return false
    }
  }
  guard s.unicodeScalars.contains(where: { odd($0.value) }) else { return s }
  let all = Array(s.unicodeScalars)
  func joins(_ i: Int) -> Bool {
    guard all.indices.contains(i) else { return false }
    let v = all[i].value
    return (0x600..<0x1100).contains(v) || (0x1780..<0x1900).contains(v) || v == 0xFE0F || v == 0x20E3 || (v > 0xFF && all[i].properties.isEmoji)
  }
  var out = String.UnicodeScalarView()
  for (i, c) in all.enumerated() {
    switch c.value {
    case 0xB, 0xC, 0x2028, 0x2029: out.append("\n")
    case 0x200C, 0x200D: if joins(i - 1), joins(i + 1) { out.append(c) }
    case let v where odd(v): break
    default: out.append(c)
    }
  }
  return String(out)
}

/// An address as a link's: nil for one that leads nowhere outside the page it was on.
func address(_ raw: String) -> String? {
  var s = String(raw.trimmingCharacters(in: .whitespacesAndNewlines).filter { !$0.isNewline && $0 != "\t" })
  if s.hasPrefix("//") { s = "https:" + s }
  guard let colon = s.firstIndex(of: ":") else { return nil }
  let scheme = s[..<colon].lowercased()
  guard scheme.count > 1, scheme.first!.isLetter, scheme.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || "+-.".contains($0)) }),
    !["javascript", "vbscript", "data", "blob", "about", "file", "cid", "webkit-fake-url", "applewebdata"].contains(scheme) else { return nil }
  return encodedAddress(s)
}

/// What an address can't be written with inside `](…)` (nor in a table's cell), percent-encoded; brackets only when one closes.
func encodedAddress(_ s: String) -> String {
  let brackets = s.contains(")")
  return s.unicodeScalars.map { c in
    switch c {
    case "(", ")": return brackets ? (c == "(" ? "%28" : "%29") : String(c)
    case "<", ">", "\"", "`", "|", "\\": return String(format: "%%%02X", c.value)
    default: return c.properties.isWhitespace || c.value < 0x20 ? String(c).utf8.map { String(format: "%%%02X", $0) }.joined() : String(c)
    }
  }.joined()
}

/// `s` as inline code; nil when it can't be (backticks at its ends would be its marks').
private func codeSpan(_ s: String) -> String? {
  guard !s.isEmpty, !s.hasPrefix("`"), !s.hasSuffix("`") else { return nil }
  let mark = String(repeating: "`", count: codeMark(Array(s.utf16)))
  return mark + s + mark
}
/// More backticks than are in it.
func codeMark(_ s: some Sequence<unichar>) -> Int {
  var most = 0, run = 0
  for c in s { run = c == 0x60 ? run + 1 : 0; most = max(most, run) }
  return most + 1
}

// ---------- what is pasted, before it is written ----------

/// One line's words, unit by unit. A formula's are written out, `$` and all (`.math`).
struct Ink: Equatable {
  fileprivate(set) var units: [unichar] = []
  fileprivate(set) var look: [Look] = []
  /// Which address of the paste's, -1: none.
  fileprivate(set) var link: [Int] = []
  var count: Int { units.count }

  mutating func add(_ c: unichar, _ l: Look, _ to: Int = -1) {
    units.append(c)
    look.append(l)
    link.append(to)
  }
  mutating func add(_ s: String, _ l: Look, _ to: Int = -1) { for c in s.utf16 { add(c, l, to) } }
  mutating func add(_ x: Ink) {
    units += x.units
    look += x.look
    link += x.link
  }
  func part(_ r: Range<Int>) -> Ink { Ink(units: Array(units[r]), look: Array(look[r]), link: Array(link[r])) }
  var trimmed: Ink {
    guard let a = units.firstIndex(where: { !isJSSpace($0) }), let b = units.lastIndex(where: { !isJSSpace($0) }) else { return Ink() }
    return part(a..<(b + 1))
  }
  /// All of its words look so.
  func all(_ l: Look) -> Bool { units.indices.allSatisfy { isJSSpace(units[$0]) || look[$0].contains(l) } }
  mutating func take(_ l: Look) { for i in look.indices { look[i].subtract(l) } }

  /// The stretches that look `l` (a link's: to one address).
  func stretches(_ l: Look) -> [Range<Int>] {
    var out: [Range<Int>] = [], i = 0
    while i < count {
      guard look[i].contains(l) else { i += 1; continue }
      var j = i + 1
      while j < count, look[j].contains(l), l != .link || link[j] == link[i] { j += 1 }
      out.append(i..<j)
      i = j
    }
    return out
  }

  /// Made what can be written: marks hold no spaces at their ends, a link no code with a `]`; what can't stand together doesn't.
  fileprivate func settled(_ hrefs: [String]) -> Ink {
    var x = trimmed
    for i in x.look.indices {
      if x.look[i].isSuperset(of: [.link, .code]), x.units[i] == 0x5D { x.look[i].remove(.link) }
      if !x.look[i].isDisjoint(with: [.link, .strike]) { x.look[i].remove(.underline) }
      if x.look[i].contains(.math) { x.look[i].remove(.code) }
    }
    for l in [Look.bold, .italic, .underline, .strike, .highlight, .code, .link] {
      for r in x.stretches(l) {
        for i in r { if isJSSpace(x.units[i]) { x.look[i].remove(l) } else { break } }
        for i in r.reversed() { if isJSSpace(x.units[i]) { x.look[i].remove(l) } else { break } }
      }
    }
    // backticks at its ends would be code's own
    for r in x.stretches(.code) where x.units[r.lowerBound] == 0x60 || x.units[r.upperBound - 1] == 0x60 {
      for i in r { x.look[i].remove(.code) }
    }
    // `~一~~~二~~` is neither
    for r in x.stretches(.underline) where (r.lowerBound > 0 && x.look[r.lowerBound - 1].contains(.strike)) || (r.upperBound < x.count && x.look[r.upperBound].contains(.strike)) {
      for i in r { x.look[i].remove(.underline) }
    }
    // an address shown as itself needs no link; `<…>` where what follows would be taken for more of it
    for r in x.stretches(.link) where x.link[r.lowerBound] >= 0 {
      let words = String(decoding: x.units[r], as: UTF16.self), to = hrefs[x.link[r.lowerBound]]
      // (`https://a.com/` shown without its slash is the same place, `https://a.com/b/` isn't)
      let host = words.range(of: "^https?://[^>\\s/?#]+$", options: .regularExpression) != nil
      guard to == encodedAddress(words) || host && to == encodedAddress(words) + "/", words.range(of: "^https?://[^>\\s]+$", options: .regularExpression) != nil else { continue }
      let ends = r.upperBound == x.count || isJSSpace(x.units[r.upperBound]) || "，。；！？、）】」』".utf16.contains(x.units[r.upperBound])
      let bare = ends && !".,;:!?)]'\"<，。；！？、）】」』".contains(words.last!) && (r.lowerBound == 0 || !isWordOrSlash(x.units[r.lowerBound - 1])) && x.look[r].allSatisfy { $0 == .link }
      for i in r {
        x.look[i].remove(.link)
        if !bare { x.look[i].insert(.autolink); x.look[i].remove(.code) }
      }
    }
    for i in x.look.indices where !x.look[i].contains(.link) { x.link[i] = -1 }
    return x
  }
}

private func isWordOrSlash(_ c: unichar) -> Bool { c == 0x2F || c == 0x5F || (c >= 0x30 && c <= 0x39) || (c < 0x80 && (c | 0x20) >= 0x61 && (c | 0x20) <= 0x7A) }

private extension Look {
  /// A background behind the words: a highlight unless the whole paragraph has one.
  static let tint = Look(rawValue: 32768)
}

private indirect enum PasteBlock {
  /// A paragraph, line by line.
  case words([Ink])
  case heading(Int, Ink)
  case rule
  case code(lang: String, String)
  case math(String)
  case item(PasteItem)
  case quote([PasteBlock])
  case table([[Ink]], [TableColumn])
}
private struct PasteItem {
  enum Marker { case bullet, number(Int), task(Bool), none }
  /// 0: the outermost list's.
  var level: Int
  /// `.none`: more of the item before it.
  var marker: Marker
  /// The first of a list at the top (what stood before it was another).
  var first = false
  var blocks: [PasteBlock]
}

/// Gathers blocks as they are read; words wait in `now` and `lines` until their paragraph ends.
private final class Flow {
  var blocks: [PasteBlock] = []
  private(set) var lines: [Ink] = []
  private(set) var now = Ink()
  /// The last of `now` is white space that swallows the next.
  private var soft = false
  var task: Bool?
  let rich: Rich
  init(_ r: Rich) { rich = r }

  var isEmpty: Bool { blocks.isEmpty && lines.isEmpty && now.trimmed.count == 0 }

  func add(_ ink: Ink) { now.add(ink); soft = false }
  /// `keep`: white space stays as it is, and a line break is one; `breaks`: only the latter.
  func text(_ units: [unichar], _ l: Look, _ link: Int, keep: Bool = false, breaks: Bool = false) {
    for c in units {
      switch c {
      case 0x0A where keep || breaks: newline()
      case 0x0D where keep: break
      case 0x20, 0x09, 0x0A, 0x0C, 0x0D:
        if keep { now.add(0x20, l, link); soft = false }
        else if now.count > 0, !soft { now.add(0x20, l, link); soft = true }
      case 0xA0: now.add(0x20, l, link); soft = false
      default: now.add(c, l, link); soft = false
      }
    }
  }
  /// `<br>`: the line ends, an empty one ends the paragraph.
  func newline() {
    if now.trimmed.count == 0 { paragraph() } else { line() }
  }
  func line() {
    let x = now.trimmed
    (now, soft) = (Ink(), false)
    if x.count > 0 { lines.append(x) }
  }
  func paragraph() {
    line()
    guard !lines.isEmpty else { return }
    let whole = lines.allSatisfy { $0.all(.tint) }
    blocks.append(.words(lines.map { line in
      var x = line
      for i in x.look.indices where x.look[i].contains(.tint) {
        x.look[i].remove(.tint)
        if !whole { x.look[i].insert(.highlight) }
      }
      return x.settled(rich.hrefs)
    }))
    lines = []
  }
  func block(_ b: PasteBlock) {
    paragraph()
    blocks.append(b)
  }
}

/// All words of `blocks` on one line, or as a cell's lines.
private func flat(_ blocks: [PasteBlock], _ gap: String) -> Ink {
  var out = Ink()
  func add(_ x: Ink) {
    guard x.count > 0 else { return }
    if out.count > 0 { out.add(gap, []) }
    out.add(x)
  }
  for b in blocks {
    switch b {
    case .words(let ls): ls.forEach(add)
    case .heading(_, let x): add(x)
    case .rule: break
    case .code(_, let s):
      for l in s.split(separator: "\n") {
        var x = Ink()
        x.add(String(l), .code)
        add(x.settled([]))
      }
    case .math(let s): add(formula(s, []))
    case .quote(let bs): add(flat(bs, gap))
    case .table(let rows, _): for r in rows { add(flat([.words(r)], " ")) }
    case .item(let i):
      var x = Ink()
      switch i.marker {
      case .bullet: x.add("- ", [])
      case .number(let n): x.add("\(n). ", [])
      case .task(let done): x.add(done ? "- [x] " : "- [ ] ", [])
      case .none: break
      }
      let words = flat(i.blocks, gap)
      if words.count > 0 { x.add(words); add(x) }
    }
  }
  return out
}

/// `$…$`, or the TeX as words where it can't be.
private func formula(_ tex: String, _ l: Look, _ link: Int = -1) -> Ink {
  let t = tex.split(whereSeparator: \.isWhitespace).joined(separator: " ")
  var x = Ink()
  if t.isEmpty { return x }
  if t.contains("$") { x.add(t, l, link) } else { x.add("$\(t)$", l.union(.math).subtracting(.code), link) }
  return x
}

// ---------- reading ----------

private final class Rich {
  fileprivate(set) var hrefs: [String] = []
  private var blocks: [PasteBlock] = []
  /// Nothing but code: its plain text is it.
  private var isCode = false
  private(set) var onlyPicture = false

  private var sawPicture = false, sawWords = false, sawMono = false, sawOther = false, sawTags = false

  /// The Markdown; nil when the plain text is as good.
  var markdown: String? { isCode || !blocks.contains(where: formatted) ? nil : anyway }
  /// The Markdown whatever it is, nil when there is nothing.
  var anyway: String? {
    let s = lay(blocks, hrefs)
    return s.isEmpty ? nil : s
  }
  private func formatted(_ b: PasteBlock) -> Bool {
    guard case .words(let lines) = b else { return true }
    return lines.contains { $0.look.contains { !$0.subtracting(.autolink).isEmpty } }
  }

  private func link(_ raw: String?) -> Int? {
    guard let to = raw.flatMap(address) else { return nil }
    if hrefs.last != to { hrefs.append(to) }
    return hrefs.count - 1
  }

  // ----- HTML -----

  private struct Context {
    var look: Look = []
    var link = -1
    /// In a link, one that leads nowhere too: its underline is only a link's.
    var inLink = false
    var keep = false, breaks = false
    var mono = false
    var lang = ""
    var level = -1
  }

  init(html: String) {
    let f = Flow(self)
    walk(parseHtml(html), Context(), f)
    f.paragraph()
    blocks = f.blocks
    if blocks.count == 1, case .code = blocks[0] { isCode = true }
    if sawMono, !sawOther, !sawTags { isCode = true }
    onlyPicture = sawPicture && !sawWords
  }

  private static let skipped: Set = ["head", "script", "style", "template", "button", "svg", "select", "datalist", "object", "canvas", "audio", "video", "map", "clipboard-copy"]
  /// Ends the paragraph before and after it; `lined`, only the line.
  private static let blocked: Set = ["p", "article", "aside", "details", "dl", "fieldset", "figcaption", "figure", "footer", "form", "header", "main", "nav", "section", "caption", "tr", "td", "th"]
  private static let lined: Set = ["div", "address", "center", "dt", "dd", "summary", "legend"]
  private static let plainTags: Set = ["#root", "html", "body", "div", "span", "br", "meta", "font"]

  private func walk(_ n: HtmlNode, _ c: Context, _ f: Flow) {
    if n.tag.isEmpty {
      let units = Array(seenOnly(String(decoding: n.text, as: UTF16.self)).utf16)
      if units.contains(where: { !isJSSpace($0) }) {
        sawWords = true
        if c.mono { sawMono = true } else { sawOther = true }
      }
      f.text(units, c.look, c.link, keep: c.keep, breaks: c.breaks)
      return
    }
    if Self.skipped.contains(n.tag) || maths(n, c, f) || hidden(n) { return }
    if !Self.plainTags.contains(n.tag) { sawTags = true }
    var c = c
    style(n, &c)
    let each = { (c: Context, f: Flow) in for k in n.kids { self.walk(k, c, f) } }
    switch n.tag {
    case "br": f.newline()
    case "hr": f.block(.rule)
    case "img": picture(n, c, f)
    case "input": if n["type"]?.lowercased() == "checkbox" { f.task = n["checked"] != nil }
    case "h1", "h2", "h3", "h4", "h5", "h6":
      f.paragraph()
      let inner = Flow(self)
      each(c, inner)
      inner.paragraph()
      var x = flat(inner.blocks, " ")
      if x.all(.bold) { x.take(.bold) }
      if x.count > 0 { f.blocks.append(.heading(Int(n.tag.dropFirst())!, x)) }
    case "pre": code(n, c, f)
    case "blockquote":
      f.paragraph()
      let inner = Flow(self)
      c.level = -1
      each(c, inner)
      inner.paragraph()
      if !inner.blocks.isEmpty { f.blocks.append(.quote(inner.blocks)) }
    case "ul", "ol", "menu", "dir":
      f.paragraph()
      c.level += 1
      var number = n.tag == "ol" ? max(0, min(Int(trimJSSpace(n["start"] ?? "")) ?? 1, 999_999_999)) : nil, first = c.level == 0
      items(n.kids, c, f, &number, &first)
    case "li": // out of any list
      f.paragraph()
      c.level = max(c.level, 0)
      var number: Int?, first = false
      items([n], c, f, &number, &first)
    case "table": table(n, c, f)
    case "p" where wordItem(n, c, f): break
    default:
      let display = n.style["display"] ?? ""
      if display.hasPrefix("inline") || display == "contents" { each(c, f) }
      else if Self.blocked.contains(n.tag) { f.paragraph(); each(c, f); f.paragraph() }
      else if Self.lined.contains(n.tag) || ["block", "flex", "grid", "list-item"].contains(display) { f.line(); each(c, f); f.line() }
      else { each(c, f) }
    }
  }

  private func hidden(_ n: HtmlNode) -> Bool {
    n["hidden"] != nil || n.style["display"] == "none" || n.style["visibility"] == "hidden" || n.style["mso-hide"] == "all"
  }

  private func style(_ n: HtmlNode, _ c: inout Context) {
    let s = n.style
    func set(_ l: Look, _ on: Bool) { if on { c.look.insert(l) } else { c.look.remove(l) } }
    if let w = s["font-weight"], w != "inherit" { set(.bold, w == "bold" || w == "bolder" || (Int(w) ?? 0) >= 600) }
    else if ["b", "strong"].contains(n.tag) { set(.bold, true) }
    if let i = s["font-style"], i != "inherit" { set(.italic, i.hasPrefix("italic") || i.hasPrefix("oblique")) }
    else if ["i", "em", "dfn", "var", "cite"].contains(n.tag) { set(.italic, true) }
    if n.tag == "a" {
      c.inLink = true
      if n["href"] != nil {
        c.link = link(n["href"]) ?? -1
        set(.link, c.link >= 0)
      }
    }
    // (a decoration runs through what is inside, whatever that says)
    let line = s["text-decoration-line"] ?? s["text-decoration"]
    if line?.contains("line-through") ?? ["s", "strike", "del"].contains(n.tag) { set(.strike, true) }
    if line?.contains("underline") ?? ["u", "ins"].contains(n.tag) { set(.underline, true) }
    if c.inLink { set(.underline, false) }
    if ["code", "kbd", "samp", "tt"].contains(n.tag) { set(.code, true) }
    if n.tag == "mark" { set(.highlight, true) }
    else if !Self.blocked.contains(n.tag), !Self.lined.contains(n.tag), !["li", "body", "html", "table", "ul", "ol", "pre", "blockquote", "code", "h1", "h2", "h3", "h4", "h5", "h6", "tbody", "thead"].contains(n.tag),
      let shown = (s["background-color"] ?? s["background"]).flatMap(tinted) { set(.tint, shown) }
    if let f = s["font-family"] ?? s["font"] { c.mono = monospaced(f) }
    if n.tag == "pre" { c.mono = true }
    switch s["white-space"] ?? "" {
    case "pre", "pre-wrap", "break-spaces": (c.keep, c.breaks) = (true, true)
    case "pre-line": (c.keep, c.breaks) = (false, true)
    case "normal", "nowrap": (c.keep, c.breaks) = (false, false)
    default: break
    }
    switch s["white-space-collapse"] ?? "" {
    case "preserve", "break-spaces": (c.keep, c.breaks) = (true, true)
    case "preserve-breaks": (c.keep, c.breaks) = (false, true)
    case "collapse": (c.keep, c.breaks) = (false, false)
    default: break
    }
    if let l = language(n) { c.lang = l }
  }

  /// Whether a background shows as one: nil when it says nothing, false for white.
  private func tinted(_ s: String) -> Bool? {
    if s.isEmpty || s.contains("gradient") || s.contains("url(") || ["none", "transparent", "initial", "inherit", "unset"].contains(where: s.hasPrefix) { return nil }
    if s.hasPrefix("white") || s.hasPrefix("window") { return false }
    var v: [Double] = []
    if s.hasPrefix("#") {
      var h = Array(s.dropFirst().prefix { $0.isASCII && $0.isHexDigit })
      if h.count < 6 { h = h.flatMap { [$0, $0] } }
      v = stride(from: 0, to: h.count - 1, by: 2).map { Double(Int(String(h[$0...($0 + 1)]), radix: 16)!) }
      if v.count == 4 { v[3] /= 255 }
    } else if s.hasPrefix("rgb") {
      v = s.drop { $0 != "(" }.dropFirst().prefix { $0 != ")" }.split { ", /".contains($0) }.map { $0.hasSuffix("%") ? (Double($0.dropLast()) ?? 0) / 100 : Double($0) ?? 0 }
    } else if s.contains("(") { return nil }
    else { return true } // a colour's name
    guard v.count >= 3 else { return nil }
    if v.count > 3, v[3] < 0.05 { return nil }
    return !v.prefix(3).allSatisfy { $0 >= 245 }
  }

  private func monospaced(_ family: String) -> Bool {
    ["mono", "menlo", "monaco", "consolas", "courier", "fira code", "source code", "cascadia"].contains { family.contains($0) }
  }

  private func language(_ n: HtmlNode) -> String? {
    let named = n["data-lang"] ?? n["data-language"] ?? n["data-lark-language"] ?? n.classes.lazy.compactMap { c in
      ["language-", "lang-", "highlight-source-", "highlight-text-"].first(where: c.hasPrefix).map { String(c.dropFirst($0.count)) }
    }.first
    guard let l = named?.lowercased().prefix(while: { !$0.isWhitespace && $0 != "`" }) else { return nil }
    return ["plaintext", "text", "plain", "none", "txt"].contains(String(l)) ? "" : String(l)
  }

  private func maths(_ n: HtmlNode, _ c: Context, _ f: Flow) -> Bool {
    let whole = n.tag == "math" || n.tag == "mjx-container" || n.classes.contains { ["katex-display", "katex", "mwe-math-element", "MathJax", "MathJax_Display"].contains($0) }
    guard whole, let a = n.first({ $0.tag == "annotation" && $0["encoding"] == "application/x-tex" }) else { return false }
    let tex = a.words.trimmingCharacters(in: .whitespacesAndNewlines)
    let display = n.classes.contains { $0 == "katex-display" || $0 == "MathJax_Display" } || n["display"] == "true" || n["display"] == "block"
      || n.first { $0.tag == "math" && $0["display"] == "block" } != nil
    (sawWords, sawTags) = (true, true)
    if tex.isEmpty { return true }
    if display, !tex.contains("$$") { f.block(.math(tex)) } else { f.add(formula(tex, c.look, c.link)) }
    return true
  }

  private func picture(_ n: HtmlNode, _ c: Context, _ f: Flow) {
    let alt = seenOnly(n["alt"] ?? "").split(whereSeparator: \.isWhitespace).joined(separator: " ")
    // an emoji drawn as a picture is that emoji
    if !alt.isEmpty, alt.count <= 2, alt.unicodeScalars.allSatisfy({ $0.value > 0xFF && ($0.properties.isEmoji || $0.value == 0xFE0F || $0.value == 0x200D) }) {
      f.text(Array(alt.utf16), c.look, c.link)
      sawWords = true
      return
    }
    sawPicture = true
    if n["width"] == "1" || n["height"] == "1" { return }
    guard let to = link(n["src"]) ?? link(n["data-src"]) else { return }
    var x = Ink()
    x.add(alt.isEmpty ? "图片" : alt, c.look.subtracting([.code, .underline]).union(.link), to)
    f.add(x)
  }

  private func code(_ n: HtmlNode, _ c: Context, _ f: Flow) {
    var lang = c.lang
    // a page's own code box has its language and buttons in the <pre> too: only what is in <code> is the code
    var inside: [HtmlNode] = []
    func find(_ n: HtmlNode) { for k in n.kids { if k.tag == "code" { inside.append(k) } else { find(k) } } }
    find(n)
    let whole = raw(n, except: false)
    var s = whole
    if !inside.isEmpty {
      if let l = inside.lazy.compactMap(language).first { lang = l }
      let apart = inside.contains { $0.classes.contains { $0.hasPrefix("language-") || $0.hasPrefix("lang-") || $0.hasPrefix("hljs") || $0.hasPrefix("whitespace-pre") } }
      if apart || trimJSSpace(raw(n, except: true)).isEmpty { s = inside.map { raw($0, except: false) }.joined(separator: inside.count > 1 ? "\n" : "") }
    }
    s = cleaned(s)
    // (the last line's end is no line of its own)
    if s.hasSuffix("\n") { s.removeLast() }
    guard !trimJSSpace(s).isEmpty else { return }
    (sawWords, sawMono) = (true, true)
    f.block(.code(lang: lang, s))
  }
  /// The words as they stand in a <pre>; `except`: those in <code> left out.
  private func raw(_ n: HtmlNode, except: Bool) -> String {
    var out = "", pending = false
    func go(_ n: HtmlNode) {
      if n.tag.isEmpty {
        let s = String(decoding: n.text, as: UTF16.self)
        if s.isEmpty { return }
        if pending { out += "\n"; pending = false }
        out += s
        return
      }
      if Self.skipped.contains(n.tag) || hidden(n) || (except && n.tag == "code") || n.classes.contains(where: { ["line-number", "line-numbers", "lineno", "linenos", "gutter"].contains($0) }) { return }
      if n.tag == "br" { if pending { out += "\n"; pending = false }; out += "\n"; return }
      let block = Self.lined.contains(n.tag) || Self.blocked.contains(n.tag)
      if block, !out.isEmpty, !out.hasSuffix("\n") { pending = true }
      n.kids.forEach(go)
      if block, !out.isEmpty, !out.hasSuffix("\n") { pending = true }
    }
    n.kids.forEach(go)
    return CellText.lines(out)
  }

  private func items(_ kids: [HtmlNode], _ c: Context, _ f: Flow, _ number: inout Int?, _ first: inout Bool) {
    for k in kids {
      if k.tag == "li" {
        if hidden(k) { continue }
        sawTags = true
        if number != nil, let n = k["value"].flatMap({ Int(trimJSSpace($0)) }) { number = max(0, min(n, 999_999_999)) }
        let inner = Flow(self)
        var own = c
        style(k, &own)
        for x in k.kids { walk(x, own, inner) }
        inner.paragraph()
        let kind = k["data-list"] ?? ""
        let task = inner.task ?? (kind == "check" ? false : kind == "done" || kind == "checked" ? true : nil)
        let words = inner.blocks.prefix { if case .item = $0 { return false }; return true }
        if !words.isEmpty {
          f.blocks.append(.item(PasteItem(level: c.level, marker: task.map { .task($0) } ?? number.map { .number($0) } ?? .bullet, first: first, blocks: Array(words))))
          first = false
        }
        // what comes after the lists inside it is still the item's
        for b in inner.blocks.dropFirst(words.count) {
          if case .item = b { f.blocks.append(b) } else { f.blocks.append(.item(PasteItem(level: c.level, marker: .none, blocks: [b]))) }
        }
        if !inner.blocks.isEmpty { number = number.map { min($0, 999_999_998) + 1 } }
      } else if ["ul", "ol", "menu"].contains(k.tag) {
        walk(k, c, f)
      } else if k.tag.isEmpty {
        if k.text.contains(where: { !isJSSpace($0) }) { walk(k, c, f); f.paragraph() }
      } else if !Self.skipped.contains(k.tag), !hidden(k) {
        items(k.kids, c, f, &number, &first)
      }
    }
  }

  /// Word and WPS write a list as paragraphs that say which level they are, the marker among their words.
  private func wordItem(_ n: HtmlNode, _ c: Context, _ f: Flow) -> Bool {
    guard let list = n.style["mso-list"], let at = list.range(of: "level"), let level = Int(list[at.upperBound...].prefix { $0.isNumber }) else { return false }
    let mark = { (n: HtmlNode) in n.style["mso-list"] == "ignore" }
    let marker = trimJSSpace(n.first(mark)?.words ?? "")
    f.paragraph()
    let inner = Flow(self)
    func go(_ n: HtmlNode, _ c: Context) {
      if mark(n) { return }
      // (the marker can be a few spans deep)
      if n.first(mark) == nil { return walk(n, c, inner) }
      var c = c
      style(n, &c)
      n.kids.forEach { go($0, c) }
    }
    n.kids.forEach { go($0, c) }
    inner.paragraph()
    if !inner.blocks.isEmpty { f.blocks.append(.item(PasteItem(level: max(0, min(level, 9) - 1), marker: listMarker(marker), blocks: inner.blocks))) }
    return true
  }

  /// `1.` `(2)` `b)` `三、` count, `·` and the letters Wingdings draws as bullets don't.
  private func listMarker(_ s: String) -> PasteItem.Marker {
    if let n = s.split(whereSeparator: { !$0.isASCII || !$0.isNumber }).last.flatMap({ Int($0) }), n < 1_000_000_000 { return .number(n) }
    return s.count > 1 && s.contains(where: \.isLetter) && s.contains(where: { ".)、）".contains($0) }) ? .number(1) : .bullet
  }

  private func table(_ n: HtmlNode, _ c: Context, _ f: Flow) {
    f.paragraph()
    var rows: [[HtmlNode]] = []
    func find(_ n: HtmlNode) {
      for k in n.kids where !hidden(k) {
        if k.tag == "tr" { rows.append(k.kids.filter { ($0.tag == "td" || $0.tag == "th") && !hidden($0) }) }
        else if ["thead", "tbody", "tfoot"].contains(k.tag) { find(k) }
        else if k.tag == "caption" { walk(k, c, f) }
      }
    }
    find(n)
    rows.removeAll(where: \.isEmpty)
    // one cell, or tables in it: only there to place things
    if rows.reduce(0, { $0 + $1.count }) < 2 || rows.contains(where: { $0.contains { $0.first { $0.tag == "table" } != nil } }) {
      for r in rows { for k in r { walk(k, c, f) } }
      return
    }
    var grid: [[Ink]] = [], aligns: [[TableColumn.Align?]] = [], down: [Int: Int] = [:]
    for r in rows {
      var cells: [Ink] = [], own: [TableColumn.Align?] = []
      func skip() { while let left = down[cells.count], left > 0 { down[cells.count] = left - 1; cells.append(Ink()); own.append(nil) } }
      for k in r {
        skip()
        var inside = c
        inside.level = -1
        style(k, &inside)
        let inner = Flow(self)
        for x in k.kids { walk(x, inside, inner) }
        inner.paragraph()
        var x = flat(inner.blocks, "\n")
        if grid.isEmpty, x.all(.bold) { x.take(.bold) }
        let align: TableColumn.Align? = switch k.style["text-align"] ?? k["align"]?.lowercased() ?? "" { case "left": .left; case "center": .center; case "right": .right; default: nil }
        for i in 0..<max(1, min(Int(k["colspan"] ?? "") ?? 1, 100)) {
          if let span = Int(k["rowspan"] ?? ""), span > 1 { down[cells.count] = span - 1 }
          cells.append(i == 0 ? x : Ink())
          own.append(align)
        }
      }
      skip()
      grid.append(cells)
      aligns.append(own)
    }
    add(grid, aligns, f)
  }

  private func add(_ rows: [[Ink]], _ aligns: [[TableColumn.Align?]], _ f: Flow) {
    let n = rows.map(\.count).max() ?? 0
    let grid = rows.map { $0 + Array(repeating: Ink(), count: n - $0.count) }
    guard grid.contains(where: { $0.contains { $0.count > 0 } }) else { return }
    // a column's: what its head says, else what all its cells with words agree on
    let columns = (0..<n).map { k -> TableColumn in
      let said = aligns.indices.filter { k < aligns[$0].count && (rows[$0][k].count > 0 || $0 == 0) }.map { aligns[$0][k] }
      let body = said.dropFirst()
      return TableColumn(align: (said.first ?? nil) ?? (body.allSatisfy { $0 == body.first } ? body.first ?? nil : nil), width: nil)
    }
    f.blocks.append(.table(grid, columns))
  }

  // ----- RTF -----

  init(_ text: NSAttributedString) {
    let s = text.string as NSString, f = Flow(self)
    var at = 0, table: (NSTextTable, [[(NSTextTableBlock, Flow)]])?
    func endTable() {
      guard let (_, rows) = table else { return }
      table = nil
      var grid: [[Ink]] = [], aligns: [[TableColumn.Align?]] = []
      for (r, row) in rows.enumerated() {
        for (b, inner) in row {
          while grid.count <= r { grid.append([]); aligns.append([]) }
          inner.paragraph()
          var x = flat(inner.blocks, "\n")
          if r == 0, x.all(.bold) { x.take(.bold) }
          while grid[r].count <= b.startingColumn { grid[r].append(Ink()); aligns[r].append(nil) }
          grid[r][b.startingColumn] = x
        }
        while grid.count <= r { grid.append([]); aligns.append([]) }
      }
      add(grid, aligns, f)
    }
    var spaced = false
    while at < s.length {
      let p = s.paragraphRange(for: NSRange(location: at, length: 0))
      at = NSMaxRange(p)
      let style = text.attribute(.paragraphStyle, at: p.location, effectiveRange: nil) as? NSParagraphStyle
      if let b = style?.textBlocks.first as? NSTextTableBlock, b.startingRow < 10_000, b.startingColumn < 1000 {
        if table?.0 !== b.table { f.paragraph(); endTable(); table = (b.table, []) }
        while table!.1.count <= b.startingRow { table!.1.append([]) }
        let row = b.startingRow
        if table!.1[row].last?.0.startingColumn != b.startingColumn { table!.1[row].append((b, Flow(self))) }
        let inner = table!.1[row].last!.1
        read(text, p, inner)
        inner.line()
        continue
      }
      if table != nil { endTable() }
      let words = s.substring(with: p)
      if trimJSSpace(words).isEmpty { f.paragraph(); continue }
      if let level = style?.headerLevel, level > 0 {
        let inner = Flow(self)
        read(text, p, inner)
        inner.paragraph()
        var x = flat(inner.blocks, " ")
        if x.all(.bold) { x.take(.bold) }
        if x.count > 0 { f.block(.heading(min(level, 6), x)) }
      } else if let lists = style?.textLists, let list = lists.last {
        // its marker stands in the text, between tabs
        var from = p, marker = ""
        let parts = words.split(separator: "\t", maxSplits: 2, omittingEmptySubsequences: false)
        if parts.count == 3, parts[0].isEmpty { marker = String(parts[1]) } else if parts.count >= 2, parts[0].count < 8 { marker = String(parts[0]) }
        if !marker.isEmpty {
          let skip = marker.utf16.count + (words.hasPrefix("\t") ? 2 : 1)
          from = NSRange(location: p.location + skip, length: p.length - skip)
        }
        let inner = Flow(self)
        read(text, from, inner)
        inner.paragraph()
        let kind: PasteItem.Marker = switch list.markerFormat { case .box: .task(false); case .check: .task(true); default: listMarker(marker) }
        if !inner.blocks.isEmpty { f.block(.item(PasteItem(level: lists.count - 1, marker: kind, blocks: inner.blocks))) }
      } else {
        if spaced || (style?.paragraphSpacingBefore ?? 0) > 0 { f.paragraph() }
        read(text, p, f)
        f.line()
      }
      spaced = (style?.paragraphSpacing ?? 0) > 0
    }
    endTable()
    f.paragraph()
    blocks = f.blocks
    isCode = sawMono && !sawOther
  }

  private func read(_ text: NSAttributedString, _ r: NSRange, _ f: Flow) {
    text.enumerateAttributes(in: r) { a, r, _ in
      let words = seenOnly((text.string as NSString).substring(with: r).trimmingCharacters(in: ["\n", "\r", "\u{2029}"]))
      let traits = (a[.font] as? NSFont)?.fontDescriptor.symbolicTraits ?? []
      let mono = traits.contains(.monoSpace)
      if !trimJSSpace(words).isEmpty { if mono { sawMono = true } else { sawOther = true } }
      let to = link((a[.link] as? URL)?.absoluteString ?? a[.link] as? String) ?? -1
      func on(_ k: NSAttributedString.Key) -> Bool { (a[k] as? Int ?? 0) != 0 }
      var l: Look = []
      if traits.contains(.bold) { l.insert(.bold) }
      if traits.contains(.italic) || (a[.obliqueness] as? Double ?? 0) > 0 { l.insert(.italic) }
      if on(.underlineStyle), a[.link] == nil { l.insert(.underline) }
      if on(.strikethroughStyle) { l.insert(.strike) }
      if mono { l.insert(.code) }
      if to >= 0 { l.insert(.link) }
      if let c = (a[.backgroundColor] as? NSColor)?.usingColorSpace(.sRGB), c.alphaComponent >= 0.05,
        min(c.redComponent, c.greenComponent, c.blueComponent) * 255 < 245 { l.insert(.tint) }
      f.text(Array(words.utf16), l, to, keep: true)
    }
  }
}

// ---------- writing ----------

private struct Prefix {
  enum Kind: Equatable { case words, heading, item, cell }
  var prefix: String
  var kind: Kind
}

private func lay(_ blocks: [PasteBlock], _ hrefs: [String]) -> String {
  let writer = LineWriter(hrefs: hrefs)
  var out: [String] = []
  /// Each level's last number (nil: a bullet), from the outermost.
  var numbers: [Int?] = []
  func blank(_ prefix: String) {
    let b = prefix.contains(">") ? String(prefix[...prefix.lastIndex(of: ">")!]) : ""
    if let last = out.last, last != b { out.append(b) }
  }
  func words(_ x: Ink, _ prefix: String, _ kind: Prefix.Kind) { out.append(writer.written(x, .init(prefix: prefix, kind: kind), after: out.last)) }

  /// `head`: what the first line has in front of it; `rest`: the others.
  func put(_ blocks: [PasteBlock], _ head: String, _ rest: String, inItem: Bool) {
    var prefix = head, isItem = false, apart = false
    for (i, b) in blocks.enumerated() {
      let wasItem = isItem, wasApart = apart
      switch b { case .code, .table, .math: apart = true; default: apart = false }
      // a quote holds only lines of words: a block of another kind stands between two
      let quoted = rest.contains(">"), own = quoted ? "" : rest
      let gap = quoted && (apart || wasApart) ? "" : rest
      if case .item(let x) = b { isItem = true; if i > 0, !wasItem || x.first { blank(gap) } }
      else {
        isItem = false
        if i > 0, !inItem { blank(gap) }
        if !inItem { numbers = [] }
      }
      // (nor does one start on an item's own line)
      var below = apart
      if case .quote = b { below = true }
      if below, head != rest, prefix == head { out.append(prefix); prefix = rest }
      if apart, quoted { blank("") }
      switch b {
      case .words(let lines):
        for l in lines { words(l, prefix, prefix == head && head != rest ? .item : .words); prefix = rest }
      case .heading(let n, let x):
        if inItem { words(x, prefix, prefix == head && head != rest ? .item : .words) } else { words(x, prefix + String(repeating: "#", count: n) + " ", .heading) }
      case .rule: out.append((inItem ? "" : prefix) + "---")
      case .code(let lang, let s):
        let lines = s.components(separatedBy: "\n")
        let fence = String(repeating: "`", count: max(3, lines.map { l in codeMark(l.utf16) }.max()!))
        out += [own + fence + lang] + lines + [own + fence]
      case .math(let tex):
        let lines = tex.components(separatedBy: .newlines).filter { !$0.allSatisfy(\.isWhitespace) }
        out += lines.count == 1 ? ["\(own)$$\(lines[0])$$"] : ["\(own)$$"] + lines + ["\(own)$$"]
      case .table(let rows, let columns):
        for (r, row) in rows.enumerated() {
          out.append(own + "| " + row.map { writer.written($0, .init(prefix: "", kind: .cell)) }.joined(separator: " | ") + " |")
          if r == 0 { out.append(own + tableRule("", columns)) }
        }
      case .quote(let inner):
        put(inner, prefix + "> ", rest + "> ", inItem: false)
      case .item(let x):
        let indent = String(repeating: "  ", count: x.level)
        var marker = indent + "  "
        while numbers.count > x.level + 1 { numbers.removeLast() }
        let had = numbers.count == x.level + 1 ? numbers[x.level] : nil
        while numbers.count <= x.level { numbers.append(nil) }
        switch x.marker {
        case .none: break
        case .bullet: marker = indent + "- "; numbers[x.level] = nil
        case .task(let done): marker = indent + (done ? "- [x] " : "- [ ] "); numbers[x.level] = nil
        case .number(let n):
          let k = x.level == 0 ? n : (had ?? 0) + 1
          numbers[x.level] = k
          marker = indent + "\(k). "
        }
        put(x.blocks, rest + marker, rest + indent + "  ", inItem: true)
      }
      prefix = rest
    }
  }
  put(blocks, "", "", inItem: false)
  return out.joined(separator: "\n")
}

/// Writes one line's (or cell's) words with their marks, and makes sure they read back.
private struct LineWriter {
  let hrefs: [String]

  /// `after`: the line before it (under one with a `|`, dashes would make a table).
  func written(_ ink: Ink, _ p: Prefix, after: String? = nil) -> String {
    var ink = ink
    if ink.count == 0 { return p.kind == .cell ? "" : p.prefix }
    /// The units with a `\` before them; whether an address may still be put in `<>`.
    var plain: Set<Int> = [], links = true
    while true {
      var fixes: [Fix] = [], line = ""
      for v in 0..<4 {
        let (md, from) = marks(ink, plain, v, cell: p.kind == .cell)
        line = p.prefix + String(decoding: md, as: UTF16.self)
        guard let found = check(ink, line, from, p, after, plain) else { return line }
        if fixes.isEmpty { fixes = found }
      }
      // (each only adds a `\` or takes a look: there is an end to it)
      if fixes.reduce(false, { apply($1, &ink, &plain, links) || $0 }) { continue }
      // no letter is to blame: perhaps one of the marks' own, in one or next to it
      let near = ink.units.indices.filter { i in "*_~=".utf16.contains(ink.units[i]) && [i - 1, i, i + 1].contains { ink.look.indices.contains($0) && !ink.look[$0].isEmpty } }
      if near.reduce(false, { apply(.plain($1), &ink, &plain, links) || $0 }) { continue }
      // some of the marks can't stand together
      guard let l = [Look.underline, .highlight, .strike, .autolink, .italic, .code, .bold, .link].first(where: { l in ink.look.contains { $0.contains(l) } }) else { return line }
      ink.take(l)
      // (put there again, it would go on for ever)
      if l == .autolink { links = false }
      plain = []
    }
  }

  // ----- marks -----

  /// The source, and which of the ink's units each of its units is (-1: a mark's, a `\` of ours too).
  private func marks(_ ink: Ink, _ plain: Set<Int>, _ variant: Int, cell: Bool) -> (md: [unichar], from: [Int]) {
    var md: [unichar] = [], from: [Int] = []
    func mark(_ s: String) { for c in s.utf16 { md.append(c); from.append(-1) } }
    var plain = plain
    if cell {
      for i in ink.units.indices where ink.look[i].isDisjoint(with: [.code, .math]) {
        if ink.units[i] == 0x60 { plain.insert(i) } else if let end = breaks(ink.units, i), ink.look[i...end].allSatisfy({ $0 == ink.look[i] }) { plain.insert(end) }
      }
    }
    func word(_ i: Int) {
      let look = ink.look[i]
      // (a backtick next to code would be one more of its own)
      let edge = ink.units[i] == 0x60 && (i > 0 && ink.look[i - 1].contains(.code) || i + 1 < ink.count && ink.look[i + 1].contains(.code))
      // (nor does a link's mark and its first letter open a [[link]])
      let opens = ink.units[i] == 0x5B && md.last == 0x5B && !(md.count > 1 && md[md.count - 2] == 0x5C)
      if plain.contains(i) || !look.contains(.code) && (edge || look.contains(.link) && (ink.units[i] == 0x5D || opens)) { mark("\\") }
      md.append(ink.units[i])
      from.append(i)
    }
    func write(_ r: Range<Int>, _ open: Look) {
      var i = r.lowerBound
      while i < r.upperBound {
        let mine = ink.look[i].subtracting(open)
        // the one that goes on longest is outside
        var best: (look: Look, end: Int)?
        for l in [Look.link, .highlight, .strike, .bold, .italic, .underline] where mine.contains(l) {
          var j = i + 1
          while j < r.upperBound, ink.look[j].contains(l), l != .link || ink.link[j] == ink.link[i] { j += 1 }
          if j > (best?.end ?? 0) { best = (l, j) }
        }
        if best == nil, let l = [Look.code, .autolink].first(where: mine.contains) {
          var j = i + 1
          while j < r.upperBound, ink.look[j] == ink.look[i] { j += 1 }
          let s = l == .code ? String(repeating: "`", count: codeMark(ink.units[i..<j])) : "<"
          mark(s)
          (i..<j).forEach(word)
          mark(l == .code ? s : ">")
          i = j
          continue
        }
        guard let (l, end) = best else {
          word(i)
          i += 1
          continue
        }
        let open = open.union(l)
        switch l {
        case .link:
          mark("[")
          write(i..<end, open)
          mark("](\(hrefs[ink.link[i]]))")
        case .bold:
          // an italic's `*` at its edge would run into its own
          let edge = { (k: Int) in ink.look[k].subtracting(open).contains(.italic) }
          let s = variant & 1 == 1 || edge(i) || edge(end - 1) || md.last == 0x2A ? "__" : "**"
          mark(s)
          write(i..<end, open)
          mark(s)
        default:
          let s = l == .highlight ? "==" : l == .strike ? "~~" : l == .underline ? "~" : variant & 2 == 2 ? "_" : "*"
          mark(s)
          write(i..<end, open)
          mark(s)
        }
        i = end
      }
    }
    // (a cell's lines: no mark goes over a break)
    var a = 0
    while a <= ink.count {
      let b = ink.units[a...].firstIndex(of: 0x0A) ?? ink.count
      write(a..<b, [])
      if b < ink.count { md.append(0x0A); from.append(b) }
      a = b + 1
    }
    return cell ? inCell(md, from) : (md, from)
  }

  /// As a cell writes it (CellText): `\|`, `<br>`, and the backslashes before a pipe or a backtick two for one.
  private func inCell(_ md: [unichar], _ from: [Int]) -> (md: [unichar], from: [Int]) {
    var out: [unichar] = [], ours: [Int] = [], i = 0
    func put(_ c: unichar, _ k: Int) { out.append(c); ours.append(k) }
    while i < md.count {
      var n = i
      while n < md.count, md[n] == 0x5C { n += 1 }
      if n < md.count, md[n] == 0x7C || md[n] == 0x60 {
        for k in i..<n where from[k] >= 0 { put(0x5C, -1); put(0x5C, from[k]) }
        if md[n] == 0x7C || n > i && from[n - 1] < 0 { put(0x5C, -1) }
      } else { for k in i..<n { put(0x5C, from[k]) } }
      if n < md.count { if md[n] == 0x0A { for c in "<br>".utf16 { put(c, from[n]) } } else { put(md[n], from[n]) } }
      i = n + 1
    }
    return (out, ours)
  }

  // ----- reading it back -----

  private enum Fix {
    /// A letter that would be a mark.
    case plain(Int)
    case autolink(Range<Int>)
    /// One no `\` makes plain (a highlight's own 🟢): it can't look so.
    case without(Int, Look)
  }

  /// What is wrong with the line as written; nil: it reads as meant.
  private func check(_ ink: Ink, _ line: String, _ from: [Int], _ p: Prefix, _ after: String?, _ plain: Set<Int>) -> [Fix]? {
    let cell = p.kind == .cell, whole = NSRange(location: 0, length: line.utf16.count)
    let start = cell ? 2 : p.prefix.utf16.count
    let text = ParsedText(cell ? "| \(line) |\n| --- |" : line)
    let l = text.lines[0]
    /// Which of the ink's units is written at an offset of the line.
    func unit(_ o: Int) -> Int { from.indices.contains(o - start) ? from[o - start] : -1 }

    // the line is something else than it should be: its first letters make it that
    let same: Bool = switch (p.kind, l.kind) {
    case (.words, .paragraph), (.heading, .heading), (.cell, .tableRow): true
    case (.item, .list(let m)): m.body == start
    default: false
    }
    if !cell, !same || (l.quote?.length ?? 0) > start || l.callout != nil || isMathOpener(line as NSString, in: whole)
      || (after.map { startsWithPipe($0 as NSString, in: NSRange(location: 0, length: $0.utf16.count)) } ?? false) && isTableSep(line as NSString, in: whole) {
      // a number's dot, a picture's or a card's bracket, else the first
      let digits = ink.units.prefix { $0 >= 0x30 && $0 <= 0x39 }.count
      return [.plain(digits > 0 ? digits : ink.units[0] == 0x21 && ink.count > 1 && ink.units[1] == 0x5B && !plain.contains(1) ? 1 : 0)]
    }
    if l.fold != nil {
      let k = unit(text.string.range(of: "<!--", options: .backwards).location)
      if k >= 0 { return [.plain(k)] }
    }
    var fixes: [Fix] = []
    func look(_ xs: [Inline]) {
      for x in xs {
        let first = unit(x.range.location)
        switch x.kind {
        case .url:
          // marks of ours it took for more of the address
          let units = (x.range.location..<NSMaxRange(x.range)).map(unit)
          if let k = units.firstIndex(of: -1), k > 0 { fixes.append(.autolink(units[0]..<(units[k - 1] + 1))) }
        case .tag, .icon: if first >= 0 { fixes.append(.plain(first)) }
        case .image: if first >= 0 { fixes.append(.plain(max(unit(x.range.location + 1), first))) }
        case .math where first >= 0 && ink.look[first].contains(.math): break
        default:
          if let k = x.marks.lazy.flatMap({ $0.location..<NSMaxRange($0) }).map(unit).first(where: { $0 >= 0 }) {
            if case .highlight = x.kind, !isASCIIPunct(ink.units[k]) { fixes.append(.without(k, .highlight)) } else { fixes.append(.plain(k)) }
            continue
          }
          look(x.children)
        }
      }
    }
    look(l.inlines)
    if !fixes.isEmpty { return fixes }

    let seen = Seen(text, lines: 0..<1)
    guard let part = seen.parts.first, !cell || seen.parts.filter({ if case .cell = $0.site { return true }; return false }).count == 1 else { return [] }
    let r = part.units.filter { seen.from[$0] >= start }
    return r.count == ink.count && zip(r, ink.units.indices).allSatisfy { seen.units[$0] == ink.units[$1] && seen.look[$0].subtracting(.url) == ink.look[$1] } ? nil : []
  }

  private func apply(_ f: Fix, _ ink: inout Ink, _ plain: inout Set<Int>, _ links: Bool) -> Bool {
    switch f {
    case .plain(let k):
      return k >= 0 && k < ink.count && isASCIIPunct(ink.units[k]) && ink.look[k].isDisjoint(with: [.code, .math, .autolink]) && plain.insert(k).inserted
    case .autolink(let r):
      if links, String(decoding: ink.units[r], as: UTF16.self).range(of: "^https?://[^>\\s]+$", options: .regularExpression) != nil, !ink.look[r].contains(where: { $0.contains(.autolink) }) {
        for i in r { ink.look[i].insert(.autolink) }
        return true
      }
      // no address at all: its `:`, or the dot of its `www.`
      return ink.units[r].firstIndex { $0 == 0x3A || $0 == 0x2E }.map { apply(.plain($0), &ink, &plain, links) } ?? false
    case .without(let k, let l):
      return ink.look[k].remove(l) != nil
    }
  }
  /// Where the `<br>` that starts there ends.
  private func breaks(_ u: [unichar], _ i: Int) -> Int? {
    guard u[i] == 0x3C, let n = u[i..<min(u.count, i + 6)].firstIndex(of: 0x3E), ["<br>", "<br >", "<br/>", "<br />"].contains(String(decoding: u[i...n], as: UTF16.self).lowercased()) else { return nil }
    return n
  }
}
