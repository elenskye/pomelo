// The format bar's, the menus' and the keys' formats, done where the caret is: in the body, or in the cell being written. One
// step of the history each; the keyboard stays where it is. What is written: Document/Formats.swift.
import AppKit

extension EditorView: FormatTarget {
  /// Nothing is done when it can't be, when it is only read, when cells are picked. A link the caret is in is asked about instead.
  func format(_ f: Format) {
    guard text.isEditable, finish(), tables.picked == nil else { return }
    linkBox?.dismiss()
    let at = text.caret
    if f == .link, at.selection.length == 0, let l = link(at) { return askLink(l) }
    if at.cell == nil { text.unfoldAcross(at.selection) }
    // (one just typed in the line the caret is in)
    text.lang.left()
    guard let c = formatting(document.parsed, at, f, lang: text.lang.last) else { return }
    document.history.cut()
    // (in a table no list is touched)
    if c.place.cell != nil || c.pieces.isEmpty { document.edit(c, before: at) } else { document.edit(c.pieces, selection: c.place.selection, before: at) }
    document.history.cut()
  }
  /// For what shows it (a menu's row, the bar's button).
  func canFormat(_ f: Format) -> Bool { text.isEditable && tables.picked == nil && formattable(document.parsed, text.caret, f) }
  func isOn(_ f: Format) -> Bool { tables.picked == nil && formatted(document.parsed, text.caret, f) }

  private func link(_ at: Place) -> NSRange? {
    let p = document.parsed, i = p.lineIndex(at: at.selection.location), x = at.selection.location - p.starts[i]
    func find(_ xs: [Inline]) -> NSRange? {
      for q in xs where q.range.location < x && x < NSMaxRange(q.range) {
        if case .link = q.kind { return NSRange(location: p.starts[i] + q.range.location, length: q.range.length) }
        return find(q.children)
      }
      return nil
    }
    return find(p.lines[i].inlines)
  }

  /// The key's format; digits by the key: ⌥ makes other letters of them.
  func formatKey(_ e: NSEvent) -> Format? {
    switch (e.charactersIgnoringModifiers?.lowercased(), e.modifierFlags.intersection([.command, .shift, .option, .control])) {
    case ("b", .command): return .bold
    case ("i", .command): return .italic
    case ("u", .command): return .underline
    case ("e", [.command, .shift]): return .strike
    case ("h", [.command, .shift]): return .highlight("")
    case ("c", [.command, .shift]): return .code
    case ("k", [.command, .shift]): return .link
    case ("l", [.command, .shift]): return .task
    case ("t", [.command, .option]): return .table
    case (_, [.command, .option]): return [29, 18, 19, 20, 21, 23, 22].firstIndex(of: e.keyCode).map { .heading($0) }
    default: return nil
    }
  }
}
