// What the format bar, the keys and the right-click list write (Bear's; the web's boxes have much the same rules:
// shared/editor/LiveText.tsx `applyFormat`).
import Foundation

enum Format: Equatable {
  case bold, italic, underline, strike, code
  /// `==…==`; the patch's own letter in front (`🟢`), or nothing.
  case highlight(String)
  case link, wiki
  /// 0: a line of the body again.
  case heading(Int)
  case list, ordered, task, quote
  case codeBlock, table, rule, math, diagram, footnote
  /// `note`, `tip`, `important`, `warning`, `caution`.
  case callout(String)
  /// Words as they are, over what is selected (an icon's `:pm-…:`, a 柚子链接).
  case insert(String)
}
