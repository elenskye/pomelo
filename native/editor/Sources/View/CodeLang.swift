// Which language the next block of code is in (`Format.codeBlock`, ↩ behind a bare fence). Rust keeps it (`articles.codeLang`): told by
// `told`, given back once, when the editor is made (`pomelo_editor_lang`).
import Foundation

/// The language last written on a block's first line, for the next one that names none. Only what is typed there counts, once the
/// caret leaves that line; no language does too, a diagram doesn't.
final class CodeLang {
  private weak var text: EditorTextView?
  var last = "" { didSet { if last.utf16.contains(where: { isJSSpace($0) || $0 == 0x60 }) { last = "" } } }
  /// It is another one now.
  var told: ((String) -> Void)?
  /// The change under way is typed: not pasted, not taken back, not from elsewhere.
  private var typed = false
  /// The line the caret is in, by its start; the language there when it came, or since that was noted (nil: no block began there);
  /// whether none began there when it came.
  private var line: (at: Int, was: String?, new: Bool)?
  /// The text changes: where the caret is isn't known yet.
  private var changing = false

  init(_ t: EditorTextView) { text = t }

  func typing(_ act: () -> Void) {
    let was = typed
    typed = true
    act()
    typed = was
  }
  func change(_ step: TextStep, _ act: () -> Void) {
    changing = true
    act()
    changing = false
    switch step {
    case .edit where typed, .nothing: moved()
    case .edit(let changes, _): beside(changes); moved()
    default: line = here()
    }
  }
  /// Changed, but not by typing (a task's box, the bar, what is dropped): the line has moved along, what was typed in it still counts. If
  /// it is that line that changed, what it says now is how it was found.
  private func beside(_ changes: [Change]) {
    guard var l = line, let p = text?.document.parsed else { return }
    var hit: Int?
    for c in changes {
      let old = c.old.utf16.count, end = c.at + old
      if end < l.at || end == l.at && c.at < l.at || end == l.at && c.new.hasSuffix("\n") { l.at += c.new.utf16.count - old } else { hit = min(hit ?? .max, max(0, c.at - l.at)) }
    }
    line = l
    guard let hit else { return }
    guard l.at <= p.string.length, case let i = p.lineIndex(at: l.at), p.starts[i] == l.at, hit > p.lines[i].length else {
      if let now = here() { line = (now.at, now.was, now.at == l.at ? l.new : now.new) } else { line = nil }
      return
    }
  }
  func moved() {
    guard !changing else { return }
    let now = here()
    if line?.at == now?.at { return }
    left()
    line = now
  }
  /// The caret goes from there, or the keyboard does.
  func left() {
    guard let l = line, let p = text?.document.parsed, l.at <= p.string.length else { return }
    let i = p.lineIndex(at: l.at)
    guard p.starts[i] == l.at, let o = p.opening(i), o.lang != l.was ?? "" else { return }
    line!.was = o.lang
    note(o.lang)
  }
  /// What a block that names none gets: none, where the one there was just taken away.
  var next: String { line?.was?.isEmpty == false ? "" : last }
  /// The block the caret is at the first line of was only begun now.
  var new: Bool { line?.new ?? false }
  private func here() -> (at: Int, was: String?, new: Bool)? {
    guard let t = text, case let c = t.caret, c.cell == nil else { return nil }
    let p = t.document.parsed, i = p.lineIndex(at: c.selection.location)
    let was = p.opening(i)?.lang
    return (p.starts[i], was, was == nil)
  }
  private func note(_ l: String) {
    guard l.lowercased() != "mermaid", l != last else { return }
    last = l
    told?(last)
  }
}
