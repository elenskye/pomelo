// Clicks on what opens something: a web address, `[[…]]`, an attachment, a tag. On the line being written (in a table: in the
// cell being written) only with ⌘, elsewhere at once. A link's address is a pencil: a click on it asks for
// another title or address in a little box beside it (LinkBox.swift), and what comes back is one edit.
import AppKit

/// A target as it is looked up.
func linkKey(_ target: String) -> NSString { trimJSSpace(target) as NSString }

extension ParsedText {
  /// What its `[[…]]` name, each once, in the order they stand (a note set in on a line of its own looks after itself).
  var targets: [String] {
    var out: [String] = [], seen = Set<NSString>()
    func look(_ x: Inline) {
      if case .wiki(let t, _) = x.kind, case let k = linkKey(t), k.length > 0, seen.insert(k).inserted { out.append(k as String) }
      x.children.forEach(look)
    }
    for l in lines { l.inlines.forEach(look) }
    return out
  }
}

/// The mouse from a press on, for who follows it until the button is up. The release may have gone to somebody else (a menu
/// that was open meanwhile): waited for, every key would lie in the queue until the next click, and come out over whatever
/// that selects. So the button itself is asked too, and when it is up and no release comes, that was it: nil.
struct Press {
  static var held = { NSEvent.pressedMouseButtons & 1 != 0 }
  private var up = 0
  mutating func next(_ w: NSWindow) -> NSEvent? {
    while true {
      let n = w.nextEvent(matching: [.leftMouseDragged, .leftMouseUp, .periodic], until: Date(timeIntervalSinceNow: 0.1), inMode: .eventTracking, dequeue: true)
      if let n, n.type != .periodic { up = 0; return n }
      // (its event may still be on the way)
      up = Press.held() ? 0 : up + 1
      if up == 3 { return nil }
      if let n { return n }
    }
  }
}
extension NSEvent {
  /// A press with ⌃ was a right click: `menu(for:)` has shown the menu, and as it gives AppKit none to show, the press comes
  /// after it all the same.
  var askedForMenu: Bool { type == .leftMouseDown && modifierFlags.contains(.control) }
}

/// Followed until the button is up. False: it was dragged, the press selects.
func pressed(_ e: NSEvent, in w: NSWindow?) -> Bool {
  guard let w else { return true }
  var press = Press()
  while let n = press.next(w) {
    if n.type == .leftMouseUp { return true }
    if hypot(n.locationInWindow.x - e.locationInWindow.x, n.locationInWindow.y - e.locationInWindow.y) >= 3 { return false }
  }
  return true
}

extension Drawings {
  func gone(_ t: LinkTarget) -> Bool { if case .wiki(let s) = t { return linked(s)?.gone == true }; return false }
}

extension EditorTextView {
  private func hit(_ p: NSPoint) -> Int? {
    guard let d = layout.character(at: NSPoint(x: p.x - textContainerOrigin.x, y: p.y - textContainerOrigin.y)), d < length else { return nil }
    return d
  }
  func link(at p: NSPoint, command: Bool) -> LinkTarget? {
    // (only read, the press on a table is the text's: `hitTest`)
    if !isEditable, let g = tables?.grids.first(where: { $0.frame.contains(p) }) { return g.link(at: g.convert(p, from: self), command: command) }
    guard let d = hit(p), let l = textStorage!.attribute(.pmLink, at: d, effectiveRange: nil) as? LinkMark else { return nil }
    let t = document.parsed
    if !command, isEditable, window?.firstResponder === self, t.lineIndex(at: map.source(d)) == t.lineIndex(at: map.source(head)) { return nil }
    return l.target
  }
  /// The link whose pencil is there: all of it, in the text.
  func pencil(at p: NSPoint) -> NSRange? {
    guard isEditable, let d = hit(p), (textStorage!.attribute(.pmAtom, at: d, effectiveRange: nil) as? AtomBox)?.kind == .pencil else { return nil }
    return linkRange(document.parsed, map.source(d))
  }
  /// The mouse is on something that a click opens.
  func opens(at p: NSPoint, command: Bool) -> Bool { link(at: p, command: command).map { !drawings.gone($0) } == true || pencil(at: p) != nil || previewHit(p)?.opens != nil }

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

/// The `[words](address)` whose address is at `at`, its words and its address.
func linkAt(_ p: ParsedText, _ at: Int) -> (all: NSRange, words: NSRange, address: NSRange)? {
  let i = p.lineIndex(at: at), start = p.starts[i]
  func there(_ r: NSRange) -> NSRange { NSRange(location: start + r.location, length: r.length) }
  func find(_ x: Inline) -> (all: NSRange, words: NSRange, address: NSRange)? {
    if case .link = x.kind, let a = x.atoms.first(where: { NSLocationInRange(at - start, $0) }) { return (there(x.range), there(x.content), there(a)) }
    return x.children.lazy.compactMap(find).first
  }
  return p.lines[i].inlines.lazy.compactMap(find).first
}
func linkRange(_ p: ParsedText, _ at: Int) -> NSRange? { linkAt(p, at)?.all }

extension EditorView {
  /// The box beside the link's pencil; what it says is written back.
  func askLink(_ link: NSRange) {
    guard text.isEditable, let window, let rect = pencilRect(link).map({ text.convert(window.convertFromScreen($0), from: nil) }) else { return }
    linkBox?.dismiss()
    let c = tables.active.flatMap { NSIntersectionRange(tables.cell.span, link).length > 0 ? $0.place : nil }
    guard finish(), link.length > 1, let l = linkAt(document.parsed, NSMaxRange(link) - 2), l.all == link else { return }
    // (in a cell as it reads there)
    func read(_ r: NSRange) -> String { let s = document.text.substring(with: r); return c == nil ? s : CellText(s).words }
    let was = (title: read(l.words), address: read(l.address)), revision = document.revision
    let box = LinkBox(theme: theme), size = box.fittingSize
    var seen = text.visibleRect.insetBy(dx: 8, dy: 8)
    seen.size.height = min(seen.height, contentView.bounds.maxY - contentInsets.bottom - seen.minY)
    linkBox = box
    for f in [box.title, box.address] { f.editor.board = text.board }
    let under = rect.maxY + 6 + size.height <= seen.maxY
    box.frame = NSRect(x: max(seen.minX, min(rect.midX - size.width / 2, seen.maxX - size.width)), y: max(seen.minY, under ? rect.maxY + 6 : rect.minY - 6 - size.height), width: min(size.width, seen.width), height: size.height)
    text.addSubview(box)
    // (the pencil it belongs to stays)
    if c == nil { text.look(l.address) } else { tables.cell.looking = l.address.location }
    box.open(title: was.title, address: was.address) { [weak self, weak box] new in
      guard let self, let box else { return }
      if box.holdsKeys { box.window?.makeFirstResponder(c != nil && self.tables.active != nil ? self.tables.cell : self.text) }
      if self.linkBox === box { self.linkBox = nil }
      if c != nil { self.tables.cell.looking = nil } else if !self.finding { self.text.look(nil) }
      box.removeFromSuperview()
      if let new, self.document.revision == revision { self.write(l.all, words: l.words, c, was, new) }
    }
  }

  /// No address: only the words are left. No title: the old one stays. Written so that it reads as one link, or not at all.
  private func write(_ link: NSRange, words at: NSRange, _ c: CellPlace?, _ was: (title: String, address: String), _ new: (title: String, address: String)) {
    let p = document.parsed, before = text.caret
    var title = trimJSSpace(new.title), to = trimJSSpace(new.address)
    if title.isEmpty { title = was.title }
    if title == was.title, to == was.address { return }
    if to != was.address, !to.isEmpty {
      if to.lowercased().hasPrefix("www.") { to = "https://" + to }
      // (one with no scheme names an attachment)
      guard let a = address(to) ?? (to.range(of: "^[A-Za-z][A-Za-z0-9+.-]+:", options: .regularExpression) == nil ? encodedAddress(to) : nil) else { return NSSound.beep() }
      to = a
    }
    // (a bracket that would end it early gets a \)
    let shut = title.replacingOccurrences(of: "]", with: "\\]")
    for t in [title, shut, shut.replacingOccurrences(of: "[", with: "\\["), plainWords(title)] {
      let words = to.isEmpty ? t : "[\(t)](\(to))"
      guard let e = c == nil ? TextEdit(range: link, text: words, selection: NSRange(location: link.location, length: words.utf16.count)) : text.cellEdit(words, over: link, in: c!) else { continue }
      guard to.isEmpty || p.isLink(e.selection, after: e.range, e.text) else { continue }
      document.history.cut()
      // (the caret where it was: in the words, else behind the link)
      func there(_ x: Int) -> Int {
        if x <= link.location { return x }
        if x >= NSMaxRange(link) { return x + e.text.utf16.count - e.range.length }
        return to.isEmpty || x > NSMaxRange(at) ? NSMaxRange(e.selection) : min(x, e.selection.location + 1 + t.utf16.count)
      }
      let from = there(before.selection.location)
      document.edit(TextEdit(range: e.range, text: e.text, selection: NSRange(location: from, length: there(NSMaxRange(before.selection)) - from)), .other, before: before, cell: c)
      return document.history.cut()
    }
    NSSound.beep()
  }
}
