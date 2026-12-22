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

registerAll()
let only = CommandLine.arguments.dropFirst().first
var failed = 0
let began = Date()
let wanted = checks.filter { only == nil || $0.0.contains(only!) }
for (name, run) in wanted {
  do { try run() } catch let f as Failure { failed += 1; print("✗ \(name)\n    \(f.what)") } catch { failed += 1; print("✗ \(name): \(error)") }
}
print("native editor: \(wanted.count - failed)/\(wanted.count) checks, \(Int(Date().timeIntervalSince(began) * 1000)) ms")
exit(failed == 0 ? 0 : 1)
