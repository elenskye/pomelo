// TextKit 1's layout manager with two things of our own: characters marked hidden make no glyphs (width truly nothing;
// lines without height would put the caret and the candidates where nothing shows), and an atom's first character takes a box's width and is drawn as what it means.
import AppKit

final class EditorLayout: NSLayoutManager, NSLayoutManagerDelegate {
  var theme = Theme()
  var drawings: Drawings?
  /// The body's (a cell has nothing drawn over its text).
  weak var view: EditorTextView?

  override init() {
    super.init()
    delegate = self
    allowsNonContiguousLayout = false
  }
  required init?(coder: NSCoder) { fatalError() }

  // MARK: all of it, always
  // Laid out in one go TextKit sets every line under a change anew whenever it moved; allowed holes, it moves them. So holes
  // are allowed once the body's characters change. But what TextKit says of places under a hole is a guess, and nobody may see
  // one: whoever asks anything about glyphs or places has all of it filled first (every question the class has: AppKit's text
  // view asks them too), and the view is not made as high as a guess. The answers are then those of a layout made from nothing
  // (SpeedTests). A new width takes the leave back, all of it is new then.

  /// Something changed since all of it was laid out: there may be holes.
  private var open = false
  /// TextKit is taking a change in, or filling already: no layout may begin.
  private var busy = false
  /// The height the view has yet to come down to.
  private var low: CGFloat?
  private var soon = false
  /// A cell's (`view` is the body's). Every change sets all of it: a formula or code over several lines of it hides the breaks
  /// in there, and TextKit begins a row at each when it sets only some of the lines, none when it sets them all. The table was a
  /// row too high.
  var cell = false
  /// To the text view there never are any holes: it would scroll by other rules.
  override var allowsNonContiguousLayout: Bool { get { false } set { super.allowsNonContiguousLayout = newValue } }

  override func processEditing(for s: NSTextStorage, edited: NSTextStorageEditActions, range: NSRange, changeInLength by: Int, invalidatedRange: NSRange) {
    let was = busy
    busy = true
    // (not while lines are still to be laid for a new width: TextKit cuts one in two there. All of them come anew then)
    if let view, super.allowsNonContiguousLayout || edited.contains(.editedCharacters) && super.firstUnlaidCharacterIndex() >= s.length - by {
      (open, allowsNonContiguousLayout, view.isVerticallyResizable) = (true, true, false)
      later()
    }
    let from = cell ? 0 : clean(invalidatedRange.location, s.string as NSString, s.length - by), to = cell ? s.length : NSMaxRange(invalidatedRange)
    super.processEditing(for: s, edited: edited, range: range, changeInLength: by, invalidatedRange: NSRange(location: from, length: to - from))
    busy = was
  }
  /// From where on to set anew for a change at `at`, when the text was `old` long. TextKit goes back to the start of the row
  /// over the change's, but by characters: a row that begins with a hidden one it takes for beginning at the last letter of the
  /// row over it, and that letter gets into the wrong row. And now and then a letter stands elsewhere than in a paragraph set
  /// from its start, the less wide the more often, however the row begins. So from the paragraph's start; where that is far,
  /// a few rows up, from one under a row that begins with something seen (all of 20 000 characters would be felt at every key).
  private func clean(_ at: Int, _ words: NSString, _ old: Int) -> Int {
    let head = words.paragraphRange(for: NSRange(location: min(at, words.length), length: 0)).location
    // (nothing to go by where rows are still to be set: the glyphs there are of other words)
    guard at - head > 2000, at <= old, super.firstUnlaidCharacterIndex() >= old else { return head }
    var from = at, row = NSRange(), up = 4
    super.lineFragmentRect(forGlyphAt: super.glyphIndexForCharacter(at: min(at, old - 1)), effectiveRange: &row, withoutAdditionalLayout: true)
    while row.location > 0 {
      super.lineFragmentRect(forGlyphAt: row.location - 1, effectiveRange: &row, withoutAdditionalLayout: true)
      if super.characterIndexForGlyph(at: row.location) <= head { return head }
      if super.propertyForGlyph(at: row.location) != .null { up -= 1 }
      if up == 0 { return from }
      guard let seen = (row.location..<NSMaxRange(row)).first(where: { super.propertyForGlyph(at: $0) != .null }) else { continue }
      from = super.characterIndexForGlyph(at: seen)
    }
    return head
  }
  /// The empty last line as the line it is in the text. (TextKit makes it, and the caret in it, like what is typed where the
  /// caret stands, or like the line over it: as high as a heading, and as far to the left.)
  override func setExtraLineFragmentRect(_ r: NSRect, usedRect u: NSRect, textContainer box: NSTextContainer) {
    if cell, r.height > 0 {
      // (TextKit has one behind a formula that hides a break too, and at 20 pt makes it a point higher than a line)
      if let s = textStorage, s.length > 0, !s.mutableString.hasSuffix("\n") { return super.setExtraLineFragmentRect(.zero, usedRect: .zero, textContainer: box) }
      let high = theme.lineHeight()
      return super.setExtraLineFragmentRect(NSRect(x: r.minX, y: r.minY, width: r.width, height: high), usedRect: NSRect(x: u.minX, y: r.minY, width: u.width, height: high), textContainer: box)
    }
    guard r.height > 0, let last = lastLine() else { return super.setExtraLineFragmentRect(r, usedRect: u, textContainer: box) }
    // (the room under it is the line's, as TextKit has it for one with letters)
    super.setExtraLineFragmentRect(NSRect(x: r.minX, y: r.minY, width: r.width, height: last.height), usedRect: NSRect(x: r.minX + last.x, y: r.minY, width: 0, height: last.height), textContainer: box)
  }
  private func lastLine() -> (x: CGFloat, height: CGFloat)? {
    (lastLook()?[.paragraphStyle] as? NSParagraphStyle).map { ($0.firstLineHeadIndent, $0.paragraphSpacingBefore + $0.maximumLineHeight + $0.paragraphSpacing) }
  }
  /// Where the text's last line stands if it has no letters to stand on: it is empty, or of nothing but hidden marks (a shut ```:
  /// TextKit makes no room for it).
  private func lastRow() -> NSRect? {
    let r = extraLineFragmentRect
    if r.height > 0 { return r }
    guard let p = view?.document.parsed, numberOfGlyphs > 0, let high = lastLine()?.height else { return nil }
    var g = NSRange()
    let above = lineFragmentRect(forGlyphAt: numberOfGlyphs - 1, effectiveRange: &g)
    return characterIndexForGlyph(at: g.location) < p.starts[p.starts.count - 1] ? NSRect(x: 0, y: above.maxY, width: above.width, height: high) : nil
  }
  private func lastLook() -> [NSAttributedString.Key: Any]? {
    guard let view else { return nil }
    // (a line break that was just typed isn't in `parsed` yet, and the last line there is the one before it: under code there
    // is more code, under all else the body. Without one it is the last line itself, of nothing but hidden marks: a shut ```)
    let p = view.document.parsed, line = p.lines[p.lines.count - 1]
    let known = line.length == 0 || line.kind == .code || textStorage?.mutableString.hasSuffix("\n") != true
    return known ? view.styler.baseAttributes(p, p.lines.count - 1, own: true) : view.styler.baseAttributes(ParsedText(""), 0, own: true)
  }
  private func fill() {
    // (in the middle of an edit the glyphs are still those of the words before it)
    guard open, !busy, let view, let box = textContainers.first, textStorage?.editedMask.isEmpty == true else { return }
    busy = true
    super.ensureLayout(for: box)
    let high = reach + view.textContainerInset.height * 2
    (busy, open) = (false, false)
    view.isVerticallyResizable = true
    if high >= view.frame.height { return fit(high) }
    // (one step can be several changes, a table closed and open again: lower in between, the window would be moved up. So only
    // when all of it is asked for, or nothing goes on any more)
    low = high
    later()
  }
  /// When nothing goes on any more: nobody may ever ask after what the system wrote or a picture that came.
  private func later() {
    if soon { return }
    soon = true
    RunLoop.main.perform(inModes: [.common]) { [weak self] in
      self?.soon = false
      self?.settle()
    }
  }
  private func settle() {
    fill()
    if let low { fit(low) }
  }
  private func fit(_ high: CGFloat) {
    low = nil
    if let view { view.setConstrainedFrameSize(NSSize(width: view.frame.width, height: high)) }
  }
  /// No holes from here on, before the width changes: the text view compares where things were with where they are.
  func close() {
    guard super.allowsNonContiguousLayout, let box = textContainers.first else { return }
    settle()
    allowsNonContiguousLayout = false
    super.ensureLayout(for: box)
  }
  /// How far down the words go, as TextKit has it for a layout in one go. (After holes it leaves out what is used under a line's
  /// own box, the room over a heading: only the last few lines can reach furthest.)
  var reach: CGFloat {
    var most = extraLineFragmentRect.height > 0 ? extraLineFragmentRect.maxY : 0, g = numberOfGlyphs
    while g > 0 {
      var r = NSRange()
      let f = lineFragmentRect(forGlyphAt: g - 1, effectiveRange: &r)
      if f.maxY + theme.lineHeight() * 2 < most { break }
      most = max(most, f.maxY, lineFragmentUsedRect(forGlyphAt: g - 1, effectiveRange: nil).maxY)
      g = r.location
    }
    return most
  }
  /// Without any text nothing says that the empty line looks otherwise now.
  func lookAgain() { if textStorage?.length == 0, let box = textContainers.first { textContainerChangedGeometry(box) } }
  override func textContainerChangedGeometry(_ box: NSTextContainer) {
    if let view, super.allowsNonContiguousLayout { (open, low, allowsNonContiguousLayout, view.isVerticallyResizable) = (false, nil, false, true) }
    super.textContainerChangedGeometry(box)
  }
  override func ensureLayout(for box: NSTextContainer) {
    if !busy { settle() }
    super.ensureLayout(for: box)
    // (asked for in one go it makes the view short of `reach` too, and the window doesn't get to the end)
    guard !busy, let view, view.isVerticallyResizable, textStorage?.editedMask.isEmpty == true else { return }
    let high = reach + view.textContainerInset.height * 2
    if high > view.frame.height + 0.5 { fit(high) }
  }
  /// (TextKit's own height is short of `reach` after holes, and stays so when there may be none any more)
  override func usedRect(for box: NSTextContainer) -> NSRect {
    fill()
    var r = super.usedRect(for: box)
    if !busy, view != nil, super.allowsNonContiguousLayout || super.firstUnlaidCharacterIndex() >= textStorage?.length ?? 0 { r.size.height = reach - r.minY }
    return r
  }
  override func ensureLayout(forCharacterRange r: NSRange) { fill(); super.ensureLayout(forCharacterRange: r) }
  override func ensureLayout(forGlyphRange r: NSRange) { fill(); super.ensureLayout(forGlyphRange: r) }
  override func ensureLayout(forBoundingRect r: NSRect, in box: NSTextContainer) { fill(); super.ensureLayout(forBoundingRect: r, in: box) }
  @discardableResult override func lineFragmentRect(forGlyphAt g: Int, effectiveRange r: NSRangePointer?) -> NSRect { fill(); return super.lineFragmentRect(forGlyphAt: g, effectiveRange: r) }
  override func glyphIndex(for p: NSPoint, in box: NSTextContainer, fractionOfDistanceThroughGlyph f: UnsafeMutablePointer<CGFloat>?) -> Int { fill(); return super.glyphIndex(for: p, in: box, fractionOfDistanceThroughGlyph: f) }
  override func characterIndex(for p: NSPoint, in box: NSTextContainer, fractionOfDistanceBetweenInsertionPoints f: UnsafeMutablePointer<CGFloat>?) -> Int { fill(); return super.characterIndex(for: p, in: box, fractionOfDistanceBetweenInsertionPoints: f) }
  /// (Allowed holes TextKit asks this while it fills them, for what is in the window, to scroll there itself after the next
  /// change: nothing. Where the view stands is EditorTextView's to say.)
  override func glyphRange(forBoundingRect r: NSRect, in box: NSTextContainer) -> NSRange {
    if busy { return NSRange() }
    fill()
    return super.glyphRange(forBoundingRect: r, in: box)
  }
  override func boundingRect(forGlyphRange g: NSRange, in box: NSTextContainer) -> NSRect { fill(); return super.boundingRect(forGlyphRange: g, in: box) }
  override var hasNonContiguousLayout: Bool { fill(); return super.hasNonContiguousLayout }
  override var extraLineFragmentRect: NSRect { fill(); return super.extraLineFragmentRect }
  override var extraLineFragmentUsedRect: NSRect { fill(); return super.extraLineFragmentUsedRect }
  override var extraLineFragmentTextContainer: NSTextContainer? { fill(); return super.extraLineFragmentTextContainer }
  override var numberOfGlyphs: Int { fill(); return super.numberOfGlyphs }
  override func getFirstUnlaidCharacterIndex(_ c: UnsafeMutablePointer<Int>?, glyphIndex g: UnsafeMutablePointer<Int>?) { fill(); super.getFirstUnlaidCharacterIndex(c, glyphIndex: g) }
  override func firstUnlaidCharacterIndex() -> Int { fill(); return super.firstUnlaidCharacterIndex() }
  override func firstUnlaidGlyphIndex() -> Int { fill(); return super.firstUnlaidGlyphIndex() }
  override func lineFragmentRect(forGlyphAt g: Int, effectiveRange r: NSRangePointer?, withoutAdditionalLayout w: Bool) -> NSRect { fill(); return super.lineFragmentRect(forGlyphAt: g, effectiveRange: r, withoutAdditionalLayout: w) }
  override func lineFragmentUsedRect(forGlyphAt g: Int, effectiveRange r: NSRangePointer?) -> NSRect { fill(); return super.lineFragmentUsedRect(forGlyphAt: g, effectiveRange: r) }
  override func lineFragmentUsedRect(forGlyphAt g: Int, effectiveRange r: NSRangePointer?, withoutAdditionalLayout w: Bool) -> NSRect { fill(); return super.lineFragmentUsedRect(forGlyphAt: g, effectiveRange: r, withoutAdditionalLayout: w) }
  override func textContainer(forGlyphAt g: Int, effectiveRange r: NSRangePointer?) -> NSTextContainer? { fill(); return super.textContainer(forGlyphAt: g, effectiveRange: r) }
  override func textContainer(forGlyphAt g: Int, effectiveRange r: NSRangePointer?, withoutAdditionalLayout w: Bool) -> NSTextContainer? { fill(); return super.textContainer(forGlyphAt: g, effectiveRange: r, withoutAdditionalLayout: w) }
  override func location(forGlyphAt g: Int) -> NSPoint { fill(); return super.location(forGlyphAt: g) }
  override func glyphRange(for box: NSTextContainer) -> NSRange { fill(); return super.glyphRange(for: box) }
  override func glyphRange(forBoundingRectWithoutAdditionalLayout r: NSRect, in box: NSTextContainer) -> NSRange { fill(); return super.glyphRange(forBoundingRectWithoutAdditionalLayout: r, in: box) }
  override func glyphIndex(for p: NSPoint, in box: NSTextContainer) -> Int { fill(); return super.glyphIndex(for: p, in: box) }
  override func fractionOfDistanceThroughGlyph(for p: NSPoint, in box: NSTextContainer) -> CGFloat { fill(); return super.fractionOfDistanceThroughGlyph(for: p, in: box) }
  override func getLineFragmentInsertionPoints(forCharacterAt i: Int, alternatePositions a: Bool, inDisplayOrder d: Bool, positions p: UnsafeMutablePointer<CGFloat>?, characterIndexes c: UnsafeMutablePointer<Int>?) -> Int { fill(); return super.getLineFragmentInsertionPoints(forCharacterAt: i, alternatePositions: a, inDisplayOrder: d, positions: p, characterIndexes: c) }
  override func rectArray(forCharacterRange r: NSRange, withinSelectedCharacterRange s: NSRange, in box: NSTextContainer, rectCount n: UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<NSRect>? { fill(); return super.rectArray(forCharacterRange: r, withinSelectedCharacterRange: s, in: box, rectCount: n) }
  override func rectArray(forGlyphRange r: NSRange, withinSelectedGlyphRange s: NSRange, in box: NSTextContainer, rectCount n: UnsafeMutablePointer<Int>) -> UnsafeMutablePointer<NSRect>? { fill(); return super.rectArray(forGlyphRange: r, withinSelectedGlyphRange: s, in: box, rectCount: n) }
  override func enumerateEnclosingRects(forGlyphRange r: NSRange, withinSelectedGlyphRange s: NSRange, in box: NSTextContainer, using f: @escaping (NSRect, UnsafeMutablePointer<ObjCBool>) -> Void) { fill(); super.enumerateEnclosingRects(forGlyphRange: r, withinSelectedGlyphRange: s, in: box, using: f) }
  override func glyphRange(forCharacterRange r: NSRange, actualCharacterRange a: NSRangePointer?) -> NSRange { fill(); return super.glyphRange(forCharacterRange: r, actualCharacterRange: a) }
  override func characterRange(forGlyphRange r: NSRange, actualGlyphRange a: NSRangePointer?) -> NSRange { fill(); return super.characterRange(forGlyphRange: r, actualGlyphRange: a) }
  override func glyphIndexForCharacter(at i: Int) -> Int { fill(); return super.glyphIndexForCharacter(at: i) }
  override func characterIndexForGlyph(at g: Int) -> Int { fill(); return super.characterIndexForGlyph(at: g) }
  override func isValidGlyphIndex(_ g: Int) -> Bool { fill(); return super.isValidGlyphIndex(g) }
  override func cgGlyph(at g: Int) -> CGGlyph { fill(); return super.cgGlyph(at: g) }
  override func cgGlyph(at g: Int, isValidIndex v: UnsafeMutablePointer<ObjCBool>?) -> CGGlyph { fill(); return super.cgGlyph(at: g, isValidIndex: v) }
  override func propertyForGlyph(at g: Int) -> NSLayoutManager.GlyphProperty { fill(); return super.propertyForGlyph(at: g) }
  override func getGlyphs(in r: NSRange, glyphs g: UnsafeMutablePointer<CGGlyph>?, properties p: UnsafeMutablePointer<NSLayoutManager.GlyphProperty>?, characterIndexes c: UnsafeMutablePointer<Int>?, bidiLevels b: UnsafeMutablePointer<UInt8>?) -> Int { fill(); return super.getGlyphs(in: r, glyphs: g, properties: p, characterIndexes: c, bidiLevels: b) }
  override func notShownAttribute(forGlyphAt g: Int) -> Bool { fill(); return super.notShownAttribute(forGlyphAt: g) }
  override func drawsOutsideLineFragment(forGlyphAt g: Int) -> Bool { fill(); return super.drawsOutsideLineFragment(forGlyphAt: g) }
  override func attachmentSize(forGlyphAt g: Int) -> NSSize { fill(); return super.attachmentSize(forGlyphAt: g) }
  override func truncatedGlyphRange(inLineFragmentForGlyphAt g: Int) -> NSRange { fill(); return super.truncatedGlyphRange(inLineFragmentForGlyphAt: g) }
  override func range(ofNominallySpacedGlyphsContaining g: Int) -> NSRange { fill(); return super.range(ofNominallySpacedGlyphsContaining: g) }
  override func invalidateDisplay(forCharacterRange r: NSRange) { fill(); super.invalidateDisplay(forCharacterRange: r) }
  override func invalidateDisplay(forGlyphRange r: NSRange) { fill(); super.invalidateDisplay(forGlyphRange: r) }
  override func enumerateLineFragments(forGlyphRange g: NSRange, using f: @escaping (NSRect, NSRect, NSTextContainer, NSRange, UnsafeMutablePointer<ObjCBool>) -> Void) { fill(); super.enumerateLineFragments(forGlyphRange: g, using: f) }

  func layoutManager(_ lm: NSLayoutManager, shouldGenerateGlyphs glyphs: UnsafePointer<CGGlyph>, properties props: UnsafePointer<NSLayoutManager.GlyphProperty>, characterIndexes idx: UnsafePointer<Int>, font: NSFont, forGlyphRange range: NSRange) -> Int {
    guard let text = textStorage, range.length > 0 else { return 0 }
    var out: [NSLayoutManager.GlyphProperty]?
    var i = 0
    // TextKit makes them some thousand characters at a time, and where it stops between the two halves of an emoji or a rare
    // character neither half gets a glyph: it is gone. The first half gets the one of both, the other has none as always.
    let last = range.length - 1, whole = pair(text, idx[last], font)
    if whole != nil { out = Array(UnsafeBufferPointer(start: props, count: range.length)); out![last] = [] }
    while i < range.length {
      var run = NSRange()
      let a = text.attributes(at: idx[i], effectiveRange: &run)
      let hidden = a[.pmHidden] != nil
      let atom = a[.pmAtom] != nil
      let from = i
      while i < range.length, idx[i] < NSMaxRange(run) { i += 1 }
      guard hidden || atom else { continue }
      if out == nil { out = Array(UnsafeBufferPointer(start: props, count: range.length)) }
      for k in from..<i { out![k] = atom ? .controlCharacter : .null }
    }
    guard let out else { return 0 }
    var made = Array(UnsafeBufferPointer(start: glyphs, count: range.length))
    if let whole { made[last] = whole }
    lm.setGlyphs(made, properties: out, characterIndexes: idx, font: font, forGlyphRange: range)
    return range.length
  }
  /// The glyph of the character whose first half is at `i`.
  private func pair(_ text: NSTextStorage, _ i: Int, _ font: NSFont) -> CGGlyph? {
    let s = text.mutableString
    guard i + 1 < s.length, UTF16.isLeadSurrogate(s.character(at: i)) else { return nil }
    var halves = [s.character(at: i), s.character(at: i + 1)], made: [CGGlyph] = [0, 0]
    return CTFontGetGlyphsForCharacters(font, &halves, &made, 2) && made[0] != 0 ? made[0] : nil
  }

  func layoutManager(_ lm: NSLayoutManager, shouldUse action: NSLayoutManager.ControlCharacterAction, forControlCharacterAt i: Int) -> NSLayoutManager.ControlCharacterAction {
    textStorage?.attribute(.pmAtom, at: i, effectiveRange: nil) != nil ? .whitespace : action
  }
  func layoutManager(_ lm: NSLayoutManager, boundingBoxForControlGlyphAt glyph: Int, for container: NSTextContainer, proposedLineFragment rect: NSRect, glyphPosition: NSPoint, characterIndex i: Int) -> NSRect {
    guard let box = textStorage?.attribute(.pmAtom, at: i, effectiveRange: nil) as? AtomBox else { return .zero }
    return NSRect(x: glyphPosition.x, y: glyphPosition.y, width: box.width, height: rect.height)
  }

  /// Fixed line heights put the words at the bottom of the line: the baseline goes up so they stand in the middle, further
  /// where a box in the line is taller. The room over and under a paragraph is given here too: left to TextKit it comes and
  /// goes with whether the first character is hidden, and is missing under a last line without a break.
  func layoutManager(_ lm: NSLayoutManager, shouldSetLineFragmentRect rect: UnsafeMutablePointer<NSRect>, lineFragmentUsedRect used: UnsafeMutablePointer<NSRect>, baselineOffset: UnsafeMutablePointer<CGFloat>, in container: NSTextContainer, forGlyphRange range: NSRange) -> Bool {
    guard let text = textStorage, text.length > 0 else { return false }
    let chars = characterRange(forGlyphRange: range, actualGlyphRange: nil)
    let i = min(chars.location, text.length - 1)
    let held = text.attribute(.attachment, at: i, effectiveRange: nil)
    if let room = held as? Room, room.kind == .preview {
      rect.pointee.size.height = room.size.height
      used.pointee.size.height = room.size.height
      baselineOffset.pointee = room.size.height
      return true
    }
    if text.attribute(.pmGone, at: i, effectiveRange: nil) != nil {
      rect.pointee.size.height = 0
      used.pointee.size.height = 0
      baselineOffset.pointee = 0
      return true
    }
    guard held == nil, let q = stands(chars, text) else { return false }
    used.pointee.size.height = q.before + q.over + q.under
    rect.pointee.size.height = used.pointee.height + q.after
    // (the view ends where what is used does)
    if NSMaxRange(chars) >= text.length { used.pointee.size.height += q.after }
    baselineOffset.pointee = q.before + q.over
    return true
  }
  /// A row's rooms: over its line, from there to the baseline, from that to the line's end, under it; the font its line goes by.
  private func stands(_ chars: NSRange, _ text: NSTextStorage) -> (before: CGFloat, over: CGFloat, under: CGFloat, after: CGFloat, font: NSFont)? {
    let i = min(chars.location, text.length - 1)
    guard let s = text.attribute(.paragraphStyle, at: i, effectiveRange: nil) as? NSParagraphStyle, s.maximumLineHeight > 0, let f = text.attribute(.pmLine, at: i, effectiveRange: nil) as? NSFont else { return nil }
    var over = Self.over(s, f), under = s.maximumLineHeight - over
    text.enumerateAttribute(.pmAtom, in: chars) { v, _, _ in
      if let b = v as? AtomBox, b.rise + b.drop > 0 { (over, under) = (max(over, b.rise.rounded(.up)), max(under, b.drop.rounded(.up))) }
    }
    let (starts, ends) = edges(chars, text)
    return (starts ? s.paragraphSpacingBefore : 0, over, under, ends ? s.paragraphSpacing : 0, f)
  }
  /// From a line's top to its baseline.
  private static func over(_ s: NSParagraphStyle, _ f: NSFont) -> CGFloat { (s.maximumLineHeight - (f.ascender - f.descender)) / 2 + f.ascender }
  /// The plain letters of the row at `y`, where the caret at `d` is: their size and where they stand, in the container. nil: it is a block's (a table), or not set
  /// by us.
  func letters(at y: CGFloat, _ d: Int) -> (size: CGFloat, baseline: CGFloat)? {
    guard let text = textStorage, let box = textContainers.first else { return nil }
    let last = extraLineFragmentRect
    if text.length == 0 || last.height > 0 && y >= last.minY {
      guard let a = cell ? TableGrid.attributes(theme, head: false) : lastLook(), let s = a[.paragraphStyle] as? NSParagraphStyle, let f = a[.pmLine] as? NSFont else { return nil }
      return (f.pointSize, last.minY + s.paragraphSpacingBefore + Self.over(s, f))
    }
    // (its own row or, at a row's end, the one before; by the place alone TextKit now and then has the next one)
    var row = NSRange(), rect = NSRect.zero
    func holds(_ i: Int) -> Bool { i >= 0 && i < text.length && { rect = lineFragmentRect(forGlyphAt: glyphIndexForCharacter(at: i), effectiveRange: &row); return rect.minY <= y && y < rect.maxY }() }
    if !holds(d), !holds(d - 1) { rect = lineFragmentRect(forGlyphAt: glyphIndex(for: NSPoint(x: 0, y: y), in: box), effectiveRange: &row) }
    let chars = characterRange(forGlyphRange: row, actualGlyphRange: nil), i = min(chars.location, text.length - 1)
    guard rect.height > 0, text.attribute(.attachment, at: i, effectiveRange: nil) == nil, let q = stands(chars, text) else { return nil }
    return (q.font.pointSize, rect.minY + q.before + q.over)
  }
  /// Whether a row is its paragraph's first, its last. (Hidden characters at either end, the break after them, those after
  /// that, may or may not be in the range.)
  private func edges(_ chars: NSRange, _ text: NSTextStorage) -> (Bool, Bool) {
    let words = text.string as NSString, n = words.length, i = min(chars.location, n - 1)
    func head(_ d: Int) -> Bool { d == 0 || words.character(at: d - 1) == 10 }
    var start = i, end = NSMaxRange(chars)
    while start > 0, !head(start), text.attribute(.pmHidden, at: start - 1, effectiveRange: nil) != nil { start -= 1 }
    while end < n, !head(end), text.attribute(.pmHidden, at: end, effectiveRange: nil) != nil { end += 1 }
    return (head(start), end >= n || (i...end).reversed().contains { words.character(at: $0) == 10 })
  }

  // MARK: drawing

  override func drawBackground(forGlyphRange range: NSRange, at origin: NSPoint) {
    drawBands(range, origin)
    drawPatches(range, origin)
    super.drawBackground(forGlyphRange: range, at: origin)
    view?.drawPreviews(characterRange(forGlyphRange: range, actualGlyphRange: nil))
    view?.drawFolds(range)
  }

  /// One shape for the rows of a block that are drawn: round only where the block begins and ends.
  private func drawBands(_ range: NSRange, _ origin: NSPoint) {
    guard let text = textStorage, text.length > 0, let box = textContainers.first else { return }
    let left = origin.x + theme.gutter, width = box.size.width - theme.gutter
    var group: (kind: Band.Kind, top: Bool, y: CGFloat, end: CGFloat)?
    func close(_ bottom: Bool) {
      guard let g = group else { return }
      group = nil
      let r = NSRect(x: left, y: g.y, width: width, height: g.end - g.y), bar = NSRect(x: left, y: g.y, width: 3, height: g.end - g.y)
      switch g.kind {
      case .quote: theme.pen.withAlphaComponent(0.35).setFill(); bar.fill()
      case .callout(let k):
        guard let c = theme.callouts[k] else { return }
        c.tint.setFill()
        round(r, tl: 0, tr: g.top ? 10 : 0, bl: 0, br: bottom ? 10 : 0).fill()
        c.bar.setFill()
        bar.fill()
      case .code:
        theme.code.withAlphaComponent(0.75).setFill()
        round(r, tl: g.top ? 10 : 0, tr: g.top ? 10 : 0, bl: bottom ? 10 : 0, br: bottom ? 10 : 0).fill()
      case .rule: break
      }
    }
    var icons: [(NSPoint, Theme.Callout)] = []
    enumerateLineFragments(forGlyphRange: range) { rect, _, _, g, _ in
      let chars = self.characterRange(forGlyphRange: g, actualGlyphRange: nil), i = min(chars.location, text.length - 1)
      guard rect.height > 0, let b = text.attribute(.pmBand, at: i, effectiveRange: nil) as? Band else { return close(false) }
      let (first, last) = self.edges(chars, text), y = origin.y + rect.minY, style = text.attribute(.paragraphStyle, at: i, effectiveRange: nil) as? NSParagraphStyle
      if case .rule(let from) = b.kind {
        close(false)
        let mid = y + (style?.maximumLineHeight ?? rect.height) / 2, l = NSBezierPath()
        l.lineWidth = 1.5
        l.setLineDash([4, 3], count: 2, phase: 0)
        l.move(to: NSPoint(x: left + from, y: mid)); l.line(to: NSPoint(x: left + width, y: mid))
        self.theme.pen.withAlphaComponent(0.45).setStroke()
        return l.stroke()
      }
      if group.map({ $0.kind != b.kind || first && b.top }) ?? true { close(false); group = (b.kind, first && b.top, y, y) }
      group!.end = origin.y + rect.maxY - (last ? b.below : 0)
      if first, b.top, case .callout(let k) = b.kind, let c = self.theme.callouts[k], let style { icons.append((NSPoint(x: left + self.theme.quote, y: y + style.paragraphSpacingBefore + style.maximumLineHeight / 2), c)) }
      if last, b.bottom { close(true) }
    }
    let look = text.mutableString.hasSuffix("\n") ? lastLook() : text.attributes(at: text.length - 1, effectiveRange: nil)
    if NSMaxRange(range) >= numberOfGlyphs, let b = look?[.pmBand] as? Band, let r = lastRow() {
      if group.map({ $0.kind != b.kind }) ?? true { close(false); group = (b.kind, b.top, origin.y + r.minY, 0) }
      group!.end = origin.y + r.maxY - b.below
      close(b.bottom)
    }
    close(false)
    let em = theme.size * 1.2
    for (p, c) in icons {
      guard let k = calloutKey(c), case .picture(let q)? = drawings?.get(k) else { continue }
      q.image.draw(in: NSRect(x: p.x, y: p.y - em / 2, width: em, height: em), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
    }
  }
  func calloutKey(_ c: Theme.Callout) -> RenderKey? {
    drawings.map { RenderKey(kind: .mark("icons/\(c.icon)"), source: "", size: theme.size, width: 0, dark: $0.dark, colour: $0.css(c.bar)) }
  }
  private func round(_ r: NSRect, tl: CGFloat, tr: CGFloat, bl: CGFloat, br: CGFloat) -> NSBezierPath {
    let p = NSBezierPath()
    // (the view is flipped: minY is the top)
    p.move(to: NSPoint(x: r.minX + tl, y: r.minY))
    p.line(to: NSPoint(x: r.maxX - tr, y: r.minY))
    if tr > 0 { p.appendArc(from: NSPoint(x: r.maxX, y: r.minY), to: NSPoint(x: r.maxX, y: r.minY + tr), radius: tr) }
    p.line(to: NSPoint(x: r.maxX, y: r.maxY - br))
    if br > 0 { p.appendArc(from: NSPoint(x: r.maxX, y: r.maxY), to: NSPoint(x: r.maxX - br, y: r.maxY), radius: br) }
    p.line(to: NSPoint(x: r.minX + bl, y: r.maxY))
    if bl > 0 { p.appendArc(from: NSPoint(x: r.minX, y: r.maxY), to: NSPoint(x: r.minX, y: r.maxY - bl), radius: bl) }
    p.line(to: NSPoint(x: r.minX, y: r.minY + tl))
    if tl > 0 { p.appendArc(from: NSPoint(x: r.minX, y: r.minY), to: NSPoint(x: r.minX + tl, y: r.minY), radius: tl) }
    p.close()
    return p
  }

  private func drawPatches(_ range: NSRange, _ origin: NSPoint) {
    guard let text = textStorage else { return }
    text.enumerateAttribute(.pmPatch, in: characterRange(forGlyphRange: range, actualGlyphRange: nil)) { v, r, _ in
      guard let patch = v as? Patch, let f = text.attribute(.pmLine, at: r.location, effectiveRange: nil) as? NSFont else { return }
      patch.colour.setFill()
      let g = glyphRange(forCharacterRange: r, actualCharacterRange: nil)
      enumerateLineFragments(forGlyphRange: g) { rect, _, _, row, _ in
        let part = NSIntersectionRange(g, row)
        guard part.length > 0, rect.height > 0 else { return }
        let b = self.box(of: part), base = origin.y + rect.minY + self.location(forGlyphAt: row.location).y
        // (a raised character says where it is itself: the row's baseline is its first glyph's)
        let top = base - f.ascender, tall = f.ascender - f.descender
        let r = NSRect(x: origin.x + b.minX, y: top + tall * patch.from, width: b.width, height: tall * (patch.to - patch.from))
        NSBezierPath(roundedRect: r, xRadius: min(patch.radius, r.width / 2), yRadius: patch.radius).fill()
      }
    }
  }
  /// Where glyphs are drawn, in the container. (The system gives a hidden mark the width of the character behind it, and that
  /// character none.)
  func box(of g: NSRange) -> NSRect {
    guard let box = textContainers.first, g.length > 0, NSMaxRange(g) <= numberOfGlyphs else { return .zero }
    var row = NSRange()
    let line = lineFragmentRect(forGlyphAt: g.location, effectiveRange: &row)
    guard NSMaxRange(g) <= NSMaxRange(row) else { return boundingRect(forGlyphRange: g, in: box) }
    let a = line.minX + location(forGlyphAt: g.location).x
    let b = NSMaxRange(g) < NSMaxRange(row) ? line.minX + location(forGlyphAt: NSMaxRange(g)).x : lineFragmentUsedRect(forGlyphAt: g.location, effectiveRange: nil).maxX
    return NSRect(x: min(a, b), y: line.minY, width: abs(b - a), height: line.height)
  }
  /// The character drawn at a point of the container; nil: nothing there.
  func character(at p: NSPoint) -> Int? {
    guard let box = textContainers.first, numberOfGlyphs > 0 else { return nil }
    let g = glyphIndex(for: p, in: box)
    guard self.box(of: NSRange(location: g, length: 1)).contains(p) else { return nil }
    return characterIndexForGlyph(at: g)
  }

  override func drawGlyphs(forGlyphRange range: NSRange, at origin: NSPoint) {
    super.drawGlyphs(forGlyphRange: range, at: origin)
    guard let text = textStorage else { return }
    text.enumerateAttribute(.pmAtom, in: characterRange(forGlyphRange: range, actualGlyphRange: nil)) { v, r, _ in
      guard let box = v as? AtomBox else { return }
      let g = glyphIndexForCharacter(at: r.location)
      let line = lineFragmentRect(forGlyphAt: g, effectiveRange: nil)
      let at = location(forGlyphAt: g)
      let font = text.attribute(.font, at: r.location, effectiveRange: nil) as? NSFont ?? theme.body()
      // `at.y` is the baseline in the line; the words' middle is about 0.36 em above it
      draw(box, NSRect(x: origin.x + line.minX + at.x, y: origin.y + line.minY + at.y, width: box.width, height: 0), font)
    }
  }

  private func draw(_ box: AtomBox, _ r: NSRect, _ font: NSFont) {
    let size = theme.size
    let mid = r.minY - font.pointSize * 0.36
    func words(_ s: String, _ f: NSFont, _ c: NSColor, right: CGFloat, baseline: CGFloat) {
      let a: [NSAttributedString.Key: Any] = [.font: f, .foregroundColor: c]
      let w = (s as NSString).size(withAttributes: a).width
      (s as NSString).draw(at: NSPoint(x: right - w, y: baseline - f.ascender), withAttributes: a)
    }
    switch box.kind {
    case .heading(let n):
      // a long line, two short ones and the number
      let w = size * 1.05, h = size * 0.66
      let x = r.maxX - size * 0.55 - w, y = mid - h / 2
      theme.muted.withAlphaComponent(0.8).setFill()
      for (dy, k) in [(CGFloat(0), CGFloat(1)), (h * 0.58 - 1, 0.38), (h - 2, 0.38)] { NSRect(x: x, y: y + dy, width: w * k, height: 2).fill() }
      words("\(n)", theme.body(size * 0.66, bold: true), theme.link, right: r.maxX - size * 0.55, baseline: y + h + 1)
    case .bullet:
      let d = size * 0.36
      theme.pen.withAlphaComponent(0.8).setFill()
      NSBezierPath(ovalIn: NSRect(x: r.maxX - size * 0.98, y: mid - d / 2, width: d, height: d)).fill()
    case .number(let s):
      words(s, theme.body(), theme.pen, right: r.maxX - size * 0.4, baseline: r.minY)
    case .task(let done):
      let b = NSRect(x: r.maxX - size * 1.4, y: mid - size / 2, width: size, height: size).insetBy(dx: 0.8, dy: 0.8)
      let p = NSBezierPath(roundedRect: b, xRadius: size * 0.28, yRadius: size * 0.28)
      p.lineWidth = 1.6
      if done { theme.marker.setFill(); p.fill() }
      theme.pen.setStroke()
      p.stroke()
      if done {
        let c = NSBezierPath()
        c.lineWidth = size * 0.13
        c.move(to: NSPoint(x: b.minX + b.width * 0.24, y: b.minY + b.height * 0.52))
        c.line(to: NSPoint(x: b.minX + b.width * 0.43, y: b.minY + b.height * 0.72))
        c.line(to: NSPoint(x: b.minX + b.width * 0.77, y: b.minY + b.height * 0.3))
        theme.text.setStroke()
        c.stroke()
      }
    case .drawn(let key):
      if case .picture(let p)? = drawings?.get(key) {
        p.image.draw(in: NSRect(x: r.minX, y: r.minY - box.rise, width: r.width - box.gap, height: box.rise + box.drop), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
      } else if case .math = key.kind {
        theme.code.setFill()
        NSBezierPath(roundedRect: NSRect(x: r.minX + 1, y: mid - size * 0.55, width: r.width - 2, height: size * 1.1), xRadius: 4, yRadius: 4).fill()
      }
    case .file(let name):
      drawings?.draw(name, theme, NSRect(x: r.minX, y: r.minY - box.rise + box.drop, width: r.width, height: box.rise - box.drop))
    case .space: break
    case .clip: ("📎" as NSString).draw(at: NSPoint(x: r.minX, y: r.minY - font.ascender), withAttributes: [.font: theme.body()])
    case .pencil:
      if let i = NSImage(systemSymbolName: "pencil", accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: size * 0.72, weight: .medium).applying(.init(paletteColors: [theme.link]))) {
        i.draw(in: NSRect(x: r.minX + (r.width - i.size.width) / 2, y: mid - i.size.height / 2, width: i.size.width, height: i.size.height), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
      }
    }
  }
}
