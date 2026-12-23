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
    return (a as NSDictionary).isEqual(to: b)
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

extension NSTextView {
  /// What is typed next looks like `plain`, inside bold and the like as the character before; a hidden mark's or an atom's look
  /// must not spread to it.
  func typeLike(_ plain: [NSAttributedString.Key: Any]) {
    var a = plain
    let d = selectedRange().location, s = textStorage!
    if d > 0, d <= s.length, (s.string as NSString).character(at: d - 1) != 10 {
      let near = s.attributes(at: d - 1, effectiveRange: nil)
      if near[.pmHidden] == nil, near[.pmUnit] == nil, near[.attachment] == nil { for k in [NSAttributedString.Key.font, .foregroundColor, .pmPatch, .strikethroughStyle, .strikethroughColor, .underlineStyle, .underlineColor, .obliqueness, .baselineOffset] { a[k] = near[k] } }
    }
    typingAttributes = a
  }
}
