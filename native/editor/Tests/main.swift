// The tests (scripts/native.sh test [name]): no XCTest here, so each file registers its checks; one line each, non-zero exit
// when any failed. AppKit is available but no window is shown and nothing needs the screen.
import AppKit

struct Failure: Error { let what: String }
var checks: [(String, () throws -> Void)] = []
func check(_ name: String, _ run: @escaping () throws -> Void) { checks.append((name, run)) }
func expect(_ ok: Bool, _ what: @autoclosure () -> String, _ file: StaticString = #fileID, _ line: UInt = #line) throws {
  if !ok { throw Failure(what: "\(file):\(line) \(what())") }
}
func equal<T: Equatable>(_ got: T, _ want: T, _ what: String = "", _ file: StaticString = #fileID, _ line: UInt = #line) throws {
  if got != want { throw Failure(what: "\(file):\(line) \(what)\n    got  \(got)\n    want \(want)") }
}
/// The same numbers on every run (SplitMix64).
struct Seeded: RandomNumberGenerator {
  var state: UInt64
  init(_ seed: UInt64) { state = seed }
  mutating func next() -> UInt64 {
    state &+= 0x9E37_79B9_7F4A_7C15
    var z = state
    z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
    z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
    return z ^ (z >> 31)
  }
}

// (`-parity [texts.json]`: no checks, Manifest.swift's lists)
// The bars lie over the words: the system's own way takes 17 pt off them while a mouse is plugged in.
UserDefaults.standard.removeVolatileDomain(forName: UserDefaults.argumentDomain)
UserDefaults.standard.setVolatileDomain(["AppleShowScrollBars": "WhenScrolling"], forName: UserDefaults.argumentDomain)
if let i = CommandLine.arguments.firstIndex(of: "-parity") {
  try printManifests(CommandLine.arguments.dropFirst(i + 1).first)
  exit(0)
}
setvbuf(stdout, nil, _IOLBF, 0)
// (`-long [seeds] [-steps n] [-every n]`, `-soak <minutes> [seed] [-reopen <seconds>]`: only that, LongTests.swift)
if CommandLine.arguments.contains("-long") || CommandLine.arguments.contains("-soak") { exit(runLong(Array(CommandLine.arguments.dropFirst()))) }
// (light, whatever the Mac is just now: a view made afresh to compare with looks as the app does, not as the page said)
NSApplication.shared.appearance = NSAppearance(named: .aqua)
registerAll()
let only = CommandLine.arguments.dropFirst().first { !$0.hasPrefix("-") } // (`-v`: each name before it runs)
var failed = 0
let began = Date()
// (`-1/4`: the first of four parts, run side by side)
let part = CommandLine.arguments.compactMap { a -> (Int, Int)? in let n = a.dropFirst().split(separator: "/").compactMap { Int($0) }; return a.hasPrefix("-") && n.count == 2 ? (n[0] - 1, n[1]) : nil }.first
let wanted = checks.filter { only == nil || $0.0.contains(only!) }.enumerated().filter { part == nil || (checks.count - $0.offset) % part!.1 == part!.0 }.map(\.element)
for (name, run) in wanted {
  if CommandLine.arguments.contains("-v") { print("· \(name)") }
  // (what one leaves behind is let go before the next, as after an event: hundreds of windows alive slow the later ones down)
  do { try autoreleasepool(invoking: run) } catch let f as Failure { failed += 1; print("✗ \(name)\n    \(f.what)") } catch { failed += 1; print("✗ \(name): \(error)") }
  // (AppKit keeps views in blocks waiting for the main loop: thousands of them let go at once held up the next check that waits for something)
  RunLoop.main.run(until: Date().addingTimeInterval(0.002))
}
print("native editor: \(wanted.count - failed)/\(wanted.count) checks, \(Int(Date().timeIntervalSince(began) * 1000)) ms")
exit(failed == 0 ? 0 : 1)
