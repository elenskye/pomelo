// What the body and the cell being written do alike with looks and atoms.
import AppKit

extension NSTextStorage {
  /// Give `r` this look, touching only the characters whose look differs. False: nothing did.
  @discardableResult func put(_ a: [NSAttributedString.Key: Any], _ r: NSRange) -> Bool {
    var i = r.location, did = false
    while i < NSMaxRange(r) {
      var e = NSRange()
      let now = attributes(at: i, longestEffectiveRange: &e, in: r)
      if !same(now, a) { setAttributes(a, range: e); did = true }
      i = NSMaxRange(e)
    }
    return did
  }
  private func same(_ a: [NSAttributedString.Key: Any], _ b: [NSAttributedString.Key: Any]) -> Bool {
    var a = a
    // a character the font lacks (an emoji) was given another font by the system, which keeps the one asked for here
    let asked = NSAttributedString.Key("NSOriginalFont")
    if let f = a.removeValue(forKey: asked) { a[.font] = f }
    // (one by one: as two NSDictionaries they take several times as long, and a long cell has thousands of these)
    return a.count == b.count && a.allSatisfy { k, v in b[k].map { let (v, w) = (v as AnyObject, $0 as AnyObject); return v === w || v.isEqual(w) } == true }
  }

  /// The atom around `d` (nil: `d` is a place of its own).
  func unit(around d: Int) -> NSRange? {
    guard d > 0, d < length else { return nil }
    var r = NSRange()
    guard let u = attribute(.pmUnit, at: d, longestEffectiveRange: &r, in: NSRange(location: 0, length: length)) as? Int, r.location < d, (attribute(.pmUnit, at: r.location, effectiveRange: nil) as? Int) == u else { return nil }
    return r
  }
  /// The nearest place that isn't in an atom; `forward`: the one that way.
  func outside(_ d: Int, _ forward: Bool? = nil) -> Int {
    guard let u = unit(around: d) else { return d }
    return forward ?? (d - u.location >= NSMaxRange(u) - d) ? NSMaxRange(u) : u.location
  }
  /// One step from `d`: a whole character (an emoji with its parts), a whole atom.
  func step(_ d: Int, _ forward: Bool) -> Int {
    if forward ? d >= length : d <= 0 { return d }
    let c = (string as NSString).rangeOfComposedCharacterSequence(at: forward ? d : d - 1)
    return outside(forward ? NSMaxRange(c) : c.location, forward)
  }
}

/// What the system types, in whole letters: what sends keys for somebody may cut an emoji in two, one key each. The first half waits
/// for the other only where it was typed; left alone it is a `�`.
struct Halves {
  private var first: unichar?
  /// What the letter is to be written over, when that was said with its first half (as the view counts).
  private var over: NSRange?
  private var spot: (NSRange, CellPlace?, Int)?
  /// Where it is typed now, in the text as it is (`revision`): a half that came anywhere else is forgotten.
  mutating func stand(_ p: Place, _ revision: Int) {
    let now = (p.selection, p.cell, revision)
    if let spot, spot != now { first = nil }
    spot = now
  }
  var waiting: Bool { first != nil }
  /// What came with the half is written (it is set aside meanwhile: writing ends what waits): it waits behind that now.
  mutating func follow(_ p: Place, _ revision: Int) { spot = (p.selection, p.cell, revision) }
  /// It waits no longer. Where to write what stands for it; nil: no half did.
  mutating func end() -> NSRange? {
    defer { (first, over) = (nil, nil) }
    return first.map { _ in over ?? NSRange(location: NSNotFound, length: 0) }
  }
  /// nil: half a letter so far. `r`: where it is to be written (nowhere: at `caret`), then where all of it is.
  mutating func take(_ s: String, _ r: inout NSRange, caret: NSRange) -> String? {
    guard !s.isEmpty else { return s }
    if first != nil {
      if r.location == NSNotFound { r = over ?? r } else if r != over ?? caret { first = nil }
    }
    let n = NSMutableString(string: s)
    if let first { n.insert(String(utf16CodeUnits: [first], count: 1), at: 0) }
    (first, over) = (nil, nil)
    let last = n.character(at: n.length - 1)
    if last & 0xFC00 == 0xD800 { first = last; n.deleteCharacters(in: NSRange(location: n.length - 1, length: 1)) }
    let now = n.length == 0 ? nil : mended(n as String)
    // (behind what goes over a range: the caret may stay elsewhere)
    if first != nil, r.location != NSNotFound { over = now.map { NSRange(location: r.location + $0.utf16.count, length: 0) } ?? r }
    return now
  }
}

extension NSTextView {
  /// Where the system wants to write, as whole letters.
  func whole(_ r: NSRange) -> NSRange { r.location == NSNotFound ? r : (string as NSString).whole(r) }
  /// What it composes, without halves of letters (its look, the underlines, stays).
  func marked(_ s: Any) -> Any {
    guard let given = s as? NSAttributedString else { return mended(s as? String ?? "") }
    let out = NSMutableAttributedString(attributedString: given)
    out.mutableString.setString(mended(given.string))
    return (given.string as NSString).isEqual(to: out.string) ? given : out
  }
  /// What is typed next looks like `plain`, inside bold and the like as the character before; a hidden mark's or an atom's look
  /// must not spread to it.
  func typeLike(_ plain: [NSAttributedString.Key: Any]) {
    var a = plain
    let d = selectedRange().location, s = textStorage!
    if d > 0, d <= s.length, (s.string as NSString).character(at: d - 1) != 10 {
      let near = s.attributes(at: d - 1, effectiveRange: nil)
      if near[.pmHidden] == nil, near[.pmUnit] == nil, near[.attachment] == nil { for k in [NSAttributedString.Key.font, .kern, .foregroundColor, .pmPatch, .strikethroughStyle, .strikethroughColor, .underlineStyle, .underlineColor, .obliqueness, .baselineOffset] { a[k] = near[k] } }
    }
    typingAttributes = a
  }
}
