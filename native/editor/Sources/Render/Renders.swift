// What the web draws for the editor (src/render/, in a hidden window): formulas, diagrams, set-in notes, stickers as
// pictures, code as coloured ranges. This is the one cache, by everything that changes the look; it never touches the
// document. All on the main thread. Rules:
// - One job at the source at a time, the rest wait here, so the ones nobody looks at any more can still be dropped.
// - Every answer goes into the cache (`failed` and `gone` too). No answer isn't one: a job the source lost, or says nothing
//   about for `patience`, is asked once more if it is still wanted, then left alone for `pause`, or a diagram that hangs
//   would hold up the others every time its line is drawn. Then, if it is still wanted, it is asked for again from here:
//   nothing on the screen changes, so nobody else would. An answer that comes after all is taken.
import AppKit

/// Equal is UTF-16 for UTF-16: to Swift é is e + ´ too, but the ranges in the answer aren't the same. (The hash may be Swift's.)
struct RenderKey: Hashable {
  enum Kind: Hashable {
    case math(display: Bool), diagram, code(lang: String), note
    /// `pm-<key>` an icon written in the text (`:pm-<key>:`), `module/<id>` the sticker a module wears (a link's),
    /// `icons/<file>` a drawn icon (a callout's head).
    case mark(String)

    static func == (a: Kind, b: Kind) -> Bool {
      switch (a, b) {
      case (.math(let x), .math(let y)): return x == y
      case (.diagram, .diagram), (.note, .note): return true
      case (.code(let x), .code(let y)), (.mark(let x), .mark(let y)): return same(x, y)
      default: return false
      }
    }
  }
  var kind: Kind
  /// TeX, mermaid, the code, the embed's target; "" for a mark.
  var source: String
  /// The body font's, pt.
  var size: CGFloat
  /// The room it may take (diagram, note); 0 when it doesn't matter.
  var width: CGFloat
  var dark: Bool
  /// CSS colour of the words around it (math, mark); "" when it doesn't matter.
  var colour: String
  /// The article a set-in note stands in; 0 when it doesn't matter.
  var article = 0

  static func == (a: RenderKey, b: RenderKey) -> Bool {
    a.kind == b.kind && a.size == b.size && a.width == b.width && a.dark == b.dark && same(a.colour, b.colour) && a.article == b.article && same(a.source, b.source)
  }
}

/// highlight.js's classes in the groups articles.css colours (src/render/code.ts); the theme has the colours.
enum CodeTone: String, CaseIterable { case comment, keyword, string, number, title, meta, deletion }

final class Picture {
  let image: NSImage
  let size: NSSize
  /// Below the baseline; 0 for a block.
  let descent: CGFloat
  /// What can be clicked, from the picture's top left, y down: `note/<id>` opens that note.
  let spots: [(rect: NSRect, action: String)]
  /// What it takes in memory, about.
  let bytes: Int
  init(image: NSImage, size: NSSize, descent: CGFloat = 0, spots: [(rect: NSRect, action: String)] = [], bytes: Int = 0) {
    (self.image, self.size, self.descent, self.spots, self.bytes) = (image, size, descent, spots, bytes)
  }
}

enum Rendered {
  case picture(Picture)
  /// In the code, UTF-16, in order.
  case spans([(range: NSRange, tone: CodeTone)])
  /// What to show in its place (a formula: its source).
  case failed(String)
  /// The note (or the sticker) isn't there.
  case gone

  fileprivate var bytes: Int {
    switch self {
    case .picture(let p): return p.bytes + 256
    case .spans(let s): return s.count * 40 + 64
    default: return 64
    }
  }
}

protocol RenderSource: AnyObject {
  /// `done` once and later, never before this returns; never when the job is lost.
  func render(_ key: RenderKey, done: @escaping (Rendered) -> Void)
  /// It took too long: whoever asked stopped waiting.
  func drop(_ key: RenderKey)
  /// Nothing it has been asked is to stay anywhere: no answer comes to any of it.
  func wipe()
  /// To be called when a job ends without an answer (the page crashed or closed). `Renders` sets it.
  var lost: ((RenderKey) -> Void)? { get set }
}
extension RenderSource {
  func drop(_ key: RenderKey) {}
  func wipe() {}
  var lost: ((RenderKey) -> Void)? { get { nil } set {} }
}

final class Renders {
  private let source: RenderSource?
  private let patience: TimeInterval
  private let pause: TimeInterval
  private let most: (count: Int, bytes: Int)
  /// Main thread, after it is in the cache.
  var arrived: ((RenderKey) -> Void)?

  private var cache: [RenderKey: (value: Rendered, bytes: Int, used: Int)] = [:]
  private var bytes = 0
  private var uses = 0
  private var waiting: [RenderKey] = []
  private var running: (key: RenderKey, again: Bool, wanted: Bool, timer: Timer)?
  /// Left alone until the timer goes; whether anybody still wants it then.
  private var silent: [RenderKey: (timer: Timer, wanted: Bool)] = [:]
  /// How many times something was forgotten: an answer asked for before the last one may be the old look.
  private var forgets = 0

  init(_ source: RenderSource?, patience: TimeInterval = 10, pause: TimeInterval = 60, most: (count: Int, bytes: Int) = (4000, 128 << 20)) {
    (self.source, self.patience, self.pause, self.most) = (source, patience, pause, most)
    source?.lost = { [weak self] in self?.lost($0) }
  }
  deinit {
    running?.timer.invalidate()
    silent.values.forEach { $0.timer.invalidate() }
  }

  /// Cached, or nil: nobody is asked.
  func kept(_ key: RenderKey) -> Rendered? {
    guard let hit = cache[key] else { return nil }
    uses += 1
    cache[key]!.used = uses
    return hit.value
  }
  /// What was here and had to make room.
  private(set) var fallen = Set<RenderKey>()

  /// Cached, or nil and the job is on its way (once per key).
  func get(_ key: RenderKey) -> Rendered? {
    if let hit = kept(key) { return hit }
    if running?.key == key { running!.wanted = true }
    guard source != nil, running?.key != key, !waiting.contains(key) else { return nil }
    if silent[key] != nil {
      silent[key]!.wanted = true
      return nil
    }
    waiting.append(key)
    next()
    return nil
  }

  /// Jobs still waiting that nobody wants any more are dropped, the rest go in this order.
  func want(_ keys: [RenderKey]) {
    var left = Set(waiting)
    waiting = keys.filter { left.remove($0) != nil }
    if let r = running { running!.wanted = keys.contains(r.key) }
    for key in silent.keys { silent[key]!.wanted = keys.contains(key) }
  }

  /// E.g. an embedded note changed. Whoever draws them asks again.
  func forget(_ kind: (RenderKey) -> Bool) {
    forgets += 1
    for (key, e) in cache where kind(key) {
      bytes -= e.bytes
      cache[key] = nil
    }
    for key in silent.keys where kind(key) { endSilence(key) }
  }

  /// Nothing is left of any of it, not as a key either; what is on its way isn't taken when it comes.
  func wipe() {
    forgets += 1
    (cache, bytes, waiting, fallen) = ([:], 0, [], [])
    for key in Array(silent.keys) { endSilence(key) }
    running?.timer.invalidate()
    running = nil
    source?.wipe()
  }

  private func next() {
    guard running == nil, !waiting.isEmpty else { return }
    send(waiting.removeFirst(), again: false)
  }

  private func send(_ key: RenderKey, again: Bool) {
    let timer = Timer(timeInterval: patience, repeats: false) { [weak self] _ in
      self?.source?.drop(key)
      self?.lost(key)
    }
    RunLoop.main.add(timer, forMode: .common)
    running = (key, again, true, timer)
    source?.render(key) { [weak self, forgets] in self?.answered(key, $0, asked: forgets) }
  }

  private func lost(_ key: RenderKey) {
    guard let r = running, r.key == key else { return }
    r.timer.invalidate()
    running = nil
    if r.wanted && !r.again { return send(key, again: true) }
    if r.wanted { silence(key) }
    next()
  }

  private func silence(_ key: RenderKey) {
    let timer = Timer(timeInterval: pause, repeats: false) { [weak self] _ in
      guard let self, self.endSilence(key) else { return }
      self.waiting.append(key)
      self.next()
    }
    RunLoop.main.add(timer, forMode: .common)
    silent[key] = (timer, true)
  }
  /// Whether it is still wanted.
  @discardableResult private func endSilence(_ key: RenderKey) -> Bool {
    guard let s = silent.removeValue(forKey: key) else { return false }
    s.timer.invalidate()
    return s.wanted
  }

  private func answered(_ key: RenderKey, _ value: Rendered, asked: Int) {
    let r = running?.key == key ? running : nil
    if r != nil {
      r!.timer.invalidate()
      running = nil
    }
    if asked != forgets {
      // the old look, perhaps
      if r?.wanted == true { waiting.insert(key, at: 0) }
    } else if cache[key] == nil {
      keep(key, value)
      arrived?(key)
    }
    next()
  }

  private func keep(_ key: RenderKey, _ value: Rendered) {
    uses += 1
    endSilence(key)
    waiting.removeAll { $0 == key }
    fallen.remove(key)
    cache[key] = (value, value.bytes, uses)
    bytes += value.bytes
    // (a tenth at once, so a full cache isn't searched at every arrival; the newest always stays)
    guard cache.count > most.count || bytes > most.bytes else { return }
    for (k, e) in cache.sorted(by: { $0.value.used < $1.value.used }) {
      guard k != key, cache.count > most.count * 9 / 10 || bytes > most.bytes / 10 * 9 else { break }
      bytes -= e.bytes
      cache[k] = nil
      fallen.insert(k)
    }
    if fallen.count > 20000 { fallen = [] }
  }
}
