// Pomelo Keys: posts real key and mouse events (CGEvent, the hardware level) so the real input method is exercised:
// typing 拼音 through an API or a paste never opens the candidate window (docs/testing.md「原生编辑器」). It only posts;
// what to press and what should come of it is the caller's (native/editor/Lab, scripts/keys.mjs).
// - Its own signed .app (scripts/native.sh keys), so 「辅助功能」 is granted to it alone and survives a rebuild (same certificate).
// - Before every event the front app must be the one named by `target`, one of `allowed`; anything else stops the run.
// - One line in, one line out ("ok …" / "err …") over a Unix socket in the user's own temp folder. Quits after 10 idle minutes.
//   target <bundle id> · trusted · front · key <code> [mods] · down <code> [mods] · up <code> [mods]
//   click <x> <y> [count] [mods] · rclick <x> <y> · drag <x1> <y1> <x2> <y2> [steps] [mods] · press/release/move <x> <y> · scroll <dy> <dx>
//   source [id] · quit          (mods: cmd,shift,opt,ctrl; x y: global points, top left origin)
import AppKit
import Carbon

// (Bear: only to measure how fast it is, in an article made up for it)
let allowed: Set<String> = ["com.elenskye.pomelo.editor-lab", "com.elenskye.pomelo", "com.apple.Safari", "com.apple.TextEdit", "net.shinyfrog.bear"]
var target = ""
var lastUse = Date()
let path = NSTemporaryDirectory() + "pomelo-keys.sock"
let source = CGEventSource(stateID: .hidSystemState)

func front() -> String { NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "" }

func flags(_ s: Substring?) -> CGEventFlags {
  var f: CGEventFlags = []
  for m in (s ?? "").split(separator: ",") {
    switch m {
    case "cmd": f.insert(.maskCommand)
    case "shift": f.insert(.maskShift)
    case "opt": f.insert(.maskAlternate)
    case "ctrl": f.insert(.maskControl)
    default: break
    }
  }
  return f
}

func post(_ e: CGEvent?, _ f: CGEventFlags) {
  guard let e else { return }
  e.flags = f
  // Esc goes to the target alone: system-wide it is also the user's 「stop」 for whatever is driving the screen (it ended a
  // Claude session once). The IME still gets it, from the app.
  if e.type == .keyDown || e.type == .keyUp, e.getIntegerValueField(.keyboardEventKeycode) == 53, let a = NSWorkspace.shared.frontmostApplication, a.bundleIdentifier == target {
    return e.postToPid(a.processIdentifier)
  }
  e.post(tap: .cghidEventTap)
}

func mouse(_ t: CGEventType, _ p: CGPoint, _ f: CGEventFlags, _ n: Int64 = 1) {
  let e = CGEvent(mouseEventSource: source, mouseType: t, mouseCursorPosition: p, mouseButton: .left)
  e?.setIntegerValueField(.mouseEventClickState, value: n)
  post(e, f)
}

func inputSource(_ id: String?) -> String {
  if let id {
    let list = TISCreateInputSourceList([kTISPropertyInputSourceID: id] as CFDictionary, false)?.takeRetainedValue() as? [TISInputSource]
    guard let s = list?.first else { return "err no such source" }
    TISSelectInputSource(s)
  }
  guard let cur = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(), let p = TISGetInputSourceProperty(cur, kTISPropertyInputSourceID) else { return "err no source" }
  return "ok \(Unmanaged<CFString>.fromOpaque(p).takeUnretainedValue())"
}

func run(_ line: String) -> String {
  lastUse = Date()
  let w = line.split(separator: " ")
  guard let c = w.first else { return "err empty" }
  func num(_ i: Int) -> Double? { i < w.count ? Double(w[i]) : nil }
  func word(_ i: Int) -> Substring? { i < w.count ? w[i] : nil }
  switch c {
  case "trusted": return "ok \(AXIsProcessTrusted() && CGPreflightPostEventAccess())"
  case "front": return "ok \(front())"
  case "source": return inputSource(word(1).map(String.init))
  case "quit":
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { unlink(path); exit(0) }
    return "ok"
  case "target":
    guard let t = word(1), allowed.contains(String(t)) else { return "err not allowed" }
    target = String(t)
    return "ok"
  default: break
  }
  guard !target.isEmpty, front() == target else { return "err front is \(front())" }
  switch c {
  case "key", "down", "up":
    guard let k = num(1) else { return "err key" }
    let f = flags(word(2))
    if c != "up" { post(CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(k), keyDown: true), f) }
    if c == "key" { usleep(8000) }
    if c != "down" { post(CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(k), keyDown: false), f) }
  case "click":
    guard let x = num(1), let y = num(2) else { return "err click" }
    let p = CGPoint(x: x, y: y), n = Int64(num(3) ?? 1), f = flags(word(4))
    mouse(.mouseMoved, p, f)
    usleep(15000)
    for i in 1...max(1, n) {
      mouse(.leftMouseDown, p, f, i)
      usleep(20000)
      mouse(.leftMouseUp, p, f, i)
      usleep(30000)
    }
  case "rclick":
    guard let x = num(1), let y = num(2) else { return "err rclick" }
    let p = CGPoint(x: x, y: y)
    mouse(.mouseMoved, p, [])
    usleep(15000)
    for t in [CGEventType.rightMouseDown, .rightMouseUp] {
      post(CGEvent(mouseEventSource: source, mouseType: t, mouseCursorPosition: p, mouseButton: .right), [])
      usleep(30000)
    }
  case "press", "release", "move":
    guard let x = num(1), let y = num(2) else { return "err \(c)" }
    mouse(c == "press" ? .leftMouseDown : c == "release" ? .leftMouseUp : .leftMouseDragged, CGPoint(x: x, y: y), flags(word(3)))
  case "drag":
    guard let x1 = num(1), let y1 = num(2), let x2 = num(3), let y2 = num(4) else { return "err drag" }
    let n = max(2, Int(num(5) ?? 12)), f = flags(word(6))
    mouse(.mouseMoved, CGPoint(x: x1, y: y1), f)
    usleep(20000)
    mouse(.leftMouseDown, CGPoint(x: x1, y: y1), f)
    usleep(60000)
    for i in 1...n {
      let t = Double(i) / Double(n)
      mouse(.leftMouseDragged, CGPoint(x: x1 + (x2 - x1) * t, y: y1 + (y2 - y1) * t), f)
      usleep(12000)
    }
    usleep(40000)
    mouse(.leftMouseUp, CGPoint(x: x2, y: y2), f)
  case "scroll":
    let e = CGEvent(scrollWheelEvent2Source: source, units: .pixel, wheelCount: 2, wheel1: Int32(num(1) ?? 0), wheel2: Int32(num(2) ?? 0), wheel3: 0)
    e?.post(tap: .cghidEventTap)
  default: return "err unknown"
  }
  return "ok"
}

func serve() {
  unlink(path)
  let fd = socket(AF_UNIX, SOCK_STREAM, 0)
  var a = sockaddr_un()
  a.sun_family = sa_family_t(AF_UNIX)
  _ = withUnsafeMutablePointer(to: &a.sun_path) { p in path.withCString { strlcpy(UnsafeMutableRawPointer(p).assumingMemoryBound(to: CChar.self), $0, 104) } }
  let ok = withUnsafePointer(to: &a) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } }
  guard ok == 0, chmod(path, 0o600) == 0, listen(fd, 4) == 0 else { exit(1) }
  while true {
    let c = accept(fd, nil, nil)
    if c < 0 { continue }
    Thread.detachNewThread {
      var buf = Data()
      var chunk = [UInt8](repeating: 0, count: 4096)
      while true {
        let n = read(c, &chunk, chunk.count)
        if n <= 0 { break }
        buf.append(contentsOf: chunk[0..<n])
        while let i = buf.firstIndex(of: 10) {
          let line = String(decoding: buf[buf.startIndex..<i], as: UTF8.self)
          buf.removeSubrange(buf.startIndex...i)
          let out = Array((DispatchQueue.main.sync { run(line) } + "\n").utf8)
          _ = write(c, out, out.count)
        }
      }
      close(c)
    }
  }
}

signal(SIGPIPE, SIG_IGN)
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
if !AXIsProcessTrusted() { _ = AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary) }
if !CGPreflightPostEventAccess() { _ = CGRequestPostEventAccess() }
Thread.detachNewThread(serve)
Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { _ in if Date().timeIntervalSince(lastUse) > 600 { unlink(path); exit(0) } }
app.run()
