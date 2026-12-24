// What the page asks of the open article (nativeDo.ts), one JSON object each: `{"act": …}`. What the editor tells the page
// goes through `EditorHost.say` (`native-opened`).
import AppKit

private struct Asked: Decodable {
  struct Item: Decodable {
    /// links: a `Backlink`. suggested: a `Suggestion`.
    var module: String?, id: Int?, title: String, date: String?, mark: String?, insert: String?, meta: String?
  }
  var act: String
  /// links: what links here. suggested: what it could become, for `no`.
  var items: [Item]?
  var no: Int?
  /// carry: the card's box, the pointer in it. drop: where, and the line to write.
  var x, y, w, h, gx, gy: Double?
  var line: String?
  /// dress: SVG by name, the bar's edge by its size.
  var icons: [String: String]?, edges: [String: String]?
  /// bar: `BarMode`; whether 柚子 is in the right-click menu.
  var mode: String?, assist: Bool?
  /// write: these words over from..<to, if the text is still `rev`; `pick`: they stay selected.
  var from, to, rev: Int?, text: String?, pick: Bool?
  /// files: let go of beside the text.
  var paths: [String]?
  /// things: what the article's links name (`targets`), those that were found and those that weren't.
  var things: [Thing]?
  /// holes: [x, y, w, h] each, from the article's top left.
  var rects: [[Double]]?
  struct Thing: Decodable { var to: String, gone: Bool, hint: String? }
}

/// → JSON (malloc'd), or null.
@_cdecl("pomelo_editor_do")
func editorDo(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ given: UnsafePointer<UInt8>?, _ n: Int) -> UnsafeMutablePointer<CChar>? {
  let h = host(p)
  guard h.open == open, !h.parked, let a: Asked = read(given, n) else { return nil }
  func answer(_ v: Bool) -> UnsafeMutablePointer<CChar>? { strdup(v ? "true" : "false") }
  switch a.act {
  case "links":
    h.editor.linked(from: (a.items ?? []).compactMap { i in i.module.flatMap { m in i.id.map { Backlink(module: m, id: $0, title: i.title, date: i.date ?? "") } } }) { [weak h] in h?.say(["kind": "record", "module": $0.module, "id": $0.id]) }
  case "carry":
    guard let x = a.x, let y = a.y, let w = a.w, let t = a.h, w > 0, t > 0 else { return nil }
    h.carry(NSRect(x: x, y: y, width: w, height: t), grab: NSPoint(x: a.gx ?? 0, y: a.gy ?? 0))
  case "drop": return answer(h.letGo(a.line, a.x.flatMap { x in a.y.map { NSPoint(x: x, y: $0) } }))
  case "sizes": return strdup(String(decoding: (try? JSONEncoder().encode(FormatBar.sizes.map { [$0.width, $0.height] })) ?? Data(), as: UTF8.self))
  case "dress":
    (h.editor.bars.dress.icons, h.editor.bars.dress.edges) = (a.icons ?? [:], a.edges ?? [:])
    h.editor.bars.restyle(h.editor.theme)
  case "bar":
    h.editor.assistOn = a.assist ?? false
    h.editor.barMode = a.mode.flatMap(BarMode.init) ?? .none
  case "suggested": h.suggested(a.no ?? 0, (a.items ?? []).map { Suggestion(title: $0.title, mark: $0.mark, insert: $0.insert ?? $0.title, meta: $0.meta) })
  case "write":
    guard let from = a.from, let to = a.to, from >= 0, from <= to, let rev = a.rev, let text = a.text else { return answer(false) }
    return answer(h.write(text, NSRange(location: from, length: to - from), rev, pick: a.pick ?? false))
  case "files":
    // (a name alone is a file the browser has, not one on this Mac)
    let files = (a.paths ?? []).filter { $0.hasPrefix("/") }.map { URL(fileURLWithPath: $0) }
    if !files.isEmpty { h.editor.add(.files(files)) }
  case "holes": h.holes = (a.rects ?? []).filter { $0.count == 4 }.map { NSRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]) }
  case "targets": return strdup(String(decoding: (try? JSONEncoder().encode(h.aim())) ?? Data(), as: UTF8.self))
  case "things": h.editor.text.drawings.learn(Dictionary((a.things ?? []).map { (linkKey($0.to), Linked(gone: $0.gone, hint: $0.hint)) }, uniquingKeysWith: { $1 }))
  default: break
  }
  return nil
}
