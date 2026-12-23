// Clicks on what opens something: a web address, `[[…]]`, an attachment, a tag. On the line being written (in a table: in the
// cell being written) only with ⌘, elsewhere at once. A link's address is a pencil: the page asks for a new one where it stands.
import AppKit

/// Followed until the button is up. False: it was dragged, the press selects.
func pressed(_ e: NSEvent, in w: NSWindow?) -> Bool {
  guard let w else { return true }
  while let n = w.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
    if n.type == .leftMouseUp { return true }
    if hypot(n.locationInWindow.x - e.locationInWindow.x, n.locationInWindow.y - e.locationInWindow.y) >= 3 { return false }
  }
  return true
}

extension EditorTextView {
  private func hit(_ p: NSPoint) -> Int? {
    guard let d = layout.character(at: NSPoint(x: p.x - textContainerOrigin.x, y: p.y - textContainerOrigin.y)), d < length else { return nil }
    return d
  }
  func link(at p: NSPoint, command: Bool) -> LinkTarget? {
    guard let d = hit(p), let l = textStorage!.attribute(.pmLink, at: d, effectiveRange: nil) as? LinkMark else { return nil }
    let t = document.parsed
    if !command, isEditable, window?.firstResponder === self, t.lineIndex(at: map.source(d)) == t.lineIndex(at: map.source(head)) { return nil }
    return l.target
  }
  /// The link whose pencil is there: all of it, in the text.
  func pencil(at p: NSPoint) -> NSRange? {
    guard let d = hit(p), (textStorage!.attribute(.pmAtom, at: d, effectiveRange: nil) as? AtomBox)?.kind == .pencil else { return nil }
    return linkRange(document.parsed, map.source(d))
  }
  /// The mouse is on something that a click opens.
  func opens(at p: NSPoint, command: Bool) -> Bool { link(at: p, command: command) != nil || pencil(at: p) != nil || previewHit(p)?.opens != nil }

  func clickLink(_ p: NSPoint, _ e: NSEvent? = nil, command: Bool = false) -> Bool {
    let target = link(at: p, command: command || e?.modifierFlags.contains(.command) == true), pencil = editLink == nil || !isEditable ? nil : pencil(at: p)
    guard target != nil || pencil != nil, e.map({ pressed($0, in: window) }) ?? true else { return false }
    if let pencil { editLink?(pencil) } else if let target { opened?(target) }
    return true
  }
  /// Where a pencil is drawn, in the view.
  func pencilFrame(_ link: NSRange) -> NSRect? {
    var out: NSRect?
    textStorage!.enumerateAttribute(.pmAtom, in: map.display(link)) { v, r, stop in
      guard (v as? AtomBox)?.kind == .pencil else { return }
      let g = layout.glyphRange(forCharacterRange: NSRange(location: r.location, length: 1), actualCharacterRange: nil)
      out = layout.box(of: g).offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
      stop.pointee = true
    }
    return out
  }
}

/// The `[words](address)` whose address is at `at`.
func linkRange(_ p: ParsedText, _ at: Int) -> NSRange? {
  let i = p.lineIndex(at: at), start = p.starts[i]
  func find(_ x: Inline) -> NSRange? {
    if case .link = x.kind, x.atoms.contains(where: { NSLocationInRange(at - start, $0) }) { return NSRange(location: start + x.range.location, length: x.range.length) }
    return x.children.lazy.compactMap(find).first
  }
  return p.lines[i].inlines.lazy.compactMap(find).first
}
