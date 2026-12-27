// Pomelo Editor Lab: the native editor alone in a window, on a Markdown file or the built-in sample (scripts/native-lab.mjs
// passes its gates here). A control socket in the user's temp folder lets a script read what the editor holds
// between real key presses (native/keys posts those): one JSON line in, one out.
//   {"do":"load","text":…} · state · place {"at":n} (screen point of a source offset) · select {"at":n,"len":n} · source {"id":…}
//   cell {table,row,column} · cellGlyph {table,row,column,at,len} · columnLine {table,column} (screen rects)
//   fold {at} · foldAll {shut} · rects (previews, pencils, triangles in the window: screen rects and their places in the text)
//   renders {"delay":s} (the made-up source of pictures) · files {"files":{name:path}} · opened (what clicks opened since)
//   paste {text|html, plain} (the Lab's own clipboard) · dragText {from,to,at,copy,table,row,column} (the last three: into that cell)
//   bar {mode?} (its buttons: name, screen rect, lit; what was pressed since) · suggest (the open list's rows) ·
//   find {q,replace} · findState · tableScroll {table,x} · board (string and html) · scroll {"y":n} · shot {"path":…} · front · quit
import AppKit
import Carbon
import JavaScriptCore

let sample = """
# 小样

甲 **乙丙** 丁 **戊己**，这里再写一些字，好让这一行够长，折到下一行去看看光标怎么走。

第二段有一条[链接](https://example.com/\(String(repeating: "a", count: 100)))，后面还有字。

8. 第八
9. 第九

- 圆点
  - 子项
- [ ] 任务

| 甲 | 乙 | 丙 |
| --- | --- | --- |
| A2 | B2 | C2 |
| A3 | B3 | C3 |

表下一段。
"""

// (after a crash macOS would ask about the old windows, over ours)
UserDefaults.standard.register(defaults: ["ApplePersistenceIgnoreState": true, "NSQuitAlwaysKeepsWindows": false])
let app = NSApplication.shared
app.setActivationPolicy(.regular)
let path = NSTemporaryDirectory() + "pomelo-lab.sock"
var editor = EditorView(EditorDocument(CommandLine.arguments.dropFirst().first(where: { !$0.hasPrefix("-") }).flatMap { try? String(contentsOfFile: $0, encoding: .utf8) } ?? sample))
let window = NSWindow(contentRect: NSRect(x: 160, y: 120, width: 860, height: 720), styleMask: [.titled, .closable, .resizable, .miniaturizable], backing: .buffered, defer: false)
window.title = "Pomelo Editor Lab"
var logged: [String] = []
var opened: [String] = []
var delay = 0.0
let board = NSPasteboard(name: NSPasteboard.Name("com.elenskye.pomelo.editor-lab.private"))

/// The editor itself, and what it was told to do.
final class Pressed: FormatTarget {
  var done: [String] = []
  func format(_ f: Format) { done.append("\(f)"); editor.format(f) }
  func canFormat(_ f: Format) -> Bool { editor.canFormat(f) }
  func isOn(_ f: Format) -> Bool { editor.isOn(f) }
  func foldAll(_ shut: Bool) { done.append("foldAll \(shut)"); editor.foldAll(shut) }
}
let pressed = Pressed()
/// The page's drawings, from the files it has them from.
let vendor = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../src/vendor/pomelo").standardizedFileURL
let icons = Dictionary(uniqueKeysWithValues: Dress.symbols.keys.compactMap { n in (try? String(contentsOf: vendor.appendingPathComponent("marks/icons/\(n).svg"), encoding: .utf8)).map { (n, $0) } })
let edges: [String: String] = {
  guard let js = try? String(contentsOf: vendor.appendingPathComponent("handmade.js"), encoding: .utf8), let c = JSContext() else { return [:] }
  c.evaluateScript("var window = this")
  c.evaluateScript(js)
  return Dictionary(uniqueKeysWithValues: FormatBar.sizes.enumerated().compactMap { i, s in
    c.evaluateScript("Pomelo.hand.wob(\(s.width), \(s.height), { r: 12, amp: 0.6, sw: 1.6, pad: 4, seed: \(i == 3 ? 1871 : 1870), fill: 'currentColor' })")?.toString().map { (Dress.key(s), $0) }
  })
}()
let things = [Suggestion(title: "小样", mark: "articles", insert: "小样"), Suggestion(title: "买菜", mark: "notes", insert: "念念不忘/买菜"), Suggestion(title: "一本书", mark: "books", insert: "摸鱼读读/一本书")]
let tags = ["工作", "工作/周报", "生活", "旅行"]

func show(_ text: String) {
  editor = EditorView(EditorDocument(text))
  editor.text.board = board
  editor.tables.cell.board = board
  window.contentView = editor
  editor.renders = Renders(FakeRenderer(delay: delay))
  editor.opened = { opened.append("\($0)") }
  (editor.bars.target, editor.bars.dress.icons, editor.bars.dress.edges) = (pressed, icons, edges)
  editor.bars.asked = { a in
    pressed.done.append("\(a)")
    if a == .pin { editor.barMode = editor.barMode == .always ? .select : .always }
  }
  editor.bars.menuAsked = { pressed.done.append("\($0)") }
  editor.bars.suggests.ask = { kind, q, answer in
    let all = kind == .lang ? ["python", "javascript", "bash", "swift"].filter { $0.hasPrefix(q) }.map { Suggestion(title: $0, insert: $0) } : kind == .tag ? tags.filter { $0.contains(q) || q.isEmpty }.map { Suggestion(title: "#" + $0, insert: $0) } : things.filter { $0.title.contains(q) || q.isEmpty }
    DispatchQueue.main.asyncAfter(deadline: .now() + delay) { answer(all) }
  }
  editor.barMode = .always
  editor.text.log = { logged.append($0); if logged.count > 400 { logged.removeFirst() } }
  window.makeFirstResponder(editor.text)
}

let menu = NSMenu()
func submenu(_ title: String, _ items: [(String, Selector, String, NSEvent.ModifierFlags)]) {
  let top = NSMenuItem()
  top.submenu = NSMenu(title: title)
  for (t, a, k, m) in items {
    let i = NSMenuItem(title: t, action: a, keyEquivalent: k)
    i.keyEquivalentModifierMask = m
    top.submenu!.addItem(i)
  }
  menu.addItem(top)
}
submenu("Lab", [("Quit", #selector(NSApplication.terminate(_:)), "q", .command)])
submenu("Edit", [
  ("Undo", #selector(EditorTextView.undo(_:)), "z", .command), ("Redo", #selector(EditorTextView.redo(_:)), "z", [.command, .shift]),
  ("Cut", #selector(NSText.cut(_:)), "x", .command), ("Copy", #selector(NSText.copy(_:)), "c", .command), ("Paste", #selector(NSText.paste(_:)), "v", .command),
  ("Paste as Plain Text", #selector(NSTextView.pasteAsPlainText(_:)), "v", [.command, .option, .shift]), ("Select All", #selector(NSText.selectAll(_:)), "a", .command),
])
let finder = #selector(NSTextView.performFindPanelAction(_:))
submenu("Find", [("Find", finder, "f", .command), ("Replace", finder, "f", [.command, .option]), ("Next", finder, "g", .command), ("Previous", finder, "g", [.command, .shift])])
for (i, tag) in zip(menu.items.last!.submenu!.items, [1, 12, 2, 3]) { i.tag = tag }
app.mainMenu = menu
show(editor.document.string)
window.makeKeyAndOrderFront(nil)
app.activate(ignoringOtherApps: true)

/// A view rectangle as global points from the screen's top left (what the key poster clicks at).
func screen(_ r: NSRect, _ v: NSView) -> [String: Double] {
  let s = window.convertToScreen(v.convert(r, to: nil))
  let h = NSScreen.screens[0].frame.height
  return ["x": s.minX, "y": h - s.maxY, "w": s.width, "h": s.height]
}

func state() -> [String: Any] {
  let t = editor.text
  let p = window.firstResponder === editor.tables.cell ? editor.tables.cell.place : t.place
  let input = window.firstResponder as? NSTextView
  let marked = input?.hasMarkedText() ?? false
  var out: [String: Any] = [
    "text": editor.document.string, "at": p.selection.location, "len": p.selection.length, "backward": p.backward, "marked": marked, "revision": editor.document.revision,
    "past": editor.document.history.past.count, "future": editor.document.history.future.count, "shown": t.string, "ends": t.reveal.ends, "scroll": editor.contentView.bounds.minY,
    // (pictures asked for, or there and not in the text yet: every one moves what is under it)
    "coming": t.drawings.asked.count + t.arrivals.count,
    "focus": window.firstResponder === t ? "body" : window.firstResponder === editor.tables.cell ? "cell" : "none", "key": window.isKeyWindow,
    "source": NSTextInputContext.current?.selectedKeyboardInputSource ?? "",
  ]
  // what is shown is what the document says (a table is one character there)
  if !marked {
    var want = "", at = 0
    for q in t.map.pieces { want += editor.document.text.substring(with: NSRange(location: at, length: q.source.location - at)) + (q.kind == .fold ? "" : "\u{FFFC}"); at = NSMaxRange(q.source) }
    out["agree"] = t.string == want + editor.document.text.substring(from: at)
  }
  if let c = p.cell { out["cell"] = [c.row, c.column] }
  if let pick = editor.tables.picked { out["picked"] = [pick.rows.lowerBound, pick.columns.lowerBound, pick.rows.upperBound, pick.columns.upperBound] }
  out["tableScroll"] = (editor.tables.active?.grid ?? editor.tables.grids.first)?.offset ?? 0
  if marked, let i = input {
    let r = i.markedRange()
    out["composing"] = (i.string as NSString).substring(with: r)
    var got = NSRange()
    let f = i.firstRect(forCharacterRange: NSRange(location: r.location, length: 0), actualRange: &got)
    out["candidate"] = ["x": f.minX, "y": NSScreen.screens[0].frame.height - f.maxY, "w": f.width, "h": f.height]
  }
  return out
}

func findState() -> [String: Any] {
  let s = editor.search
  return [
    "open": editor.finding, "q": s.query, "count": s.hits.count, "current": s.current.map { $0 as Any } ?? NSNull(), "hits": s.hits.map { [$0.range.location, $0.range.length] },
    "keys": editor.bar?.holdsKeys == true, "replacing": editor.bar?.expanded == true, "bar": editor.finding ? screen(editor.bar!.bounds, editor.bar!) : NSNull(), "folds": editor.folds,
  ]
}

func run(_ q: [String: Any]) -> [String: Any] {
  let t = editor.text
  let int = { (k: String) in q[k] as? Int ?? 0 }
  switch q["do"] as? String {
  case "load":
    // (the same view takes the next article, as in the app)
    editor.finish()
    editor.document.load(q["text"] as? String ?? "")
    window.makeFirstResponder(t)
  case "state": break
  case "log":
    defer { logged = [] }
    return ["log": logged]
  case "select":
    if window.firstResponder !== t { editor.tables.out(int("at")) }
    t.go(Place(selection: NSRange(location: int("at"), length: int("len")), backward: q["backward"] as? Bool ?? false))
    editor.document.history.cut()
  case "place":
    // the caret's x at this offset, and its line
    let d = t.map.display(int("at"))
    t.scrollRangeToVisible(NSRange(location: d, length: 0))
    var got = NSRange()
    let f = t.firstRect(forCharacterRange: NSRange(location: d, length: 0), actualRange: &got)
    return ["x": f.minX, "y": NSScreen.screens[0].frame.height - f.maxY, "h": f.height]
  case "glyph":
    // the box of the characters at an offset, as drawn
    let r = t.map.display(NSRange(location: int("at"), length: max(1, int("len"))))
    let g = t.layout.glyphRange(forCharacterRange: r, actualCharacterRange: nil)
    var b = t.layout.box(of: g)
    b = b.offsetBy(dx: t.textContainerOrigin.x, dy: t.textContainerOrigin.y)
    return screen(b, t)
  case "cell", "cellGlyph", "columnLine", "tableScroll":
    guard let g = editor.tables.grids.dropFirst(int("table")).first else { return ["error": "no such table"] }
    if q["do"] as? String == "tableScroll" { g.scroll(to: CGFloat(q["x"] as? Double ?? 0)); return state() }
    let row = q["do"] as? String == "columnLine" ? 0 : int("row"), col = int("column")
    guard g.rect(row, col) != nil else { return ["error": "no such cell"] }
    g.reveal(CellPlace(table: g.table, row: row, column: col))
    if q["do"] as? String == "columnLine", let r = g.rect(row, col), r.maxX > g.bounds.width {
      g.scroll(to: g.offset + r.maxX - g.bounds.width + 1)
    }
    if q["do"] as? String == "cellGlyph", let box = g.glyph(row, col, at: int("at"), len: max(1, int("len"))) {
      if box.minX < 0 { g.scroll(to: g.offset + box.minX) }
      else if box.maxX > g.bounds.width { g.scroll(to: g.offset + box.maxX - g.bounds.width) }
    }
    guard let r = g.rect(row, col) else { return ["error": "no such cell"] }
    g.scrollToVisible(r.intersection(g.bounds))
    if q["do"] as? String == "cellGlyph", let box = g.glyph(row, col, at: int("at"), len: max(1, int("len"))) {
      let visible = box.intersection(g.bounds)
      g.scrollToVisible(visible)
      return screen(visible, g)
    }
    if q["do"] as? String == "columnLine" { return screen(NSRect(x: r.maxX, y: r.midY, width: 0, height: 0), g) }
    return screen(r.intersection(g.bounds), g)
  case "fold": return ["folded": editor.toggleFold(at: int("at")), "folds": editor.folds]
  case "foldAll":
    editor.foldAll(q["shut"] as? Bool ?? true)
    return ["folds": editor.folds]
  case "renders":
    delay = q["delay"] as? Double ?? 0
    editor.renders = Renders(FakeRenderer(delay: delay))
  case "files": editor.files = (q["files"] as? [NSString: String] ?? [:]).mapValues { URL(fileURLWithPath: $0) }
  case "opened":
    defer { opened = [] }
    return ["opened": opened]
  case "rects":
    let p = editor.document.parsed, seen = t.visibleRect
    func at(_ r: NSRect, _ a: Int, _ more: [String: Any] = [:]) -> [String: Any] { more.merging(screen(r, t)) { a, _ in a }.merging(["at": a]) { a, _ in a } }
    var pencils: [[String: Any]] = []
    func look(_ x: Inline, _ start: Int) {
      if case .link = x.kind, let r = editor.pencilRect(NSRange(location: start + x.range.location, length: x.range.length)) {
        pencils.append(["at": start + x.range.location, "len": x.range.length, "x": r.minX, "y": NSScreen.screens[0].frame.height - r.maxY, "w": r.width, "h": r.height])
      }
      x.children.forEach { look($0, start) }
    }
    for i in p.lines.indices { p.lines[i].inlines.forEach { look($0, p.starts[i]) } }
    let folds = p.lines.indices.filter { hiddenLines(p, $0) != nil }.compactMap { i in t.triangle(p.starts[i]).flatMap { $0.intersects(seen) ? at($0, p.starts[i], ["folded": editor.folds.contains(p.starts[i])]) : nil } }
    return [
      "previews": t.previews().filter { $0.frame.intersects(seen) }.map { at($0.frame, p.starts[$0.lines.lowerBound], ["len": NSMaxRange(p.lineRange($0.lines.upperBound - 1)) - p.starts[$0.lines.lowerBound], "open": $0.open]) },
      "pencils": pencils, "triangles": folds,
    ]
  case "paste":
    board.clearContents()
    if let s = q["text"] as? String { board.setString(s, forType: .string) }
    if let s = q["html"] as? String { board.setString(s, forType: .html) }
    guard let v = window.firstResponder as? NSTextView else { return ["error": "no text has the keyboard"] }
    if q["plain"] as? Bool == true { v.pasteAsPlainText(nil) } else { v.paste(nil) }
  case "dragText":
    var to = Landing(at: int("at"))
    if q["row"] != nil {
      guard let g = editor.tables.grids.dropFirst(int("table")).first else { return ["error": "no such table"] }
      to.cell = CellPlace(table: g.table, row: int("row"), column: int("column"))
    } else {
      let d = t.map.display(to.at)
      to = Landing(at: to.at, behind: t.room(d - 1) != nil, ahead: t.room(d) != nil)
    }
    let done = t.move(NSRange(location: int("from"), length: max(0, int("to") - int("from"))), cell: nil, to: to, copy: q["copy"] as? Bool ?? false)
    return state().merging(["moved": done]) { a, _ in a }
  case "bar":
    if let m = (q["mode"] as? String).flatMap(BarMode.init) { editor.barMode = m }
    editor.bars.now()
    defer { pressed.done = [] }
    let b = editor.bars.docked ?? editor.bars.floating
    return ["mode": editor.barMode.rawValue, "shown": b?.isHidden == false, "pressed": pressed.done, "buttons": b?.buttons.map { b -> [String: Any] in ["name": b.item.name, "on": b.on, "can": b.can, "rect": screen(b.bounds, b)] } ?? []]
  case "suggest":
    editor.bars.now()
    let l = editor.bars.suggests.list
    return ["open": l != nil, "rows": l?.rows.map(\.title) ?? [], "active": l?.active ?? 0, "rect": l.map { screen($0.bounds, $0) } ?? NSNull()]
  case "find":
    editor.find(replace: q["replace"] != nil)
    if let s = q["q"] as? String {
      editor.bar!.query.set(s)
      editor.bar!.query.focus()
      editor.findChanged(s)
    }
    if let s = q["replace"] as? String { editor.findReplaceAll(s) }
    return findState()
  case "findState": return findState()
  case "board": return ["string": board.string(forType: .string) ?? "", "html": board.string(forType: .html) ?? ""]
  case "scroll": t.scroll(NSPoint(x: 0, y: int("y")))
  case "source": NSTextInputContext.current?.selectedKeyboardInputSource = q["id"] as? String
  case "front":
    app.activate(ignoringOtherApps: true)
    window.makeKeyAndOrderFront(nil)
    if window.firstResponder === window { window.makeFirstResponder(t) }
  case "shot":
    guard let v = window.contentView, let rep = v.bitmapImageRepForCachingDisplay(in: v.bounds) else { return ["error": "no picture"] }
    v.cacheDisplay(in: v.bounds, to: rep)
    try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: q["path"] as? String ?? "/dev/null"))
  case "quit": DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { unlink(path); exit(0) }
  default: return ["error": "unknown"]
  }
  return state()
}

func serve() {
  unlink(path)
  let fd = socket(AF_UNIX, SOCK_STREAM, 0)
  var a = sockaddr_un()
  a.sun_family = sa_family_t(AF_UNIX)
  _ = withUnsafeMutablePointer(to: &a.sun_path) { p in path.withCString { strlcpy(UnsafeMutableRawPointer(p).assumingMemoryBound(to: CChar.self), $0, 104) } }
  let ok = withUnsafePointer(to: &a) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } }
  guard ok == 0, chmod(path, 0o600) == 0, listen(fd, 4) == 0 else { return }
  while true {
    let c = accept(fd, nil, nil)
    if c < 0 { continue }
    Thread.detachNewThread {
      var buf = Data()
      var chunk = [UInt8](repeating: 0, count: 65536)
      while true {
        let n = read(c, &chunk, chunk.count)
        if n <= 0 { break }
        buf.append(contentsOf: chunk[0..<n])
        while let i = buf.firstIndex(of: 10) {
          let q = (try? JSONSerialization.jsonObject(with: buf[buf.startIndex..<i])) as? [String: Any] ?? [:]
          buf.removeSubrange(buf.startIndex...i)
          var out = DispatchQueue.main.sync { (try? JSONSerialization.data(withJSONObject: run(q))) ?? Data("{}".utf8) }
          out.append(10)
          out.withUnsafeBytes { p in
            var sent = 0
            while sent < p.count {
              let k = write(c, p.baseAddress! + sent, p.count - sent)
              if k <= 0 { break }
              sent += k
            }
          }
        }
      }
      close(c)
    }
  }
}
signal(SIGPIPE, SIG_IGN)
Thread.detachNewThread(serve)
app.run()
