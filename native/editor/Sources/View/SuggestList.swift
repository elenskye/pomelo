// What a `[[`, a `#` or the language of a block of code being typed could become: a small list under it (LiveText has the web's).
// It opens for what is typed, not for a caret that only comes by; asks the page (`ask`), drops answers to what was typed before; while it
// is open ↑ ↓ ↩ Tab and Esc are its, all else the text's. Put away with Esc it stays away for that word.
import AppKit

enum SuggestKind: String { case link, tag, lang }

struct Suggestion: Equatable {
  /// As it is listed (`#工作`, an article's title).
  var title: String
  /// The module whose sticker stands before it (`notes`), or nil.
  var mark: String?
  /// What goes in, bare: the tag's name, the link's target.
  var insert: String
  /// A soft line under it.
  var meta: String?
  /// Which one it is there (a link's): others may have its name.
  var id: Int?
}

/// Something being typed right before the caret, in a line (or a cell's words) up to there: from where on, what of it is there.
struct Typing: Equatable {
  var kind: SuggestKind, start: Int, query: String

  private static let link = try! NSRegularExpression(pattern: #"\[\[([^\]\n\[|]*)$"#), tag = try! NSRegularExpression(pattern: #"(?:^|\s)#([^\s#]*)$"#)
  init?(_ before: String) {
    let s = before as NSString, all = NSRange(location: 0, length: s.length)
    if let m = Self.link.firstMatch(in: before, range: all) {
      (kind, start, query) = (.link, m.range.location, s.substring(with: m.range(at: 1)))
      return
    }
    guard let m = Self.tag.firstMatch(in: before, range: all) else { return nil }
    // (`#`, `##` alone on their line are going to be a heading)
    let line = before.components(separatedBy: "\n").last!.trimmingCharacters(in: .whitespaces)
    if line.count <= 6, line.allSatisfy({ $0 == "#" }) { return nil }
    (kind, start, query) = (.tag, m.range(at: 1).location - 1, s.substring(with: m.range(at: 1)))
  }
  /// The language on a block's first line, its letters up to `caret` (nil: none yet, more behind it).
  init?(_ o: Opening, caret: Int, line: Int) {
    guard o.word.length > 0, caret == NSMaxRange(o.word) else { return nil }
    (kind, start, query) = (.lang, o.word.location - line, o.lang)
  }
  /// What goes in its place, `after` being what follows, and how much of that is stepped over.
  func written(_ s: String, before after: String) -> (text: String, over: Int) {
    switch kind {
    case .link: return after.hasPrefix("]]") ? ("[[" + s, 2) : ("[[" + s + "]]", 0)
    case .lang: return (s, 0)
    case .tag: return ("#" + s + (after.hasPrefix(" ") ? "" : " "), 0)
    }
  }
}

final class Suggests {
  private weak var editor: EditorView?
  /// The page's: what fits, best first; the answer may take its time.
  var ask: ((SuggestKind, String, @escaping ([Suggestion]) -> Void) -> Void)?
  /// One was taken.
  var took: ((Suggestion) -> Void)?
  private(set) var list: SuggestList?
  /// What the list is for, or was asked for.
  private var typing: Typing?, at = 0, cell: CellPlace?
  /// The rows are for that; else they are the last ones, which stay until the answer is there (nothing flickers) but can't be taken.
  private var fresh = false
  private var asks = 0
  /// The text was changed, not only gone about in.
  private var typed = false
  /// Where a word begins that is to be left alone.
  private var done: Int?

  init(_ e: EditorView) { editor = e }

  func close() {
    asks += 1
    typing = nil
    fresh = false
    list?.removeFromSuperview()
    list = nil
  }
  func moved(_ step: TextStep) {
    switch step {
    case .nothing: return
    case .load: (typed, done) = (false, nil); close()
    case .edit(let changes, _), .back(let changes, _), .again(let changes, _):
      if case .edit = step { typed = true }
      for c in changes {
        guard let d = done else { break }
        let by = c.new.utf16.count - c.old.utf16.count, end = c.at + c.old.utf16.count
        done = end <= d ? d + by : c.at <= d ? nil : d
      }
    }
  }

  /// Where the caret is now, what is typed there: the start in the text, the cell, what follows it.
  private func look(_ e: EditorView) -> (Typing, at: Int, cell: CellPlace?, after: String)? {
    guard ask != nil, e.text.isEditable, !e.pending, !e.text.tracking, !e.tables.cell.still, e.linkBox == nil, e.tables.picked == nil, let w = e.window else { return nil }
    guard w.firstResponder === e.text || w.firstResponder === e.tables.cell && e.tables.active != nil else { return nil }
    let p = e.document.parsed, place = e.text.caret, caret = place.selection
    guard caret.length == 0 else { return nil }
    if place.cell == nil, case let i = p.lineIndex(at: caret.location), let o = p.opening(i) { return Typing(o, caret: caret.location, line: p.starts[i]).map { ($0, o.word.location, nil, p.string.substring(with: NSRange(location: caret.location, length: o.end - caret.location))) } }
    guard !p.into(caret).plain else { return nil }
    if let c = place.cell {
      guard let s = e.tables.spot(c)?.words, caret.location >= s.location, caret.location <= NSMaxRange(s) else { return nil }
      let text = CellText(p.string.substring(with: s)), words = text.words as NSString, d = text.display(caret.location - s.location)
      guard let t = Typing(words.substring(to: d)) else { return nil }
      return (t, s.location + text.source(NSRange(location: t.start, length: d - t.start)).location, c, words.substring(from: d))
    }
    let line = p.lineRange(p.lineIndex(at: caret.location))
    guard let t = Typing(p.string.substring(with: NSRange(location: line.location, length: caret.location - line.location))) else { return nil }
    return (t, line.location + t.start, nil, p.string.substring(with: NSRange(location: caret.location, length: NSMaxRange(line) - caret.location)))
  }

  func now() {
    guard let e = editor else { return }
    let new = typed
    typed = false
    guard let l = look(e), l.at != done, new || typing != nil && l.at == at && l.cell == cell && l.0.kind == typing!.kind else {
      if typing != nil { close() }
      return
    }
    if typing == l.0, at == l.at, cell == l.cell { return place() }
    // (another word: nothing of the last one's may be taken for it)
    if l.at != at || l.cell != cell || l.0.kind != typing?.kind { close() }
    (typing, at, cell) = (l.0, l.at, l.cell)
    fresh = false
    asks += 1
    let mine = asks, query = l.0.query, kind = l.0.kind
    ask?(kind, query) { [weak self] found in
      guard let self, mine == asks, let e = self.editor, self.stands(e) != nil else { return }
      fresh = true
      // (a tag that is all there needs none, nor a language that is and could be no other)
      show(kind == .tag && found.contains { same($0.insert, query) } || kind == .lang && found.count == 1 && whole(found[0]) ? [] : Array(found.prefix(8)))
    }
  }
  /// A language written out as it is in that row.
  private func whole(_ s: Suggestion) -> Bool { typing?.kind == .lang && s.insert.lowercased() == typing!.query.lowercased() }
  /// How it looks there, if what is typed is still what was asked about.
  private func stands(_ e: EditorView) -> (Typing, at: Int, cell: CellPlace?, after: String)? { look(e).flatMap { $0.0 == typing && $0.at == at && $0.cell == cell ? $0 : nil } }
  private func show(_ rows: [Suggestion]) {
    guard let e = editor, !rows.isEmpty else {
      list?.removeFromSuperview()
      list = nil
      return
    }
    if list == nil {
      let l = SuggestList(theme: e.theme)
      l.picked = { [weak self] in self?.take($0) }
      l.sticker = { [weak self] in self?.sticker($0) }
      e.addSubview(l, positioned: .above, relativeTo: nil)
      list = l
    }
    list!.set(rows, typing?.query ?? "")
    place()
  }
  /// Under the word it is for; away when that is no longer in the window.
  func place() {
    guard let e = editor, let l = list, typing != nil else { return }
    var d = e.text.map.display(at)
    if let c = cell {
      guard let s = e.tables.spot(c)?.words else { return close() }
      d = CellText(e.document.text.substring(with: s)).display(at - s.location)
    }
    guard let word = e.rect(NSRange(location: d, length: 1), cell == nil ? e.text : e.tables.cell), word.maxY > 0, word.minY < e.bounds.height else { return close() }
    var seen = e.bounds
    if let b = e.dressed?.docked, !b.isHidden { seen.size.height = b.frame.minY }
    l.fit(word, in: seen)
  }

  /// True: the key was the list's.
  func key(_ e: NSEvent) -> Bool {
    guard let l = list, editor?.pending == false, e.modifierFlags.isDisjoint(with: [.command, .shift, .option, .control]) else { return false }
    switch e.keyCode {
    case 125: l.step(1)
    case 126: l.step(-1)
    case 36, 76, 48:
      // (still the last ones: the key is the text's, as if there were none)
      // (or it is written out already: that stays, unless another is chosen)
      guard fresh, !whole(l.rows[l.active]) else { close(); return false }
      take(l.rows[l.active], on: e.keyCode != 48)
    case 53:
      done = at
      close()
    default: return false
    }
    return true
  }
  /// `on`: a new block of code is made with it, as ↩ does.
  private func take(_ s: Suggestion, on: Bool = true) {
    guard fresh else { return }
    guard let e = editor, let l = stands(e) else { return close() }
    let before = e.text.caret, over = NSRange(location: at, length: before.selection.location - at), new = l.0.written(s.insert, before: l.after)
    let edit = cell == nil ? TextEdit(range: over, text: new.text, selection: NSRange(location: at + new.text.utf16.count, length: 0)) : e.text.cellEdit(new.text, over: over, in: cell!)
    guard var edit else { return close() }
    edit.selection = NSRange(location: NSMaxRange(edit.selection) + new.over, length: 0)
    if on, l.0.kind == .lang, let all = e.document.parsed.ending(before.selection, new: e.text.lang.new, lang: "", named: s.insert) { edit = all }
    let start = at
    e.document.history.cut()
    e.text.lang.typing { e.document.edit(edit, .other, before: before, cell: cell) }
    e.document.history.cut()
    done = start
    close()
    took?(s)
  }

  // MARK: stickers

  private func sticker(_ module: String) -> NSImage? {
    guard let e = editor, case .picture(let p)? = e.text.drawings.get(sticker(module, e)) else { return nil }
    return p.image
  }
  private func sticker(_ module: String, _ e: EditorView) -> RenderKey {
    let d = e.text.drawings
    return RenderKey(kind: .mark("module/\(module)"), source: "", size: 20, width: 0, dark: d.dark, colour: d.css(e.theme.text))
  }
  /// Those still to be drawn are wanted as long as the list is open.
  var wanted: [RenderKey] { list.flatMap { l in editor.map { e in Set(l.rows.compactMap(\.mark)).map { sticker($0, e) } } } ?? [] }
  func came() { list?.needsDisplay = true }
}

final class SuggestList: BarCard {
  private(set) var rows: [Suggestion] = []
  private(set) var active = 0 { didSet { needsDisplay = true } }
  /// The first one that shows: where there is little room not all do.
  private var first = 0
  var picked: ((Suggestion) -> Void)?
  var sticker: ((String) -> NSImage?)?
  /// What is typed: marked in the names of what can be linked to.
  private var query = ""
  private var high: CGFloat { rows.contains { $0.meta != nil } ? 46 : rows.contains { $0.mark != nil } ? 32 : 28 }
  private static let pad: CGFloat = 5

  init(theme: Theme) {
    super.init(theme: theme, size: .zero)
    setAccessibilityElement(true)
    setAccessibilityRole(.list)
    setAccessibilityLabel("补全")
  }
  required init?(coder: NSCoder) { fatalError() }

  func set(_ r: [Suggestion], _ q: String) {
    (rows, active, first, query) = (r, 0, 0, trimJSSpace(q))
  }
  func hit(_ s: Suggestion) -> NSRange? {
    guard s.mark != nil, !query.isEmpty else { return nil }
    let r = (s.title as NSString).range(of: query, options: .caseInsensitive)
    return r.location == NSNotFound ? nil : r
  }
  func step(_ by: Int) { active = (active + by + rows.count) % rows.count; follow() }
  private func follow() {
    let n = max(1, Int((bounds.height - Self.pad * 2) / high))
    first = max(0, min(max(first, active - n + 1), active, rows.count - n))
  }

  private var font: NSFont { theme.body(rows.contains { $0.meta != nil } ? 15 : 14) }
  private var small: NSFont { theme.body(12) }
  override var fittingSize: NSSize {
    let wide = rows.map { max(($0.title as NSString).size(withAttributes: [.font: font]).width, (($0.meta ?? "") as NSString).size(withAttributes: [.font: small]).width) + ($0.mark == nil ? 0 : 26) }.max() ?? 0
    return NSSize(width: max(192, min(320, ceil(wide) + 24 + Self.pad * 2)), height: CGFloat(rows.count) * high + Self.pad * 2)
  }
  /// Under the word, over it when there is more room there; as many rows as fit.
  func fit(_ word: NSRect, in seen: NSRect) {
    let at = Self.frame(fittingSize, word: word, in: seen, row: high)
    if frame != at { frame = at }
    follow()
    needsDisplay = true
  }
  static func frame(_ size: NSSize, word: NSRect, in seen: NSRect, row: CGFloat) -> NSRect {
    let under = seen.maxY - 8 - (word.maxY + 4), over = word.minY - 4 - seen.minY - 8, below = size.height <= under || under >= over
    let rows = max(1, floor((max(below ? under : over, 0) - pad * 2) / row)), h = min(size.height, rows * row + pad * 2)
    return NSRect(x: max(seen.minX + 8, min(word.minX - 4, seen.maxX - size.width - 8)).rounded(), y: (below ? word.maxY + 4 : word.minY - 4 - h).rounded(), width: size.width, height: h)
  }
  private func rect(_ i: Int) -> NSRect { NSRect(x: Self.pad, y: Self.pad + CGFloat(i - first) * high, width: bounds.width - Self.pad * 2, height: high) }
  private func row(_ e: NSEvent) -> Int? {
    let p = convert(e.locationInWindow, from: nil)
    return rows.indices.first { rect($0).contains(p) && bounds.contains(p) }
  }

  override func draw(_ dirty: NSRect) {
    super.draw(dirty)
    let style = NSMutableParagraphStyle()
    style.lineBreakMode = .byTruncatingTail
    let look: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: theme.text, .paragraphStyle: style], line = ceil(font.ascender - font.descender)
    let soft: [NSAttributedString.Key: Any] = [.font: small, .foregroundColor: theme.muted, .paragraphStyle: style], under = ceil(small.ascender - small.descender)
    for i in rows.indices {
      let r = rect(i)
      guard r.minY >= 0, r.maxY <= bounds.height else { continue }
      if i == active {
        theme.code.setFill()
        NSBezierPath(roundedRect: r, xRadius: 7, yRadius: 7).fill()
      }
      var x = r.minX + 12
      if let m = rows[i].mark {
        sticker?(m)?.draw(in: NSRect(x: x - 4, y: r.midY - 11, width: 22, height: 22), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        x += 26
      }
      let title = rows[i].title as NSString, meta = rows[i].meta, name = NSRect(x: x, y: (r.midY - (line + (meta == nil ? 0 : under + 1)) / 2).rounded(), width: r.maxX - 12 - x, height: line)
      if let h = hit(rows[i]) {
        func wide(_ n: Int) -> CGFloat { title.substring(to: n).size(withAttributes: [.font: font]).width }
        let a = wide(h.location)
        theme.marker.setFill()
        NSRect(x: x + a, y: name.minY + line * 0.52, width: wide(NSMaxRange(h)) - a, height: line * 0.4).intersection(name).fill(using: .sourceOver)
      }
      title.draw(with: name, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: look)
      if let meta { (meta as NSString).draw(with: NSRect(x: x, y: name.maxY + 1, width: name.width, height: under), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: soft) }
    }
  }

  override func updateTrackingAreas() {
    super.updateTrackingAreas()
    trackingAreas.forEach(removeTrackingArea)
    addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .activeInKeyWindow, .inVisibleRect], owner: self))
  }
  override func mouseMoved(with e: NSEvent) { if let i = row(e), i != active { active = i } }
  // (on the press: letting go, the text may have another caret)
  override func mouseDown(with e: NSEvent) { if let i = row(e) { picked?(rows[i]) } }

  override func accessibilityChildren() -> [Any]? {
    rows.indices.map { i in
      let r = NSAccessibilityElement.element(withRole: .staticText, frame: window.map { $0.convertToScreen(convert(rect(i), to: nil)) } ?? .zero, label: rows[i].title + (rows[i].meta.map { "，" + $0 } ?? ""), parent: self) as! NSAccessibilityElement
      r.setAccessibilitySelected(i == active)
      return r
    }
  }
}
