// ⌘V, ⇧⌥⌘V: what the clipboard holds as Markdown (Document/Paste.swift), written where the caret is, one step, the caret
// behind it; a block that lands among words gets lines of its own. A web address over selected words makes them a link; files
// and pictures without words go to `EditorView.add`.
import AppKit

/// What can be pasted, or dropped.
let takenTypes: [NSPasteboard.PasteboardType] = [.fileURL, .html, .rtfd, .rtf, .string] + ["public.png", "com.compuserve.gif", "public.jpeg", "public.heic", "public.tiff"].map { NSPasteboard.PasteboardType($0) }

extension Line {
  /// Where its words begin, behind a list's or a heading's mark.
  var head: Int { if case .list(let l) = kind { return l.body }; return marks.first.map(NSMaxRange) ?? 0 }
}
extension ParsedText {
  /// What `r` is in, a cell's words being words like others. (Before a block's first fence and behind its last is outside of it.)
  func into(_ r: NSRange) -> PasteInto {
    let i = lineIndex(at: r.location), at = r.location - starts[i], l = lines[i]
    if let b = l.block.map({ blocks[$0].lines }), at == 0 && i == b.lowerBound || at == l.length && i == b.upperBound - 1 && (l.kind == .fence || l.kind == .math && previewLines(self, i) != nil) { return .body }
    switch l.kind {
    case .fence, .code: return .code
    case .math: return .formula
    default: break
    }
    func inside(_ x: Inline) -> Bool {
      switch x.kind {
      case .code, .math: return at >= x.content.location && at + r.length <= NSMaxRange(x.content)
      default: return x.children.contains(where: inside)
      }
    }
    if l.inlines.contains(where: inside) { return .inlineCode }
    return .body
  }

  /// The words of `r` made a link to the address on the clipboard. nil: there is none, or a link there would take something
  /// else apart (a mark's half, a link's words).
  func linked(_ r: NSRange, to board: NSPasteboard) -> String? {
    guard r.length > 0, let url = board.string(forType: .string) else { return nil }
    let over = string.substring(with: r), words = trimJSSpace(over)
    guard same(copied(r, self), over), let out = PomeloEditor.linked(url, over: over) else { return nil }
    let from = r.location + (over as NSString).range(of: words).location
    return isLink(NSRange(location: from, length: words.utf16.count + out.utf16.count - over.utf16.count), after: r, out) ? out : nil
  }
  /// Whether `text` written over `r` needs a line of its own: what it begins with is one only at a line's start, what it ends
  /// with takes no words behind it (a list's last item and a quote do).
  func apart(_ text: String, _ r: NSRange) -> (before: Bool, behind: Bool) {
    let q = ParsedText(text), a = lineIndex(at: r.location), b = lineIndex(at: NSMaxRange(r))
    func words(_ from: Int, _ to: Int) -> Bool { !string.substring(with: NSRange(location: from, length: to - from)).allSatisfy(\.isWhitespace) }
    let first = q.lines[0], last = q.lines[q.lines.count - 1]
    func block(_ l: Line) -> Bool { switch l.kind { case .blank, .paragraph, .image, .embed: return false; default: return true } }
    let heads = block(first) || first.quote != nil || first.callout != nil
    var tails = block(last)
    switch last.kind { case .list, .footnote: tails = false; default: break }
    return (heads && words(starts[a] + min(lines[a].head, r.location - starts[a]), r.location), tails && words(NSMaxRange(r), starts[b] + lines[b].length))
  }
  /// With `r` written as `out`, `link` is one, all of it.
  func isLink(_ link: NSRange, after r: NSRange, _ out: String) -> Bool {
    var q = self
    _ = q.replace(r, with: out)
    let i = q.lineIndex(at: link.location), want = NSRange(location: link.location - q.starts[i], length: link.length)
    func find(_ x: Inline) -> Bool { if case .link = x.kind, x.range == want { return true }; return x.children.contains(where: find) }
    return q.lines[i].inlines.contains(where: find)
  }
}

extension EditorTextView {
  func paste(from board: NSPasteboard, plain: Bool) {
    guard isEditable else { return }
    endComposing()
    guard !pending else { return }
    let s = source, p = document.parsed, into = p.into(s)
    if !plain, into == .body, let l = p.linked(s, to: board) { return edit(TextEdit(range: s, text: l, selection: NSRange(location: s.location + l.utf16.count, length: 0)), .other) }
    guard let what = pasted(from: board, plain: plain || into.plain) else { return }
    if let a = AttachWhat(what) { editor?.add(a); return }
    let text = pasteText(what, into: into)
    guard !text.isEmpty else { return }
    // (a list where an item's words begin goes on from that item)
    var over = s
    let i = p.lineIndex(at: s.location)
    if !plain, into == .body, s.location == p.starts[i] + p.lines[i].head, case .list(let l) = p.lines[i].kind, l.indent == 0, p.lines[i].quote == nil, case .list = ParsedText(text).lines[0].kind {
      over = NSRange(location: p.starts[i], length: NSMaxRange(s) - p.starts[i])
    }
    // (one line of plain text goes in as it is written)
    let own = !plain && into == .body && (text.contains("\n") || board.string(forType: .string).map(cleaned) != text) ? p.apart(text, over) : (false, false)
    let r = selectedRange(), lead = (own.0 || isTable(r.location - 1)) && !text.hasPrefix("\n") ? "\n" : "", tail = (own.1 || isTable(NSMaxRange(r))) && !text.hasSuffix("\n") ? "\n" : ""
    edit(TextEdit(range: over, text: lead + text + tail, selection: NSRange(location: over.location + (lead + text).utf16.count, length: 0)), .other)
  }
}
extension NSTextView {
  /// (the body's, a cell's, the find bar's)
  var editor: EditorView? { sequence(first: superview, next: { $0?.superview }).lazy.compactMap { $0 as? EditorView }.first }
}

extension CellTextView {
  func paste(from board: NSPasteboard, plain: Bool) {
    guard isEditable, endComposing(), let c = at else { return }
    let was = place, p = document.parsed, all = tables?.picked != nil
    let into: PasteInto = !all && p.into(was.selection) == .inlineCode ? .inlineCode : .cell
    let words: String
    if !plain, !all, into == .cell, let l = p.linked(was.selection, to: board) { words = CellText(l).words } else {
      guard let what = pasted(from: board, plain: plain || into.plain) else { return }
      if let a = AttachWhat(what) { editor?.add(a); return }
      // (plain: the letters as they are)
      if case .text(let s) = what, plain, into == .cell { words = s } else {
        let text = pasteText(what, into: into)
        words = into == .cell ? CellText(text).words : text
      }
    }
    guard !words.isEmpty else { return }
    document.history.cut()
    insertText(words, replacementRange: NSRange(location: NSNotFound, length: 0))
    if pending { takeBack(c, was) }
    document.history.cut()
  }
}
