// A line's look, as attributes on the characters it is written with. Marks stay in the text and are hidden by taking their
// glyphs away (EditorLayout), so showing or hiding them moves no offset. An atom's first character becomes one drawn box
// (a heading's level, a bullet, a number, a checkbox, a link's pencil), the rest of it takes no room.
import AppKit

extension NSAttributedString.Key {
  /// These characters make no glyphs.
  static let pmHidden = NSAttributedString.Key("pm.hidden")
  /// This character is drawn as a box (`AtomBox`).
  static let pmAtom = NSAttributedString.Key("pm.atom")
  /// The whole run is one stop for the caret (the value tells two next to each other apart).
  static let pmUnit = NSAttributedString.Key("pm.unit")
  /// The font of the line's plain words: its baseline goes by that whatever stands first in it.
  static let pmLine = NSAttributedString.Key("pm.line")
}

final class AtomBox: NSObject {
  enum Kind: Equatable {
    case heading(Int), bullet, number(String), task(done: Bool), pencil
  }
  let kind: Kind
  let width: CGFloat
  init(_ kind: Kind, _ width: CGFloat) { (self.kind, self.width) = (kind, width) }
  override func isEqual(_ o: Any?) -> Bool { (o as? AtomBox).map { $0.kind == kind && $0.width == width } ?? false }
  override var hash: Int { Int(width) }
}

/// Which marks show: the ends of the selection (in the text) while the view has the focus, none otherwise.
struct Reveal: Equatable {
  var ends: [Int] = []
  /// The block the caret is in: its own marks show too.
  var block: Int?

  func shows(_ r: NSRange) -> Bool { ends.contains { $0 >= r.location && $0 <= NSMaxRange(r) } }
}

struct Styler {
  var theme = Theme()

  struct Run { var range: NSRange; var attributes: [NSAttributedString.Key: Any] }

  /// The runs of line `i` (offsets in the line), one after another, covering it all; and what its line break looks like.
  func runs(_ p: ParsedText, _ i: Int, _ reveal: Reveal) -> (runs: [Run], base: [NSAttributedString.Key: Any]) {
    let line = p.lines[i]
    let start = p.starts[i]
    let base = baseAttributes(line, first: i == 0)
    guard line.length > 0 else { return ([], base) }
    var out = [Run(range: NSRange(location: 0, length: line.length), attributes: base)]
    let own = line.block != nil && line.block == reveal.block

    // cut the runs at `r` and change what is inside
    func paint(_ r: NSRange, _ change: (inout [NSAttributedString.Key: Any]) -> Void) {
      guard r.length > 0 else { return }
      var next: [Run] = []
      for run in out {
        let x = NSIntersectionRange(run.range, r)
        if x.length == 0 { next.append(run); continue }
        if x.location > run.range.location { next.append(Run(range: NSRange(location: run.range.location, length: x.location - run.range.location), attributes: run.attributes)) }
        var a = run.attributes
        change(&a)
        next.append(Run(range: x, attributes: a))
        if NSMaxRange(x) < NSMaxRange(run.range) { next.append(Run(range: NSRange(location: NSMaxRange(x), length: NSMaxRange(run.range) - NSMaxRange(x)), attributes: run.attributes)) }
      }
      out = next
    }
    func mark(_ r: NSRange, shown: Bool) {
      paint(r) { a in
        if shown {
          a[.foregroundColor] = theme.muted.withAlphaComponent(0.75)
          a[.font] = theme.marks((a[.font] as? NSFont)?.pointSize ?? theme.size)
        } else { a[.pmHidden] = true }
      }
    }
    func atom(_ r: NSRange, _ box: AtomBox) {
      paint(r) { $0[.pmUnit] = start + r.location }
      paint(NSRange(location: r.location, length: 1)) { $0[.pmAtom] = box }
      paint(NSRange(location: r.location + 1, length: r.length - 1)) { $0[.pmHidden] = true }
    }
    func style(_ x: Inline) {
      switch x.kind {
      case .bold: paint(x.content) { $0[.font] = bold($0[.font] as? NSFont) }
      case .italic: paint(x.content) { $0[.obliqueness] = 0.2 }
      case .strike: paint(x.content) { $0[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
      case .underline: paint(x.content) { $0[.underlineStyle] = NSUnderlineStyle.single.rawValue; $0[.underlineColor] = theme.pen }
      case .highlight(let tint): paint(x.content) { $0[.backgroundColor] = tint.flatMap { theme.tints[$0] } ?? theme.marker }
      case .code, .math: paint(x.content) { $0[.font] = theme.mono(); $0[.backgroundColor] = theme.code }
      case .link, .autolink, .url, .wiki: paint(x.content) { $0[.foregroundColor] = theme.link; $0[.underlineStyle] = NSUnderlineStyle.single.rawValue; $0[.underlineColor] = theme.link.withAlphaComponent(0.45) }
      case .footnote: paint(x.content) { $0[.foregroundColor] = theme.link; $0[.superscript] = 1 }
      case .tag: paint(x.range) { $0[.foregroundColor] = theme.link }
      case .image, .icon: break
      }
      x.children.forEach(style)
      let shown = reveal.shows(NSRange(location: start + x.range.location, length: x.range.length))
      for m in x.marks { mark(m, shown: shown) }
      if shown { for a in x.atoms where a.length > 0 { atom(a, AtomBox(.pencil, theme.size)) } }
    }

    if case .list(let l) = line.kind {
      let from = line.quote.map(NSMaxRange) ?? 0
      atom(NSRange(location: from, length: l.body - from), listBox(l, line, p, i))
      if l.done { paint(NSRange(location: l.body, length: line.length - l.body)) { $0[.foregroundColor] = theme.muted; $0[.strikethroughStyle] = NSUnderlineStyle.single.rawValue } }
    }
    line.inlines.forEach(style)
    if case .heading(let level) = line.kind {
      for m in line.marks { atom(m, AtomBox(.heading(level), line.quote == nil ? theme.gutter : theme.size * 1.5)) }
    } else {
      // a footnote keeps its label, a rule its line
      let kept: Bool
      switch line.kind { case .footnote, .rule: kept = true; case .image, .embed: kept = line.quote != nil; default: kept = false }
      for m in line.marks { mark(m, shown: kept || own || reveal.shows(NSRange(location: start, length: line.length))) }
    }
    if let q = line.quote { mark(q, shown: own) }
    if let c = line.callout { mark(c, shown: own) }
    if let f = line.fold { mark(f, shown: reveal.shows(NSRange(location: start, length: line.length))) }
    return (out, base)
  }

  private func listBox(_ l: ListMark, _ line: Line, _ p: ParsedText, _ i: Int) -> AtomBox {
    let w = hang(l)
    if l.task != nil { return AtomBox(.task(done: l.done), w) }
    guard l.number != nil else { return AtomBox(.bullet, w) }
    return AtomBox(.number(p.string.substring(with: NSRange(location: p.starts[i] + l.marker.location, length: l.marker.length))), w)
  }
  /// How far an item's words stand from the column's edge (its deeper levels included). A number of two digits grows to the
  /// left, the words don't move (Bear, L03).
  private func hang(_ l: ListMark) -> CGFloat { (theme.size * (CGFloat(l.level) * 1.5 + 1.6)).rounded() }

  func bold(_ f: NSFont?) -> NSFont {
    guard let f else { return theme.body(bold: true) }
    if f.fontName.hasPrefix("PingFangSC") { return theme.body(f.pointSize, bold: true) }
    return NSFontManager.shared.convert(f, toHaveTrait: .boldFontMask)
  }

  /// What plain words of the line look like (also what is typed into it).
  func baseAttributes(_ line: Line, first: Bool) -> [NSAttributedString.Key: Any] {
    let s = NSMutableParagraphStyle()
    var font = theme.body()
    var colour = theme.text
    var height = theme.lineHeight()
    var left = theme.gutter
    var firstLeft: CGFloat?
    s.paragraphSpacing = theme.size * theme.paragraph
    if line.quote != nil {
      left += (theme.size * 0.9 + 3).rounded()
      colour = theme.muted
    }
    switch line.kind {
    case .heading(let level):
      font = theme.heading(level)
      height = theme.lineHeight(heading: level)
      if level > 4 { colour = theme.muted }
      // the level's box stands in the gutter, so the words start where the body's do
      firstLeft = line.quote == nil ? left - theme.gutter : left
      s.paragraphSpacingBefore = (font.pointSize * (first ? 0.35 : 0.85)).rounded()
      s.paragraphSpacing += (font.pointSize * 0.25).rounded()
    case .list(let l):
      firstLeft = left
      left += hang(l)
    case .fence, .code, .math: font = theme.mono()
    case .footnote:
      font = theme.body(theme.size * 0.86)
      colour = theme.muted
    default: break
    }
    s.firstLineHeadIndent = firstLeft ?? left
    s.headIndent = left
    s.minimumLineHeight = height
    s.maximumLineHeight = height
    s.lineBreakStrategy = []
    return [.font: font, .pmLine: font, .foregroundColor: colour, .paragraphStyle: s]
  }
}
