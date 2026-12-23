// The article's words in the system's text view (TextKit 1). The document is the truth; this shows it and turns what the
// keyboard, the IME and the mouse do into edits of it.
// - Typing and composing are the system's own: it changes the storage, `note` keeps which part differs from the document, and
//   `settle` hands that to the document once nothing is being composed. While an IME composes nothing here touches the
//   storage, the selection or the attributes.
// - Everything else (↩, Tab, ⌫, paste, a format) is an edit of the document, shown by `documentChanged`: only the lines
//   parsed again are compared and restyled.
// - Marks show where the caret is (`Reveal`); an atom (a heading's `## `, a list's marker, a link's address) is one stop.
//   Every caret move goes through `place` / `settleSelection`; the vertical ones remember the column they started in.
import AppKit

final class EditorTextView: NSTextView, NSTextStorageDelegate, DocumentView {
  let document: EditorDocument
  var styler = Styler()
  private(set) var map = DisplayMap()
  private(set) var reveal = Reveal()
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
    isEditable && super.shouldChangeText(in: r, replacementString: s)
  }
  override func hitTest(_ point: NSPoint) -> NSView? {
    let hit = super.hitTest(point)
    return !isEditable && hit != nil ? self : hit
  }
  override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
    isEditable && super.performDragOperation(sender)
  }

  /// The end of the selection that moves, in the view; the other one stays.
  private(set) var head = 0
  private(set) var anchor = 0
  var goalX: CGFloat?
  weak var tables: Tables?
  /// We are putting text or a selection in ourselves.
  private var ours = 0
  /// The system is typing: the selection it sets isn't the user's.
  private var typing = 0
  /// What the storage has that the document doesn't: `old` in the document's display, `new` in the storage.
  private var unsettled: (old: NSRange, new: NSRange)?
  /// What is being composed is being thrown away: finishing it must not write it.
  private var dropping = false
  /// Where the caret was when what isn't settled yet began.
  private var before: Place?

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
    drawsBackground = false
    textContainerInset = NSSize(width: 0, height: 10)
    documentChanged(0..<document.parsed.lines.count, place: nil)
  }
  required init?(coder: NSCoder) { fatalError() }
  override init(frame: NSRect, textContainer: NSTextContainer?) { fatalError() }

  var length: Int { textStorage!.length }
  private var shown: NSString { textStorage!.string as NSString }

  // MARK: where the caret is

  /// The selection in the text (while composing: where that began).
  var place: Place {
    if unsettled != nil, let before { return before }
    let s = selectedRange()
    return Place(selection: map.source(s), backward: s.length > 0 && head == s.location)
  }

  /// Put the caret there (offsets in the text).
  func go(_ p: Place) {
    if typing == 0, ours == 0, unsettled != nil { settle() }
    if p.cell != nil, let enterCell { return enterCell(p) }
    guard leaveCell?() != false else { return }
    if window?.firstResponder !== self, window?.firstResponder is CellTextView { window?.makeFirstResponder(self) }
    let r = map.display(p.selection)
    select(from: p.backward ? NSMaxRange(r) : r.location, to: p.backward ? r.location : NSMaxRange(r))
  }

  /// Ours: `anchor` stays, `head` moves.
  private func select(from a: Int, to h: Int, affinity: NSSelectionAffinity = .downstream, keepGoal: Bool = false) {
    let g = goalX
    ours += 1
    (anchor, head) = (a, h)
    super.setSelectedRanges([NSValue(range: NSRange(location: min(a, h), length: abs(a - h)))], affinity: affinity, stillSelecting: false)
    ours -= 1
    goalX = keepGoal ? g : nil
    settleSelection()
  }

  override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
    super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
    guard ours == 0 else { return }
    goalX = nil
    let r = selectedRange()
    // the system moved one end (its own keys that extend, a drag): the other is the anchor
    if r.length > 0, r.location == anchor { head = NSMaxRange(r) } else if r.length > 0, NSMaxRange(r) == anchor { head = r.location } else { (anchor, head) = (r.location, NSMaxRange(r)) }
    if typing > 0 || hasMarkedText() || stillSelecting { return }
    document.history.cut()
    settleSelection()
  }

  /// No end inside an atom; then the marks at the ends show, the others hide.
  private func settleSelection() {
    guard !hasMarkedText(), unsettled == nil else { return }
    let a = outside(anchor), h = outside(head)
    if a != anchor || h != head {
      ours += 1
      (anchor, head) = (a, h)
      super.setSelectedRanges([NSValue(range: NSRange(location: min(a, h), length: abs(a - h)))], affinity: .downstream, stillSelecting: false)
      ours -= 1
    }
    showMarks()
  }

  /// The atom around `d`, its ends in the view (nil: `d` is a place of its own).
  private func unit(around d: Int) -> NSRange? {
    guard d > 0, d < length else { return nil }
    var r = NSRange()
    guard let u = textStorage!.attribute(.pmUnit, at: d, longestEffectiveRange: &r, in: NSRange(location: 0, length: length)) as? Int, r.location < d, (textStorage!.attribute(.pmUnit, at: r.location, effectiveRange: nil) as? Int) == u else { return nil }
    return r
  }
  private func outside(_ d: Int) -> Int {
    guard let u = unit(around: d) else { return d }
    return d - u.location < NSMaxRange(u) - d ? u.location : NSMaxRange(u)
  }

  /// One step from `d`: a whole character (an emoji with its parts), a whole atom.
  func step(_ d: Int, _ forward: Bool) -> Int {
    if forward ? d >= length : d <= 0 { return d }
    let c = shown.rangeOfComposedCharacterSequence(at: forward ? d : d - 1)
    let to = forward ? NSMaxRange(c) : c.location
    guard let u = unit(around: to) else { return to }
    return forward ? NSMaxRange(u) : u.location
  }

  // MARK: marks

  private func wantedReveal() -> Reveal {
    guard window?.firstResponder === self, window?.isKeyWindow != false else { return Reveal() }
    let s = map.source(selectedRange())
    let ends = s.length == 0 ? [s.location] : [s.location, NSMaxRange(s)]
    return Reveal(ends: ends, block: document.parsed.lines[document.parsed.lineIndex(at: map.source(head))].block)
  }

  /// The lines whose marks can differ between two reveals are the ones the ends were and are in, and the block's.
  func showMarks() {
    let want = wantedReveal()
    guard want != reveal else { return }
    let p = document.parsed
    var lines = IndexSet()
    for r in [reveal, want] {
      for e in r.ends where e <= p.string.length { lines.insert(p.lineIndex(at: e)) }
    }
    for b in Set([reveal.block, want.block]) where reveal.block != want.block {
      if let b, b < p.blocks.count { lines.insert(integersIn: p.blocks[b].lines) }
    }
    reveal = want
    ours += 1
    textStorage!.beginEditing()
    for i in lines { restyle(i) }
    textStorage!.endEditing()
    ours -= 1
  }

  /// Give line `i` its look, touching only the characters whose look differs.
  private func restyle(_ i: Int) {
    let p = document.parsed
    if case .table? = p.lines[i].block.map({ p.blocks[$0].kind }) { return }
    let at = map.display(p.starts[i])
    let (runs, base) = styler.runs(p, i, reveal)
    for r in runs { put(r.attributes, NSRange(location: at + r.range.location, length: r.range.length)) }
    let end = at + p.lines[i].length
    if end < length { put(base, NSRange(location: end, length: 1)) }
  }
  private func put(_ a: [NSAttributedString.Key: Any], _ r: NSRange) {
    let s = textStorage!
    var i = r.location
    while i < NSMaxRange(r) {
      var e = NSRange()
      let now = s.attributes(at: i, longestEffectiveRange: &e, in: r)
      if !same(now, a) { s.setAttributes(a, range: e) }
      i = NSMaxRange(e)
    }
  }
  private func same(_ a: [NSAttributedString.Key: Any], _ b: [NSAttributedString.Key: Any]) -> Bool {
    var a = a
    // a character the font lacks (an emoji) was given another font by the system, which keeps the one asked for here
    let asked = NSAttributedString.Key("NSOriginalFont")
    if let f = a.removeValue(forKey: asked) { a[.font] = f }
    return (a as NSDictionary).isEqual(to: b)
  }

  // MARK: the document → the view

  private var shownRevision = -1
  func documentChanged(_ lines: Range<Int>, place: Place?) {
    if shownRevision != document.revision {
      shownRevision = document.revision
      tables?.cancelGestures()
    }
    let p = document.parsed
    let s = textStorage!
    let old = map
    map = DisplayMap(p)
    unsettled = nil
    before = nil
    ours += 1
    if !lines.isEmpty {
      // whole tables: a table is one character, whichever of its lines changed
      var from = lines.lowerBound, to = lines.upperBound
      for i in [from, max(from, to - 1), min(to, p.lines.count - 1)] {
        if let b = p.lines[i].block, p.blocks[b].kind == .table, p.blocks[b].lines.overlaps(from..<max(to, from + 1)) || p.blocks[b].lines.lowerBound < from {
          from = min(from, p.blocks[b].lines.lowerBound)
          to = max(to, p.blocks[b].lines.upperBound)
        }
      }
      // the storage before `from` and after `to` is as it was
      let start = old.display(p.starts[from])
      let tail = p.string.length == 0 ? 0 : map.display(p.string.length, after: true) - map.display(NSMaxRange(p.lineRange(to - 1)), after: true)
      let have = NSRange(location: start, length: max(0, s.length - tail - start))
      let want = piece(p, from..<to)
      s.beginEditing()
      let now = s.string as NSString
      // only what differs is replaced: the system keeps its layout and an attachment its view
      let (a, b) = common(now.substring(with: have) as NSString, want)
      if a < have.length - b || a < want.length - b {
        s.replaceCharacters(in: NSRange(location: have.location + a, length: have.length - a - b), with: want.substring(with: NSRange(location: a, length: want.length - a - b)))
      }
      reveal = Reveal()
      var i = from
      while i < to {
        if let b = p.lines[i].block, p.blocks[b].kind == .table {
          putTable(b)
          i = p.blocks[b].lines.upperBound
        } else {
          restyle(i)
          i += 1
        }
      }
      s.endEditing()
    }
    ours -= 1
    nameRooms()
    if let place { go(place) }
    showMarks()
    tablesChanged?()
    changed?()
    if let place, place.cell == nil { scrollRangeToVisible(NSRange(location: head, length: 0)) }
  }

  /// What the view shows for these lines.
  private func piece(_ p: ParsedText, _ lines: Range<Int>) -> NSString {
    var out = ""
    var i = lines.lowerBound
    while i < lines.upperBound {
      if i > lines.lowerBound { out += "\n" }
      if let b = p.lines[i].block, p.blocks[b].kind == .table {
        out += "\u{FFFC}"
        i = p.blocks[b].lines.upperBound
      } else {
        out += p.string.substring(with: p.lineRange(i))
        i += 1
      }
    }
    return out as NSString
  }

  // MARK: tables (one attachment each)

  /// How tall a table is drawn; Table/ sets it.
  var tableSize: (Int) -> NSSize = { _ in NSSize(width: 100, height: 60) }
  private func putTable(_ b: Int) {
    let s = textStorage!
    let p = document.parsed
    let at = map.display(p.starts[p.blocks[b].lines.lowerBound])
    let size = tableSize(b)
    let style = NSMutableParagraphStyle()
    style.firstLineHeadIndent = styler.theme.gutter
    if at + 1 < s.length { put([.paragraphStyle: style, .font: styler.theme.body(), .foregroundColor: styler.theme.text], NSRange(location: at + 1, length: 1)) }
    if let a = room(at), a.size == size {
      // (the same one stays, its look put right: a line written right beside it lent it its own)
      return put([.attachment: a, .paragraphStyle: style, .font: styler.theme.body()], NSRange(location: at, length: 1))
    }
    s.setAttributes([.attachment: Room(.table, p.starts[p.blocks[b].lines.lowerBound], size), .paragraphStyle: style, .font: styler.theme.body()], range: NSRange(location: at, length: 1))
  }
  /// The tables' sizes changed without the text's lines changing.
  func resizeTables() {
    ours += 1
    textStorage!.beginEditing()
    for q in map.pieces { putTable(q.block) }
    textStorage!.endEditing()
    ours -= 1
  }
  /// Where the table's character is drawn, in the view.
  func tableFrame(_ q: DisplayMap.Piece) -> NSRect {
    let g = layout.glyphIndexForCharacter(at: map.display(q.source.location))
    let line = layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil)
    let size = tableSize(q.block)
    let o = textContainerOrigin
    return NSRect(x: o.x + line.minX + layout.location(forGlyphAt: g).x, y: o.y + line.minY, width: size.width, height: size.height)
  }

  // MARK: typing → the document

  func textStorage(_ s: NSTextStorage, didProcessEditing mask: NSTextStorageEditActions, range: NSRange, changeInLength delta: Int) {
    guard ours == 0, mask.contains(.editedCharacters) else { return }
    let was = NSRange(location: range.location, length: range.length - delta)
    guard let u = unsettled else {
      unsettled = (was, range)
      return
    }
    let from = min(u.new.location, was.location), to = max(NSMaxRange(u.new), NSMaxRange(was))
    unsettled = (NSRange(location: u.old.location - (u.new.location - from), length: u.old.length + (u.new.location - from) + (to - NSMaxRange(u.new))), NSRange(location: from, length: to - from + delta))
  }

  /// What the system typed goes into the document (not while an IME composes). Composing may also end without a word to us
  /// (the keyboard goes to the page: AppKit just drops the marking), so everything that reads or edits the text asks first.
  func settle() {
    guard !dropping, !hasMarkedText(), let u = unsettled else { return }
    let old = map.source(u.old)
    let was = before ?? place
    let caret = selectedRange().location
    // the caret is in or right after what was typed: as far from its start as it stands now
    guard let (new, at) = written(u.new, over: old, caret: caret) else { return restore(old, was) }
    log?("settle \(old) → \(new.debugDescription)")
    document.edit(TextEdit(range: old, text: new, selection: NSRange(location: old.location + at, length: 0)), u.new.length == 0 ? .delete : .type, before: was)
  }

  /// What the system wrote over `old` can't be taken: the text as it is shows again.
  private func restore(_ old: NSRange, _ was: Place) {
    log?("not taken: \(old)")
    let line = document.parsed.lineIndex(at: old.location), last = document.parsed.lineIndex(at: NSMaxRange(old))
    documentChanged(line..<last + 1, place: was)
  }
  private func room(_ d: Int) -> Room? { d >= 0 && d < length && shown.character(at: d) == 0xFFFC ? textStorage!.attribute(.attachment, at: d, effectiveRange: nil) as? Room : nil }
  /// Every room says which block it stands for now.
  private func nameRooms() {
    for q in map.pieces { room(map.display(q.source.location))?.at = q.source.location }
  }
  private func isTable(_ d: Int) -> Bool { room(d) != nil }
  /// What `r` of the storage says in the text, tables as their Markdown, each on lines of its own whatever is put beside it;
  /// and how far into that the caret is. `old`: where that was in the text. nil: a table there is known no more (the system
  /// wrote it back as a bare character) or stands there twice; which is which is never guessed.
  private func written(_ r: NSRange, over old: NSRange, caret: Int) -> (String, Int)? {
    if r.length == 0 { return (joins(r) ? "\n" : "", 0) }
    var left = Set(map.pieces.lazy.filter { $0.source.location >= old.location && NSMaxRange($0.source) <= NSMaxRange(old) }.map(\.source.location))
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
      guard let a = room(d), left.remove(a.at) != nil, let q = map.pieces.first(where: { $0.source.location == a.at }) else { return nil }
      words(d)
      from = d + 1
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
  private func joins(_ r: NSRange) -> Bool {
    let a = r.location, b = NSMaxRange(r)
    return (isTable(a - 1) && b < length && shown.character(at: b) != 10) || (isTable(b) && a > 0 && shown.character(at: a - 1) != 10)
  }

  /// Composing ends here and now (another cell, another article, a click, the keyboard going elsewhere): what stands is taken
  /// first, then the IME is told to forget it. The other way round, or left to the IME, it hands the same letters over once
  /// more, a moment later, to wherever the caret is by then.
  func endComposing() {
    if hasMarkedText() {
      unmarkText()
      inputContext?.discardMarkedText()
    }
    settle()
  }

  /// The system types (or an IME composes) inside `run`.
  private func system(_ run: () -> Void) {
    if unsettled == nil { before = place }
    typing += 1
    run()
    typing -= 1
    if !hasMarkedText() {
      if unsettled == nil, !dropping { before = nil }
      settle()
      showMarks()
    }
  }

  override func insertText(_ string: Any, replacementRange: NSRange) {
    guard isEditable else { return }
    let s = (string as? NSAttributedString)?.string ?? string as? String ?? ""
    guard !s.isEmpty || hasMarkedText() || selectedRange().length > 0 || replacementRange.location != NSNotFound else { return }
    besideTable()
    plainTyping()
    if !hasMarkedText(), replacementRange.location == NSNotFound, wrapSelection(s) { return }
    system { super.insertText(string, replacementRange: replacementRange) }
  }
  override func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
    guard isEditable else { return }
    let empty = ((string as? NSAttributedString)?.string ?? string as? String ?? "").isEmpty
    // (`typing`: AppKit's own unmarkText empties it too, then types it)
    if typing == 0, hasMarkedText(), empty, let was = before {
      return emptied(was) { super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange) }
    }
    if !empty { besideTable() }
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

  /// Right before or after a table nothing can be written on its line (it would be a row's): a line of its own first, only
  /// shown until what is typed there goes into the text with it, in one step.
  private func besideTable() {
    let d = selectedRange().location
    guard !hasMarkedText(), unsettled == nil, selectedRange().length == 0, isTable(d) || isTable(d - 1) else { return }
    before = place
    let look = styler.baseAttributes(ParsedText("").lines[0], first: false)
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
    var a = styler.baseAttributes(p.lines[i], first: i == 0)
    // inside bold and the like: as the character before
    let d = selectedRange().location
    if d > 0, d <= length, shown.character(at: d - 1) != 10 {
      let near = textStorage!.attributes(at: d - 1, effectiveRange: nil)
      if near[.pmHidden] == nil, near[.pmUnit] == nil, near[.attachment] == nil { for k in [NSAttributedString.Key.font, .foregroundColor, .backgroundColor, .strikethroughStyle, .underlineStyle, .obliqueness] { a[k] = near[k] } }
    }
    typingAttributes = a
  }

  /// A bracket or a quote typed over a selection goes around it.
  private func wrapSelection(_ s: String) -> Bool {
    let r = selectedRange()
    guard r.length > 0, let close = ["(": ")", "[": "]", "{": "}", "\"": "\"", "'": "'", "（": "）", "「": "」", "『": "』", "“": "”", "‘": "’", "《": "》", "【": "】", "*": "*", "_": "_", "`": "`", "~": "~"][s] else { return false }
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
      return go(was)
    }
    restore(map.source(u.old), was)
  }

  @objc func undo(_ sender: Any?) {
    guard isEditable else { return }
    if hasMarkedText() { return dropComposition() }
    guard tables?.cell.endComposing() != false else { return }
    settle()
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

  private func edit(_ e: TextEdit?, _ kind: EditKind) {
    guard isEditable, let e else { return }
    document.edit(e, kind, before: place)
  }
  private var source: NSRange { map.source(selectedRange()) }
  override func doCommand(by s: Selector) {
    endComposing()
    super.doCommand(by: s)
  }

  override func insertNewline(_ sender: Any?) {
    if NSApp.currentEvent?.type == .keyDown, NSApp.currentEvent?.modifierFlags.contains(.shift) == true { return insertLineBreak(sender) }
    edit(newline(document.text, source), .other)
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
    if r.length == 0, isTable(r.location - 1), let q = map.pieces.first(where: { map.display($0.source.location) == r.location - 1 }) {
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
    if r.length == 0, isTable(r.location), let q = map.pieces.first(where: { map.display($0.source.location) == r.location }) {
      if let change = tableChange(document.parsed, CellPlace(table: q.source.location, row: 0, column: 0), .deleteTable) { document.edit(change, before: place) }
      return
    }
    delete(r.length > 0 ? r : NSRange(location: r.location, length: step(r.location, true) - r.location))
  }
  private func delete(_ r: NSRange, _ kind: EditKind = .delete) {
    guard r.length > 0 else { return }
    let s = map.source(r)
    edit(TextEdit(range: s, text: joins(r) ? "\n" : "", selection: NSRange(location: s.location, length: 0)), kind)
  }
  override func deleteWordBackward(_ sender: Any?) { deleteTo { self.word($0, false) } }
  override func deleteWordForward(_ sender: Any?) { deleteTo { self.word($0, true) } }
  override func deleteToBeginningOfLine(_ sender: Any?) { deleteTo { self.lineEdge($0, false).0 } }
  override func deleteToEndOfLine(_ sender: Any?) { deleteTo { self.lineEdge($0, true).0 } }
  override func deleteToEndOfParagraph(_ sender: Any?) { deleteTo { self.paragraphEdge($0, true) } }
  private func deleteTo(_ to: (Int) -> Int) {
    let r = selectedRange()
    if r.length > 0 { return delete(r) }
    let t = outside(to(r.location))
    delete(NSRange(location: min(t, r.location), length: abs(t - r.location)))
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
  override func moveToEndOfDocumentAndModifySelection(_ s: Any?) { moveBy({ _, _ in self.length }, true, true) }
  override func moveUp(_ s: Any?) { vertical(false, false) }
  override func moveDown(_ s: Any?) { vertical(true, false) }
  override func moveUpAndModifySelection(_ s: Any?) { vertical(false, true) }
  override func moveDownAndModifySelection(_ s: Any?) { vertical(true, true) }

  private func word(_ d: Int, _ forward: Bool) -> Int {
    guard forward ? d < length : d > 0 else { return d }
    let to = outside(textStorage!.nextWord(from: d, forward: forward))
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
  private func visualLine(_ d: Int, upstream: Bool) -> (rect: NSRect, range: NSRange) {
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
      return layout.boundingRect(forGlyphRange: NSRange(location: g, length: 1), in: textContainer!).maxX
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
        let b = layout.boundingRect(forGlyphRange: g, in: textContainer!)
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
    if last.height > 0, q.y >= last.minY { return (length, .downstream) }
    let g = layout.glyphIndex(for: NSPoint(x: max(q.x, 0), y: q.y), in: textContainer!)
    var r = NSRange()
    layout.lineFragmentRect(forGlyphAt: g, effectiveRange: &r)
    var c = layout.characterRange(forGlyphRange: r, actualGlyphRange: nil)
    if c.length > 0, shown.character(at: NSMaxRange(c) - 1) == 10 { c.length -= 1 }
    return nearest(q.x, in: c)
  }

  /// The whole press is followed here, not by the system: nothing shows or hides its marks until the button is up (what is
  /// under the pointer would move away from it), and the ends are never inside hidden marks.
  func settledHit(at point: NSPoint) -> (Int, NSSelectionAffinity)? {
    let hit = place(at: point)
    var source = map.source(hit.0)
    let length = document.text.length
    let cellTable = tables?.active.flatMap { active in map.pieces.first { $0.source.location == active.place.table } }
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
    let down = convert(e.locationInWindow, from: nil)
    let task = isEditable && e.clickCount == 1 && taskHit(down)
    guard let at = settledHit(at: down), let w = window else { return }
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
    let revision = document.revision, gesture = tables?.gestureVersion
    NSEvent.startPeriodicEvents(afterDelay: 0.1, withPeriod: 0.05)
    while let n = w.nextEvent(matching: [.leftMouseDragged, .leftMouseUp, .periodic]) {
      if document.revision != revision || tables?.gestureVersion != gesture { NSEvent.stopPeriodicEvents(); return }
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
    select(from: ends.0, to: ends.1, affinity: ends.0 == ends.1 ? at.1 : .downstream)
  }

  /// A task's box: a click ticks it, the caret stays.
  private func taskHit(_ p: NSPoint) -> Bool {
    let o = textContainerOrigin
    guard length > 0 else { return false }
    let g = layout.glyphIndex(for: NSPoint(x: p.x - o.x, y: p.y - o.y), in: textContainer!)
    let c = layout.characterIndexForGlyph(at: g)
    guard c < length, let box = textStorage!.attribute(.pmAtom, at: c, effectiveRange: nil) as? AtomBox, case .task = box.kind, layout.boundingRect(forGlyphRange: NSRange(location: g, length: 1), in: textContainer!).contains(NSPoint(x: p.x - o.x, y: p.y - o.y)) else { return false }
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
    guard selectedRange().length > 0 else { return }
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
  override func selectAll(_ sender: Any?) {
    endComposing()
    super.selectAll(sender)
  }
  override func paste(_ sender: Any?) {
    guard isEditable else { return }
    guard let t = board.string(forType: .string) else { return }
    endComposing()
    let r = selectedRange(), s = source
    let text = CellText.lines(t)
    let lead = isTable(r.location - 1) && !text.hasPrefix("\n") ? "\n" : "", tail = isTable(NSMaxRange(r)) && !text.hasSuffix("\n") ? "\n" : ""
    edit(TextEdit(range: s, text: lead + text + tail, selection: NSRange(location: s.location + (lead + text).utf16.count, length: 0)), .other)
  }
  override func pasteAsPlainText(_ sender: Any?) { paste(sender) }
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
