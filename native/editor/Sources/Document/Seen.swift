// What reads of the text once its marks are hidden, unit by unit: where each is written and how it looks. One list for a
// whole text (or some of its lines), cut into parts: a line's words, a table cell's (its escapes undone, `<br>` a line
// break, as CellText reads it), a link's address. Finding looks through it; pasting and replacing check with it that what
// they wrote reads as meant.
// - Marks, a list's marker, a quote's `>`, a footnote's label and a fence's lines don't read. Pictures, formulas and cards
//   are read as they are written; an icon is one U+FFFC; a [[link]] is its alias, else its name. What a
//   `\` makes plain is one unit written as two.
import Foundation

struct Look: OptionSet, Hashable {
  let rawValue: UInt16
  static let bold = Look(rawValue: 1), italic = Look(rawValue: 2), underline = Look(rawValue: 4), strike = Look(rawValue: 8)
  static let highlight = Look(rawValue: 16), code = Look(rawValue: 32), link = Look(rawValue: 64), math = Look(rawValue: 128)
  static let image = Look(rawValue: 256), wiki = Look(rawValue: 512), footnote = Look(rawValue: 1024), tag = Look(rawValue: 2048)
  static let url = Look(rawValue: 4096), autolink = Look(rawValue: 8192), icon = Look(rawValue: 16384)
}

extension Inline {
  var look: Look {
    if isEscape { return [] }
    switch kind {
    case .code: return .code
    case .math: return .math
    case .image: return .image
    case .wiki: return .wiki
    case .footnote: return .footnote
    case .link: return .link
    case .bold: return .bold
    case .italic: return .italic
    case .strike: return .strike
    case .underline: return .underline
    case .highlight: return .highlight
    case .autolink: return .autolink
    case .icon: return .icon
    case .tag: return .tag
    case .url: return .url
    }
  }
}

struct Seen {
  enum Site: Equatable {
    case body, cell(CellPlace)
    /// A link's address, its title not included (nil: not in a table).
    case address(CellPlace?)
  }
  struct Part {
    var units: Range<Int>
    var line: Int
    var site: Site
  }
  /// After each part: in no text.
  static let gap: unichar = 0xFFFF
  static let object: unichar = 0xFFFC

  private(set) var units: [unichar] = []
  /// Where each is written: [from, to) in the source text.
  private(set) var from: [Int] = []
  private(set) var to: [Int] = []
  private(set) var look: [Look] = []
  private(set) var parts: [Part] = []

  private let source: [unichar]
  private let base: Int

  init(_ p: ParsedText, lines: Range<Int>? = nil) {
    let lines = lines ?? 0..<p.lines.count
    base = lines.isEmpty ? 0 : p.starts[lines.lowerBound]
    let end = lines.isEmpty ? 0 : p.starts[lines.upperBound - 1] + p.lines[lines.upperBound - 1].length
    var all = [unichar](repeating: 0, count: end - base)
    p.string.getCharacters(&all, range: NSRange(location: base, length: end - base))
    source = all
    units.reserveCapacity(all.count)
    from.reserveCapacity(all.count)
    to.reserveCapacity(all.count)
    look.reserveCapacity(all.count)
    for i in lines { line(p, i) }
  }

  func string(_ part: Part) -> String { String(decoding: units[part.units], as: UTF16.self) }

  private mutating func add(_ c: unichar, _ a: Int, _ b: Int, _ l: Look) {
    units.append(c)
    from.append(a)
    to.append(b)
    look.append(l)
  }
  private mutating func close(_ start: Int, _ line: Int, _ site: Site) {
    parts.append(Part(units: start..<units.count, line: line, site: site))
    add(Self.gap, to.last ?? base, to.last ?? base, [])
  }

  private mutating func line(_ p: ParsedText, _ i: Int) {
    let l = p.lines[i], at = p.starts[i]
    var a = (l.callout ?? l.quote).map(NSMaxRange) ?? 0
    let b = l.fold?.location ?? l.length
    switch l.kind {
    case .blank, .rule, .fence, .tableRule: return
    case .heading, .footnote: a = l.marks.first.map(NSMaxRange) ?? a
    case .list(let m): a = m.body
    case .paragraph, .code, .math, .image, .embed: break
    case .tableRow: return row(p, i)
    }
    let start = units.count
    read(at + min(a, b), at + b, l.inlines, at, [])
    close(start, i, .body)
    addresses(l.inlines, i, at, nil)
  }

  private mutating func row(_ p: ParsedText, _ i: Int) {
    let l = p.lines[i], at = p.starts[i]
    guard let k = l.block else { return }
    let first = p.blocks[k].lines.lowerBound
    let s = p.string.substring(with: p.lineRange(i)) as NSString
    var next = 0
    for (column, c) in cellSpans(s).enumerated() {
      var mine: [Inline] = []
      while next < l.inlines.count, l.inlines[next].range.location < NSMaxRange(c.outer) { mine.append(l.inlines[next]); next += 1 }
      let place = CellPlace(table: p.starts[first], row: i == first ? 0 : i - first - 1, column: column)
      let start = units.count
      if !isAllJSSpace(s, in: c.outer) {
        read(at + c.words.location, at + NSMaxRange(c.words), mine, at, [])
        unescape(start, s.substring(with: c.words), at + c.words.location)
      }
      close(start, i, .cell(place))
      addresses(mine, i, at, place)
    }
  }

  /// [a, b) of the text; `at`: where the line of `inlines` starts.
  private mutating func read(_ a: Int, _ b: Int, _ inlines: [Inline], _ at: Int, _ l: Look) {
    var i = a
    for x in inlines {
      let whole = (at + x.range.location, at + NSMaxRange(x.range)), words = (at + x.content.location, at + NSMaxRange(x.content))
      while i < whole.0 { add(source[i - base], i, i + 1, l); i += 1 }
      switch x.kind {
      case _ where x.isEscape: add(source[whole.1 - 1 - base], whole.0, whole.1, l)
      case .math, .image: read(whole.0, whole.1, [], at, l.union(x.look))
      case .icon: add(Self.object, whole.0, whole.1, l.union(.icon))
      case .wiki(_, nil):
        var k = words.0
        while k < words.1 {
          let end = source[k - base] == 0x5C && k + 1 < words.1 && isASCIIPunct(source[k + 1 - base]) ? k + 2 : k + 1
          add(source[end - 1 - base], k, end, l.union(.wiki))
          k = end
        }
      default: read(words.0, words.1, x.children, at, l.union(x.look))
      }
      i = whole.1
    }
    while i < b { add(source[i - base], i, i + 1, l); i += 1 }
  }

  /// The units from `start` on, a cell's as it is written (`raw`, at `at`), made what the cell reads.
  private mutating func unescape(_ start: Int, _ raw: String, _ at: Int) {
    guard raw.utf16.contains(where: { $0 == 0x5C || $0 == 0x3C }) else { return }
    let cell = CellText(raw), words = Array(cell.words.utf16)
    var here = [Int?](repeating: nil, count: raw.utf16.count)
    for k in start..<units.count { here[from[k] - at] = k - start }
    let was = (units: Array(units[start...]), from: Array(from[start...]), to: Array(to[start...]), look: Array(look[start...]))
    units.removeSubrange(start...)
    from.removeSubrange(start...)
    to.removeSubrange(start...)
    look.removeSubrange(start...)
    for (k, c) in words.enumerated() {
      guard let j = (cell.at[k]..<cell.at[k + 1]).lazy.compactMap({ here[$0] }).first else { continue }
      // (an icon, an escaped letter: one already)
      if was.to[j] - was.from[j] > 1 { add(was.units[j], at + cell.at[k], was.to[j], was.look[j]) }
      else { add(c, at + cell.at[k], at + cell.at[k + 1], was.look[j]) }
    }
  }

  private mutating func addresses(_ inlines: [Inline], _ line: Int, _ at: Int, _ cell: CellPlace?) {
    for x in inlines {
      if case .link(let href) = x.kind, !href.isEmpty, let r = x.atoms.first {
        let start = units.count
        read(at + r.location, at + r.location + href.utf16.count, [], at, [])
        close(start, line, .address(cell))
      }
      addresses(x.children, line, at, cell)
    }
  }
}
