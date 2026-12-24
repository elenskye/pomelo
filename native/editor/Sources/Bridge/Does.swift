// What the page asks of the open article (nativeDo.ts), one JSON object each: `{"act": …}`. What the editor tells the page
// goes through `EditorHost.say` (`native-opened`).
import AppKit

private struct Asked: Decodable {
  var act: String
  /// links: what links here.
  var items: [Backlink]?
  /// carry: the card's box, the pointer in it. drop: where, and the line to write.
  var x, y, w, h, gx, gy: Double?
  var line: String?
}

/// → JSON (malloc'd), or null.
@_cdecl("pomelo_editor_do")
func editorDo(_ p: UnsafeMutableRawPointer, _ open: UInt64, _ given: UnsafePointer<UInt8>?, _ n: Int) -> UnsafeMutablePointer<CChar>? {
  let h = host(p)
  guard h.open == open, !h.parked, let a: Asked = read(given, n) else { return nil }
  func answer(_ v: Bool) -> UnsafeMutablePointer<CChar>? { strdup(v ? "true" : "false") }
  switch a.act {
  case "links":
    h.editor.linked(from: a.items ?? []) { [weak h] in h?.say(["kind": "record", "module": $0.module, "id": $0.id]) }
  case "carry":
    guard let x = a.x, let y = a.y, let w = a.w, let t = a.h, w > 0, t > 0 else { return nil }
    h.carry(NSRect(x: x, y: y, width: w, height: t), grab: NSPoint(x: a.gx ?? 0, y: a.gy ?? 0))
  case "drop": return answer(h.letGo(a.line, a.x.flatMap { x in a.y.map { NSPoint(x: x, y: $0) } }))
  default: break
  }
  return nil
}
