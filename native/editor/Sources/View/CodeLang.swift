// Which language the next block of code is in (`Format.codeBlock`, ↩ behind a bare fence). The page keeps it (`articles.codeLang`):
// told by `told`, given back by `code` (Does.swift) when an article opens.
import Foundation

/// The language last written on a block's first line, for the next one that names none. Only what is typed there counts, once the
/// caret leaves that line; no language does too, a diagram doesn't.
final class CodeLang {
  private weak var text: EditorTextView?
  var last = "" { didSet { if last.contains(where: { $0.isWhitespace || $0 == "`" }) { last = "" } } }
  /// It is another one now.
  var told: ((String) -> Void)?
  /// The change under way is typed: not pasted, not taken back, not from elsewhere.
  private var typed = false
  /// The line the caret is in, by its start, and the language there when it came (nil: no block began there).
  private var line: (at: Int, was: String?)?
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
    default: line = here()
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
  private func here() -> (at: Int, was: String?)? {
    guard let t = text, case let c = t.caret, c.cell == nil else { return nil }
    let p = t.document.parsed, i = p.lineIndex(at: c.selection.location)
    return (p.starts[i], p.opening(i)?.lang)
  }
  private func note(_ l: String) {
    guard l.lowercased() != "mermaid", l != last else { return }
    last = l
    told?(last)
  }
}
