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
  /// What the line stands on (`Band`), what these words stand on (`Patch`).
  static let pmBand = NSAttributedString.Key("pm.band")
  static let pmPatch = NSAttributedString.Key("pm.patch")
  /// A line that takes no room at all.
  static let pmGone = NSAttributedString.Key("pm.gone")
  /// What a click on it opens (`LinkMark`).
  static let pmLink = NSAttributedString.Key("pm.link")
}

/// The ground of a quote, a callout, a block of code, from its first line to its last; a rule.
final class Band: NSObject {
  enum Kind: Equatable { case quote, callout(String), code, rule(from: CGFloat) }
  let kind: Kind
  /// The block's first line, its last one.
  let top: Bool, bottom: Bool
  /// The part of the room under the line that isn't the block's.
  let below: CGFloat
  init(_ kind: Kind, top: Bool = false, bottom: Bool = false, below: CGFloat = 0) { (self.kind, self.top, self.bottom, self.below) = (kind, top, bottom, below) }
  override func isEqual(_ o: Any?) -> Bool { (o as? Band).map { $0.kind == kind && $0.top == top && $0.bottom == bottom && $0.below == below } ?? false }
  override var hash: Int { (top ? 1 : 0) + (bottom ? 2 : 0) }
}
/// Colour behind words, over a part of their height (0: the top of the letters' box, 1: its bottom).
final class Patch: NSObject {
  let colour: NSColor, from: CGFloat, to: CGFloat, radius: CGFloat
  init(_ colour: NSColor, _ from: CGFloat = 0, _ to: CGFloat = 1, radius: CGFloat = 0) { (self.colour, self.from, self.to, self.radius) = (colour, from, to, radius) }
  override func isEqual(_ o: Any?) -> Bool { (o as? Patch).map { $0.colour == colour && $0.from == from && $0.to == to && $0.radius == radius } ?? false }
  override var hash: Int { Int(radius) }
}
final class LinkMark: NSObject {
  let target: LinkTarget
  init(_ target: LinkTarget) { self.target = target }
  override func isEqual(_ o: Any?) -> Bool { (o as? LinkMark)?.target == target }
  override var hash: Int { 0 }
}

final class AtomBox: NSObject {
  enum Kind: Equatable {
    case heading(Int), bullet, number(String), task(done: Bool), pencil
    /// What the web draws (a formula, an icon), one of the article's pictures.
    case drawn(RenderKey), file(String)
    /// In front of an attachment's name; only room (beside inline code).
    case clip, space
  }
  let kind: Kind
  let width: CGFloat
  /// How far it reaches over and under the baseline: its line makes room. 0: no further than the words.
  let rise: CGFloat, drop: CGFloat
  /// Room behind it, in `width`.
  let gap: CGFloat
  init(_ kind: Kind, _ width: CGFloat, rise: CGFloat = 0, drop: CGFloat = 0, gap: CGFloat = 0) { (self.kind, self.width, self.rise, self.drop, self.gap) = (kind, width, rise, drop, gap) }
  override func isEqual(_ o: Any?) -> Bool { (o as? AtomBox).map { $0.kind == kind && $0.width == width && $0.rise == rise && $0.drop == drop && $0.gap == gap } ?? false }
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
  var drawings: Drawings?
  /// How wide a line of words is.
  var column: CGFloat = 640
  /// The colours of a line of code, in the line.
  var tones: ((_ line: Int) -> [(range: NSRange, tone: CodeTone)])?

  struct Run { var range: NSRange; var attributes: [NSAttributedString.Key: Any] }

  /// One line, or one cell, being given its look: runs one after another that cover it all.
  private final class Brush {
    let theme: Theme, drawings: Drawings?
    /// Where offset 0 is: in `source`, and in the text (what `reveal` counts in).
    let source: NSString, base: Int, at: Int
    let reveal: Reveal
    /// What a picture may take.
    let room: NSSize
    var out: [Run]
    init(theme: Theme, drawings: Drawings?, source: NSString, base: Int, at: Int, reveal: Reveal, room: NSSize, out: [Run]) {
      (self.theme, self.drawings, self.source, self.base, self.at, self.reveal, self.room, self.out) = (theme, drawings, source, base, at, reveal, room, out)
    }

    func text(_ r: NSRange) -> String { source.substring(with: NSRange(location: base + r.location, length: r.length)) }
    func shows(_ r: NSRange) -> Bool { reveal.shows(NSRange(location: at + r.location, length: r.length)) }

    /// Which run `i` is in (past the end: the last).
    func run(at i: Int) -> Int {
      var lo = 0, hi = out.count - 1
      while lo < hi { let m = (lo + hi) / 2; if NSMaxRange(out[m].range) <= i { lo = m + 1 } else { hi = m } }
      return lo
    }
    /// Cut the runs at `r` and change what is inside. (Only those: a cell may have thousands.)
    func paint(_ r: NSRange, _ change: (inout [NSAttributedString.Key: Any]) -> Void) {
      guard r.length > 0 else { return }
      let first = run(at: r.location)
      var next: [Run] = [], end = first
      while end < out.count, out[end].range.location < NSMaxRange(r) {
        let run = out[end], x = NSIntersectionRange(run.range, r)
        end += 1
        if x.length == 0 { next.append(run); continue }
        if x.location > run.range.location { next.append(Run(range: NSRange(location: run.range.location, length: x.location - run.range.location), attributes: run.attributes)) }
        var a = run.attributes
        change(&a)
        next.append(Run(range: x, attributes: a))
        if NSMaxRange(x) < NSMaxRange(run.range) { next.append(Run(range: NSRange(location: NSMaxRange(x), length: NSMaxRange(run.range) - NSMaxRange(x)), attributes: run.attributes)) }
      }
      out.replaceSubrange(first..<end, with: next)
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
      paint(r) { $0[.pmUnit] = at + r.location }
      paint(NSRange(location: r.location, length: 1)) { $0[.pmAtom] = box }
      paint(NSRange(location: r.location + 1, length: r.length - 1)) { $0[.pmHidden] = true }
    }
    /// Drawn in place of `r`; false: it can't be, its source stays.
    func drawn(_ r: NSRange, _ kind: RenderKey.Kind, _ source: String, gap: CGFloat = 0) -> Bool {
      guard let drawings, r.length > 0 else { return false }
      let a = out[run(at: r.location)].attributes
      let size = (a[.font] as? NSFont)?.pointSize ?? theme.size
      let key = RenderKey(kind: kind, source: source, size: size, width: 0, dark: drawings.dark, colour: drawings.css(a[.foregroundColor] as? NSColor ?? theme.text))
      switch drawings.get(key) {
      case .picture(let q)?: atom(r, AtomBox(.drawn(key), q.size.width + gap, rise: q.size.height - q.descent, drop: q.descent, gap: gap))
      case nil: atom(r, AtomBox(.drawn(key), (kind == .math(display: false) ? max(1, CGFloat(source.utf16.count) * 0.45) : 1.2) * size + gap, gap: gap))
      default: return false
      }
      return true
    }
    /// A picture among words. One that isn't there is only its source.
    func picture(_ r: NSRange, _ name: String, shown: Bool) {
      guard let s = drawings?.size(name) else {
        if drawings?.attached(name) != true { paint(r) { $0[.foregroundColor] = theme.destructive } }
        return
      }
      if shown { return mark(r, shown: true) }
      let k = min(1, room.width / s.width, room.height / s.height), pad = theme.size * 0.3
      atom(r, AtomBox(.file(name), max(1, (s.width * k).rounded()), rise: (s.height * k).rounded() + pad, drop: pad))
    }
    func link(_ r: NSRange, _ target: LinkTarget) {
      paint(r) { $0[.foregroundColor] = theme.link; $0[.underlineStyle] = NSUnderlineStyle.single.rawValue; $0[.underlineColor] = theme.link.withAlphaComponent(0.45); $0[.pmLink] = LinkMark(target) }
    }

    /// The words of a `[[…]]`: grey when there is no such thing; how the note begins, for the mouse. True: there is none.
    func names(_ x: Inline, _ target: String) -> Bool {
      let known = drawings?.linked(target), gone = known?.gone == true
      paint(x.content) {
        $0[.foregroundColor] = gone ? theme.muted : theme.pomelo
        $0[.pmLink] = LinkMark(.wiki(target))
        if let h = known?.hint { $0[.toolTip] = h }
      }
      return gone
    }

    func style(_ x: Inline) {
      let shown = shows(x.range)
      var marks = x.marks
      switch x.kind {
      case .bold: paint(x.content) { $0[.font] = theme.bold($0[.font] as? NSFont) }
      case .italic: paint(x.content) { $0[.obliqueness] = 0.2 }
      case .strike: paint(x.content) { $0[.strikethroughStyle] = NSUnderlineStyle.single.rawValue; $0[.strikethroughColor] = theme.text.withAlphaComponent(0.55) }
      case .underline: paint(x.content) { $0[.underlineStyle] = NSUnderlineStyle.single.rawValue; $0[.underlineColor] = theme.pen }
      case .highlight(let tint):
        let patch = tint.flatMap { theme.tints[$0] }.map { Patch($0, radius: 3) } ?? Patch(theme.marker, 0.42, 0.92)
        paint(x.content) { $0[.pmPatch] = patch }
      case .math where !shown && drawn(x.range, .math(display: false), text(x.content)): return
      case .math:
        paint(x.range) { $0[.font] = theme.mono(); $0[.kern] = 0 }
        if shown { for m in [NSRange(location: x.range.location, length: 1), NSRange(location: NSMaxRange(x.range) - 1, length: 1)] { mark(m, shown: true) } }
        return
      case .icon(let name):
        if !shown { _ = drawn(x.range, .mark("pm-\(name)"), "") }
        return
      case .image(let name): return picture(x.range, name, shown: shown)
      case .code:
        paint(x.content) { $0[.font] = theme.mono(); $0[.kern] = 0 }
        paint(shown ? x.content : x.range) { $0[.pmPatch] = Patch(theme.code, 0, 1, radius: 4) }
        // (the marks' place is the room beside the letters)
        if !shown {
          for m in marks { atom(m, AtomBox(.space, (theme.size * 0.215).rounded())) }
          marks = []
        }
      case .link(let href):
        let name = decodeName(href)
        guard drawings?.attached(name) == true else { link(x.content, .url(href.hasPrefix("www.") ? "https://" + href : href)); break }
        paint(x.content) { $0[.foregroundColor] = theme.link; $0[.pmLink] = LinkMark(.file(name)) }
        if !shown, let m = marks.first {
          atom(m, AtomBox(.clip, (theme.size * 1.35).rounded()))
          marks.removeFirst()
        }
      case .autolink(let href), .url(let href): link(x.content, .url(href.hasPrefix("www.") ? "https://" + href : href))
      case .wiki(let target, nil):
        let gone = names(x, target)
        let chip = Patch(gone ? theme.muted.withAlphaComponent(theme.muted.alphaComponent * 0.08) : theme.pomelo.withAlphaComponent(0.09), radius: shown ? 4 : 7)
        if shown { paint(x.content) { $0[.pmPatch] = chip }; break }
        // the module's name is a mark, its sticker stands in front
        let (module, prefix) = linkModule(target)
        let named = prefix > 0 && text(x.content).hasPrefix((target as NSString).substring(to: prefix))
        let front = NSRange(location: x.range.location, length: x.content.location + (named ? prefix : 0) - x.range.location)
        let hint = drawings?.linked(target)?.hint
        paint(NSRange(location: front.location, length: NSMaxRange(x.content) - front.location)) { $0[.pmPatch] = chip; $0[.pmLink] = LinkMark(.wiki(target)); if let hint { $0[.toolTip] = hint } }
        if drawn(front, .mark("module/\(module)"), "", gap: (theme.size * 0.2).rounded()) { marks.removeFirst() } else { mark(front, shown: false) }
      case .wiki(let target, _):
        let ink = names(x, target) ? theme.muted : theme.pomelo
        paint(x.content) { $0[.underlineStyle] = NSUnderlineStyle.single.rawValue | NSUnderlineStyle.patternDot.rawValue; $0[.underlineColor] = ink }
      case .footnote: paint(x.content) { $0[.foregroundColor] = theme.link; $0[.font] = theme.body(theme.size * 0.7); $0[.baselineOffset] = (theme.size * 0.36).rounded() }
      case .tag(let name):
        var name = name
        while name.hasSuffix("/") { name.removeLast() }
        paint(x.range) { $0[.pmPatch] = Patch(theme.marker, 0.56, 0.94); $0[.pmLink] = LinkMark(.tag(name)) }
      }
      for c in x.children { style(c) }
      for m in marks + x.escapes { mark(m, shown: shown) }
      if shown { for a in x.atoms where a.length > 0 { atom(a, AtomBox(.pencil, theme.size)) } }
    }
  }

  /// The runs of line `i` (offsets in the line), and what its line break looks like. `bare`: the marks of the block it is in show.
  func runs(_ p: ParsedText, _ i: Int, _ reveal: Reveal, bare: Bool = false) -> (runs: [Run], base: [NSAttributedString.Key: Any]) {
    let line = p.lines[i]
    let start = p.starts[i]
    let own = bare || line.block != nil && line.block == reveal.block
    let base = baseAttributes(p, i, own: own || line.kind == .rule && reveal.shows(NSRange(location: start, length: line.length)))
    guard line.length > 0 else { return ([], base) }
    let all = NSRange(location: 0, length: line.length), indent = (base[.paragraphStyle] as? NSParagraphStyle)?.headIndent ?? theme.gutter
    let b = Brush(theme: theme, drawings: drawings, source: p.string, base: start, at: start, reveal: reveal, room: NSSize(width: column + theme.gutter - indent, height: 520), out: [Run(range: all, attributes: base)])
    let touched = b.shows(all)

    if case .list(let l) = line.kind {
      let from = line.quote.map(NSMaxRange) ?? 0
      b.atom(NSRange(location: from, length: l.body - from), listBox(l, line, p, i))
      if l.done { b.paint(NSRange(location: l.body, length: line.length - l.body)) { $0[.foregroundColor] = theme.muted; $0[.strikethroughStyle] = NSUnderlineStyle.single.rawValue; $0[.strikethroughColor] = theme.muted.withAlphaComponent(0.7) } }
    }
    if line.kind == .code { for t in tones?(i) ?? [] { b.paint(t.range) { $0[.foregroundColor] = theme.tone[t.tone]; if t.tone == .comment { $0[.obliqueness] = 0.15 } } } }
    line.inlines.forEach { b.style($0) }
    // (one that isn't there is no preview: its source is among the words)
    if case .image(_, let name) = line.kind, line.quote != nil || drawings?.size(name) == nil {
      for m in line.marks { b.picture(m, name, shown: b.shows(m)) }
    } else if case .heading(let level) = line.kind {
      for m in line.marks { b.atom(m, AtomBox(.heading(level), line.quote == nil ? theme.gutter : theme.size * 1.5)) }
    } else if line.kind == .rule, !touched {
      // (they keep their room: the line has something to stand on)
      for m in line.marks { b.paint(m) { $0[.foregroundColor] = NSColor.clear } }
    } else {
      // a footnote keeps its label
      let kept: Bool
      switch line.kind { case .footnote, .rule: kept = true; case .embed: kept = line.quote != nil; default: kept = false }
      for m in line.marks { b.mark(m, shown: kept || own || touched) }
    }
    if let q = line.quote {
      b.mark(q, shown: own)
      // (a line none of whose first characters is there is no paragraph's first to TextKit: it would lose its own indent)
      if !own { b.paint(NSRange(location: q.location, length: 1)) { $0[.pmHidden] = nil; $0[.pmAtom] = AtomBox(.space, 0) } }
    }
    if let c = line.callout { b.mark(c, shown: own) }
    // (behind words Bear's mark never shows, and the caret is before it)
    if let t = p.tail(i) { b.paint(NSRange(location: t.location - start, length: t.length)) { $0[.pmHidden] = true; $0[.pmUnit] = t.location } }
    else if let f = line.fold { b.mark(f, shown: touched) }
    return (b.out, base)
  }

  /// A cell's words, dressed. `width`: the room for a picture (nil: as wide as one counts for a column). `at`: where the cell
  /// is in the text, for `reveal`.
  func cell(_ c: Cell, head: Bool, align: TableColumn.Align? = nil, width: CGFloat? = nil, reveal: Reveal = Reveal(), at: Int = 0) -> NSAttributedString {
    let base = TableGrid.attributes(theme, head: head, align: align)
    let words = NSMutableAttributedString(string: c.text.words, attributes: base)
    guard !c.inlines.isEmpty else { return words }
    let b = Brush(theme: theme, drawings: drawings, source: c.raw as NSString, base: 0, at: at, reveal: reveal, room: NSSize(width: max(theme.size, width ?? theme.size * 8), height: theme.size * 12), out: [Run(range: NSRange(location: 0, length: c.raw.utf16.count), attributes: base)])
    c.inlines.forEach { b.style($0) }
    for r in b.out {
      let from = c.text.first(from: r.range.location), to = c.text.first(from: NSMaxRange(r.range))
      if to > from { words.setAttributes(r.attributes, range: NSRange(location: from, length: to - from)) }
    }
    // (a backslash and what it escapes are one unit here: hidden only when all of it is)
    if c.raw.contains("\\") {
      for k in 0..<c.text.at.count - 1 where c.text.at[k + 1] - c.text.at[k] > 1 {
        if b.out[b.run(at: c.text.at[k])].attributes[.pmHidden] != nil, case let last = b.out[b.run(at: c.text.at[k + 1] - 1)].attributes, last[.pmHidden] == nil { words.setAttributes(last, range: NSRange(location: k, length: 1)) }
      }
    }
    return words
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

  /// A callout's first line that says nothing but `[!TIP]`: away from the caret it isn't there, the next one is the first.
  private func bareHead(_ p: ParsedText, _ b: Block) -> Bool {
    let i = b.lines.lowerBound, l = p.lines[i]
    guard b.lines.count > 1, let c = l.callout else { return false }
    return p.string.substring(with: NSRange(location: p.starts[i] + NSMaxRange(c), length: l.length - NSMaxRange(c))).allSatisfy(\.isWhitespace)
  }

  /// What plain words of the line look like (also what is typed into it). `own`: the marks of its block show.
  func baseAttributes(_ p: ParsedText, _ i: Int, own: Bool = false) -> [NSAttributedString.Key: Any] {
    let line = p.lines[i]
    let s = NSMutableParagraphStyle()
    var font = theme.body()
    var colour = theme.text
    var height = theme.lineHeight()
    var left = theme.gutter
    var firstLeft: CGFloat?
    var band: Band?, gone = false, icon: CGFloat = 0
    s.paragraphSpacing = theme.size * theme.paragraph
    if line.quote != nil {
      left += theme.quote
      colour = theme.muted
      if let b = line.block.map({ p.blocks[$0] }), case .quote(let callout, _) = b.kind {
        let bare = callout != nil && !own && bareHead(p, b), top = i == b.lines.lowerBound + (bare ? 1 : 0), bottom = i == b.lines.upperBound - 1
        band = Band(.quote, top: top, bottom: bottom)
        if let callout {
          let below = bottom ? (theme.size * 0.2).rounded() : 0
          colour = theme.text
          s.tailIndent = -(theme.size * 0.9).rounded()
          band = Band(.callout(callout), top: top, bottom: bottom, below: below)
          if top { s.paragraphSpacingBefore = (theme.size * 0.4).rounded(); icon = (theme.size * 1.65).rounded() }
          if bottom { s.paragraphSpacing += (theme.size * 0.4).rounded() + below }
          gone = bare && i == b.lines.lowerBound
        }
      }
    }
    switch line.kind {
    case .heading(let level):
      font = theme.heading(level)
      height = theme.lineHeight(heading: level)
      if level > 4 { colour = theme.muted }
      // the level's box stands in the gutter, so the words start where the body's do
      firstLeft = line.quote == nil ? left - theme.gutter : left
      s.paragraphSpacingBefore += (font.pointSize * (i == 0 || line.quote != nil ? 0.35 : 0.85)).rounded()
      if line.quote == nil { s.paragraphSpacing += (font.pointSize * 0.25).rounded() }
    case .list(let l):
      firstLeft = left
      left += hang(l)
    case .fence, .code, .math:
      font = theme.mono(Theme.block)
      height = theme.codeHeight
      left += theme.codePad
      s.tailIndent = -theme.codePad
      let b = line.block.map { p.blocks[$0].lines } ?? i..<i + 1, top = i == b.lowerBound, bottom = i == b.upperBound - 1, below = bottom ? (theme.size * 0.2).rounded() : 0
      band = Band(.code, top: top, bottom: bottom, below: below)
      if top { s.paragraphSpacingBefore = (theme.codePad * 0.35).rounded() }
      if bottom { s.paragraphSpacing += (theme.codePad * 0.35).rounded() + below }
    case .rule: band = Band(.rule(from: own ? theme.size * 3 : 0))
    case .footnote:
      font = theme.body(theme.size * 0.86)
      colour = theme.muted
    default: break
    }
    if icon > 0 { firstLeft = (firstLeft ?? left) + icon }
    s.firstLineHeadIndent = firstLeft ?? left
    s.headIndent = left
    s.minimumLineHeight = height
    s.maximumLineHeight = height
    s.lineBreakStrategy = []
    var a: [NSAttributedString.Key: Any] = [.font: font, .pmLine: font, .foregroundColor: colour, .paragraphStyle: s]
    if let band { a[.pmBand] = band }
    if gone { a[.pmGone] = true }
    return a
  }
}

extension Theme {
  func bold(_ f: NSFont?) -> NSFont {
    guard let f else { return body(bold: true) }
    if f.fontName.hasPrefix("PingFangSC") { return body(f.pointSize, bold: true) }
    return NSFontManager.shared.convert(f, toHaveTrait: .boldFontMask)
  }
}
