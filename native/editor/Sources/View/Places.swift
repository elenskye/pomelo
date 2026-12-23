// Where an article is left, and back there: the caret (a cell's too), what is folded, the first line in the window. Rust keeps
// it (src-tauri/src/native_editor/places.rs) and says whether the text is still the one it was in. Rules:
// - Asking changes nothing: what is being composed stays so, and doesn't count.
// - Putting back never takes the keyboard. First the folds, then the caret, last the scrolling, which waits (`Places.waiting`)
//   until the view has its size: how lines break is the width's. Asked meanwhile, the line waited for is the answer.
// - What isn't drawn yet is lower than it will be: near the end the window may not get as far down as it was. It goes on when
//   drawings come (`Places.short`), unless the caret, the text or the window was moved meanwhile.
// - In another text (`same` false, or not as long) only the caret and the line are tried, as whole characters in it.
import AppKit

/// places.rs `Spot`, whose `updatedAt` is Rust's. Offsets are UTF-16, into the Markdown.
struct Spot: Codable, Equatable {
  struct Cell: Codable, Equatable { var table: Int, row: Int, column: Int }
  var at = 0
  var len = 0
  /// The end that moves is the lower one.
  var back = false
  var cell: Cell?
  /// How far the cell's table is scrolled sideways.
  var x = 0.0
  /// The first line in the window: its first character, and how much of it is scrolled away (0 to 1).
  var top = 0
  var part = 0.0
  /// Where the folded lines start.
  var folds: [Int] = []
  /// How long the text was.
  var chars = 0
}

/// One view's; it lives as long as the view does.
final class Places: NSObject {
  /// To be scrolled to, in this revision of the text.
  var waiting: (spot: Spot, revision: Int)?
  /// As far down as the window got, on its way to `spot`.
  var short: (spot: Spot, revision: Int, place: Place, y: CGFloat)?
  /// The text has stood still for `pause` since it was scrolled.
  var moved: (() -> Void)?
  var pause: TimeInterval = 1
  private var timer: Timer?

  init(_ view: EditorView) {
    super.init()
    view.contentView.postsBoundsChangedNotifications = true
    NotificationCenter.default.addObserver(self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification, object: view.contentView)
  }
  deinit { timer?.invalidate() }

  @objc private func scrolled() {
    guard moved != nil else { return }
    let then = Date(timeIntervalSinceNow: pause)
    if let timer, timer.isValid { timer.fireDate = then; return }
    timer = Timer(fire: then, interval: 0, repeats: false) { [weak self] _ in self?.moved?() }
    RunLoop.main.add(timer!, forMode: .common)
  }
}

private var key = 0
extension EditorView {
  var places: Places {
    if let p = objc_getAssociatedObject(self, &key) as? Places { return p }
    let p = Places(self)
    objc_setAssociatedObject(self, &key, p, .OBJC_ASSOCIATION_RETAIN)
    return p
  }

  func spot() -> Spot {
    let cell = tables.active, p = cell == nil ? text.place : tables.cell.place
    var s = Spot(at: p.selection.location, len: p.selection.length, back: p.backward, folds: folds, chars: document.text.length)
    if let cell {
      s.cell = Spot.Cell(table: cell.place.table, row: cell.place.row, column: cell.place.column)
      s.x = Double(cell.grid.offset)
    }
    if let w = places.waiting, w.revision == document.revision {
      (s.top, s.part) = (w.spot.top, w.spot.part)
      if s.cell != nil { s.x = w.spot.x }
    } else if let w = stillShort {
      (s.top, s.part) = (w.top, w.part)
    } else {
      (s.top, s.part) = text.topLine()
    }
    return s
  }

  /// `laid`: the view has the size it is seen in; else `scrollBack` is to be called when it has.
  func restore(_ spot: Spot, same: Bool = true, laid: Bool = true) {
    let s = document.text, same = same && spot.chars == s.length
    func whole(_ p: Int) -> Int { p <= 0 ? 0 : p >= s.length ? s.length : s.rangeOfComposedCharacterSequence(at: p).location }
    if same { folds = spot.folds }
    let from = whole(spot.at), to = same ? max(from, whole(spot.at &+ spot.len)) : from
    let cell = same ? spot.cell.map { CellPlace(table: $0.table, row: $0.row, column: $0.column) } : nil
    let place = Place(selection: NSRange(location: from, length: to - from), backward: spot.back && to > from, cell: cell)
    tables.quiet = (window?.firstResponder as? NSView)?.isDescendant(of: self) != true
    // (in this text the caret stood exactly there: an edit may have left it in a mark)
    text.go(place, stay: same)
    tables.quiet = false
    var line = spot
    line.top = whole(spot.top)
    places.waiting = (line, document.revision)
    if laid { scrollBack() }
  }

  /// The view has its size: the scrolling that waited for it.
  func scrollBack() {
    guard let w = places.waiting, contentSize.width > 0 else { return }
    places.waiting = nil
    guard w.revision == document.revision else { return }
    tables.active?.grid.scroll(to: CGFloat(w.spot.x))
    scroll(to: w.spot)
  }
  /// The line the window is still on its way to.
  var stillShort: Spot? {
    guard let w = places.short, w.revision == document.revision, w.place == text.place, abs(w.y - contentView.bounds.minY) < 0.5 else { return nil }
    return w.spot
  }
  func scroll(to spot: Spot) {
    let y = text.height(of: spot.top, CGFloat(spot.part))
    text.scroll(NSPoint(x: contentView.bounds.minX, y: y))
    let got = contentView.bounds.minY
    places.short = y - got > 1 ? (spot, document.revision, text.place, got) : nil
  }
}

extension EditorTextView {
  /// The first line in the window: where it starts in the text, how much of it is above the window.
  fileprivate func topLine() -> (at: Int, part: Double) {
    guard let clip = enclosingScrollView?.contentView, let box = textContainer else { return (0, 0) }
    layout.ensureLayout(for: box)
    let y = clip.bounds.minY - textContainerOrigin.y, last = layout.extraLineFragmentRect
    guard y > 0, length > 0 else { return (0, 0) }
    var r = NSRange(), at = document.text.length, line = last
    if last.height == 0 || y < last.minY {
      line = layout.lineFragmentRect(forGlyphAt: layout.glyphIndex(for: NSPoint(x: 0, y: y), in: box), effectiveRange: &r)
      // (hidden marks before the first letter that shows are now of this line, now of the one above, as it was laid out)
      let shown = (r.location..<NSMaxRange(r)).first { layout.propertyForGlyph(at: $0) != .null } ?? r.location
      // (while composing the view has letters the text hasn't)
      at = min(at, map.source(layout.characterIndexForGlyph(at: shown)))
    }
    return (at, line.height > 0 ? Double(min(1, max(0, (y - line.minY) / line.height))) : 0)
  }
  /// The other way: how far down that is.
  fileprivate func height(of at: Int, _ part: CGFloat) -> CGFloat {
    guard at > 0 || part > 0, length > 0, let box = textContainer else { return 0 }
    layout.ensureLayout(for: box)
    let d = map.display(at), last = layout.extraLineFragmentRect
    // (a mark that showed then, a hit in its block: hidden now it may be of the line above, what shows after it is where it was)
    var g = layout.glyphIndexForCharacter(at: min(d, length - 1))
    while g + 1 < layout.numberOfGlyphs, layout.propertyForGlyph(at: g) == .null { g += 1 }
    let line = d >= length && last.height > 0 ? last : layout.lineFragmentRect(forGlyphAt: g, effectiveRange: nil)
    return textContainerOrigin.y + line.minY + min(1, max(0, part)) * line.height
  }
}
