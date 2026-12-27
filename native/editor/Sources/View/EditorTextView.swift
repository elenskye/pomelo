// The article's words in the system's text view (TextKit 1). The document is the truth; this shows it and turns what the
// keyboard, the IME and the mouse do into edits of it.
// - Typing and composing are the system's own: it changes the storage, `note` keeps which part differs from the document, and
//   `settle` hands that to the document once nothing is being composed. While an IME composes nothing here touches the
//   storage, the selection or the attributes.
// - Everything else (↩, Tab, ⌫, paste, a format) is an edit of the document, shown by `documentChanged`: only the lines
//   parsed again are compared and restyled.
// - What is shown changes in one place, `rebuild`, whatever the reason (the text, a fold, a preview opening, a size). Where
//   the view is meanwhile not to be touched (`held`) the reasons that aren't the text wait for `flush`.
// - Marks show where the caret is (`Reveal`); an atom (a heading's `## `, a list's marker, a link's address) is one stop.
//   Every caret move goes through `place` / `settleSelection`; the vertical ones remember the column they started in.
import AppKit

final class EditorTextView: NSTextView, NSTextStorageDelegate, DocumentView {
  let document: EditorDocument
  var styler = Styler()
  private(set) var map = DisplayMap()
  private(set) var reveal = Reveal()
  /// Counts what is shown, as the revision counts the text: places in the view from before mean nothing now.
  private(set) var displayVersion = 0
  /// The lines folded.
  private var folding = Folding()
  var folds: [Int] { folding.at }
  /// What it is drawn with, and what a click opens.
  let drawings = Drawings()
  var opened: ((LinkTarget) -> Void)?
  /// A link's pencil was clicked: all of the link, in the text.
  var editLink: ((NSRange) -> Void)?
  /// The room under the open previews' last lines, by line.
  private(set) var under: [Int: CGFloat] = [:]
  /// The last picture of a block, by where that starts in the text: it stays until the next one is there.
  var recent: [Int: RenderKey] = [:]
  var arrivals = Set<Drawings.Come>()
  /// What else is drawn with `drawings` in the window; and some of it may be there now.
  var others: (() -> [RenderKey])?
  var came: (() -> Void)?
  /// The line the mouse is on, if it can be folded.
  var hovered: Int? { didSet { if hovered != oldValue { needsDisplay = true } } }
  let layout = EditorLayout()
  /// The tables' views (Table/), kept in step after each layout.
  var tablesChanged: (() -> Void)?
  /// Asked for when a place is in a table's cell.
  var enterCell: ((Place) -> Void)?
  /// The caret is in the body: no cell is being written.
  var leaveCell: (() -> Bool)?
  /// (the tests have one of their own)
  lazy var board = NSPasteboard.general
  var log: ((String) -> Void)?
  var changed: (() -> Void)?
  var lostFocus: (() -> Void)?
  var pending: Bool { unsettled != nil || hasMarkedText() }
  @discardableResult override func shouldChangeText(in r: NSRange, replacementString s: String?) -> Bool {
    if isEditable { begin() }
    return isEditable && super.shouldChangeText(in: r, replacementString: s)
  }
  override func shouldChangeText(inRanges r: [NSValue], replacementStrings s: [String]?) -> Bool {
    if isEditable { begin() }
    return super.shouldChangeText(inRanges: r, replacementStrings: s)
  }
  override func hitTest(_ point: NSPoint) -> NSView? {
    let hit = super.hitTest(point)
    return !isEditable && hit != nil ? self : hit
  }

  private lazy var insertion = Caret(self)
  private(set) lazy var lang = CodeLang(self)
  override func didAddSubview(_ v: NSView) { super.didAddSubview(v); insertion.came(v) }

  /// The end of the selection that moves, in the view; the other one stays.
  private(set) var head = 0
  private(set) var anchor = 0
  /// The selection in the text where the view's can't say it: an end is in a preview that closed when the keyboard went
  /// elsewhere, or it takes all of a fold the article ends with. Gone with the next selection.
  private var exact: NSRange? { didSet { everything = false } }
  /// ⌘A took it, not a selection that came to be as long.
  private var everything = false
  /// Where an edit left the caret (in the text): it stays there though that is inside an atom by now (`#` written before ` a`),
  /// so that what is typed next stands behind what was typed last. Gone when the caret moves.
  private(set) var resting: Int?
  var goalX: CGFloat?
  /// Its own: AppKit may hold the view a while longer than the editor does, and ask it to draw.
  var tables: Tables?
  /// The hit gone to while the keyboard is elsewhere: it shows as if it were selected.
  private(set) var looking: NSRange?
  var stepped: ((TextStep) -> Void)?
  /// The lines parsed again in that step.
  private(set) var again = 0..<0
  /// (Dragging.swift)
  var dragged: Dragged?
  var dropMark: DropMark?
  private var halves = Halves()
  /// We are putting text or a selection in ourselves.
  private var ours = 0
  /// The system is typing: the selection it sets isn't the user's.
  private var typing = 0
  /// The lines the system wrote in, as they were numbered, and how many there were: while that goes into the document.
  private var wrote: (lines: Range<Int>, of: Int)?
  /// What the storage has that the document doesn't: `old` in the document's display, `new` in the storage.
  private var unsettled: (old: NSRange, new: NSRange)?
  /// What is being composed is being thrown away: finishing it must not write it.
  private var dropping = false
  /// Where the caret was when what isn't settled yet began.
  private var before: Place?
  /// The selection as the view had it then, when that was less than was selected (`exact`).
  private var short: NSRange?
  /// The system is about to write: it may have moved the selection by the time it says so.
  private func begin() {
    guard unsettled == nil, !hasMarkedText() else { return }
    before = tables?.active == nil ? place : tables?.cell.place
    short = exact == nil ? nil : selectedRange()
  }

  init(_ document: EditorDocument, theme: Theme = Theme()) {
    self.document = document
    styler.theme = theme
    layout.theme = theme
    let storage = NSTextStorage()
    storage.addLayoutManager(layout)
    let container = NSTextContainer(size: NSSize(width: theme.width, height: .greatestFiniteMagnitude))
    container.lineFragmentPadding = 0
    container.widthTracksTextView = true
    layout.addTextContainer(container)
    super.init(frame: NSRect(x: 0, y: 0, width: theme.width, height: 400), textContainer: container)
    storage.delegate = self
    layout.view = self
    layout.drawings = drawings
    styler.drawings = drawings
    styler.tones = { [weak self] in self?.tones($0) ?? [] }
    drawings.arrived = { [weak self] in self?.came($0) }
    document.view = self
    isVerticallyResizable = true
    isHorizontallyResizable = false
    autoresizingMask = .width
    minSize = .zero
    maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
    isRichText = false
    importsGraphics = false
    // the history is the document's
    allowsUndo = false
    // nothing may rewrite the Markdown behind our back
    isAutomaticQuoteSubstitutionEnabled = false
    isAutomaticDashSubstitutionEnabled = false
    isAutomaticTextReplacementEnabled = false
    isAutomaticSpellingCorrectionEnabled = false
    isAutomaticTextCompletionEnabled = false
    isAutomaticLinkDetectionEnabled = false
    isAutomaticDataDetectionEnabled = false
    isContinuousSpellCheckingEnabled = false
    isGrammarCheckingEnabled = false
    smartInsertDeleteEnabled = false
    inlinePredictionType = .no
    writingToolsBehavior = .none
    usesFindBar = false
    usesFindPanel = false
    drawsBackground = false
    textContainerInset = NSSize(width: 0, height: 10)
    insertionPointColor = theme.pen
    updateDragTypeRegistration()
    folding.at = marked()
    documentChanged(0..<document.parsed.lines.count, place: nil, by: .nothing)
  }
  required init?(coder: NSCoder) { fatalError() }
  override init(frame: NSRect, textContainer: NSTextContainer?) { fatalError() }

  var length: Int { textStorage!.length }
  private var shown: NSString { textStorage!.string as NSString }

  // MARK: where the caret is

  /// The selection in the text (while composing: where that began).
  var place: Place {
    if unsettled != nil, let before { return before }
    return Place(selection: source, backward: selectedRange().length > 0 && head == selectedRange().location)
  }
  var source: NSRange { exact ?? map.source(selectedRange()) }
  /// `s`, when what the view has for it is something else.
  private func unsaid(_ s: NSRange) -> NSRange? {
    // (in a table only a cell has places)
    func out(_ e: Int, _ after: Bool) -> Int {
      let d = map.display(e, after: after)
      return map.piece(at: after ? d - 1 : d)?.kind == .table ? map.source(d) : e
    }
    let a = out(s.location, false), b = s.length == 0 ? a : max(a, out(NSMaxRange(s), true)), r = NSRange(location: a, length: b - a)
    return map.source(map.display(s)) == r ? nil : r
  }

  /// Put the caret there (offsets in the text). `stay`: exactly there, an edit left it (behind the table that has become of it).
  func go(_ p: Place, stay: Bool = false) {
    if typing == 0, ours == 0, unsettled != nil { settle() }
    if unfold(folding.around(p.selection, document.parsed)) { rebuild(0..<0, place) }
    if let c = p.cell, let enterCell {
      // (the keyboard stays in the find bar: beside the table)
      return window?.firstResponder is BarEditor && tables?.widening != true ? go(Place(selection: NSRange(location: c.table, length: 0))) : enterCell(p)
    }
    if p.selection.length == 0, let t = document.parsed.tail(document.parsed.lineIndex(at: p.selection.location)), p.selection.location > t.location { return go(Place(selection: NSRange(location: t.location, length: 0)), stay: stay) }
    guard leaveCell?() != false else { return }
    if window?.firstResponder !== self, window?.firstResponder is CellTextView { window?.makeFirstResponder(self) }
    // (a block it goes into has its places only when it is open)
    if !held, !frozen, wantedReveal(p) != reveal { rebuild(0..<0, p) }
    let left = stay && p.selection.length == 0, r = left ? NSRange(location: map.display(p.selection.location, after: true), length: 0) : map.display(p.selection)
    resting = left ? p.selection.location : nil
    select(from: p.backward ? NSMaxRange(r) : r.location, to: p.backward ? r.location : NSMaxRange(r), exact: unsaid(p.selection))
  }

  /// Ours: `anchor` stays, `head` moves.
  private func select(from a: Int, to h: Int, affinity: NSSelectionAffinity = .downstream, keepGoal: Bool = false, exact: NSRange? = nil) {
    let g = goalX
    self.exact = exact
    if unsettled == nil, typing == 0 { before = nil }
    ours += 1
    (anchor, head) = (a, h)
    super.setSelectedRanges([NSValue(range: NSRange(location: min(a, h), length: abs(a - h)))], affinity: affinity, stillSelecting: false)
    ours -= 1
    goalX = keepGoal ? g : nil
    settleSelection()
  }

  override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
    super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
    guard ours == 0, textStorage != nil else { return }
    goalX = nil
    exact = nil
    if typing == 0, !hasMarkedText() { resting = nil }
    let r = selectedRange()
    // the system moved one end (its own keys that extend, a drag): the other is the anchor
    if r.length > 0, r.location == anchor { head = NSMaxRange(r) } else if r.length > 0, NSMaxRange(r) == anchor { head = r.location } else { (anchor, head) = (r.location, NSMaxRange(r)) }
    if typing > 0 || hasMarkedText() || stillSelecting { return }
    document.history.cut()
    if unsettled == nil { before = nil }
    settleSelection()
  }

  /// No end inside an atom; then the marks at the ends show, the others hide.
  private func settleSelection() {
    guard !hasMarkedText(), unsettled == nil else { return }
    if anchor != head || map.source(head) != resting { resting = nil }
    var a = resting == nil ? outside(anchor) : anchor, h = resting == nil ? outside(head) : head
    if a == h, let t = tail(at: h) { (a, h) = (t.location, t.location) }
    if a != anchor || h != head {
      ours += 1
      exact = nil
      (anchor, head) = (a, h)
      super.setSelectedRanges([NSValue(range: NSRange(location: min(a, h), length: abs(a - h)))], affinity: .downstream, stillSelecting: false)
      ours -= 1
    }
    lang.moved()
    showMarks()
  }

  private func outside(_ d: Int) -> Int { textStorage!.outside(d) }
  /// Bear's mark that `d` is before, in or behind.
  func tail(at d: Int) -> NSRange? {
    let p = document.parsed, s = map.source(min(d, length))
    guard unsettled == nil, let t = p.tail(p.lineIndex(at: s)), s >= t.location else { return nil }
    return map.display(t)
  }
  /// (Bear's mark behind a line's words is no place to be: from its line's end one goes to the next)
  func step(_ d: Int, _ forward: Bool) -> Int {
    if let t = tail(at: d) {
      if forward { return NSMaxRange(t) < length ? textStorage!.step(NSMaxRange(t), true) : d }
      if d > t.location { return textStorage!.step(t.location, false) }
    }
    let to = textStorage!.step(d, forward)
    return forward ? to : tail(at: to)?.location ?? to
  }

  // MARK: marks

  /// With the caret at `at`.
  private func wantedReveal(_ at: Place) -> Reveal {
    var at = at
    if let looking, window?.firstResponder !== self { at = Place(selection: looking) } else {
      guard at.cell == nil, window?.firstResponder === self, window?.isKeyWindow != false else { return Reveal() }
    }
    let s = at.selection
    let ends = s.length == 0 ? [s.location] : [s.location, NSMaxRange(s)]
    return Reveal(ends: ends, block: document.parsed.lines[document.parsed.lineIndex(at: at.backward ? s.location : NSMaxRange(s))].block)
  }

  func showMarks() {
    guard !busy, !frozen else { late = true; return }
    let at = place
    if wantedReveal(at) != reveal { rebuild(0..<0, at) }
  }

  /// The lines `r` is folded at.
  func folded(around r: NSRange) -> [Int] { folding.around(r, document.parsed) }
  /// Show this hit (in a cell: only what it is folded in opens). Which lines had to be unfolded.
  @discardableResult func look(_ r: NSRange?, cell: Bool = false) -> [Int] {
    guard !held, !frozen else { return [] }
    looking = cell ? nil : r
    let shut = r.map(folded(around:)) ?? []
    if unfold(shut) || wantedReveal(place) != reveal { rebuild(0..<0, place) }
    return shut
  }

  /// Give line `i` its look, touching only the characters whose look differs.
  private func restyle(_ i: Int) {
    let p = document.parsed
    let at = map.display(p.starts[i])
    var (runs, base) = styler.runs(p, i, reveal, bare: p.lines[i].block.map { made.broken.contains(p.blocks[$0].lines.lowerBound) } ?? false)
    if let h = under[i] {
      base = roomy(base, h)
      for k in runs.indices { runs[k].attributes[.paragraphStyle] = base[.paragraphStyle]; runs[k].attributes[.pmBand] = base[.pmBand] }
    }
    for r in runs { textStorage!.put(r.attributes, NSRange(location: at + r.range.location, length: r.range.length)) }
    let end = at + p.lines[i].length
    if end < length { textStorage!.put(base, NSRange(location: end, length: 1)) }
  }
  /// The line's look with room under it.
  private func roomy(_ a: [NSAttributedString.Key: Any], _ h: CGFloat) -> [NSAttributedString.Key: Any] {
    var a = a
    let s = (a[.paragraphStyle] as! NSParagraphStyle).mutableCopy() as! NSMutableParagraphStyle
    s.paragraphSpacing += h
    a[.paragraphStyle] = s
    if let b = a[.pmBand] as? Band { a[.pmBand] = Band(b.kind, top: b.top, bottom: b.bottom, below: b.below + h) }
    return a
  }

  // MARK: code's colours

  /// The last colours of a block of code, by where it starts in the text: what is written in it keeps them until the new are there.
  private var coloured: [Int: (source: NSString, spans: [(range: NSRange, tone: CodeTone)])] = [:]
  /// (of one block, while its lines are given their look)
  private var block: (at: Int, first: Int, spans: [(range: NSRange, tone: CodeTone)])?
  private func colours(_ b: Block) -> [(range: NSRange, tone: CodeTone)] {
    guard let key = codeKey(b) else { return [] }
    let at = document.parsed.starts[b.lines.lowerBound], new = key.source as NSString
    switch drawings.get(key) {
    case .spans(let s)?: coloured[at] = (new, s); return s
    case nil: break
    default: coloured[at] = nil; return []
    }
    guard let (old, spans) = coloured[at] else { return [] }
    let (a, z) = common(old, new), by = new.length - old.length, end = old.length - z
    func moved(_ x: Int) -> Int { x <= a ? x : x >= end ? x + by : min(x, new.length - z) }
    return spans.compactMap { s in
      let from = moved(s.range.location), to = moved(NSMaxRange(s.range))
      return to > from ? (NSRange(location: from, length: to - from), s.tone) : nil
    }
  }
  private func tones(_ i: Int) -> [(range: NSRange, tone: CodeTone)] {
    let p = document.parsed
    guard let n = p.lines[i].block else { return [] }
    if block?.at != n { block = (n, p.starts[p.blocks[n].lines.lowerBound + 1], colours(p.blocks[n])) }
    let spans = block!.spans, from = p.starts[i] - block!.first, line = NSRange(location: from, length: p.lines[i].length)
    var lo = 0, hi = spans.count
    while lo < hi { let m = (lo + hi) / 2; if NSMaxRange(spans[m].range) <= from { lo = m + 1 } else { hi = m } }
    var out: [(range: NSRange, tone: CodeTone)] = []
    while lo < spans.count, spans[lo].range.location < NSMaxRange(line) {
      let x = NSIntersectionRange(spans[lo].range, line)
      if x.length > 0 { out.append((NSRange(location: x.location - from, length: x.length), spans[lo].tone)) }
      lo += 1
    }
    return out
  }

  // MARK: the document → the view

  /// What is shown was made from a text this long, these lines folded, these previews open, the marks of these lines showing.
  private var made = (length: 0, lines: 0, folds: [Int](), open: Set<Int>(), broken: Set<Int>(), column: CGFloat(0), ends: IndexSet(), block: nil as Range<Int>?)
  private var shownRevision = -1
  /// Nothing here may touch the storage or the selection: the system is writing in it, or the mouse is selecting.
  private var held: Bool { hasMarkedText() || unsettled != nil || tracking || typing > 0 }
  /// Nothing shown may change under the hand: that, or a cell is being composed in, cells are picked, a column is dragged.
  var busy: Bool { held || tables?.busy == true }
  private(set) var tracking = false { didSet { if tracking != oldValue { editor?.dressed?.later() } } }
  /// The article is being left: only its text may still be shown anew.
  var frozen = false { didSet { if !frozen { flush() } else if !oldValue { lang.left() } } }
  /// Something was to be shown differently while it could not be.
  private var late = false
  /// All of it was.
  private var anew = false
  /// What else waits for that (Wear.swift).
  var after: (() -> Void)?
  func flush() {
    guard late || after != nil, !busy, !frozen else { return }
    after?()
    guard late else { return }
    late = false
    if anew { drawAnew() } else { rebuild(0..<0, place, sizes: true) }
    takeArrivals()
  }
  /// What has been drawn meanwhile goes in, when nothing is in the way.
  func takeArrivals() {
    guard !arrivals.isEmpty, textStorage != nil else { return }
    guard !busy, !frozen else { late = true; return }
    let come = arrivals, touched = lines(with: come)
    arrivals = []
    drawings.untaken = []
    editor?.dressed?.suggests.came()
    tables?.came(come)
    if come.contains(where: { if case .render(let k) = $0, case .mark(let m) = k.kind { return m.hasPrefix("icons/") }; return false }) { needsDisplay = true }
    rebuild(0..<0, place, touched: touched, sizes: true)
    for i in touched where map.piece(line: i) == nil { layout.invalidateDisplay(forCharacterRange: map.display(document.parsed.lineRange(i))) }
    for q in previews() { setNeedsDisplay(q.frame) }
    came?()
    if drawings.asked.isEmpty { wantDrawings(scrolled: false) }
  }
  /// The light or the dark, or what is drawn with, changed.
  func drawAnew() {
    guard shownRevision >= 0 else { return }
    guard !busy else { (late, anew) = (true, true); return }
    anew = false
    tables?.came(nil)
    rebuild(0..<0, place, touched: IndexSet(integersIn: document.parsed.lines.indices), sizes: true)
    if textStorage?.length == 0 { plainTyping(); layout.lookAgain(); insertion.again() }
    needsDisplay = true
  }
  override func viewDidChangeEffectiveAppearance() {
    super.viewDidChangeEffectiveAppearance()
    lookAround()
  }
  /// (nobody says it changed when it is from the start as the system is)
  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    if window != nil { lookAround() }
  }
  private func lookAround() {
    let dark = effectiveAppearance.isDark
    if dark != drawings.dark { drawings.dark = dark; drawAnew() }
  }

  func documentChanged(_ parsed: Range<Int>, place: Place?, by step: TextStep) { lang.change(step) { taken(parsed, place, step) } }
  private func taken(_ parsed: Range<Int>, _ place: Place?, _ step: TextStep) {
    let lines = wrote.map { min(parsed.lowerBound, $0.lines.lowerBound)..<max(parsed.upperBound, $0.lines.upperBound + document.parsed.lines.count - $0.of) } ?? parsed
    if shownRevision != document.revision {
      shownRevision = document.revision
      tables?.cancelGestures()
    }
    let at = place ?? self.place
    switch step {
    case .load:
      (folding, recent, coloured, standing) = (Folding(at: marked()), [:], [:], [:])
      insertion.forget()
    case .edit(let c, _), .back(let c, _), .again(let c, _):
      folding.apply(step, document.parsed, oldest: document.history.past.first?.id ?? 0)
      for c in c where !recent.isEmpty || !coloured.isEmpty {
        let end = c.at + c.old.utf16.count, by = c.new.utf16.count - c.old.utf16.count
        let moved = { (at: Int) in at >= end && (at > c.at || by == 0) ? at + by : at <= c.at ? at : nil }
        recent = Dictionary(recent.compactMap { at, k in moved(at).map { ($0, k) } }, uniquingKeysWith: { a, _ in a })
        coloured = Dictionary(coloured.compactMap { at, k in moved(at).map { ($0, k) } }, uniquingKeysWith: { a, _ in a })
      }
      // (what is no such block any more)
      let p = document.parsed
      func first(_ at: Int) -> Int? { let i = p.lineIndex(at: min(at, p.string.length)); return p.starts[i] == at ? i : nil }
      recent = recent.filter { at, _ in first(at).map { i in previewLines(p, i)?.lowerBound == i } == true }
      coloured = coloured.filter { at, _ in first(at).flatMap { p.lines[$0].block.map { p.blocks[$0] } }.map { p.starts[$0.lines.lowerBound] == at && codeKey($0) != nil } == true }
    case .nothing: break
    }
    if !lines.isEmpty { looking = nil }
    again = lines
    stepped?(step)
    unsettled = nil
    before = nil
    if place != nil { _ = unfold(folding.around(at.selection, document.parsed)) }
    rebuild(lines, at)
    if let place { go(place, stay: true) }
    showMarks()
    flush()
    tablesChanged?()
    changed?()
    if let place, place.cell == nil, tables?.widening != true { scrollRangeToVisible(NSRange(location: head, length: 0)) }
  }

  /// The only way to what is shown: made from the text, the folds and where the caret is (`at`, in the text), and only what
  /// differs from what stands there is touched. `lines`: those parsed again (none: the text is the same). `sizes`: a block's
  /// size may have changed. `touched`: lines drawn with something that has. `anchored`: the words at the top of the window stay where they are.
  private func rebuild(_ lines: Range<Int>, _ at: Place, touched: IndexSet = IndexSet(), sizes: Bool = false, anchored: Bool = true) {
    // (being taken apart: a turn later the storage may be gone already)
    guard let s = textStorage else { return }
    let p = document.parsed, old = map, was = made
    block = nil
    let more = (length: p.string.length - was.length, lines: p.lines.count - was.lines)
    // a line's number and a place in the text, from before the change to after it (in what was parsed again: its edges)
    let edge = lines.upperBound - more.lines
    func moved(_ r: Range<Int>) -> Range<Int> {
      if lines.isEmpty { return r }
      let a = r.lowerBound < lines.lowerBound ? r.lowerBound : r.lowerBound >= edge ? r.lowerBound + more.lines : lines.lowerBound
      let b = r.upperBound <= lines.lowerBound ? r.upperBound : r.upperBound >= edge ? r.upperBound + more.lines : lines.upperBound
      return a..<max(a, b)
    }
    let want = wantedReveal(at)
    let folded = folding.at.map { p.lineIndex(at: $0) }
    let near = want.ends.compactMap { previewLines(p, p.lineIndex(at: $0)) }
    var bad = broken(p)
    // (a picture whose file came, or went, under the hand: as it was until the hand is off)
    if busy { bad = bad.filter { $0 >= lines.lowerBound && $0 < lines.upperBound }.union(was.broken.filter { $0 < lines.lowerBound || $0 >= edge }.map { moved($0..<$0 + 1).lowerBound }) }
    let open = bad.union(near.map(\.lowerBound))
    let wide = column, before = under
    styler.column = wide
    under = [:]
    if !lines.isEmpty || folded != was.folds || open != was.open { map = DisplayMap(p, folds: folded, open: open) }
    let now = map
    // (all is selected, its end in a fold: that one isn't seen)
    for l in near where now.piece(line: l.lowerBound) == nil { if let v = preview(l, open: true) { under[l.upperBound - 1] = v.size.height } }

    // where the two differ, in lines
    func whole(_ q: DisplayMap.Piece) -> Range<Int> { q.kind == .fold ? q.lines.lowerBound - 1..<q.lines.upperBound : q.lines }
    var spots: [Range<Int>] = lines.isEmpty ? [] : [lines]
    if now != old || !lines.isEmpty {
      var blocks: [(lines: Range<Int>, whole: Range<Int>)] = now.pieces.map { ($0.lines, whole($0)) }
      var i = 0
      for var q in old.pieces {
        let there = moved(whole(q))
        blocks.append((moved(q.lines), there))
        if !lines.isEmpty, q.lines.lowerBound >= edge {
          q.lines = q.lines.lowerBound + more.lines..<q.lines.upperBound + more.lines
          q.source.location += more.length
        } else if !lines.isEmpty, q.lines.upperBound > lines.lowerBound {
          spots.append(there)
          continue
        }
        while i < now.pieces.count, now.pieces[i].source.location < q.source.location { spots.append(whole(now.pieces[i])); i += 1 }
        if i < now.pieces.count, now.pieces[i] == q { i += 1 } else { spots.append(there) }
      }
      while i < now.pieces.count { spots.append(whole(now.pieces[i])); i += 1 }
      // never a part of a block
      spots = joined(spots)
      while true {
        let grown = joined(spots.map { r in blocks.reduce(r) { $1.lines.overlaps($0) ? min($0.lowerBound, $1.whole.lowerBound)..<max($0.upperBound, $1.whole.upperBound) : $0 } })
        if grown == spots { break }
        spots = grown
      }
    }

    // whose look differs: those, and the lines whose marks showed or show now
    var ends = IndexSet(), look = touched
    for e in want.ends { ends.insert(p.lineIndex(at: e)) }
    let block = want.block.map { p.blocks[$0].lines }
    // a block's first and last line look otherwise than those between, a callout's all like its first; code's colours
    // depend on all of it
    if !lines.isEmpty, lines.count < p.lines.count {
      for n in Set((max(0, lines.lowerBound - 1)..<min(p.lines.count, lines.upperBound + 1)).compactMap { p.lines[$0].block }) {
        let b = p.blocks[n]
        switch b.kind {
        case .quote: look.insert(integersIn: b.lines)
        case .fence:
          for i in [lines.lowerBound - 1, lines.upperBound] where b.lines.contains(i) { look.insert(i) }
          // (with no language, or without a line of code: nothing to wait for)
          if b.lines.overlaps(lines), codeKey(b).map({ drawings.get($0) != nil }) ?? true { look.insert(integersIn: b.lines) }
        default: break
        }
      }
    }
    for r in spots { look.insert(integersIn: r) }
    if want != reveal || !lines.isEmpty {
      look.formUnion(ends)
      for i in was.ends { look.insert(integersIn: moved(i..<i + 1)) }
      let before = was.block.map(moved)
      if before != block { for r in [before, block] { if let r { look.insert(integersIn: r) } } }
    }
    for (i, h) in before { let i = moved(i..<i + 1).lowerBound; if under[i] != h, i < p.lines.count { look.insert(i) } }
    for (i, h) in under where before[i] != h { look.insert(i) }
    for i in bad.symmetricDifference(was.broken.map { moved($0..<$0 + 1).lowerBound }) where i < p.lines.count { if let b = p.lines[i].block { look.insert(integersIn: p.blocks[b].lines) } }
    if wide != was.column { for i in p.lines.indices where p.lines[i].inlines.contains(where: hasPicture) || p.lines[i].quote != nil { look.insert(i) } }
    reveal = want
    made = (p.string.length, p.lines.count, folded, open, bad, wide, ends, block)
    let rooms = now.pieces.filter { $0.width == 1 && (look.intersects(integersIn: $0.lines) || sizes && ($0.kind == .table || !busy) && room(now.display($0.source.location))?.size != size($0)) }
    if look.isEmpty, rooms.isEmpty { return }

    let shows = !spots.isEmpty || !rooms.isEmpty || !touched.isEmpty || under != before
    if shows { displayVersion += 1 }
    let top = shows && anchored && lines.isEmpty ? topWords(old) : nil, short = shows && lines.isEmpty ? (enclosingScrollView as? EditorView)?.stillShort : nil
    let affinity = selectionAffinity
    // (what the system typed is in the storage already)
    let typed = s.length - old.shown(was.length)
    ours += 1
    s.beginEditing()
    for r in spots.reversed() {
      let a = p.starts[r.lowerBound], b = NSMaxRange(p.lineRange(r.upperBound - 1))
      let after = !lines.isEmpty && r.lowerBound >= lines.upperBound, past = !lines.isEmpty && r.upperBound >= lines.upperBound
      let from = old.display(after ? a - more.length : a) + (after ? typed : 0)
      let to = old.display(past ? b - more.length : b, after: true) + (past ? typed : 0)
      let have = NSRange(location: from, length: max(0, to - from)), text = now.text(p.string, a, b)
      // only what differs is replaced: the system keeps its layout and an attachment its view
      let (x, y) = common((s.string as NSString).substring(with: have) as NSString, text)
      if x < have.length - y || x < text.length - y {
        s.replaceCharacters(in: NSRange(location: from + x, length: have.length - x - y), with: text.substring(with: NSRange(location: x, length: text.length - x - y)))
      }
    }
    for i in look where now.piece(line: i) == nil { restyle(i) }
    for q in rooms { putRoom(q) }
    s.endEditing()
    standing = [:]
    for q in now.pieces { if let a = room(now.display(q.source.location)) { a.at = q.source.location; standing[a.at] = a } }
    if !spots.isEmpty {
      let r = now.display(at.selection)
      (anchor, head) = at.backward ? (NSMaxRange(r), r.location) : (r.location, NSMaxRange(r))
      let all = everything
      exact = at.cell == nil ? unsaid(at.selection) : nil
      everything = all
      super.setSelectedRanges([NSValue(range: r)], affinity: affinity, stillSelecting: false)
    }
    ours -= 1
    if let short { (enclosingScrollView as? EditorView)?.scroll(to: short) } else if let top { putBack(top) }
    insertion.again()
    // (marks that show may take a line more)
    if lines.isEmpty { if shows { tablesChanged?() } else { tables?.follow() } }
  }
  private func hasPicture(_ x: Inline) -> Bool { if case .image = x.kind { return true }; return x.children.contains(where: hasPicture) }
  private func joined(_ a: [Range<Int>]) -> [Range<Int>] {
    var out: [Range<Int>] = []
    for r in a.sorted(by: { $0.lowerBound < $1.lowerBound }) {
      if let l = out.last, r.lowerBound < l.upperBound { out[out.count - 1] = l.lowerBound..<max(l.upperBound, r.upperBound) } else { out.append(r) }
    }
    return out
  }

  /// The first line of words in the window: where it is in the text, and how far under the window's top; the window's top in a
  /// table: that, its row there and how far under the top that is. nil: the window is at the article's top, and stays there.
  private func topWords(_ map: DisplayMap) -> (at: Int, row: Int?, gap: CGFloat)? {
    guard let clip = enclosingScrollView?.contentView, clip.bounds.minY > 0, length > 0 else { return nil }
    let y = clip.bounds.minY - textContainerOrigin.y
    var g = layout.glyphIndex(for: NSPoint(x: 0, y: max(0, y)), in: textContainer!)
    if let q = map.piece(at: layout.characterIndexForGlyph(at: g)), q.kind == .table, let (row, into) = tables?.row(q.source.location, y - layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil).minY) { return (q.source.location, row, -into) }
    while g < layout.numberOfGlyphs {
      var r = NSRange()
      let line = layout.lineFragmentRect(forGlyphAt: g, effectiveRange: &r)
      if line.minY > y + clip.bounds.height { break }
      let d = layout.characterIndexForGlyph(at: r.location)
      if line.minY >= y, room(d) == nil { return (map.source(d), nil, line.minY - y) }
      g = NSMaxRange(r)
    }
    return nil
  }
  private func putBack(_ top: (at: Int, row: Int?, gap: CGFloat)) {
    guard let clip = enclosingScrollView?.contentView, length > 0 else { return }
    layout.ensureLayout(for: textContainer!)
    let g = layout.glyphIndexForCharacter(at: min(map.display(top.at), length - 1))
    let row = top.row.flatMap { tables?.top(top.at, $0) } ?? 0
    let y = max(0, layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil).minY + row - top.gap + textContainerOrigin.y)
    if abs(y - clip.bounds.minY) > 0.5 { scroll(NSPoint(x: clip.bounds.minX, y: y)) }
  }

  // MARK: folds

  private func marked() -> [Int] { markedFolds(document.parsed).filter { hiddenLines(document.parsed, $0) != nil }.map { document.parsed.starts[$0] } }
  private func unfold(_ lines: [Int]) -> Bool {
    guard !lines.isEmpty else { return false }
    folding.at.removeAll { lines.contains($0) }
    return true
  }
  /// What `r` of the text would take out of folds shows first. True: something was folded there.
  @discardableResult func unfoldAcross(_ r: NSRange) -> Bool {
    guard !map.folds(in: r).isEmpty, unfold(folding.across(r, document.parsed)) else { return false }
    rebuild(0..<0, place)
    return true
  }
  /// Exactly these lines (where they start in the text) are folded; what can't be is left out. A caret in what is hidden now
  /// goes to the end of the line it is folded at. The keyboard stays where it is.
  @discardableResult func fold(_ lines: [Int]) -> Bool {
    guard !frozen, !tracking, tables?.cell.endComposing() != false else { return false }
    endComposing()
    guard !pending else { return false }
    let p = document.parsed
    let next = Set(lines).filter { $0 >= 0 && $0 <= p.string.length && p.starts[p.lineIndex(at: $0)] == $0 && hiddenLines(p, p.lineIndex(at: $0)) != nil }.sorted()
    guard next != folds else { return true }
    document.history.cut()
    var at = place
    let gone = next.map { Folding.hidden(p, $0)! }
    // (first: leaving a cell may show the text anew)
    if let c = tables?.active?.place, gone.contains(where: { c.table > $0.location && c.table <= NSMaxRange($0) }), tables?.leave() == false { return false }
    folding.at = next
    for q in gone {
      func out(_ e: Int) -> Int { e > q.location && e <= NSMaxRange(q) ? q.location : e }
      let a = at.selection.location, b = NSMaxRange(at.selection)
      if a <= q.location, b == p.string.length, b > a { continue }
      at.selection = NSRange(location: out(a), length: out(b) - out(a))
    }
    rebuild(0..<0, at)
    showMarks()
    return true
  }

  // MARK: tables (one attachment each)

  /// The rooms that stand in the storage since it was last shown, by where their blocks start in the text. Only these stand
  /// for a block when the system writes one back: another article's, or one from before it was drawn anew, says nothing.
  private var standing: [Int: Room] = [:]
  /// How tall a table is drawn; Table/ sets it.
  var tableSize: (Int) -> NSSize = { _ in NSSize(width: 100, height: 60) }
  private func size(_ q: DisplayMap.Piece) -> NSSize {
    q.kind == .table ? tableSize(document.parsed.lines[q.lines.lowerBound].block!) : preview(q.lines)?.size ?? NSSize(width: column, height: styler.theme.lineHeight())
  }
  /// The room it has now.
  func roomSize(_ q: DisplayMap.Piece) -> NSSize? { room(map.display(q.source.location))?.size }
  private func putRoom(_ q: DisplayMap.Piece) {
    let s = textStorage!
    let at = map.display(q.source.location)
    let size = size(q)
    let style = NSMutableParagraphStyle()
    style.firstLineHeadIndent = styler.theme.gutter
    if at + 1 < s.length { s.put([.paragraphStyle: style, .font: styler.theme.body(), .foregroundColor: styler.theme.text], NSRange(location: at + 1, length: 1)) }
    if let a = room(at), standing[a.at] === a, a.kind == q.kind, a.size == size {
      // (the same one stays, its look put right: a line written right beside it lent it its own)
      s.put([.attachment: a, .paragraphStyle: style, .font: styler.theme.body()], NSRange(location: at, length: 1))
      return
    }
    s.setAttributes([.attachment: Room(q.kind, q.source.location, size), .paragraphStyle: style, .font: styler.theme.body()], range: NSRange(location: at, length: 1))
  }
  /// The tables' sizes changed without the text's lines changing.
  func resizeTables() {
    guard !held else { late = true; return }
    rebuild(0..<0, place, sizes: true, anchored: false)
    flush()
  }
  /// Where the table's character is drawn, in the view.
  func tableFrame(_ q: DisplayMap.Piece) -> NSRect {
    var d = map.display(q.source.location)
    if let u = unsettled, d >= NSMaxRange(u.old) { d += u.new.length - u.old.length }
    let g = layout.glyphIndexForCharacter(at: d)
    let line = layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil)
    let size = size(q)
    let o = textContainerOrigin
    return NSRect(x: o.x + line.minX + layout.location(forGlyphAt: g).x, y: o.y + line.minY, width: size.width, height: size.height)
  }

  // MARK: typing → the document

  func textStorage(_ s: NSTextStorage, didProcessEditing mask: NSTextStorageEditActions, range: NSRange, changeInLength delta: Int) {
    guard ours == 0, mask.contains(.editedCharacters) else { return }
    let was = NSRange(location: range.location, length: range.length - delta)
    guard let u = unsettled else {
      if before == nil { begin() }
      unsettled = (was, range)
      return
    }
    let from = min(u.new.location, was.location), to = max(NSMaxRange(u.new), NSMaxRange(was))
    unsettled = (NSRange(location: u.old.location - (u.new.location - from), length: u.old.length + (u.new.location - from) + (to - NSMaxRange(u.new))), NSRange(location: from, length: to - from + delta))
  }

  /// What the system typed goes into the document (not while an IME composes). Composing may also end without a word to us
  /// (the keyboard goes to the page: AppKit just drops the marking), so everything that reads or edits the text asks first.
  func settle() {
    guard !dropping, !hasMarkedText(), var u = unsettled else { return }
    // (the system may name whole lines, their breaks too, for one letter: a fold there isn't written over, nor Bear's mark)
    let all = map.source(u.old), before = map.text(document.text, all.location, NSMaxRange(all)), from = u.old.location, typed = selectedRange().location
    func folds() -> Bool { u.old.length > 0 && u.new.length > 0 && !map.folds(in: map.source(u.old)).isEmpty }
    func stood(_ d: Int, _ was: Int) -> Bool { let c = shown.character(at: d); return c != 0xFFFC && c == before.character(at: was - from) }
    func marks() -> Bool { let e = NSMaxRange(map.source(u.old)); return u.old.length > 0 && u.new.length > 0 && (document.parsed.tail(document.parsed.lineIndex(at: max(0, e - 1)))?.location ?? e) < e }
    while folds() || marks(), NSMaxRange(u.new) > typed, stood(NSMaxRange(u.new) - 1, NSMaxRange(u.old) - 1) { u.old.length -= 1; u.new.length -= 1 }
    while folds(), u.new.location < typed, stood(u.new.location, u.old.location) { u = (NSRange(location: u.old.location + 1, length: u.old.length - 1), NSRange(location: u.new.location + 1, length: u.new.length - 1)) }
    unsettled = u
    let old = map.source(u.old)
    let was = self.before ?? place
    // (folds go with what is written over them only when it is seen)
    if !map.folds(in: old).isEmpty {
      _ = unfold(folding.across(old, document.parsed))
      return restore(all, was)
    }
    // (over a selection of which it saw only a part)
    if let s = short, u.old.location <= NSMaxRange(s), NSMaxRange(u.old) >= s.location {
      _ = unfold(folding.across(was.selection, document.parsed))
      return restore(all, was)
    }
    let caret = selectedRange().location
    // the caret is in or right after what was typed: as far from its start as it stands now
    guard let (new, at) = written(u.new, over: old, caret: caret) else { return restore(all, was) }
    log?("settle \(old) → \(new.debugDescription)")
    if same(new, document.text.substring(with: old)) {
      // the text is the same, what the view has isn't: a table's line break it took, looks it wrote over
      document.history.cut()
      let put = same(shown.substring(with: u.new), map.text(document.text, old.location, NSMaxRange(old)) as String)
      return restore(all, put ? Place(selection: NSRange(location: old.location + at, length: 0)) : was)
    }
    let had = document.text.substring(with: old), caretAt = NSRange(location: old.location + at, length: 0)
    // (what it wrote back unchanged has lost its looks too)
    let p = document.parsed
    wrote = (p.lineIndex(at: all.location)..<p.lineIndex(at: NSMaxRange(all)) + 1, p.lines.count)
    defer { wrote = nil }
    if had.utf16.contains(10), new.utf16.contains(10) {
      let pieces = rewritten(had, new).map { TableChange.Piece(range: NSRange(location: old.location + $0.range.location, length: $0.range.length), text: $0.text) }
      return lang.typing { document.edit(pieces, selection: caretAt, before: was) }
    }
    // (it may name a whole line for one letter: what stood on both sides of the caret, and still does, isn't part of the edit)
    let (h, n) = (had as NSString, new as NSString)
    let ahead = min(max(0, was.selection.location - old.location), at, h.length), behind = min(max(0, NSMaxRange(old) - NSMaxRange(was.selection)), n.length - at, h.length)
    var a = 0, b = 0
    while a < ahead, h.character(at: a) == n.character(at: a) { a += 1 }
    while b < behind, b < h.length - a, b < n.length - a, h.character(at: h.length - 1 - b) == n.character(at: n.length - 1 - b) { b += 1 }
    if a > 0, h.character(at: a - 1) & 0xFC00 == 0xD800 { a -= 1 }
    if b > 0, h.character(at: h.length - b) & 0xFC00 == 0xDC00 { b -= 1 }
    let e = TextEdit(range: NSRange(location: old.location + a, length: h.length - a - b), text: n.substring(with: NSRange(location: a, length: n.length - a - b)), selection: caretAt)
    lang.typing { document.edit(e, u.new.length == 0 ? .delete : .type, before: was) }
  }

  /// What the system wrote over `old` can't be taken: the text as it is shows again.
  private func restore(_ old: NSRange, _ was: Place) {
    log?("not taken: \(old)")
    // (the rooms in it may be others' by now)
    if let u = unsettled {
      ours += 1
      textStorage!.removeAttribute(.attachment, range: u.new)
      ours -= 1
    }
    let line = document.parsed.lineIndex(at: old.location), last = document.parsed.lineIndex(at: NSMaxRange(old))
    documentChanged(line..<last + 1, place: was, by: .nothing)
  }
  func room(_ d: Int) -> Room? { d >= 0 && d < length && shown.character(at: d) == 0xFFFC ? textStorage!.attribute(.attachment, at: d, effectiveRange: nil) as? Room : nil }
  func isTable(_ d: Int) -> Bool { room(d)?.kind == .table }
  /// What `r` of the storage says in the text, blocks as their Markdown, tables on lines of their own whatever is put beside
  /// them; and how far into that the caret is. `old`: where that was in the text. nil: a block there is known no more (the system
  /// wrote it back as a bare character) or stands there twice; which is which is never guessed.
  private func written(_ r: NSRange, over old: NSRange, caret: Int) -> (String, Int)? {
    if r.length == 0 { return (joins(r) ? "\n" : "", 0) }
    var left = Set(map.pieces.lazy.filter { $0.width == 1 && $0.source.location >= old.location && NSMaxRange($0.source) <= NSMaxRange(old) }.map(\.source.location))
    var bare = false
    var out = "", at: Int?
    var line = r.location == 0 || shown.character(at: r.location - 1) == 10
    var from = r.location
    func words(_ to: Int) {
      if caret >= from, caret <= to, at == nil { at = out.utf16.count + caret - from }
      out += shown.substring(with: NSRange(location: from, length: to - from))
      if to > from { line = shown.character(at: to - 1) == 10 }
    }
    if isTable(r.location - 1), shown.character(at: r.location) != 10 { out = "\n"; line = true }
    for d in r.location..<NSMaxRange(r) where shown.character(at: d) == 0xFFFC {
      // (the character itself, written in the text)
      guard textStorage!.attribute(.attachment, at: d, effectiveRange: nil) != nil else { bare = true; continue }
      guard let a = room(d), standing[a.at] === a, left.remove(a.at) != nil, let q = map.pieces.first(where: { $0.source.location == a.at }) else { return nil }
      words(d)
      from = d + 1
      guard a.kind == .table else { out += document.text.substring(with: q.source); line = false; continue }
      out += (line ? "" : "\n") + document.text.substring(with: q.source)
      if d + 1 < length, shown.character(at: d + 1) != 10 { out += "\n"; line = true } else { line = false }
    }
    if bare, !left.isEmpty { return nil }
    words(NSMaxRange(r))
    let after = out.utf16.count
    if isTable(NSMaxRange(r)), !line { out += "\n" }
    return (out, at ?? after)
  }
  /// Without `r`, words would be on a table's line.
  func joins(_ r: NSRange) -> Bool {
    let a = r.location, b = NSMaxRange(r)
    return (isTable(a - 1) && b < length && shown.character(at: b) != 10) || (isTable(b) && a > 0 && shown.character(at: a - 1) != 10)
  }

  /// Composing ends here and now (another cell, another article, a click, the keyboard going elsewhere): what stands is taken
  /// first, then the IME is told to forget it. The other way round, or left to the IME, it hands the same letters over once
  /// more, a moment later, to wherever the caret is by then.
  func endComposing() {
    endHalf()
    if hasMarkedText() {
      unmarkText()
      inputContext?.discardMarkedText()
    }
    settle()
  }

  /// No other half comes: what there is of the letter goes into the text.
  private func endHalf() {
    halves.stand(place, document.revision)
    if let r = halves.end() { insertText("\u{FFFD}", replacementRange: r) }
  }

  /// The system types (or an IME composes) inside `run`.
  private func system(_ run: () -> Void) {
    begin()
    typing += 1
    run()
    typing -= 1
    // (AppKit ends composing by emptying the marked text and typing it: in between nothing is typed yet)
    if typing == 0, !hasMarkedText() {
      if unsettled == nil, !dropping { before = nil }
      settle()
      showMarks()
      flush()
    }
  }

  override func insertText(_ string: Any, replacementRange: NSRange) {
    guard isEditable else { return }
    halves.stand(place, document.revision)
    var replacementRange = whole(replacementRange)
    guard let s = halves.take((string as? NSAttributedString)?.string ?? string as? String ?? "", &replacementRange, caret: selectedRange()) else { return }
    guard !s.isEmpty || hasMarkedText() || selectedRange().length > 0 || replacementRange.location != NSNotFound else { return }
    guard let replacementRange = clear(replacementRange) else { return }
    if replacementRange.location == NSNotFound { besideTable() }
    plainTyping()
    if !hasMarkedText(), replacementRange.location == NSNotFound, !halves.waiting, wrapSelection(s) { return }
    let half = halves
    halves = Halves()
    system { super.insertText(s, replacementRange: replacementRange) }
    halves = half
    halves.follow(place, document.revision)
  }
  override func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
    guard isEditable else { return }
    let empty = ((string as? NSAttributedString)?.string ?? string as? String ?? "").isEmpty
    // (`typing`: AppKit's own unmarkText empties it too, then types it)
    if typing == 0, hasMarkedText(), empty, let was = before {
      return emptied(was) { super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange) }
    }
    if !hasMarkedText(), replacementRange.location == NSNotFound { endHalf() }
    let string = marked(string)
    guard let replacementRange = clear(whole(replacementRange)) else { return }
    if !empty, replacementRange.location == NSNotFound { besideTable() }
    plainTyping()
    system { super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange) }
  }
  override func unmarkText() {
    system { super.unmarkText() }
  }
  override func didChangeText() {
    super.didChangeText()
    if typing == 0 { settle() }
  }

  /// Something is about to be written over `r` (nowhere: over the selection): the blocks and marks it touches show, what it
  /// takes out of a fold too. Where `r` is then; nil: there is no such range.
  private func clear(_ r: NSRange) -> NSRange? {
    guard r.location == NSNotFound || NSMaxRange(r) <= length else { return nil }
    guard !hasMarkedText(), unsettled == nil else { return r }
    let s = r.location == NSNotFound ? nil : map.source(r)
    showMarks()
    _ = unfoldAcross(s ?? source)
    return s.map { map.display($0) } ?? r
  }

  /// Right before or after a table nothing can be written on its line (it would be a row's): a line of its own first, only
  /// shown until what is typed there goes into the text with it, in one step.
  private func besideTable() {
    let d = selectedRange().location
    guard !hasMarkedText(), unsettled == nil, selectedRange().length == 0, isTable(d) || isTable(d - 1) else { return }
    before = place
    let look = styler.baseAttributes(ParsedText(""), 0)
    typing += 1
    textStorage!.insert(NSAttributedString(string: "\n", attributes: look), at: d)
    setSelectedRange(NSRange(location: isTable(d - 1) ? d + 1 : d, length: 0))
    typing -= 1
    typingAttributes = look
  }

  /// What is typed next looks like plain words of its line: a hidden mark's or an atom's look must not spread to it.
  private func plainTyping() {
    guard !hasMarkedText(), unsettled == nil else { return }
    let p = document.parsed
    let i = p.lineIndex(at: map.source(selectedRange().location))
    let a = styler.baseAttributes(p, i, own: true)
    typeLike(under[i].map { roomy(a, $0) } ?? a)
  }

  /// A bracket or a quote typed over a selection goes around it.
  private func wrapSelection(_ s: String) -> Bool {
    let r = selectedRange()
    guard r.length > 0, let close = ["(": ")", "[": "]", "{": "}", "\"": "\"", "'": "'", "（": "）", "「": "」", "『": "』", "“": "”", "‘": "’", "《": "》", "【": "】", "*": "*", "_": "_", "`": "`", "~": "~"][s], !hollow(document.parsed, source) else { return false }
    let at = map.source(r)
    guard !shown.substring(with: r).contains(where: { $0 == "\n" || $0 == "\u{FFFC}" }) else { return false }
    document.edit(TextEdit(range: at, text: s + document.text.substring(with: at) + close, selection: NSRange(location: at.location + s.utf16.count, length: at.length)), .other, before: place, backward: place.backward)
    return true
  }

  // MARK: undo

  /// While composing, ⌘Z only takes back what is being composed: the text, what was selected and the history stay.
  func dropComposition() {
    guard hasMarkedText(), let was = before else { return }
    emptied(was) { inputContext?.discardMarkedText() }
    document.history.cut()
  }
  /// Nothing is left of what was being composed (given up, or an IME starting its first letter over: 微信输入法 does after
  /// a few words): as if it had never begun, what was selected there again. No step, and the run of typing goes on.
  private func emptied(_ was: Place, _ run: () -> Void) {
    (typing, dropping) = (typing + 1, true)
    run()
    if hasMarkedText() { super.unmarkText() }
    (typing, dropping) = (typing - 1, false)
    guard let u = unsettled else {
      before = nil
      return go(was, stay: true)
    }
    restore(map.source(u.old), was)
  }

  @objc func undo(_ sender: Any?) {
    guard isEditable else { return }
    if hasMarkedText() { return dropComposition() }
    guard tables?.cell.endComposing() != false else { return }
    settle()
    _ = halves.end()
    tables?.cancelGestures()
    document.undo()
  }
  @objc func redo(_ sender: Any?) {
    guard isEditable else { return }
    if hasMarkedText() { return }
    guard tables?.cell.endComposing() != false else { return }
    settle()
    tables?.cancelGestures()
    document.redo()
  }
  override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
    switch item.action {
    case #selector(undo(_:)): return hasMarkedText() || document.history.canUndo
    case #selector(redo(_:)): return !hasMarkedText() && document.history.canRedo
    case #selector(performFindPanelAction(_:)), #selector(performTextFinderAction(_:)): return editor?.canFind(item) ?? false
    case #selector(paste(_:)), #selector(pasteAsPlainText(_:)): return isEditable && board.availableType(from: takenTypes) != nil
    default: return super.validateUserInterfaceItem(item)
    }
  }

  // MARK: keys

  override func keyDown(with e: NSEvent) {
    if (enclosingScrollView as? EditorView)?.gaveAway(e) == true { return }
    if !hasMarkedText() {
      settle()
      document.keyStart()
    }
    super.keyDown(with: e)
  }

  /// `typed`: not pasted.
  func edit(_ e: TextEdit?, _ kind: EditKind, typed: Bool = true) {
    guard isEditable, let e else { return }
    _ = unfoldAcross(source)
    if typed { lang.typing { document.edit(e, kind, before: place) } } else { document.edit(e, kind, before: place) }
  }
  override func doCommand(by s: Selector) {
    endComposing()
    super.doCommand(by: s)
  }

  override func insertNewline(_ sender: Any?) {
    if NSApp.currentEvent?.type == .keyDown, NSApp.currentEvent?.modifierFlags.contains(.shift) == true { return insertLineBreak(sender) }
    edit(document.parsed.ending(source, new: lang.new, lang: lang.next) ?? newline(document.text, source), .other)
  }
  override func insertLineBreak(_ sender: Any?) { edit(plainNewline(document.text, source), .other) }
  override func insertNewlineIgnoringFieldEditor(_ sender: Any?) { insertLineBreak(sender) }
  override func insertTab(_ sender: Any?) {
    if let e = PomeloEditor.indent(document.text, source, out: false) { return edit(e, .other) }
    insertText("\t", replacementRange: NSRange(location: NSNotFound, length: 0))
  }
  override func insertBacktab(_ sender: Any?) { edit(PomeloEditor.indent(document.text, source, out: true), .other) }

  override func deleteBackward(_ sender: Any?) {
    let r = selectedRange()
    if r.length == 0, isTable(r.location - 1), let q = map.piece(at: r.location - 1) {
      if let change = tableChange(document.parsed, CellPlace(table: q.source.location, row: 0, column: 0), .deleteTable) { document.edit(change, before: place) }
      return
    }
    if r.length == 0, r.location >= 2, isTable(r.location - 2), shown.character(at: r.location - 1) == 10, r.location == length || shown.character(at: r.location) != 10 {
      return select(from: r.location - 1, to: r.location - 1)
    }
    if r.length == 0, let e = deleteAtMarker(document.text, source.location) { return edit(e, .delete) }
    delete(r.length > 0 ? r : NSRange(location: step(r.location, false), length: r.location - step(r.location, false)))
  }
  override func deleteForward(_ sender: Any?) {
    let r = selectedRange()
    if r.length == 0, isTable(r.location), let q = map.piece(at: r.location) {
      if let change = tableChange(document.parsed, CellPlace(table: q.source.location, row: 0, column: 0), .deleteTable) { document.edit(change, before: place) }
      return
    }
    delete(r.length > 0 ? r : NSRange(location: r.location, length: step(r.location, true) - r.location))
  }
  private func delete(_ r: NSRange, _ kind: EditKind = .delete) {
    guard r.length > 0 else { return }
    let s = r == selectedRange() ? source : map.source(r)
    // (nothing goes that isn't seen: the first time it only shows; ⌘A means what is folded too)
    if isEditable, !everything || s.length < document.text.length, unfoldAcross(s) { return }
    edit(TextEdit(range: s, text: joins(r) ? "\n" : "", selection: NSRange(location: s.location, length: 0)), kind)
  }
  override func deleteWordBackward(_ sender: Any?) { deleteTo { self.word($0, false) } }
  override func deleteWordForward(_ sender: Any?) { deleteTo { self.word($0, true) } }
  override func deleteToBeginningOfLine(_ sender: Any?) { deleteTo { self.lineEdge($0, false).0 } }
  override func deleteToEndOfLine(_ sender: Any?) { deleteTo { self.lineEdge($0, true).0 } }
  override func deleteToBeginningOfParagraph(_ sender: Any?) { deleteTo { self.paragraphEdge($0, false) } }
  override func deleteToEndOfParagraph(_ sender: Any?) { deleteTo { self.paragraphEdge($0, true) } }
  private func deleteTo(_ to: (Int) -> Int) {
    let r = selectedRange()
    if r.length > 0 { return delete(r) }
    let d = r.location
    var t = outside(to(d))
    // no block goes with them, nor the break that keeps words off its line: with nothing else between the caret goes to its edge
    let on = t > d
    if t != d, let b = (on ? Array(d..<t) : (t..<d).reversed()).first(where: { room($0) != nil }) { t = on ? b : b + 1 }
    if t != d, room(on ? t : t - 1) != nil, shown.character(at: on ? t - 1 : t) == 10 {
      if abs(t - d) == 1 { return select(from: t, to: t) }
      t += on ? -1 : 1
    }
    delete(NSRange(location: min(t, d), length: abs(t - d)))
  }

  override func performFindPanelAction(_ sender: Any?) { editor?.findAction(sender) }
  override func performTextFinderAction(_ sender: Any?) { editor?.findAction(sender) }
  override func cancelOperation(_ sender: Any?) {
    if let e = editor, e.finding { e.closeFind() } else { editor?.escaped() }
  }

  // MARK: moving

  /// `to`: from the end that moves. Without ⇧ a selection first closes at the side one goes to (`close`).
  private func move(extend: Bool, forward: Bool, close: Bool = false, _ to: (Int) -> (Int, NSSelectionAffinity)) {
    document.history.cut()
    let r = selectedRange()
    if close, !extend, r.length > 0 {
      let e = forward ? NSMaxRange(r) : r.location
      return select(from: e, to: e)
    }
    let from = extend ? head : (forward ? NSMaxRange(r) : r.location)
    let (t, side) = to(from)
    select(from: extend ? anchor : t, to: t, affinity: side)
    scrollRangeToVisible(NSRange(location: head, length: 0))
  }
  private func moveBy(_ to: @escaping (Int, Bool) -> Int, _ forward: Bool, _ extend: Bool, close: Bool = false) {
    move(extend: extend, forward: forward, close: close) { (to($0, forward), .downstream) }
  }
  private func enterBesideTable(_ forward: Bool) -> Bool {
    let r = selectedRange()
    guard r.length == 0, let tables, isTable(forward ? r.location : r.location - 1) else { return false }
    tables.enterTable(map.source(forward ? r.location : r.location - 1), forward: forward)
    return true
  }
  override func moveLeft(_ s: Any?) { if !enterBesideTable(false) { moveBy(step, false, false, close: true) } }
  override func moveRight(_ s: Any?) { if !enterBesideTable(true) { moveBy(step, true, false, close: true) } }
  override func moveLeftAndModifySelection(_ s: Any?) { moveBy(step, false, true) }
  override func moveRightAndModifySelection(_ s: Any?) { moveBy(step, true, true) }
  override func moveBackward(_ s: Any?) { moveLeft(s) }
  override func moveForward(_ s: Any?) { moveRight(s) }
  override func moveBackwardAndModifySelection(_ s: Any?) { moveLeftAndModifySelection(s) }
  override func moveForwardAndModifySelection(_ s: Any?) { moveRightAndModifySelection(s) }
  override func moveWordLeft(_ s: Any?) { moveBy(word, false, false) }
  override func moveWordRight(_ s: Any?) { moveBy(word, true, false) }
  override func moveWordLeftAndModifySelection(_ s: Any?) { moveBy(word, false, true) }
  override func moveWordRightAndModifySelection(_ s: Any?) { moveBy(word, true, true) }
  override func moveWordBackward(_ s: Any?) { moveWordLeft(s) }
  override func moveWordForward(_ s: Any?) { moveWordRight(s) }
  override func moveToBeginningOfLine(_ s: Any?) { move(extend: false, forward: false) { self.lineEdge($0, false) } }
  override func moveToEndOfLine(_ s: Any?) { move(extend: false, forward: true) { self.lineEdge($0, true) } }
  override func moveToBeginningOfLineAndModifySelection(_ s: Any?) { move(extend: true, forward: false) { self.lineEdge($0, false) } }
  override func moveToEndOfLineAndModifySelection(_ s: Any?) { move(extend: true, forward: true) { self.lineEdge($0, true) } }
  override func moveToLeftEndOfLine(_ s: Any?) { moveToBeginningOfLine(s) }
  override func moveToRightEndOfLine(_ s: Any?) { moveToEndOfLine(s) }
  override func moveToLeftEndOfLineAndModifySelection(_ s: Any?) { moveToBeginningOfLineAndModifySelection(s) }
  override func moveToRightEndOfLineAndModifySelection(_ s: Any?) { moveToEndOfLineAndModifySelection(s) }
  override func moveToBeginningOfParagraph(_ s: Any?) { moveBy(paragraphEdge, false, false) }
  override func moveToEndOfParagraph(_ s: Any?) { moveBy(paragraphEdge, true, false) }
  override func moveToBeginningOfDocument(_ s: Any?) { moveBy({ _, _ in 0 }, false, false) }
  override func moveToEndOfDocument(_ s: Any?) { moveBy({ _, _ in self.length }, true, false) }
  override func moveToBeginningOfDocumentAndModifySelection(_ s: Any?) { moveBy({ _, _ in 0 }, false, true) }
  override func moveToEndOfDocumentAndModifySelection(_ s: Any?) {
    moveBy({ _, _ in self.length }, true, true)
    selectThrough()
  }
  override func moveUp(_ s: Any?) { vertical(false, false) }
  override func moveDown(_ s: Any?) { vertical(true, false) }
  override func moveUpAndModifySelection(_ s: Any?) { vertical(false, true) }
  override func moveDownAndModifySelection(_ s: Any?) { vertical(true, true) }

  /// The selection reaches the article's very end.
  private func selectThrough() {
    let from = map.source(selectedRange()).location, to = document.text.length
    exact = selectedRange().length > 0 && head >= anchor ? unsaid(NSRange(location: from, length: to - from)) : nil
    showMarks()
  }

  private func word(_ d: Int, _ forward: Bool) -> Int {
    guard forward ? d < length : d > 0 else { return d }
    var from = d
    if let t = tail(at: d) { from = forward ? NSMaxRange(t) : t.location }
    guard from < length || !forward else { return d }
    var to = outside(textStorage!.nextWord(from: from, forward: forward))
    if let t = tail(at: to) { to = t.location }
    // a table is never passed over (or deleted) with the word before or after it
    let between = NSRange(location: min(d, to), length: abs(to - d))
    let table = shown.range(of: "\u{FFFC}", options: forward ? [] : .backwards, range: between)
    if table.location == NSNotFound { return to }
    let edge = forward ? table.location : NSMaxRange(table)
    return edge == d ? to : edge
  }
  private func paragraphEdge(_ d: Int, _ forward: Bool) -> Int {
    let r = shown.paragraphRange(for: NSRange(location: d, length: 0))
    guard forward else { return r.location }
    let e = NSMaxRange(r)
    return e > r.location && shown.character(at: e - 1) == 10 ? e - 1 : e
  }
  /// The visual line `d` is on: its rectangle and characters (its line break not counted); the empty one at the very end.
  func visualLine(_ d: Int, upstream: Bool) -> (rect: NSRect, range: NSRange) {
    layout.ensureLayout(for: textContainer!)
    if d >= length, length == 0 || shown.character(at: length - 1) == 10 { return (layout.extraLineFragmentRect, NSRange(location: length, length: 0)) }
    var g = layout.glyphIndexForCharacter(at: min(d, length - 1))
    var r = NSRange()
    var rect = layout.lineFragmentRect(forGlyphAt: g, effectiveRange: &r)
    if upstream, g == r.location, g > 0, d > 0, shown.character(at: d - 1) != 10 {
      g -= 1
      rect = layout.lineFragmentRect(forGlyphAt: g, effectiveRange: &r)
    }
    var c = layout.characterRange(forGlyphRange: r, actualGlyphRange: nil)
    if c.length > 0, shown.character(at: NSMaxRange(c) - 1) == 10 { c.length -= 1 }
    return (rect, c)
  }
  private func lineEdge(_ d: Int, _ forward: Bool) -> (Int, NSSelectionAffinity) {
    let l = visualLine(d, upstream: selectionAffinity == .upstream && selectedRange().length == 0)
    guard forward else { return (l.range.location, .downstream) }
    let e = NSMaxRange(l.range)
    return (e, e < length && shown.character(at: e) != 10 ? .upstream : .downstream)
  }

  /// Up or down one visual line, to the place nearest the column the first of these moves started in.
  private func vertical(_ down: Bool, _ extend: Bool) {
    document.history.cut()
    let r = selectedRange()
    let from = extend ? head : (down ? NSMaxRange(r) : r.location)
    let up = selectionAffinity == .upstream && r.length == 0
    let x = goalX ?? caretX(from, upstream: up)
    let now = visualLine(from, upstream: up)
    var to = down ? length : 0
    var side = NSSelectionAffinity.downstream
    if down ? NSMaxRange(now.range) < length : now.range.location > 0 {
      // the next line's first character is after this one's last (its line break too); the one before ends right before it
      let end = NSMaxRange(now.range)
      let next = down ? visualLine(shown.character(at: end) == 10 ? end + 1 : end, upstream: false) : visualLine(now.range.location - 1, upstream: false)
      if !extend, isTable(next.range.location), let tables {
        let table = map.source(next.range.location)
        tables.verticalInto(table, row: down ? 0 : tables.size(of: table).rows - 1, x: x, down: down)
        return
      }
      (to, side) = nearest(x, in: next.range)
    }
    let keep = to != from
    goalX = x
    select(from: extend ? anchor : to, to: to, affinity: side, keepGoal: keep)
    scrollRangeToVisible(NSRange(location: head, length: 0))
  }

  func moveVerticalFromTable(_ down: Bool) { vertical(down, false) }
  func clearForCell(_ table: Int) {
    let at = map.display(table)
    select(from: at, to: at, keepGoal: true)
  }
  func selectAcrossTable(_ a: Int, _ h: Int) {
    window?.makeFirstResponder(self)
    select(from: a, to: h)
  }

  /// The caret's x at `d`, in the container.
  func caretX(_ d: Int, upstream: Bool = false) -> CGFloat {
    let l = visualLine(d, upstream: upstream)
    if l.range.length == 0 || length == 0 { return paragraphIndent(d) }
    if d >= NSMaxRange(l.range) {
      let g = layout.glyphIndexForCharacter(at: NSMaxRange(l.range) - 1)
      return layout.box(of: NSRange(location: g, length: 1)).maxX
    }
    let g = layout.glyphIndexForCharacter(at: d)
    return l.rect.minX + layout.location(forGlyphAt: g).x
  }
  private func paragraphIndent(_ d: Int) -> CGFloat {
    let a = d < length ? textStorage!.attributes(at: d, effectiveRange: nil) : typingAttributes
    return (a[.paragraphStyle] as? NSParagraphStyle)?.firstLineHeadIndent ?? 0
  }

  /// The place on a visual line nearest `x`: between the two characters it falls between. Hidden marks sit between them too:
  /// nearer the one on the left the caret stays outside of what starts there, nearer the one on the right it goes inside.
  private func nearest(_ x: CGFloat, in line: NSRange) -> (Int, NSSelectionAffinity) {
    guard line.length > 0 else { return (line.location, .downstream) }
    var d = line.location
    while d < NSMaxRange(line) {
      let n = min(step(d, true), NSMaxRange(line))
      if n == d { break }
      if !hidden(d) {
        let g = layout.glyphRange(forCharacterRange: NSRange(location: d, length: n - d), actualCharacterRange: nil)
        let b = layout.box(of: g)
        if x < b.midX { return (d, .downstream) }
        if x < b.maxX { return (n, n == NSMaxRange(line) && n < length && shown.character(at: n) != 10 ? .upstream : .downstream) }
      }
      d = n
    }
    let e = NSMaxRange(line)
    return (e, e < length && shown.character(at: e) != 10 ? .upstream : .downstream)
  }
  private func hidden(_ d: Int) -> Bool { textStorage!.attribute(.pmHidden, at: d, effectiveRange: nil) != nil }

  // MARK: mouse

  /// The place under a point in the view.
  func place(at p: NSPoint) -> (Int, NSSelectionAffinity) {
    let o = textContainerOrigin
    let q = NSPoint(x: p.x - o.x, y: p.y - o.y)
    guard length > 0 else { return (0, .downstream) }
    layout.ensureLayout(for: textContainer!)
    let last = layout.extraLineFragmentRect
    if last.height > 0 ? q.y >= last.minY : q.y >= layout.reach { return (length, .downstream) }
    let g = layout.glyphIndex(for: NSPoint(x: max(q.x, 0), y: q.y), in: textContainer!)
    var r = NSRange()
    layout.lineFragmentRect(forGlyphAt: g, effectiveRange: &r)
    var c = layout.characterRange(forGlyphRange: r, actualGlyphRange: nil)
    if c.length > 0, shown.character(at: NSMaxRange(c) - 1) == 10 { c.length -= 1 }
    return nearest(q.x, in: c)
  }

  /// Under the last line there is.
  func below(_ p: NSPoint) -> Bool {
    layout.ensureLayout(for: textContainer!)
    return p.y - textContainerOrigin.y >= layout.reach
  }
  /// Under a table or a preview the article ends with a click makes a line to write on, as ↓ does from the table's last row.
  /// False: there are words there, or it is only read. `was`: where the caret was.
  func lineBelow(_ was: Place) -> Bool {
    let p = document.parsed, i = p.lines.count - 1, end = p.string.length
    guard isEditable, let shows = map.piece(line: i).map({ $0.kind != .fold }) ?? previewLines(p, i).map({ !made.broken.contains($0.lowerBound) }), shows else { return false }
    document.history.cut()
    document.edit(TextEdit(range: NSRange(location: end, length: 0), text: "\n", selection: NSRange(location: end + 1, length: 0)), .other, before: was)
    return true
  }

  /// The whole press is followed here, not by the system: nothing shows or hides its marks until the button is up (what is
  /// under the pointer would move away from it), and the ends are never inside hidden marks.
  func settledHit(at point: NSPoint) -> (Int, NSSelectionAffinity)? {
    let hit = place(at: point)
    var source = map.source(hit.0)
    let length = document.text.length
    let cellTable = tables?.active.flatMap { active in map.table(active.place.table) }
    if let u = unsettled {
      let old = map.source(u.old), (new, offset) = written(u.new, over: old, caret: hit.0) ?? (document.text.substring(with: old), 0)
      if hit.0 >= NSMaxRange(u.new) {
        source = map.source(hit.0 - u.new.length + u.old.length) + new.utf16.count - old.length
      } else if hit.0 >= u.new.location {
        source = old.location + offset
      }
    }
    guard tables?.cell.endComposing() != false else { return nil }
    if let cellTable, source >= NSMaxRange(cellTable.source) { source += document.text.length - length }
    endComposing()
    guard !pending else { return nil }
    return (map.display(max(0, min(source, document.text.length))), hit.1)
  }

  override func mouseDown(with e: NSEvent) {
    if e.askedForMenu || dragSelection(e) { return }
    let down = convert(e.locationInWindow, from: nil)
    if clickFold(down) || e.clickCount == 1 && !e.modifierFlags.contains(.shift) && (clickPreview(down) || clickLink(down, e)) { return }
    let task = isEditable && e.clickCount == 1 && taskHit(down)
    guard let at = settledHit(at: down), let w = window else { return }
    let was = caret
    if w.firstResponder !== self, !w.makeFirstResponder(self) { return }
    if task, toggleTask(at: at.0) { return }
    document.history.cut()
    let by: NSSelectionGranularity = e.clickCount == 1 ? .selectByCharacter : e.clickCount == 2 ? .selectByWord : .selectByParagraph
    let whole = { (d: Int) in by == .selectByCharacter ? NSRange(location: d, length: 0) : self.selectionRange(forProposedRange: NSRange(location: d, length: 0), granularity: by) }
    let first = by == .selectByCharacter && e.modifierFlags.contains(.shift) ? NSRange(location: anchor, length: 0) : whole(at.0)
    var ends = (first.location, NSMaxRange(first))
    func reach(_ d: Int) {
      let r = whole(d)
      ends = r.location < first.location ? (NSMaxRange(first), r.location) : (first.location, max(NSMaxRange(first), NSMaxRange(r)))
      ours += 1
      super.setSelectedRanges([NSValue(range: NSRange(location: min(ends.0, ends.1), length: abs(ends.0 - ends.1)))], affinity: .downstream, stillSelecting: true)
      ours -= 1
    }
    reach(at.0)
    var moved = false
    var last = e
    let version = displayVersion, gesture = tables?.gestureVersion
    tracking = true
    defer { tracking = false; flush() }
    NSEvent.startPeriodicEvents(afterDelay: 0.1, withPeriod: 0.05)
    var press = Press()
    while let n = press.next(w) {
      if displayVersion != version || tables?.gestureVersion != gesture { NSEvent.stopPeriodicEvents(); return }
      if n.type != .periodic { last = n }
      let p = convert(last.locationInWindow, from: nil)
      moved = moved || hypot(p.x - down.x, p.y - down.y) >= 3
      if moved {
        if n.type == .periodic { _ = autoscroll(with: last) }
        reach(place(at: convert(last.locationInWindow, from: nil)).0)
      }
      if n.type == .leftMouseUp { break }
    }
    NSEvent.stopPeriodicEvents()
    tracking = false
    let under = below(convert(last.locationInWindow, from: nil))
    if under, !moved, by == .selectByCharacter, first.length == 0, ends.0 == ends.1, lineBelow(was) { return }
    select(from: ends.0, to: ends.1, affinity: ends.0 == ends.1 ? at.1 : .downstream)
    if by == .selectByParagraph || under, max(ends.0, ends.1) == length { selectThrough() }
  }

  /// A press and its release are over: a task is ticked, or the caret goes there.
  func click(_ p: NSPoint) {
    let task = isEditable && taskHit(p)
    guard let at = settledHit(at: p), let w = window, w.firstResponder === self || w.makeFirstResponder(self) else { return }
    if task, toggleTask(at: at.0) { return }
    document.history.cut()
    select(from: at.0, to: at.0, affinity: at.1)
  }

  /// A task's box: a click ticks it, the caret stays.
  private func taskHit(_ p: NSPoint) -> Bool {
    let o = textContainerOrigin
    guard length > 0 else { return false }
    let g = layout.glyphIndex(for: NSPoint(x: p.x - o.x, y: p.y - o.y), in: textContainer!)
    let c = layout.characterIndexForGlyph(at: g)
    guard c < length, let box = textStorage!.attribute(.pmAtom, at: c, effectiveRange: nil) as? AtomBox, case .task = box.kind, layout.box(of: NSRange(location: g, length: 1)).contains(NSPoint(x: p.x - o.x, y: p.y - o.y)) else { return false }
    return true
  }

  private func toggleTask(at d: Int) -> Bool {
    let text = document.parsed, i = text.lineIndex(at: map.source(d))
    guard case .list(let l) = text.lines[i].kind, let t = l.task else { return false }
    let now = place
    document.edit(TextEdit(range: NSRange(location: text.starts[i] + t.location + 1, length: 1), text: l.done ? " " : "x", selection: now.selection), .other, before: now, backward: now.backward)
    return true
  }

  // MARK: focus

  override func becomeFirstResponder() -> Bool {
    guard leaveCell?() != false else { return false }
    let ok = super.becomeFirstResponder()
    if ok { DispatchQueue.main.async { [weak self] in self?.showMarks() } }
    return ok
  }
  override func resignFirstResponder() -> Bool {
    if typing == 0 { endComposing() }
    let ok = super.resignFirstResponder()
    if ok {
      DispatchQueue.main.async { [weak self] in self?.showMarks() }
      lang.left()
      lostFocus?()
    }
    return ok
  }

  // MARK: clipboard

  override var writablePasteboardTypes: [NSPasteboard.PasteboardType] { [.string] }
  override func writeSelection(to board: NSPasteboard, types: [NSPasteboard.PasteboardType]) -> Bool {
    board.clearContents()
    return board.setString(copied(source, document.parsed), forType: .string)
  }
  override func copy(_ sender: Any?) {
    endComposing()
    // (what stands between an empty pair of marks is nothing to copy)
    guard selectedRange().length > 0, !hollow(document.parsed, source) else { return }
    _ = writeSelection(to: board, types: [.string])
  }
  override func cut(_ sender: Any?) {
    guard isEditable else { return }
    copy(sender)
    delete(selectedRange(), .other)
  }
  override func delete(_ sender: Any?) {
    endComposing()
    delete(selectedRange())
  }
  /// In code its lines first; when those are what is selected, everything.
  override func selectAll(_ sender: Any?) {
    endComposing()
    guard let code = document.parsed.code(around: source), code != source else { return selectEverything() }
    document.history.cut()
    go(Place(selection: code))
  }
  func selectEverything() {
    super.selectAll(nil)
    // (all of the text, folds too, wherever the caret was)
    exact = length > 0 ? unsaid(NSRange(location: 0, length: document.text.length)) : nil
    everything = true
    showMarks()
  }
  override func paste(_ sender: Any?) { paste(from: board, plain: false) }
  override func pasteAsPlainText(_ sender: Any?) { paste(from: board, plain: true) }
}

/// The room a block takes in the text; Table/ draws a table over it. It says itself which block it stands for (its kind and
/// where that starts in the text), so that is known wherever the system puts it and whatever became of the one before it.
final class Room: NSTextAttachment {
  let kind: DisplayMap.Kind
  var at: Int
  let size: NSSize
  init(_ kind: DisplayMap.Kind, _ at: Int, _ size: NSSize) {
    (self.kind, self.at, self.size) = (kind, at, size)
    super.init(data: nil, ofType: nil)
    attachmentCell = Cell(size)
  }
  required init?(coder: NSCoder) { fatalError() }

  private final class Cell: NSTextAttachmentCell {
    let size: NSSize
    init(_ size: NSSize) {
      self.size = size
      super.init(textCell: "")
    }
    required init(coder: NSCoder) { fatalError() }
    override func cellSize() -> NSSize { size }
    override func cellBaselineOffset() -> NSPoint { .zero }
    override func draw(withFrame f: NSRect, in v: NSView?) {}
  }
}
