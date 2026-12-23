// ⌘V, ⇧⌥⌘V: what the clipboard holds as Markdown (Document/Paste.swift), written where the caret is, one step, the caret
// behind it. A web address over selected words makes them a link; files and pictures without words go to `EditorView.attach`.
import AppKit

/// What can be pasted, or dropped.
let takenTypes: [NSPasteboard.PasteboardType] = [.fileURL, .html, .rtfd, .rtf, .string] + ["public.png", "com.compuserve.gif", "public.jpeg", "public.heic", "public.tiff"].map { NSPasteboard.PasteboardType($0) }

extension Pasted {
  var attachment: AttachWhat? {
    switch self {
    case .text: return nil
    case .files(let u): return .files(u)
    case .image(let d, _): return .image(d)
    }
  }
}

extension ParsedText {
  /// What `r` is in, a cell's words being words like others. (Before a block's first fence and behind its last is outside of it.)
  func into(_ r: NSRange) -> PasteInto {
    let i = lineIndex(at: r.location), at = r.location - starts[i], l = lines[i]
    if let b = l.block.map({ blocks[$0].lines }), at == 0 && i == b.lowerBound || at == l.length && i == b.upperBound - 1 && l.kind == .fence { return .body }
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
    return isLink(NSRange(location: from, length: words.utf16.count), out.utf16.count - over.utf16.count, after: r, out) ? out : nil
  }
  /// With `r` written as `out`, `link` grown by `by` is a link and nothing but one.
  func isLink(_ link: NSRange, _ by: Int, after r: NSRange, _ out: String) -> Bool {
    var q = self
    _ = q.replace(r, with: out)
    let i = q.lineIndex(at: link.location), want = NSRange(location: link.location - q.starts[i], length: link.length + by)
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
    if let a = what.attachment { return attach(a) }
    let text = pasteText(what, into: into)
    guard !text.isEmpty else { return }
    let r = selectedRange(), lead = isTable(r.location - 1) && !text.hasPrefix("\n") ? "\n" : "", tail = isTable(NSMaxRange(r)) && !text.hasSuffix("\n") ? "\n" : ""
    edit(TextEdit(range: s, text: lead + text + tail, selection: NSRange(location: s.location + (lead + text).utf16.count, length: 0)), .other)
  }
  func attach(_ what: AttachWhat) {
    guard let e = enclosingScrollView as? EditorView else { return }
    e.attach?(what) { [weak e] in e?.insert($0) }
  }
}

extension CellTextView {
  func paste(from board: NSPasteboard, plain: Bool) {
    guard isEditable, endComposing(), let c = at else { return }
    let was = place, p = document.parsed, all = tables?.picked != nil
    let into: PasteInto = !all && p.into(was.selection) == .inlineCode ? .inlineCode : .cell
    let words: String
    if !plain, !all, into == .cell, let l = p.linked(was.selection, to: board) { words = CellText(l).words } else {
      guard let what = pasted(from: board, plain: plain || into.plain) else { return }
      if let a = what.attachment { tables?.body.attach(a); return }
      let text = pasteText(what, into: into)
      words = into == .cell ? CellText(text).words : text
    }
    guard !words.isEmpty else { return }
    document.history.cut()
    insertText(words, replacementRange: NSRange(location: NSNotFound, length: 0))
    if pending { takeBack(c, was) }
    document.history.cut()
  }
}
