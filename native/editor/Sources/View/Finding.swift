// Looking for words in the article (Document/Find.swift finds them): the bar over its top right corner, every hit lit, the one
// gone to more so. The keyboard stays in the bar: a hit is gone to by showing it (a fold opens, a preview shows its source, a
// link its pencil, a table scrolls to the cell); with the keyboard in the text the next one is selected.
// - Nothing of this is in the text's storage: the hits are drawn, in the cell being written they are the layout's own.
// - A change moves the hits along and only the lines parsed again are looked through (`follow`); the whole text is, a moment
//   after the last one and before a hit is gone to or replaced. `from` (where looking goes on) moves with the text.
// - Closing selects the hit (none: the caret is where it was, the cell too) and folds again what was opened to show the others.
import AppKit

struct Search {
  var query = ""
  var hits: [FindHit] = []
  var current: Int?
  /// Where in the text it goes on.
  var from = 0
  /// Where that will be after the change being made.
  var then: Int?
  /// The lines unfolded to show what is in them.
  var opened = Folding()
  /// The lines to be lit anew.
  var touched = IndexSet()
  /// The hits were only moved along since the text was last looked through; when it will be.
  var later: Timer?

  /// The first hit from there on.
  func first(from at: Int) -> Int {
    var lo = 0, hi = hits.count
    while lo < hi { let m = (lo + hi) / 2; if hits[m].range.location < at { lo = m + 1 } else { hi = m } }
    return lo
  }

  /// The hits are `p`'s, which `changes` made; `lines`: those parsed again. Those before and behind these lines stay the
  /// same, only in another place; in them they are looked for again.
  mutating func follow(_ changes: [Change], _ lines: Range<Int>, _ p: ParsedText) {
    guard let c = changes.first else { return }
    var by = 0, a = c.at, b = c.at, rows = false
    for c in changes {
      let old = c.old.utf16.count, new = c.new.utf16.count
      (a, b) = (min(a, c.at), max(b, c.at + old) + new - old)
      by += new - old
      rows = rows || c.old.contains(where: \.isNewline) || c.new.contains(where: \.isNewline)
    }
    var from = max(0, min(lines.lowerBound, p.lineIndex(at: a))), to = min(p.lines.count, max(lines.upperBound, p.lineIndex(at: b) + 1))
    // a hit in a table knows where that starts and which row it is in
    func table(_ i: Int) -> Range<Int>? { p.lines[i].block.flatMap { p.blocks[$0].kind == .table ? p.blocks[$0].lines : nil } }
    if rows { (from, to) = (max(0, from - 1), min(p.lines.count, to + 1)) }
    if rows, let t = table(from) { from = t.lowerBound }
    if let t = table(to - 1), rows || t.lowerBound > from { to = t.upperBound }
    let start = p.starts[from], end = p.starts[to - 1] + p.lines[to - 1].length - by
    let lo = first(from: start), hi = max(lo, first(from: end + 1))
    if by != 0 {
      hits.withUnsafeMutableBufferPointer { h in
        for k in hi..<h.count {
          h[k].range.location += by
          for j in h[k].pieces.indices { h[k].pieces[j].location += by }
          guard var t = h[k].cell, t.table > end else { continue }
          t.table += by
          if case .cell = h[k].site { h[k].site = .cell(t) } else { h[k].site = .address(t) }
        }
      }
    }
    touched = IndexSet(integersIn: from..<to)
    // (the current one may be another now)
    if let c = current, !(lo..<hi).contains(c) { touched.insert(p.lineIndex(at: hits[c].range.location)) }
    let new = Finder(p, lines: from..<to).find(query)
    if lo < hi || !new.isEmpty { hits.replaceSubrange(lo..<hi, with: new) }
  }
}

extension EditorView: FindBarTarget {
  var finding: Bool { bar?.superview != nil }

  /// ⌘F, ⌥⌘F. Words selected on one line are looked for.
  func find(replace: Bool = false) {
    guard finish() else { return }
    let b = bar ?? FindBar(theme: theme, target: self)
    bar = b
    for f in [b.query, b.replacement] { f.editor.board = text.board }
    // (⌘G may have been given others)
    var words = finding ? nil : search.query
    if !finding || !b.holdsKeys {
      search.from = text.caret.selection.location
      words = selectedWords ?? words
    }
    if !finding { addSubview(b, positioned: .above, relativeTo: nil) }
    b.readOnly = readOnly
    placeBar()
    b.open(query: words, replace: replace)
    // (nothing to look for: nothing is lit)
    if b.query.value.isEmpty { findChanged("") }
  }
  /// ⌘G, ⇧⌘G; the bar needn't be there.
  func findNext(_ forward: Bool) {
    guard !search.query.isEmpty else { return find() }
    if finding, bar!.holdsKeys { return findStep(forward) }
    guard finish() else { return }
    if finding { correct() }
    if !finding { search.hits = PomeloEditor.find(search.query, in: document.parsed) }
    let s = text.caret.selection, places = search.hits.map { place(of: $0).selection }
    guard !places.isEmpty else { return NSSound.beep() }
    let i = forward ? places.firstIndex { $0.location >= NSMaxRange(s) && $0 != s } ?? 0 : places.lastIndex { NSMaxRange($0) <= s.location && $0 != s } ?? places.count - 1
    let hit = search.hits[i]
    search.current = i
    search.from = hit.range.location
    if finding { opened(text.folded(around: hit.range)) }
    text.go(place(of: hit))
    document.history.cut()
    if finding {
      bar!.show(count: search.hits.count, current: i + 1)
      light()
    }
    show(hit)
  }
  /// Esc: the hit is selected, the keyboard the text's again (the cell's it was in, when nothing was found).
  func closeFind() {
    guard finding, let bar else { return }
    correct()
    let had = bar.holdsKeys, hit = search.current.map { search.hits[$0] }
    dropFind()
    if had {
      window?.makeFirstResponder(hit == nil && tables.active != nil ? tables.cell : text)
      if let hit { text.go(place(of: hit)) } else { text.showMarks() }
      document.history.cut()
    }
    let s = text.caret.selection
    let back = search.opened.at.filter { f in Folding.hidden(document.parsed, f).map { NSMaxRange(s) <= $0.location || s.location > NSMaxRange($0) } ?? false }
    search.opened = Folding()
    if !back.isEmpty { text.fold(Array(Set(text.folds + back)).sorted()) }
  }
  /// The bar goes, nothing is lit; the query stays for ⌘G.
  func dropFind() {
    guard finding, let bar else { return }
    bar.removeFromSuperview()
    search.later?.invalidate()
    (search.hits, search.current, search.then, search.later) = ([], nil, nil, nil)
    text.look(nil)
    light()
  }

  /// `performFindPanelAction:` and `performTextFinderAction:`, by the menu item's tag (they number alike).
  func findAction(_ sender: Any?) {
    switch (sender as? NSValidatedUserInterfaceItem)?.tag {
    case 1: find()
    case 12: find(replace: !readOnly)
    case 2: findNext(true)
    case 3: findNext(false)
    case 7:
      guard let w = selectedWords else { break }
      if !finding { search.query = w; break }
      bar!.take(w)
      search.from = text.caret.selection.location
      findChanged(w)
    case 11: closeFind()
    default: break
    }
  }
  func canFind(_ item: NSValidatedUserInterfaceItem) -> Bool {
    switch item.tag {
    case 1, 2, 3: return true
    case 12: return !readOnly
    case 7: return selectedWords != nil
    case 11: return finding
    default: return false
    }
  }

  // MARK: the bar asks

  func findChanged(_ query: String) {
    search.query = query
    again()
    lead()
  }
  func findStep(_ forward: Bool) {
    guard ready(), !search.hits.isEmpty else { return }
    let n = search.hits.count
    search.current = search.current.map { ($0 + (forward ? 1 : n - 1)) % n } ?? 0
    search.from = search.hits[search.current!].range.location
    lead()
  }
  func findReplace(_ with: String) {
    guard text.isEditable, ready(), let i = search.current else { return }
    let at = search.hits[i].range.location
    // right behind the new words (they are where its first letter was)
    change(PomeloEditor.replace(search.hits[i], with: with, in: document.parsed)) { c in
      guard let k = c.pieces.firstIndex(where: { NSMaxRange($0.range) > at || $0.range.location == at }) else { return at }
      return c.pieces[...k].reduce(NSMaxRange(c.pieces[k].range)) { $0 + $1.text.utf16.count - $1.range.length }
    }
  }
  func findReplaceAll(_ with: String) {
    guard text.isEditable, ready(), !search.hits.isEmpty else { return }
    let at = search.hits[search.current!].range.location
    change(replaceAll(search.query, with: with, in: document.parsed)) { c in c.pieces.prefix { NSMaxRange($0.range) <= at }.reduce(at) { $0 + $1.text.utf16.count - $1.range.length } }
  }
  func findClosed() { closeFind() }

  /// What is being composed goes into the text first, and the hits are that text's. False: it can't, nothing is done.
  private func ready() -> Bool {
    guard finish() else {
      NSSound.beep()
      bar?.refused()
      return false
    }
    correct()
    return true
  }
  /// The whole text looked through, when it wasn't since it changed.
  private func correct() {
    guard search.later != nil else { return }
    let had = (search.hits, search.current)
    again()
    if had.0 != search.hits || had.1 != search.current { glance(); light() }
  }

  private func change(_ c: TableChange?, _ then: (TableChange) -> Int) {
    let was = text.caret
    guard let c, tables.leave() else { bar?.refused(); return }
    let revision = document.revision
    search.then = then(c)
    document.history.cut()
    document.edit(c, before: was)
    document.history.cut()
    // (the words it had already)
    if document.revision == revision { search.from = search.then!; again() }
    search.then = nil
    lead()
  }

  // MARK: hits

  /// Look again, from where it goes on.
  private func again() {
    search.later?.invalidate()
    search.later = nil
    search.hits = search.query.isEmpty ? [] : PomeloEditor.find(search.query, in: document.parsed)
    aim()
  }
  /// The current one: the first from where it goes on.
  private func aim() {
    let i = search.first(from: search.from)
    search.current = search.hits.isEmpty ? nil : i < search.hits.count ? i : 0
    bar?.show(count: search.hits.count, current: search.current.map { $0 + 1 })
  }
  /// To the current one.
  private func lead() {
    bar?.show(count: search.hits.count, current: search.current.map { $0 + 1 })
    guard let i = search.current else { text.look(nil); return light() }
    let hit = search.hits[i], opened = text.look(hit.range, cell: hit.cell != nil)
    self.opened(opened)
    light()
    show(hit)
  }
  private func opened(_ folds: [Int]) {
    if !folds.isEmpty { search.opened.at = Array(Set(search.opened.at + folds)).sorted() }
  }
  /// The text changed (called while it is being shown).
  func searchMoved(_ step: TextStep) {
    guard finding else { return }
    switch step {
    case .load: dropFind(); search.opened = Folding()
    case .edit(let changes, _), .back(let changes, _), .again(let changes, _):
      search.opened.apply(step, document.parsed)
      if !search.query.isEmpty { search.follow(changes, text.again, document.parsed) }
      if let t = search.then { search.from = t; break }
      for c in changes {
        let end = c.at + c.old.utf16.count
        search.from = search.from >= end ? search.from + c.new.utf16.count - c.old.utf16.count : min(search.from, c.at)
      }
    case .nothing: break
    }
  }
  func searchAgain() {
    guard finding else { return }
    aim()
    search.later?.invalidate()
    search.later = Timer(timeInterval: 0.15, repeats: false) { [weak self] _ in self?.correct() }
    RunLoop.main.add(search.later!, forMode: .common)
    glance()
    if let i = search.current { search.touched.insert(document.parsed.lineIndex(at: search.hits[i].range.location)) }
    light(search.touched)
  }
  /// The current one shows, as far as nothing has to be opened for it (what is written in the text itself opens nothing).
  private func glance() {
    let hit = search.current.map { search.hits[$0] }
    text.look(hit.flatMap { h in text.map.folds(in: h.range).isEmpty ? h.range : nil }, cell: hit?.cell != nil)
  }
  /// `lines`: where they are otherwise than they were (nil: anywhere).
  private func light(_ lines: IndexSet? = nil) {
    if let lines, lines.count < 200, !lines.contains(where: { text.map.piece(line: $0).map { $0.kind != .table } ?? false }) {
      for i in lines {
        if let q = text.map.piece(line: i) { tables.grids.filter { $0.table == q.source.location }.forEach { $0.needsDisplay = true } }
        else { text.layout.invalidateDisplay(forCharacterRange: text.map.display(document.parsed.lineRange(i))) }
      }
    } else {
      text.needsDisplay = true
      tables.grids.forEach { $0.needsDisplay = true }
    }
    tables.cell.light()
  }

  /// What selecting it selects: an address goes whole.
  func place(of h: FindHit) -> Place {
    if case .address = h.site, let l = linkAt(document.parsed, h.range.location) { return Place(selection: l.address, cell: h.cell) }
    return Place(selection: h.range, cell: h.cell)
  }
  /// The words selected, as they read, when they are on one line.
  var selectedWords: String? {
    let s = text.caret.selection, p = document.parsed, i = p.lineIndex(at: s.location)
    guard s.length > 0, i == p.lineIndex(at: NSMaxRange(s)) else { return nil }
    let seen = Seen(p, lines: i..<i + 1)
    var out: [unichar] = []
    for q in seen.parts {
      if case .address = q.site { continue }
      for k in q.units where seen.from[k] >= s.location && seen.to[k] <= NSMaxRange(s) { out.append(seen.units[k]) }
    }
    let words = String(decoding: out, as: UTF16.self)
    return out.contains(Seen.object) || words.contains(where: \.isNewline) || words.allSatisfy(\.isWhitespace) ? nil : words
  }

  /// Into the window, not under the bar.
  private func show(_ h: FindHit) {
    text.layout.ensureLayout(for: text.textContainer!)
    var r: NSRect?
    if let c = h.cell {
      guard let g = tables.grids.first(where: { $0.table == c.table }), let box = g.rect(c.row, c.column) else { return }
      g.reveal(c)
      let words = text.hits(c).first { $0.now }?.range
      let at = { words.flatMap { g.glyph(c.row, c.column, at: $0.location, len: 1) } ?? g.rect(c.row, c.column) ?? box }
      if at().minX < 0 { g.scroll(to: g.offset + at().minX - TableGrid.pad) } else if at().maxX > g.bounds.width { g.scroll(to: g.offset + at().maxX - g.bounds.width + TableGrid.pad) }
      r = text.convert(at(), from: g)
    } else { r = text.row(text.map.display(h.range.location)) }
    guard let r else { return }
    let seen = contentView.bounds, top = finding ? bar!.frame.height + 28 : 20
    guard r.minY < seen.minY + top || r.maxY > seen.maxY - 30 - contentInsets.bottom else { return }
    text.scroll(NSPoint(x: seen.minX, y: max(0, min(r.midY - seen.height * 0.4, text.frame.height + contentInsets.bottom - seen.height))))
  }

  /// At the top right, clear of the scroller; narrower when the window is.
  func placeBar() {
    guard let bar, finding else { return }
    let right = bounds.width - NSScroller.scrollerWidth(for: .regular, scrollerStyle: scrollerStyle) - 10, w = max(0, min(bar.fittingSize.width, right - 10)), h = bar.fittingSize.height
    bar.frame = NSRect(x: right - w, y: isFlipped ? 10 : bounds.height - 10 - h, width: w, height: h)
  }
}

extension FindHit {
  var cell: CellPlace? {
    switch site {
    case .body: return nil
    case .cell(let c): return c
    case .address(let c): return c
    }
  }
}

extension EditorTextView {
  static func colour(_ theme: Theme, _ now: Bool) -> NSColor { (theme.callouts["warning"]?.bar ?? .systemOrange).withAlphaComponent(now ? 0.6 : 0.24) }

  /// Under the words of `chars`, over what they stand on.
  func drawHits(_ chars: NSRange) {
    guard let e = editor, e.finding, !e.search.hits.isEmpty else { return }
    let p = document.parsed, to = map.source(NSMaxRange(chars))
    var shut: [DisplayMap.Piece] = []
    for i in e.search.first(from: p.starts[p.lineIndex(at: map.source(chars.location))])..<e.search.hits.count {
      let h = e.search.hits[i], now = i == e.search.current
      if h.range.location > to { break }
      if let q = map.piece(line: p.lineIndex(at: h.range.location)) {
        if q.kind != .table, shut.last != q { shut.append(q) }
        continue
      }
      guard h.cell == nil else { continue }
      if case .address = h.site {
        guard let l = linkAt(p, h.range.location) else { continue }
        let d = map.display(l.address), pencil = d.length > 0 && textStorage!.attribute(.pmAtom, at: d.location, effectiveRange: nil) != nil
        wash(layout, pencil ? d : map.display(l.words), textContainerOrigin, now)
      } else { for x in h.pieces { wash(layout, map.display(x), textContainerOrigin, now) } }
    }
    // (what is hidden or drawn says that there is something in it)
    Self.colour(styler.theme, false).setFill()
    Self.colour(styler.theme, true).setStroke()
    for q in shut {
      if q.kind == .fold { more(q).map { NSBezierPath(roundedRect: $0.insetBy(dx: -1, dy: -1), xRadius: 7, yRadius: 7).stroke() } }
      else if let v = preview(q.lines) { let f = tableFrame(q); NSBezierPath(roundedRect: v.inside.offsetBy(dx: f.minX, dy: f.minY), xRadius: 10, yRadius: 10).fill() }
    }
  }
  /// In a cell that isn't being written.
  func drawHits(_ c: CellPlace, _ layout: EditorLayout, _ at: NSPoint) {
    for h in hits(c) { wash(layout, h.range, at, h.now) }
  }
  /// In a cell's words; `pencil`: an address', lit instead while it shows.
  func hits(_ c: CellPlace) -> [(range: NSRange, pencil: NSRange?, now: Bool)] {
    guard let e = editor, e.finding, !e.search.hits.isEmpty else { return [] }
    let p = document.parsed, line = p.lineIndex(at: min(c.table, p.string.length)) + (c.row == 0 ? 0 : c.row + 1)
    guard line < p.lines.count else { return [] }
    let first = e.search.first(from: p.starts[line]), end = NSMaxRange(p.lineRange(line))
    guard first < e.search.hits.count, e.search.hits[first].range.location <= end, let s = tables?.spot(c)?.words else { return [] }
    let words = CellText(document.text.substring(with: s))
    func there(_ r: NSRange) -> NSRange {
      let a = words.display(r.location - s.location)
      return NSRange(location: a, length: max(0, words.display(NSMaxRange(r) - s.location) - a))
    }
    var out: [(range: NSRange, pencil: NSRange?, now: Bool)] = []
    for i in first..<e.search.hits.count {
      let h = e.search.hits[i]
      if h.range.location > end { break }
      guard h.cell == c else { continue }
      if case .address = h.site {
        if let l = linkAt(p, h.range.location) { out.append((there(l.words), there(l.address), i == e.search.current)) }
      } else { out += h.pieces.map { (there($0), nil, i == e.search.current) } }
    }
    return out.filter { $0.range.length > 0 }
  }
  private func wash(_ layout: EditorLayout, _ r: NSRange, _ origin: NSPoint, _ now: Bool) {
    guard let s = layout.textStorage, r.length > 0, NSMaxRange(r) <= s.length else { return }
    var r = r
    // (what is drawn as one is lit as one)
    for e in [r.location, NSMaxRange(r) - 1] {
      var u = NSRange()
      if s.attribute(.pmUnit, at: e, longestEffectiveRange: &u, in: NSRange(location: 0, length: s.length)) != nil { r = NSUnionRange(r, u) }
    }
    let g = layout.glyphRange(forCharacterRange: r, actualCharacterRange: nil)
    Self.colour(styler.theme, now).setFill()
    layout.enumerateLineFragments(forGlyphRange: g) { rect, _, _, row, _ in
      let part = NSIntersectionRange(g, row)
      guard part.length > 0, rect.height > 0 else { return }
      let b = layout.box(of: part), i = layout.characterIndexForGlyph(at: part.location)
      guard b.width >= 0.5, let f = s.attribute(.pmLine, at: i, effectiveRange: nil) as? NSFont else { return }
      let base = origin.y + rect.minY + layout.location(forGlyphAt: row.location).y
      NSBezierPath(roundedRect: NSRect(x: origin.x + b.minX, y: base - f.ascender, width: b.width, height: f.ascender - f.descender), xRadius: 3, yRadius: 3).fill()
    }
  }
}
