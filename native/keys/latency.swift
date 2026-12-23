// How long from a key to the picture changing, in any app's front window: Pomelo Keys posts the keys (it must be running and
// its target in front), ScreenCaptureKit says when the window server showed a frame that differs. The same ruler for Bear and
// for us (docs/editor/plan.md「怎么测」4).
//   latency <bundle id> <times> <keys: comma-separated codes[:mods], repeated> [out.json] · latency probe <bundle id>
import AppKit
import ScreenCaptureKit

setvbuf(stdout, nil, _IOLBF, 0)
var tb = mach_timebase_info()
mach_timebase_info(&tb)
func ms(_ t: UInt64) -> Double { Double(t) * Double(tb.numer) / Double(tb.denom) / 1e6 }

final class Keys {
  let fd = socket(AF_UNIX, SOCK_STREAM, 0)
  init?() {
    var a = sockaddr_un()
    a.sun_family = sa_family_t(AF_UNIX)
    let path = NSTemporaryDirectory() + "pomelo-keys.sock"
    _ = withUnsafeMutablePointer(to: &a.sun_path) { p in path.withCString { strlcpy(UnsafeMutableRawPointer(p).assumingMemoryBound(to: CChar.self), $0, 104) } }
    guard withUnsafePointer(to: &a, { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } }) == 0 else { return nil }
  }
  func send(_ s: String) { let b = Array((s + "\n").utf8); _ = write(fd, b, b.count) }
  func answer() -> String { var b = [UInt8](repeating: 0, count: 512); let n = read(fd, &b, 512); return n > 0 ? String(decoding: b[0..<n], as: UTF8.self).trimmingCharacters(in: .newlines) : "" }
  func ask(_ s: String) -> String { send(s); return answer() }
}

final class Watch: NSObject, SCStreamOutput, SCStreamDelegate {
  let lock = NSLock()
  private var shown: [(at: Double, area: Double)] = []
  func stream(_ s: SCStream, didOutputSampleBuffer b: CMSampleBuffer, of type: SCStreamOutputType) {
    guard type == .screen, let i = (CMSampleBufferGetSampleAttachmentsArray(b, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first,
      let raw = i[.status] as? Int, SCFrameStatus(rawValue: raw) == .complete, let t = i[.displayTime] as? UInt64 else { return }
    let rects = (i[.dirtyRects] as? [CFDictionary] ?? []).compactMap { CGRect(dictionaryRepresentation: $0) }
    let area = rects.reduce(0) { $0 + $1.width * $1.height }
    guard area > 0 else { return }
    lock.lock(); shown.append((ms(t), area)); lock.unlock()
  }
  func stream(_ s: SCStream, didStopWithError e: Error) { print("stopped", e); exit(3) }
  func after(_ t: Double) -> [(at: Double, area: Double)] { lock.lock(); defer { lock.unlock() }; return shown.filter { $0.at >= t } }
}

@MainActor func go() async throws {
  let a = Array(CommandLine.arguments.dropFirst())
  let probe = a[0] == "probe", id = probe ? a[1] : a[0]
  let all = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
  guard let w = all.windows.filter({ $0.owningApplication?.bundleIdentifier == id && $0.windowLayer == 0 && $0.frame.width > 300 }).max(by: { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }) else { print("no window of", id); exit(2) }
  let c = SCStreamConfiguration()
  c.width = Int(w.frame.width); c.height = Int(w.frame.height)
  c.minimumFrameInterval = CMTime(value: 1, timescale: 240)
  c.queueDepth = 8
  c.showsCursor = false
  let watch = Watch()
  let s = SCStream(filter: SCContentFilter(desktopIndependentWindow: w), configuration: c, delegate: watch)
  try s.addStreamOutput(watch, type: .screen, sampleHandlerQueue: DispatchQueue(label: "frames", qos: .userInteractive))
  try await s.startCapture()
  try await Task.sleep(nanoseconds: 600_000_000)
  if probe { print("window", w.frame, "changed frames in 0.6 s:", watch.after(0).count); exit(0) }
  let times = Int(a[1])!, codes = a[2].split(separator: ",").map { $0.split(separator: ":").map(String.init) }
  guard let k = Keys(), k.ask("target \(id)") == "ok" else { print("Pomelo Keys says no"); exit(2) }
  var got: [[String: Double]] = [], missed = 0
  for n in 0..<times {
    let c = codes[n % codes.count]
    // (not in step with the screen or the caret's blinking)
    try await Task.sleep(nanoseconds: UInt64(110 + (n * 37) % 61) * 1_000_000)
    let t = ms(mach_absolute_time())
    k.send("key \(c[0]) \(c.count > 1 ? c[1] : "")")
    try await Task.sleep(nanoseconds: 90_000_000)
    let r = k.answer()
    guard r == "ok" else { print("stopped at", n, r); exit(3) }
    let f = watch.after(t)
    guard let first = f.first else { missed += 1; continue }
    got.append(["n": Double(n), "first": first.at - t, "last": f.last!.at - t, "frames": Double(f.count)])
  }
  try await s.stopCapture()
  func p(_ k: String, _ q: Double) -> String { let v = got.map { $0[k]! }.sorted(); return v.isEmpty ? "-" : String(format: "%.1f", v[min(v.count - 1, Int(Double(v.count) * q))]) }
  print("\(id) \(got.count)/\(times) (no change: \(missed)) first ms p50 \(p("first", 0.5)) p95 \(p("first", 0.95)) max \(p("first", 1)) · last p95 \(p("last", 0.95))")
  if a.count > 3 { try JSONSerialization.data(withJSONObject: got).write(to: URL(fileURLWithPath: a[3])) }
  exit(0)
}
_ = NSApplication.shared
Task { @MainActor in do { try await go() } catch { print("ERR", error); exit(1) } }
RunLoop.main.run()
