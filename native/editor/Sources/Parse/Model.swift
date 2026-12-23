// What the parser finds in an article's Markdown (rules: src/modules/articles/bear.ts, table.ts, shared/editor/lists.ts).
// The one source of truth is the text; these are ranges into it. All offsets are UTF-16.
// - `Line` is relative to its own start (so an edit above it changes nothing in it); `ParsedText.starts` has where each begins.
// - A mark is text that is hidden unless the caret is at its construct. An atom is a mark the caret never goes into: a
//   heading's `## `, a link's whole address: one stop, one delete.
import Foundation

struct Inline: Equatable {
  enum Kind: Equatable {
    case code, math
    case image(name: String)
    /// `[[target|alias]]`: `target` with the \x escapes undone, trimmed.
    case wiki(target: String, alias: String?)
    case footnote(id: String)
    case link(href: String)
    case bold, italic, strike, underline
    /// `==…==`; the patch's tint (`mint` `pink` `sky` `yuzu` `grape`), nil: the default.
    case highlight(tint: String?)
    /// `<https://…>`
    case autolink(href: String)
    /// `:pm-name:`
    case icon(name: String)
    /// `#tag`, without its #; not a tag when inside a link's label.
    case tag(name: String)
    /// A bare address (its trailing punctuation left out).
    case url(href: String)
  }
  var kind: Kind
  /// The whole construct in its line.
  var range: NSRange
  /// What reads when the marks are hidden.
  var content: NSRange
  /// The hidden pieces, in order (`**` and `**`; `[` and `](address)`). Empty: nothing to hide (tag, url, icon).
  var marks: [NSRange]
  /// The parts of `marks` that are one stop (a link's address, without its brackets).
  var atoms: [NSRange]
  var children: [Inline]
  /// The backslashes in a `[[name]]`'s words that only escape what follows them (hidden as the marks are). Not in `marks`:
  /// those are what opens and closes it.
  var escapes: [NSRange] = []

  /// `\*`: a backslash before ASCII punctuation is a mark, what follows it only a letter. Written as an italic with no words
  /// (which no text can make): it is painted like nothing, its mark hides and shows as any other.
  static func escape(_ at: Int) -> Inline {
    Inline(kind: .italic, range: NSRange(location: at, length: 2), content: NSRange(location: at + 1, length: 0), marks: [NSRange(location: at, length: 1)], atoms: [], children: [])
  }
  var isEscape: Bool { kind == .italic && content.length == 0 }
}

struct ListMark: Equatable {
  /// Leading white space, as many characters as written, and its level (2 columns each, a tab is 4).
  var indent: Int
  var level: Int
  /// `-` or `12.` (no space after it), and what follows it.
  var marker: NSRange
  var number: Int?
  var space: NSRange
  /// `[ ] ` with the space after it.
  var task: NSRange?
  var done: Bool
  /// Where the item's words start.
  var body: Int
}

struct Line: Equatable {
  enum Kind: Equatable {
    case blank, paragraph
    case heading(level: Int)
    case list(ListMark)
    case rule
    /// `[^id]: …`: the mark is `[^id]:`.
    case footnote(id: String)
    /// Only a picture: `![alt](name)`.
    case image(alt: String, name: String)
    /// Only `![[念念不忘/…]]` (anything else set in is words and a link).
    case embed(target: String)
    case fence, code
    case math
    case tableRow(head: Bool), tableRule
  }
  /// Without its line break.
  var length: Int
  /// The kind; inside a quote, what follows the `>`.
  var kind: Kind
  /// `> ` (all levels of it) when the line is in a quote.
  var quote: NSRange?
  /// `[!TIP]` on a callout's first line.
  var callout: NSRange?
  /// The marks of the line itself: `## ` (an atom), a rule, a fence, `[^1]:`, a picture's or embed's source. Not `quote`,
  /// `callout`, `fold`, nor a list's (that is in `kind`).
  var marks: [NSRange]
  /// Bear's `<!-- {"fold":true} -->` at the end, with the white space before it.
  var fold: NSRange?
  var inlines: [Inline]
  /// Which of `ParsedText.blocks` holds it.
  var block: Int?
}

struct Block: Equatable {
  enum Kind: Equatable {
    case fence(lang: String), math, table
    /// `callout`: note, tip, important, warning, caution.
    case quote(callout: String?, folded: Bool)
  }
  var kind: Kind
  /// Line numbers, the end not included.
  var lines: Range<Int>
}

/// One table cell in its row: between the pipes, and the words (the spaces around them left out; a cell of spaces only
/// keeps them: the caret's place). bear.ts `cellSpans`.
struct CellSpan: Equatable {
  var outer: NSRange
  var words: NSRange
}

struct TableColumn: Equatable {
  enum Align: Equatable { case left, center, right }
  var align: Align?
  /// Set by hand, in em; nil: by its content. bear.ts `tableCols`.
  var width: Double?
}
