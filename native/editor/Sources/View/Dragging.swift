// Selected words dragged: within the article they move (⌥: a copy), one step, and stand selected where they were dropped;
// another app gets their Markdown. Words from another app are pasted where they fall, files and pictures go to `EditorView.add`.
// The body takes every drop, over its tables too, and works out both ends in the text: the system never writes in the storage.
// - What is dropped beside a table or a closed preview gets a line of its own; in a cell it is what pasting there makes of it.
// - Taking words out follows deleting: what a fold hides of them shows first, no words come to stand on a table's line.
// - In the text it goes where pasting would put it (`pasting`), once what is moved is taken out.
// - Two tables stay two: a blank line comes between them.
// - Ordered lists at both ends are renumbered in the same step.
import AppKit

/// Where something is dropped: a place in the text, in a cell's words or not; `behind` / `ahead`: right after, right before a
/// block that stands closed there.
struct Landing: Equatable {
  var at: Int
  var cell: CellPlace?
  var behind = false, ahead = false
}
/// What is being dragged out of an article, good while its text is the same.
struct Dragged { var range: NSRange; var cell: CellPlace?; var revision: Int }

/// The bar where it would fall. (Over the tables too.)
final class DropMark: NSView {
  var colour = NSColor.controlAccentColor
  override func draw(_ dirty: NSRect) { colour.setFill(); bounds.fill() }
  override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

extension NSTextView {
  /// The press is on selected words.
  fileprivate func onSelection(_ e: NSEvent, _ layout: EditorLayout) -> Bool {
    guard e.clickCount == 1, !e.modifierFlags.contains(.shift), selectedRange().length > 0 else { return false }
    let p = convert(e.locationInWindow, from: nil)
    return layout.character(at: NSPoint(x: p.x - textContainerOrigin.x, y: p.y - textContainerOrigin.y)).map { NSLocationInRange($0, selectedRange()) } ?? false
  }
  fileprivate func drag(_ words: String, _ e: NSEvent) {
    let item = NSDraggingItem(pasteboardWriter: words as NSString)
    var o = NSPoint.zero
    let p = convert(e.locationInWindow, from: nil)
    if let i = dragImageForSelection(with: e, origin: &o) { item.setDraggingFrame(NSRect(x: o.x, y: o.y - i.size.height, width: i.size.width, height: i.size.height), contents: i) }
    else { item.setDraggingFrame(NSRect(origin: p, size: NSSize(width: 1, height: 1)), contents: nil) }
    beginDraggingSession(with: [item], event: e, source: self)
  }
}

extension EditorTextView {
  // MARK: out

  /// True: the press was on the selection and is dealt with, dragged or only a click.
  func dragSelection(_ e: NSEvent) -> Bool {
    guard onSelection(e, layout) else { return false }
    if !pressed(e, in: window) {
      endComposing()
      guard !pending, selectedRange().length > 0 else { return true }
      dragged = Dragged(range: source, cell: nil, revision: document.revision)
      drag(copied(source, document.parsed), e)
      return true
    }
    let p = convert(e.locationInWindow, from: nil)
    if clickFold(p) || clickPreview(p) || clickLink(p, command: e.modifierFlags.contains(.command)) { return true }
    click(p)
    return true
  }
  override func draggingSession(_ s: NSDraggingSession, sourceOperationMaskFor c: NSDraggingContext) -> NSDragOperation { c == .withinApplication && isEditable ? [.copy, .move] : .copy }

  // MARK: over

  override var acceptableDragTypes: [NSPasteboard.PasteboardType] { takenTypes }
  override func updateDragTypeRegistration() { registerForDraggedTypes(takenTypes) }
  private func ours(_ s: NSDraggingInfo) -> Dragged? {
    guard let d = dragged, let v = s.draggingSource as? NSView, v === self || v === tables?.cell, d.revision == document.revision else { return nil }
    return d
  }
  private func operation(_ s: NSDraggingInfo) -> NSDragOperation {
    guard isEditable, !frozen, !document.locked else { return [] }
    let mask = s.draggingSourceOperationMask
    if ours(s) != nil, mask.contains(.move) { return .move }
    return [.copy, .generic, .link].first { mask.contains($0) } ?? []
  }
  override func draggingEntered(_ s: NSDraggingInfo) -> NSDragOperation { draggingUpdated(s) }
  override func draggingUpdated(_ s: NSDraggingInfo) -> NSDragOperation {
    let op = operation(s), p = convert(s.draggingLocation, from: nil)
    let seen = visibleRect, by: CGFloat = p.y < seen.minY + 24 ? -14 : p.y > seen.maxY - 24 ? 14 : 0
    if op != [], by != 0 { scrollToVisible(seen.offsetBy(dx: 0, dy: by)) }
    mark(op == [] ? nil : landing(p))
    return op
  }
  override func draggingExited(_ s: NSDraggingInfo?) { mark(nil) }
  override func draggingEnded(_ s: NSDraggingInfo) { mark(nil) }
  override func prepareForDragOperation(_ s: NSDraggingInfo) -> Bool { operation(s) != [] }
  override func concludeDragOperation(_ s: NSDraggingInfo?) { mark(nil) }

  /// The place under a point: a cell's when it is on a table.
  func landing(_ p: NSPoint) -> Landing? {
    if let g = tables?.grids.first(where: { $0.frame.contains(p) }), let tables {
      let q = g.convert(p, from: self)
      guard let c = g.cell(at: q), let s = tables.spot(c), let box = g.rect(c.row, c.column) else { return nil }
      let writing = tables.active?.place == c ? tables.cell : nil
      guard let layout = writing?.layout ?? g.laid(c.row, c.column)?.layout, let storage = layout.textStorage, let room = layout.textContainers.first, storage.length > 0 else { return Landing(at: s.words.location, cell: c) }
      let o = writing.map { g.convert($0.textContainerOrigin, from: $0) } ?? NSPoint(x: box.minX + TableGrid.pad, y: box.minY + 3)
      var part: CGFloat = 0
      let i = layout.characterIndex(for: NSPoint(x: q.x - o.x, y: q.y - o.y), in: room, fractionOfDistanceBetweenInsertionPoints: &part)
      // (before or behind the whole letter: an emoji is many; past a line's end before its break)
      let letter = (storage.string as NSString).rangeOfComposedCharacterSequence(at: min(i, storage.length - 1)), past = i > letter.location || part > 0.5
      let d = storage.outside(past && (storage.string as NSString).character(at: letter.location) != 10 ? NSMaxRange(letter) : letter.location)
      if let writing { return Landing(at: writing.source(d), cell: c) }
      let text = CellText(document.text.substring(with: s.words))
      return Landing(at: s.words.location + text.at[min(d, text.at.count - 1)], cell: c)
    }
    let on = place(at: p).0, d = tail(at: on)?.location ?? on
    return Landing(at: map.source(d), behind: room(d - 1) != nil, ahead: room(d) != nil)
  }

  private func mark(_ to: Landing?) {
    guard let to, let r = bar(to) else {
      dropMark?.removeFromSuperview()
      dropMark = nil
      return
    }
    let v = dropMark ?? DropMark()
    dropMark = v
    v.colour = styler.theme.pen
    if v.frame != r { v.frame = r }
    if v.superview !== self || subviews.last !== v { addSubview(v) }
  }
  private func bar(_ to: Landing) -> NSRect? {
    if let c = to.cell {
      guard let tables, let g = tables.grids.first(where: { $0.table == c.table }), let s = tables.spot(c), let box = g.rect(c.row, c.column) else { return nil }
      let words = NSUnionRange(s.words, NSRange(location: to.at, length: 0)), d = CellText(document.text.substring(with: words)).display(to.at - words.location)
      let r: NSRect
      if let n = g.glyph(c.row, c.column, at: d, len: 1), n.height > 0 { r = NSRect(x: n.minX, y: n.minY, width: 2, height: n.height) }
      else if d > 0, let n = g.glyph(c.row, c.column, at: d - 1, len: 1), n.height > 0 { r = NSRect(x: n.maxX, y: n.minY, width: 2, height: n.height) }
      else { r = NSRect(x: box.minX + TableGrid.pad, y: box.minY + 3, width: 2, height: styler.theme.lineHeight()) }
      return convert(r.intersection(g.bounds), from: g)
    }
    let d = map.display(to.at, after: to.behind), l = visualLine(d, upstream: false).rect
    return NSRect(x: textContainerOrigin.x + caretX(d) - 1, y: textContainerOrigin.y + l.minY, width: 2, height: l.height)
  }

  // MARK: in

  override func performDragOperation(_ s: NSDraggingInfo) -> Bool {
    mark(nil)
    guard operation(s) != [], tables?.cell.endComposing() != false else { return false }
    let mine = ours(s)
    endComposing()
    guard !pending, let to = landing(convert(s.draggingLocation, from: nil)) else { return false }
    if let d = mine, d.revision == document.revision { return move(d.range, cell: d.cell, to: to, copy: !s.draggingSourceOperationMask.contains(.move)) }
    return take(s.draggingPasteboard, to)
  }

  /// Where the caret is, in the body or in the cell being written.
  var caret: Place { tables?.active != nil ? tables!.cell.place : place }

  /// Pasted there, wherever the caret was.
  private func take(_ board: NSPasteboard, _ to: Landing) -> Bool {
    let into = document.parsed.into(NSRange(location: to.at, length: 0)), here: PasteInto = to.cell == nil || into.plain ? into : .cell
    guard let what = pasted(from: board, plain: here.plain) else { return false }
    let was = caret
    if let a = AttachWhat(what) {
      guard tables?.leave() != false, window?.makeFirstResponder(self) != false else { return false }
      go(Place(selection: NSRange(location: to.at, length: 0), cell: to.cell))
      document.history.cut()
      editor?.add(a)
      return true
    }
    let text = pasteText(what, into: here)
    guard !text.isEmpty else { return false }
    if to.cell == nil {
      let x = document.parsed.placed(text, over: NSRange(location: to.at, length: 0), asIs: isLine(text, board), plain: into != .body, beside: (to.behind, to.ahead))
      write(renumbered(TableChange(pieces: [TableChange.Piece(range: x.over, text: x.text)], place: Place(selection: x.caret))), was)
      return true
    }
    guard let c = put(here == .cell ? CellText(text).words : text, to, taking: nil, caretOnly: true) else { return false }
    write(c, was)
    return true
  }

  /// `from` of the text, in the cell `c` or in the body, goes to `to`. False: it can't.
  func move(_ from: NSRange, cell c: CellPlace?, to: Landing, copy: Bool) -> Bool {
    // (dropped on itself)
    if !copy, to.at > from.location && to.at < NSMaxRange(from) || to.cell == c && (to.at == from.location || to.at == NSMaxRange(from)) { return true }
    let p = document.parsed, md = copied(from, p), was = caret
    let words = c == nil ? to.cell == nil ? md : CellText(cellPaste(md)).words : cellWords(from, c!)
    guard !words.isEmpty else { return false }
    // blocks that are moved stand on lines of their own there too
    var to = to
    if c == nil, to.cell == nil {
      let blocks = map.pieces.filter { $0.width == 1 && $0.source.location >= from.location && NSMaxRange($0.source) <= NSMaxRange(from) }
      let i = p.lineIndex(at: to.at), at = to.at - p.starts[i]
      // (at a line's marks: over it)
      if blocks.first?.source.location == from.location || blocks.last.map({ NSMaxRange($0.source) }) == NSMaxRange(from), at > 0, at <= p.head(i), p.head(i) < p.lines[i].length { to = Landing(at: p.starts[i], ahead: true) }
      if blocks.first?.source.location == from.location, to.at > 0, p.string.character(at: to.at - 1) != 10 { to.behind = true }
      if let b = blocks.last, NSMaxRange(b.source) == NSMaxRange(from), to.at < p.string.length, p.string.character(at: to.at) != 10 { to.ahead = true }
    }
    guard let change = c == nil && to.cell == nil ? carried(words, from, to, copy: copy) : put(words, to, taking: copy ? nil : (from, c), caretOnly: false) else { return false }
    if !copy, c == nil { unfoldAcross(from) }
    write(change, was)
    return true
  }
  /// `words` of the body, `r` of its text, put at `to` as pasting would (a part of a line goes in as it is).
  private func carried(_ words: String, _ r: NSRange, _ to: Landing, copy: Bool) -> TableChange {
    typealias Piece = TableChange.Piece
    let p = document.parsed, asIs = !words.contains("\n") && r.location > p.starts[p.lineIndex(at: r.location)]
    func tables(_ p: ParsedText) -> Int { p.blocks.reduce(0) { $1.kind == .table ? $0 + 1 : $0 } }
    /// Into this text.
    func placed(_ q: ParsedText, _ at: Int) -> Placed {
      let into = q.into(NSRange(location: at, length: 0))
      return q.placed(words, over: NSRange(location: at, length: 0), asIs: asIs, plain: into != .body, beside: (to.behind, to.ahead))
    }
    func change(_ pieces: [Piece], _ x: Placed) -> TableChange { renumbered(TableChange(pieces: pieces, place: Place(selection: NSRange(location: x.over.location + x.part.location, length: x.part.length)))) }
    if copy {
      let x = placed(p, to.at)
      return change([Piece(range: x.over, text: x.text)], x)
    }
    // first the text without them (two tables that would be one then get a blank line)
    var left = joins(map.display(r)) ? "\n" : "", q = p
    _ = q.replace(r, with: left)
    if tables(q) < tables(p) - map.tables.filter({ NSLocationInRange($0.source.location, r) }).count {
      left += "\n"
      q = p
      _ = q.replace(r, with: left)
    }
    let by = left.utf16.count - r.length, x = placed(q, to.at < NSMaxRange(r) ? to.at : to.at + by), hole = NSRange(location: r.location, length: left.utf16.count)
    // then both as they are in the text there is
    if NSMaxRange(x.over) < hole.location { return change([Piece(range: x.over, text: x.text), Piece(range: r, text: left)], x) }
    if x.over.location > NSMaxRange(hole) { return change([Piece(range: r, text: left), Piece(range: NSRange(location: x.over.location - by, length: x.over.length), text: x.text)], x) }
    let all = NSUnionRange(hole, x.over), text = q.string.substring(with: NSRange(location: all.location, length: x.over.location - all.location)) + x.text + q.string.substring(with: NSRange(location: NSMaxRange(x.over), length: NSMaxRange(all) - NSMaxRange(x.over)))
    return change([Piece(range: NSRange(location: all.location, length: all.length - by), text: text)], x)
  }
  /// `r` in a cell, as a copy holds it: marks made whole, the rest as it reads there (the whole cell says how: a `<br>` in
  /// its code is four letters).
  func cellWords(_ r: NSRange, _ c: CellPlace) -> String {
    guard let s = tables?.spot(c)?.words else { return "" }
    let part = copiedParts(r, document.parsed), all = NSUnionRange(s, NSUnionRange(r, part.range))
    let text = CellText(document.text.substring(with: all)), a = text.display(part.range.location - all.location), b = text.display(NSMaxRange(part.range) - all.location)
    return CellText(part.head).words + (text.words as NSString).substring(with: NSRange(location: a, length: max(0, b - a))) + CellText(part.tail).words
  }
  private func write(_ c: TableChange, _ was: Place) {
    guard tables?.leave() != false, window?.makeFirstResponder(self) != false else { return }
    document.history.cut()
    document.edit(c, before: was)
  }

  /// `words` written at `to` and `gone` taken out, in one change; its place: the words there, or the caret behind them.
  /// Two tables that would become one that way get a blank line between them. nil: a cell can't be written so.
  private func put(_ words: String, _ to: Landing, taking gone: (range: NSRange, cell: CellPlace?)?, caretOnly: Bool) -> TableChange? {
    func tables(_ p: ParsedText) -> Int { p.blocks.reduce(0) { $1.kind == .table ? $0 + 1 : $0 } }
    func after(_ c: TableChange) -> Int {
      var q = document.parsed
      for x in c.pieces.reversed() { _ = q.replace(x.range, with: x.text) }
      return tables(q)
    }
    guard let plain = put(words, to, taking: gone, caretOnly: caretOnly, blank: []) else { return nil }
    let moving = gone.map { $0.cell == nil } == true
    var want = tables(document.parsed)
    if to.cell == nil, !moving { want += tables(ParsedText(words)) }
    if to.cell != nil, moving { want -= map.tables.filter { NSLocationInRange($0.source.location, gone!.range) }.count }
    if after(plain) >= want { return plain }
    let ways: [Set<Blank>] = [[.gone], [.before], [.behind], [.before, .behind], [.gone, .before], [.gone, .behind], [.gone, .before, .behind]]
    return ways.lazy.compactMap { self.put(words, to, taking: gone, caretOnly: caretOnly, blank: $0) }.first { after($0) >= want } ?? plain
  }
  /// Where one more line break goes: in place of what is taken out, before or behind what is put in.
  private enum Blank { case gone, before, behind }
  private func put(_ words: String, _ to: Landing, taking gone: (range: NSRange, cell: CellPlace?)?, caretOnly: Bool, blank: Set<Blank>) -> TableChange? {
    let p = document.parsed, size = words.utf16.count
    typealias Piece = TableChange.Piece
    var pieces: [Piece] = [], rows: [Int: Row] = [:]
    func row(_ c: CellPlace) -> Int { p.lineIndex(at: c.table) + (c.row == 0 ? 0 : c.row + 1) }
    func line(_ i: Int) -> Row { rows[i] ?? Row(p.string.substring(with: p.lineRange(i))) }
    /// (spaces at its end count when something in them is meant)
    func spread(_ c: CellPlace, with r: NSRange) -> NSRange? {
      guard let s = tables?.spot(c) else { return nil }
      return r.location >= s.outer.location && NSMaxRange(r) <= NSMaxRange(s.outer) ? NSUnionRange(s.words, r) : s.words
    }
    var at = 0
    if let c = to.cell {
      guard let s = spread(c, with: NSRange(location: to.at, length: 0)) else { return nil }
      at = CellText(p.string.substring(with: s)).display(to.at - s.location)
    }
    var last: NSRange?
    if let (r, from) = gone {
      if let from {
        guard let s = spread(from, with: from == to.cell ? NSUnionRange(r, NSRange(location: to.at, length: 0)) : r) else { return nil }
        let i = row(from), text = CellText(p.string.substring(with: s)), a = text.display(r.location - s.location), b = text.display(NSMaxRange(r) - s.location)
        guard let done = line(i).with(from.column, NSRange(location: s.location - p.starts[i], length: s.length), NSRange(location: a, length: b - a), "") else { return nil }
        rows[i] = done
        if from == to.cell { last = done.span; if at >= b { at -= b - a } }
      } else { pieces.append(Piece(range: r, text: (joins(map.display(r)) ? "\n" : "") + (blank.contains(.gone) ? "\n" : ""))) }
    }
    if let c = to.cell {
      let i = row(c), l = line(i)
      let span: NSRange
      if let last { span = last } else {
        // (another cell of the line may have changed before it)
        let s = CellSpot(l.now, c.column), was = spread(c, with: NSRange(location: to.at, length: 0))!
        span = NSRange(location: s.words.location, length: rows[i] == nil ? was.length : s.words.length)
        if rows[i] == nil { at = min(at, CellText(l.now.substring(with: NSRange(location: was.location - p.starts[i], length: was.length))).words.utf16.count) }
        else { at = min(at, CellText(l.now.substring(with: span)).words.utf16.count) }
      }
      guard let done = l.with(c.column, span, NSRange(location: at, length: 0), words) else { return nil }
      rows[i] = done
    }
    for (i, r) in rows {
      let (a, b) = common(r.old, r.now)
      pieces.append(Piece(range: NSRange(location: p.starts[i] + a, length: r.old.length - a - b), text: r.now.substring(with: NSRange(location: a, length: r.now.length - a - b))))
    }
    var lead = ""
    if to.cell == nil {
      lead = (to.behind && !words.hasPrefix("\n") ? "\n" : "") + (blank.contains(.before) ? "\n" : "")
      pieces.append(Piece(range: NSRange(location: to.at, length: 0), text: lead + words + (to.ahead && !words.hasSuffix("\n") ? "\n" : "") + (blank.contains(.behind) ? "\n" : "")))
    }
    pieces.sort { ($0.range.location, NSMaxRange($0.range)) < ($1.range.location, NSMaxRange($1.range)) }
    /// How far what starts at `x` goes.
    func shift(_ x: Int) -> Int { pieces.reduce(0) { NSMaxRange($1.range) <= x && $1.range.location < x ? $0 + $1.text.utf16.count - $1.range.length : $0 } }
    if var c = to.cell {
      let i = row(c), r = rows[i]!, text = CellText(r.now.substring(with: r.span)), n = text.words.utf16.count
      let s = text.source(NSRange(location: min(at, n), length: min(size, n - min(at, n)))), from = p.starts[i] + shift(p.starts[i]) + r.span.location + s.location
      c.table += shift(c.table)
      return renumbered(TableChange(pieces: pieces, place: Place(selection: caretOnly ? NSRange(location: from + s.length, length: 0) : NSRange(location: from, length: s.length), cell: c)))
    }
    let from = to.at + shift(to.at) + lead.utf16.count
    return renumbered(TableChange(pieces: pieces, place: Place(selection: caretOnly ? NSRange(location: from + size, length: 0) : NSRange(location: from, length: size))))
  }

  /// `words` written over `r`, some of the cell's; selected: where they are then. nil: they can't be.
  func cellEdit(_ words: String, over r: NSRange, in c: CellPlace) -> TextEdit? {
    guard let s = tables?.spot(c)?.words else { return nil }
    let p = document.parsed, i = p.lineIndex(at: s.location), start = p.starts[i], text = CellText(p.string.substring(with: s)), a = text.display(r.location - s.location)
    guard let done = Row(p.string.substring(with: p.lineRange(i))).with(c.column, NSRange(location: s.location - start, length: s.length), NSRange(location: a, length: text.display(NSMaxRange(r) - s.location) - a), words) else { return nil }
    let (x, y) = common(done.old, done.now), now = CellText(done.now.substring(with: done.span)), at = now.source(NSRange(location: a, length: min(words.utf16.count, now.words.utf16.count - a)))
    return TextEdit(range: NSRange(location: start + x, length: done.old.length - x - y), text: done.now.substring(with: NSRange(location: x, length: done.now.length - x - y)), selection: NSRange(location: start + done.span.location + at.location, length: at.length))
  }

  /// With the ordered lists it touches renumbered, as every edit's are. A number that is only partly in a piece makes one with
  /// it: every number is written, so the places can go by all of them.
  private func renumbered(_ c: TableChange) -> TableChange {
    var q = document.parsed
    for x in c.pieces.reversed() { _ = q.replace(x.range, with: x.text) }
    /// `now`: where it is afterwards, numbers not yet written.
    struct Span { var old: NSRange, now: NSRange, numbers: [TextEdit] = [] }
    var spans: [Span] = [], by = 0
    for x in c.pieces {
      spans.append(Span(old: x.range, now: NSRange(location: x.range.location + by, length: x.text.utf16.count)))
      by += x.text.utf16.count - x.range.length
    }
    var numbers: [Int: TextEdit] = [:]
    for r in spans.map(\.now) {
      for n in renumbering(q.string, changed: r, plain: { at in if case .math = q.lines[q.lineIndex(at: at)].kind { return true }; return false }) where !spans.contains(where: { inNumber(n.range, $0.now) }) { numbers[n.range.location] = n }
    }
    let all = numbers.values.sorted { $0.range.location < $1.range.location }
    guard !all.isEmpty else { return c }
    for n in all {
      let a = n.range.location, b = NSMaxRange(n.range)
      let on = spans.indices.filter { spans[$0].now.location < b && NSMaxRange(spans[$0].now) > a }
      var old = (a, b), now = (a, b)
      for x in spans {
        let gone = x.old.length - x.now.length
        if NSMaxRange(x.now) <= a { old.0 += gone }
        if x.now.location < b { old.1 += gone }
      }
      if let k = on.first, spans[k].now.location <= a { (old.0, now.0) = (spans[k].old.location, spans[k].now.location) }
      if let k = on.last, NSMaxRange(spans[k].now) >= b { (old.1, now.1) = (NSMaxRange(spans[k].old), NSMaxRange(spans[k].now)) }
      let one = Span(old: NSRange(location: old.0, length: old.1 - old.0), now: NSRange(location: now.0, length: now.1 - now.0), numbers: on.flatMap { spans[$0].numbers } + [n])
      if let k = on.first { spans.replaceSubrange(k...on.last!, with: [one]) } else { spans.insert(one, at: spans.firstIndex { $0.now.location >= b } ?? spans.count) }
    }
    var out = c
    out.pieces = spans.map { x in
      let text = NSMutableString(string: q.string.substring(with: x.now))
      for n in x.numbers.reversed() { text.replaceCharacters(in: NSRange(location: n.range.location - x.now.location, length: n.range.length), with: n.text) }
      return TableChange.Piece(range: x.old, text: text as String)
    }
    let s = c.place.selection, a = moved(s.location, by: all)
    out.place.selection = NSRange(location: a, length: moved(NSMaxRange(s), by: all) - a)
    if let t = c.place.cell?.table { out.place.cell!.table = moved(t, by: all) }
    return out
  }
}

/// A table's row while it is written in more than once.
private struct Row {
  let old: NSString
  var now: NSString
  /// The words of the cell written last.
  var span = NSRange()
  init(_ line: String) { (old, now) = (line as NSString, line as NSString) }
  /// `r` of a cell's words (`span` in the line) made `words`.
  func with(_ column: Int, _ span: NSRange, _ r: NSRange, _ words: String) -> Row? {
    let text = CellText(now.substring(with: span)), all = (text.words as NSString).replacingCharacters(in: r, with: words), gone = text.source(r)
    guard let w = cellWrite(now, column, span: span, gone: NSRange(location: span.location + gone.location, length: gone.length), put: words, words: all) else { return nil }
    var out = self
    out.now = now.replacingCharacters(in: w.range, with: w.text) as NSString
    out.span = w.span
    return out
  }
}

extension CellTextView {
  /// (the body takes what falls on its tables)
  override func updateDragTypeRegistration() { unregisterDraggedTypes() }
  override func performDragOperation(_ s: NSDraggingInfo) -> Bool { tables?.body.performDragOperation(s) ?? false }
  override func draggingSession(_ s: NSDraggingSession, sourceOperationMaskFor c: NSDraggingContext) -> NSDragOperation { c == .withinApplication && isEditable ? [.copy, .move] : .copy }

  /// (see EditorTextView)
  func dragSelection(_ e: NSEvent) -> Bool {
    guard let tables, let grid = superview as? TableGrid, tables.picked == nil, onSelection(e, layout) else { return false }
    let p = grid.convert(e.locationInWindow, from: nil)
    guard grid.line(at: p.x) == nil else { return false }
    if !pressed(e, in: window) {
      guard endComposing(), selectedRange().length > 0 else { return true }
      tables.body.dragged = Dragged(range: place.selection, cell: at, revision: document.revision)
      drag(picked, e)
      return true
    }
    if !grid.clickLink(p, command: e.modifierFlags.contains(.command)) {
      grid.begin(p)
      grid.finish()
    }
    return true
  }
}
