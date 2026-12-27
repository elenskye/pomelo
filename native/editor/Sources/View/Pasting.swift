// ⌘V, ⇧⌥⌘V: what the clipboard holds as Markdown (Document/Paste.swift), written where the caret is, one step, the caret
// behind it; a block that lands among words gets lines of its own. A web address over selected words makes them a link; files
// and pictures without words go to `EditorView.add`.
import AppKit

/// What can be pasted, or dropped.
let takenTypes: [NSPasteboard.PasteboardType] = [.fileURL, .html, .rtfd, .rtf, .string] + ["public.png", "com.compuserve.gif", "public.jpeg", "public.heic", "public.tiff"].map { NSPasteboard.PasteboardType($0) }

extension Line {
  /// Nothing but a mark, or a table's: with words on it it is none any more.
  var bare: Bool { switch kind { case .rule, .fence, .math, .image, .embed, .tableRow, .tableRule: return true; default: return false } }
}
/// What is written over `over`; `part` of it is what was brought.
struct Placed {
  var over: NSRange, text: String, part: NSRange
  var caret: NSRange { NSRange(location: over.location + NSMaxRange(part), length: 0) }
}
extension ParsedText {
  /// The lines of code `r` is in, without the fences; nil: it is in none, or there is nothing between them.
  func code(around r: NSRange) -> NSRange? {
    let b = lines[lineIndex(at: r.location)].block
    guard let b, lines[lineIndex(at: NSMaxRange(r))].block == b, case .fence = blocks[b].kind, into(NSRange(location: r.location, length: 0)) == .code, into(NSRange(location: NSMaxRange(r), length: 0)) == .code else { return nil }
    let all = blocks[b].lines, last = all.upperBound - (all.count > 1 && lines[all.upperBound - 1].kind == .fence ? 2 : 1)
    guard last > all.lowerBound else { return nil }
    let from = starts[all.lowerBound + 1], to = NSMaxRange(lineRange(last))
    return to > from ? NSRange(location: from, length: to - from) : nil
  }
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
  /// Where line `i`'s words begin, behind all its marks.
  func head(_ i: Int) -> Int {
    let l = lines[i]
    if l.bare { return l.length }
    if case .list(let m) = l.kind { return m.body }
    var at = max(l.quote.map(NSMaxRange) ?? 0, l.callout.map(NSMaxRange) ?? 0, l.marks.first.map(NSMaxRange) ?? 0)
    while at > 0, at < l.length, [9, 32].contains(string.character(at: starts[i] + at)) { at += 1 }
    return at
  }
  /// `text` written over `r` of the body so that nothing else is lost, neither words nor marks: what is written over what,
  /// and which part of that is `text` (or what goes on from an item), the caret behind it. `beside`: a table is there, before
  /// `r` or behind it. Rules:
  /// - A list where an empty item's words would begin goes on from that item: a `-` is its to replace, a number and a box stay.
  /// - A block between a line's marks and its words goes above that line; among words it gets lines of its own (a list's last
  ///   item and a quote take the words behind them).
  /// - No line of several joins one that begins with marks, or is nothing else.
  /// - `asIs` (one line of plain text): it goes in as it is written, but for the first and beside a fence.
  func pasting(_ text: String, over r: NSRange, asIs: Bool, beside: (before: Bool, behind: Bool)) -> Placed {
    let q = ParsedText(text), a = lineIndex(at: r.location), b = lineIndex(at: NSMaxRange(r)), start = starts[a], at = r.location - start, end = max(NSMaxRange(r), tail(b)?.location ?? starts[b] + lines[b].length)
    func words(_ from: Int, _ to: Int) -> Bool { !string.substring(with: NSRange(location: from, length: to - from)).allSatisfy(\.isWhitespace) }
    func own(_ l: Line) -> Bool { switch l.kind { case .blank, .paragraph, .image, .embed: return false; default: return true } }
    func block(_ l: Line) -> Bool { own(l) || l.quote != nil }
    // (with words on it all that follows would be code)
    func fence(_ i: Int, _ x: Int) -> Bool { (lines[i].kind == .fence || lines[i].kind == .math) && lines[i].block.map { blocks[$0].lines.count > 1 } == true && (x > starts[i] || words(x, starts[i] + lines[i].length)) }
    let first = q.lines[0], last = q.lines[q.lines.count - 1], rest = words(NSMaxRange(r), end), its = q.lines.contains(where: block)
    var over = r, out = text, lead = beside.before, tail = beside.behind, behind = ""
    if at == head(a), !rest, case .list(let mine) = lines[a].kind, case .list(let new) = first.kind, first.quote == nil {
      // (its lines stand where the item's do: in the quote, as deep)
      out = text.replacingOccurrences(of: "\n", with: "\n" + string.substring(with: NSRange(location: start, length: mine.marker.location)))
      if mine.number == nil, mine.task == nil { over = NSRange(location: start + mine.marker.location, length: NSMaxRange(r) - start - mine.marker.location) }
      else { out = (out as NSString).substring(from: mine.task == nil ? NSMaxRange(new.space) : new.body) }
    } else if fence(a, r.location) || fence(b, NSMaxRange(r)) || !asIs && (its || q.lines.count > 1) {
      if its, at > 0, at <= head(a), rest, a == b || NSMaxRange(r) - starts[b] >= head(b) {
        // (nothing of the line is written anew without need: it stays folded)
        over = NSRange(location: start, length: r.length == 0 ? 0 : NSMaxRange(r) - start)
        (tail, behind) = (true, r.length == 0 ? "" : string.substring(with: NSRange(location: start, length: at)))
      } else {
        lead = lead || (block(first) || lines[a].bare) && words(start, r.location)
        var tails = own(last)
        switch last.kind { case .list, .footnote: tails = false; default: break }
        tail = tail || rest && (tails || NSMaxRange(r) - starts[b] < head(b))
      }
    }
    /// With so many more line breaks before it and behind it.
    func whole(_ x: (Int, Int)) -> (String, NSRange) {
      let ahead = (lead && !out.hasPrefix("\n") ? "\n" : "") + String(repeating: "\n", count: x.0)
      return (ahead + out + (tail && !out.hasSuffix("\n") ? "\n" : "") + String(repeating: "\n", count: x.1) + behind, NSRange(location: ahead.utf16.count, length: out.utf16.count))
    }
    var (all, part) = whole((0, 0))
    // (two tables would be one)
    func tables(_ p: ParsedText) -> Int { p.blocks.reduce(0) { $1.kind == .table ? $0 + 1 : $0 } }
    func tables(with x: String) -> Int { var p = self; _ = p.replace(over, with: x); return tables(p) }
    if tables(q) > 0 {
      let want = tables(with: behind) + tables(q)
      if tables(with: all) < want, let x = [(1, 0), (0, 1), (1, 1)].lazy.map(whole).first(where: { tables(with: $0.0) >= want }) { (all, part) = x }
    }
    return Placed(over: over, text: all, part: part)
  }
  /// (see `pasting`; `plain`: the letters as they are)
  func placed(_ text: String, over r: NSRange, asIs: Bool, plain: Bool, beside: (before: Bool, behind: Bool)) -> Placed {
    if !plain { return pasting(text, over: r, asIs: asIs, beside: beside) }
    let lead = beside.before && !text.hasPrefix("\n") ? "\n" : ""
    return Placed(over: r, text: lead + text + (beside.behind && !text.hasSuffix("\n") ? "\n" : ""), part: NSRange(location: lead.utf16.count, length: text.utf16.count))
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
    if !plain, into == .body, let l = p.linked(s, to: board) { return edit(TextEdit(range: s, text: l, selection: NSRange(location: s.location + l.utf16.count, length: 0)), .other, typed: false) }
    guard let what = pasted(from: board, plain: plain || into.plain) else { return }
    if let a = AttachWhat(what) { editor?.add(a); return }
    let text = pasteText(what, into: into)
    guard !text.isEmpty else { return }
    let r = selectedRange(), x = p.placed(text, over: s, asIs: isLine(text, board), plain: plain || into != .body, beside: (isTable(r.location - 1), isTable(NSMaxRange(r))))
    edit(TextEdit(range: x.over, text: x.text, selection: x.caret), .other, typed: false)
  }
}
extension EditorTextView {
  var canPastePlain: Bool { isEditable && board.availableType(from: [.string]) != nil }
  /// Words to paste, where a block can go: not among code's lines, a formula's, an inline code's letters.
  var canPasteAsCode: Bool {
    let s = source, p = document.parsed, end = p.into(NSRange(location: NSMaxRange(s), length: 0))
    return isEditable && p.into(s) == .body && end != .code && end != .formula && board.availableType(from: [.string]) != nil
  }
  /// They stand between fences as they are (a longer fence than any in them), on lines of their own as any block that is
  /// pasted, the caret on the line under it: the one that is empty there or has the rest of the words, else a new one.
  /// (`plain`: hard spaces become spaces and letters of no width go. In code copied from a page they are nearly always the
  /// page's, and with them it doesn't run.)
  func pasteAsCode() {
    endComposing()
    guard !pending, canPasteAsCode, case .text(let code)? = pasted(from: board, plain: true) else { return }
    let r = selectedRange(), p = document.parsed, fence = String(repeating: "`", count: max(3, codeMark(code.utf16)))
    var x = p.pasting(fence + "\n" + code + (code.hasSuffix("\n") ? "" : "\n") + fence, over: source, asIs: false, beside: (isTable(r.location - 1), isTable(NSMaxRange(r)))), q = p
    _ = q.replace(x.over, with: x.text)
    let end = x.caret.location, next = q.lineIndex(at: end) + 1, rest = NSMaxRange(x.part) < x.text.utf16.count
    if next == q.lines.count || q.starts[next] != end + 1 || !(q.lines[next].quote == nil && (q.lines[next].kind == .blank || rest && q.head(next) == 0)) {
      x.text = (x.text as NSString).replacingCharacters(in: NSRange(location: NSMaxRange(x.part), length: 0), with: "\n")
    }
    edit(TextEdit(range: x.over, text: x.text, selection: NSRange(location: end + 1, length: 0)), .other, typed: false)
  }
}
/// One line of plain text, as the clipboard has it.
func isLine(_ text: String, _ board: NSPasteboard) -> Bool { !text.contains("\n") && board.string(forType: .string).map(cleaned) == text }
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
