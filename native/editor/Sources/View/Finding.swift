// Looking for words in the article (Document/Find.swift finds them): the bar over its top right corner, every hit lit, the one
// gone to more so. The keyboard stays in the bar: a hit is gone to by showing it (a fold opens, a preview shows its source, a
// link its pencil, a table scrolls to the cell); with the keyboard in the text the next one is selected.
// - Nothing of this is in the text's storage: the hits are drawn, in the cell being written they are the layout's own.
// - The text is looked through again after every change; `from` (where looking goes on) moves with it.
// - Closing selects the hit and folds again what was opened to show the others.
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
}

/// The hits as they are drawn.
struct Lit {
  struct Spot: Hashable { var table: Int, row: Int, column: Int }
  var hits: [FindHit] = []
  var current: Int?
  /// In a cell's words; `pencil`: an address', lit instead while it shows.
  var cells: [Spot: [(range: NSRange, now: Bool, pencil: NSRange?)]] = [:]
  var revision = -1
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
  /// Esc: the hit is selected, the keyboard the text's again.
  func closeFind() {
    guard finding, let bar else { return }
    let had = bar.holdsKeys, hit = search.current.map { search.hits[$0] }
    dropFind()
    if had {
      window?.makeFirstResponder(text)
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
    (search.hits, search.current, search.then) = ([], nil, nil)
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
    again()
    return true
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
    search.hits = search.query.isEmpty ? [] : PomeloEditor.find(search.query, in: document.parsed)
    search.current = search.hits.isEmpty ? nil : search.hits.firstIndex { $0.range.location >= search.from } ?? 0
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
    again()
    // (what is written in the text itself opens nothing)
    let hit = search.current.map { search.hits[$0] }
    text.look(hit.flatMap { h in text.map.folds(in: h.range).isEmpty ? h.range : nil }, cell: hit?.cell != nil)
    light()
  }
  private func light() {
    var lit = Lit(hits: finding ? search.hits : [], current: finding ? search.current : nil, revision: document.revision)
    for (i, h) in lit.hits.enumerated() {
      guard let c = h.cell, let s = tables.spot(c) else { continue }
      let words = CellText(document.text.substring(with: s.words))
      func there(_ r: NSRange) -> NSRange {
        let a = words.display(r.location - s.words.location)
        return NSRange(location: a, length: max(0, words.display(NSMaxRange(r) - s.words.location) - a))
      }
      func put(_ r: NSRange, _ pencil: NSRange? = nil) {
        if there(r).length > 0 { lit.cells[Lit.Spot(table: c.table, row: c.row, column: c.column), default: []].append((there(r), i == lit.current, pencil)) }
      }
      if case .address = h.site { if let l = linkAt(document.parsed, h.range.location) { put(l.words, there(l.address)) } } else { h.pieces.forEach { put($0) } }
    }
    text.lit = lit
    text.needsDisplay = true
    tables.grids.forEach { $0.needsDisplay = true }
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
      let words = text.lit.cells[Lit.Spot(table: c.table, row: c.row, column: c.column)]?.first { $0.now }?.range
      let at = { words.flatMap { g.glyph(c.row, c.column, at: $0.location, len: 1) } ?? g.rect(c.row, c.column) ?? box }
      if at().minX < 0 { g.scroll(to: g.offset + at().minX - TableGrid.pad) } else if at().maxX > g.bounds.width { g.scroll(to: g.offset + at().maxX - g.bounds.width + TableGrid.pad) }
      r = text.convert(at(), from: g)
    } else { r = text.row(text.map.display(h.range.location)) }
    guard let r else { return }
    let seen = contentView.bounds, top = finding ? bar!.frame.height + 28 : 20
    guard r.minY < seen.minY + top || r.maxY > seen.maxY - 30 else { return }
    text.scroll(NSPoint(x: seen.minX, y: max(0, min(r.midY - seen.height * 0.4, text.frame.height - seen.height))))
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
  private static func colour(_ theme: Theme, _ now: Bool) -> NSColor { (theme.callouts["warning"]?.bar ?? .systemOrange).withAlphaComponent(now ? 0.6 : 0.24) }

  /// Under the words of `chars`, over what they stand on.
  func drawHits(_ chars: NSRange) {
    guard !lit.hits.isEmpty, lit.revision == document.revision else { return }
    let p = document.parsed, from = p.starts[p.lineIndex(at: map.source(chars.location))], to = map.source(NSMaxRange(chars))
    var lo = 0, hi = lit.hits.count
    while lo < hi { let m = (lo + hi) / 2; if lit.hits[m].range.location < from { lo = m + 1 } else { hi = m } }
    var shut: [DisplayMap.Piece] = []
    for i in lo..<lit.hits.count {
      let h = lit.hits[i], now = i == lit.current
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
    guard lit.revision == document.revision, let all = lit.cells[Lit.Spot(table: c.table, row: c.row, column: c.column)] else { return }
    for h in all { wash(layout, h.range, at, h.now) }
  }
  /// In the one that is.
  func hits(_ c: CellPlace) -> [(range: NSRange, pencil: NSRange?, colour: NSColor)] {
    guard lit.revision == document.revision else { return [] }
    return (lit.cells[Lit.Spot(table: c.table, row: c.row, column: c.column)] ?? []).map { ($0.range, $0.pencil, Self.colour(styler.theme, $0.now)) }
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
