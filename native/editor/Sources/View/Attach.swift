// Pictures and files put into the article: `add` hands them to whoever keeps them (Rust, by the bridge: attachments.rs has the
// rules), what comes back is written where they were put. Rules:
// - Meanwhile the place moves with whatever is written: words typed on after it come after the file. A selection they were to
//   replace is left alone once anything in it changed.
// - What comes back while something is being composed, or while the article is being saved to be left, waits until it isn't.
// - Another article (`Arrivals.clear`, whoever loads it says so): written nowhere.
import AppKit

enum AttachWhat: Equatable {
  case files([URL])
  /// PNG.
  case image(Data)

  /// nil: words, or a picture nothing here can read.
  init?(_ p: Pasted) {
    switch p {
    case .text: return nil
    case .files(let f): self = .files(f)
    case .image(let d, .png): self = .image(d)
    case .image(let d, _):
      guard let png = NSBitmapImageRep(data: d)?.representation(using: .png, properties: [:]) else { return nil }
      self = .image(png)
    }
  }
}
/// native_editor/save.rs `Attached`.
struct AttachedFile: Codable, Equatable { var name: String; var image: Bool }

/// As src/modules/articles/Editor.tsx writes one (bear.ts `fileLabel`, `encodeName`).
func attachedMarkdown(_ f: AttachedFile) -> String {
  let label = f.image ? "!" : ""
  let words = f.image ? "" : f.name.replacingOccurrences(of: "[", with: "［").replacingOccurrences(of: "]", with: "］")
  let address = f.name.unicodeScalars.map { c in
    "%()#?<>".unicodeScalars.contains(c) || c.value <= 0xFFFF && isJSSpace(unichar(c.value)) ? String(c).utf8.map { String(format: "%%%02X", $0) }.joined() : String(c)
  }.joined()
  return "\(label)[\(words)](\(address))"
}

/// `block` on lines of its own in place of `r`, a blank line around it (LiveText.tsx `insertLines`); the caret behind it.
func ownLines(_ s: NSString, _ r: NSRange, _ block: String) -> TextEdit {
  func breaks(_ i: Int) -> Bool { s.character(at: i) == 0x0A }
  let a = r.location, b = NSMaxRange(r)
  let before = a == 0 || breaks(a - 1) ? (a >= 2 && !breaks(a - 2) ? "\n" : "") : "\n\n"
  let after = b >= s.length ? "\n" : breaks(b) ? (b + 1 < s.length && breaks(b + 1) ? "" : "\n") : "\n\n"
  return TextEdit(range: r, text: before + block + after, selection: NSRange(location: a + (before + block).utf16.count, length: 0))
}

/// One view's.
final class Arrivals {
  fileprivate struct Item { var range: NSRange; let cell: CellPlace?; var files: [AttachedFile]? }
  /// By when they were put in.
  fileprivate var items: [Int: Item] = [:]
  fileprivate var last = 0
  fileprivate var was: NSString = ""
  fileprivate var retry: Timer?
  fileprivate unowned let view: EditorView

  fileprivate init(_ view: EditorView) {
    self.view = view
    let changed = view.text.changed
    view.text.changed = { [weak self] in
      changed?()
      self?.follow()
    }
  }
  deinit { retry?.invalidate() }

  var isEmpty: Bool { items.isEmpty }
  func clear() {
    items = [:]
    was = ""
    retry?.invalidate()
  }

  /// The text changed: the places go along.
  private func follow() {
    guard !items.isEmpty else { return }
    let old = was, new = view.document.string as NSString
    was = new
    // where the caret stands is where an edit ends: of several ways to see "aa" become "aaa", the one that was typed
    let place = view.tables.active == nil ? view.text.place : view.tables.cell.place
    let most = min(old.length, new.length - min(new.length, NSMaxRange(place.selection)))
    var b = 0
    while b < most, old.character(at: old.length - 1 - b) == new.character(at: new.length - 1 - b) { b += 1 }
    let a = min(common(old, new).0, min(old.length, new.length) - b), end = old.length - b, by = new.length - old.length
    guard a < end || by != 0 else { return }
    func moved(_ p: Int) -> Int { p <= a ? p : p >= end ? p + by : max(a, min(new.length - b, p + by)) }
    for (k, i) in items {
      let from = moved(i.range.location)
      let touched = a < NSMaxRange(i.range) && end >= i.range.location
      items[k]!.range = NSRange(location: from, length: touched ? 0 : i.range.length)
    }
  }

  fileprivate func arrive() {
    retry?.invalidate()
    guard items.contains(where: { $0.value.files != nil }) else { return }
    guard view.text.isEditable, !view.pending else {
      retry = Timer(timeInterval: 0.2, repeats: false) { [weak self] _ in self?.arrive() }
      RunLoop.main.add(retry!, forMode: .common)
      return
    }
    for k in items.keys.sorted() {
      guard let i = items[k], let files = i.files else { continue }
      items[k] = nil
      if !files.isEmpty { write(files, i, k) }
    }
  }

  private func write(_ files: [AttachedFile], _ i: Item, _ k: Int) {
    let d = view.document, before = view.tables.active == nil ? view.text.place : view.tables.cell.place
    let words = files.map(attachedMarkdown)
    // (what was put in after it at the same place comes behind it)
    let later = items.keys.filter { $0 > k && items[$0]!.range == NSRange(location: i.range.location, length: 0) }
    /// The caret behind it if it still stood there, else where it is.
    func caret(_ range: NSRange, _ by: Int, _ end: Int) -> Place {
      var p = before
      func moved(_ x: Int) -> Int { x >= NSMaxRange(range) ? x + by : min(x, range.location) }
      if p.selection.location == i.range.location, p.cell != nil || i.cell == nil { p.selection = NSRange(location: end, length: 0) }
      else { p.selection = NSRange(location: moved(p.selection.location), length: max(0, moved(NSMaxRange(p.selection)) - moved(p.selection.location))) }
      if let c = p.cell, c.table > range.location { p.cell!.table += by }
      return p
    }
    var end = 0
    if let c = i.cell, let e = cellPut(d.parsed, i.range, c.column, words.joined(separator: " ")) {
      end = e.selection.location
      d.edit(TableChange(pieces: [.init(range: e.range, text: e.text)], place: caret(e.range, e.text.utf16.count - e.range.length, end)), before: before)
    } else {
      // (a cell that can't take it: under its table)
      let p = d.parsed, table = i.cell == nil ? nil : p.lines[p.lineIndex(at: i.range.location)].block.flatMap { p.blocks[$0].kind == .table ? p.blocks[$0].lines.upperBound - 1 : nil }
      let e = ownLines(d.text, table.map { NSRange(location: NSMaxRange(p.lineRange($0)), length: 0) } ?? i.range, words.joined(separator: "\n\n"))
      end = e.selection.location
      d.edit(TableChange(pieces: [.init(range: e.range, text: e.text)], place: caret(e.range, e.text.utf16.count - e.range.length, end)), before: before)
    }
    for k in later { items[k]!.range = NSRange(location: end, length: 0) }
  }
}

/// `put` in the cell `r` is in, instead of `r`; nil: it is in none (any more).
private func cellPut(_ p: ParsedText, _ r: NSRange, _ column: Int, _ put: String) -> TextEdit? {
  let i = p.lineIndex(at: r.location), start = p.starts[i]
  guard let b = p.lines[i].block, p.blocks[b].kind == .table, i != p.blocks[b].lines.lowerBound + 1 else { return nil }
  let line = p.string.substring(with: p.lineRange(i)) as NSString, at = NSRange(location: r.location - start, length: r.length)
  // (where two meet it is the one it was; one the row hasn't got yet is after its last)
  let has = cellSpans(line), within = has.indices.filter { at.location >= has[$0].outer.location && at.location <= NSMaxRange(has[$0].outer) }
  let c = within.contains(column) || column >= has.count && at.location >= (has.last.map { NSMaxRange($0.outer) } ?? 0) ? column : within.first ?? has.count
  let words = CellSpot(line, c).words
  let span = at.location >= words.location && NSMaxRange(at) <= NSMaxRange(words) ? words : NSUnionRange(words, at)
  guard NSMaxRange(span) <= line.length else { return nil }
  let old = CellText(line.substring(with: span)), s = old.words as NSString
  let from = old.display(at.location - span.location), to = max(from, old.display(NSMaxRange(at) - span.location))
  let new = s.replacingCharacters(in: NSRange(location: from, length: to - from), with: put)
  guard let w = cellWrite(line, c, span: span, gone: at, put: put, words: new) else { return nil }
  let now = CellText((line.replacingCharacters(in: w.range, with: w.text) as NSString).substring(with: w.span))
  let end = w.span.location + now.at[min(now.at.count - 1, from + put.utf16.count)]
  return TextEdit(range: NSRange(location: start + w.range.location, length: w.range.length), text: w.text, selection: NSRange(location: start + end, length: 0))
}

private var key = 0
extension EditorView {
  var arrivals: Arrivals {
    if let a = objc_getAssociatedObject(self, &key) as? Arrivals { return a }
    let a = Arrivals(self)
    objc_setAssociatedObject(self, &key, a, .OBJC_ASSOCIATION_RETAIN)
    return a
  }

  /// Pasted or dropped: kept by `attach`, then written in place of the selection (a cell's too), or of `at` in the body.
  func add(_ what: AttachWhat, at: NSRange? = nil) {
    guard let attach, text.isEditable, finish() else { return }
    let place = at.map { Place(selection: $0) } ?? (tables.active == nil ? text.place : tables.cell.place)
    let a = arrivals
    if a.items.isEmpty { a.was = document.string as NSString }
    a.last += 1
    let k = a.last
    a.items[k] = Arrivals.Item(range: place.selection, cell: place.cell)
    attach(what) { [weak a] files in
      guard a?.items[k] != nil else { return }
      a?.items[k]!.files = files
      a?.arrive()
    }
  }
}
