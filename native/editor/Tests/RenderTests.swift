// What the web draws: the cache and its queue (Renders) against the fake source, and the way through a real WKWebView
// (WebRenderer) against a page written here whose `pomeloRender` does what each test needs.
import AppKit
import WebKit

private func key(_ s: String, _ kind: RenderKey.Kind = .math(display: false), dark: Bool = false) -> RenderKey {
  RenderKey(kind: kind, source: s, size: 17, width: 0, dark: dark, colour: "#333")
}
/// One go of the main thread; how long it took.
@discardableResult private func turn() -> TimeInterval {
  let from = Date()
  RunLoop.main.run(until: from.addingTimeInterval(0.005))
  return Date().timeIntervalSince(from)
}
/// Lets the main thread go on until `done`; false: it took longer than `most` seconds. One long turn counts for little:
/// on a busy Mac it can take seconds, and nothing here has had its chance yet.
@discardableResult private func wait(_ most: TimeInterval = 10, _ done: () -> Bool) -> Bool {
  var spent: TimeInterval = 0
  while !done() {
    if spent > most { return false }
    spent += min(turn(), 0.1)
  }
  return true
}
/// A check that starts with nothing left to do on the main thread: what the editors of the checks before put off comes
/// all in one turn (seconds), and times here are hundredths.
private func calm(_ name: String, _ body: @escaping () throws -> Void) {
  check(name) {
    for _ in 0..<50 { if turn() < 0.03 { break } }
    try body()
  }
}
private func picture(_ r: Rendered?) -> Picture? { if case .picture(let p)? = r { return p } else { return nil } }

private let html = """
<!doctype html><meta charset=utf-8><body style="margin:0;background:transparent"><div id=a style="position:absolute;left:0;top:0"></div><script>
window.now = 0; window.most = 0; window.seen = [];
const nap = (ms) => new Promise((r) => setTimeout(r, ms));
const render = async (job) => {
  window.most = Math.max(window.most, ++window.now); window.seen.push(job.source);
  try {
    // (held, or WebKit collects it and says the call failed)
    if (job.source.startsWith('hang')) await new Promise((r) => { window.held = r; });
    if (job.source.startsWith('slow')) await nap(Number(job.source.slice(4)) || 300);
    if (job.source === 'bad') return { error: 'no such thing' };
    if (job.source === 'gone') return { gone: true };
    if (job.source === 'throw') throw new Error('page bug');
    if (job.source === 'odd') return { spans: [[-5, 3, 'keyword'], [9, 2, 'string'], [-9e18, 9e18, 'string'], [1e300, 1, 'string'], ['a', 1, 'string'], [1], [], [0, 3, 'keyword']] };
    if (job.source.startsWith('size')) return { w: Number(job.source.slice(4)), h: 5, spots: [{ x: 'a' }, 3], descent: 'a' };
    if (job.kind === 'code') return { spans: [[0, 3, 'keyword'], [4, 5, 'nothing'], [6, 9, 'string']] };
    const [w, h] = job.source.split('x').map(Number);
    a.style.cssText += `;width:${w}px;height:${h}px;background:${job.colour}`;
    return { w, h, descent: 4.5, spots: [{ x: w - 20, y: 5, w: 15, h: 15, action: 'note/7' }] };
  } finally { window.now--; }
};
const start = () => { window.pomeloRender = render; webkit.messageHandlers.pomeloRender?.postMessage('ready'); };
const late = Number(new URLSearchParams(location.search).get('late'));
late ? setTimeout(start, late) : start();
</script>
"""

/// Rust's part: opens a page when asked, forgets it when told.
private final class Pages {
  let source = WebRenderer()
  var web: WKWebView?
  var asks: [Bool] = []
  var opens = true
  let file: URL
  init(late: Int = 0) {
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("pomelo-render-\(UUID().uuidString)")
    try! FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let f = dir.appendingPathComponent("page.html")
    try! html.write(to: f, atomically: true, encoding: .utf8)
    file = late > 0 ? URL(string: f.absoluteString + "?late=\(late)")! : f
    source.ask = { [weak self] on in
      guard let self else { return }
      self.asks.append(on)
      if !on { self.web = nil } else if self.opens { DispatchQueue.main.async { [weak self] in self?.open() } }
    }
  }
  deinit { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
  func open() {
    let c = WKWebViewConfiguration()
    c.websiteDataStore = .nonPersistent()
    let v = WKWebView(frame: NSRect(x: 0, y: 0, width: 300, height: 200), configuration: c)
    v.loadFileURL(file, allowingReadAccessTo: file.deletingLastPathComponent())
    web = v
    source.attach(v)
  }
  func js(_ s: String) -> Any? {
    var out: Any?, done = false
    web!.evaluateJavaScript(s) { r, _ in (out, done) = (r, true) }
    wait { done }
    return out
  }
  func kill() { Darwin.kill(web!.value(forKey: "_webProcessIdentifier") as! pid_t, SIGKILL) }
}

func registerRenderTests() {
  calm("render: an encrypted article gone, its page goes with it") {
    let pages = Pages(), r = Rig("字\n$60x30$ 字\n$hang$ 字", at: 0)
    r.editor.renders = Renders(pages.source)
    try expect(wait { pages.web != nil && r.t.drawings.asked.map(\.source) == ["hang"] }, "the first one never came: \(r.t.drawings.asked.map(\.source))")
    let old = pages.web
    // the next one is in by then, and has something to be drawn
    r.editor.load("字\n$80x40$ 字")
    r.editor.wipe()
    try expect(pages.asks.contains(false) && pages.web !== old, "the page is there still: \(pages.asks)")
    try expect(wait { r.t.drawings.asked.isEmpty && pages.web != nil }, "the new one's never comes: \(r.t.drawings.asked.map(\.source))")
    try equal(pages.js("window.seen.join()") as? String, "80x40", "what the new page saw")
    // nothing more to draw: no page
    r.editor.load("")
    r.editor.wipe()
    try expect(pages.web == nil && pages.asks.last == false, "\(pages.asks)")
    let n = pages.asks.count
    r.editor.wipe()
    try equal(pages.asks.count, n, "there was none to close")
  }
  calm("render: one job per key") {
    let fake = FakeRenderer(delay: 0.02), r = Renders(fake)
    var came: [RenderKey] = []
    r.arrived = { came.append($0) }
    for _ in 0..<3 { try expect(r.get(key("a")) == nil, "nothing yet"); try expect(r.get(key("b")) == nil, "nothing yet") }
    try equal(fake.asked, [key("a")], "one at a time")
    try expect(wait { came.count == 2 }, "both arrive")
    try equal(came, [key("a"), key("b")])
    try expect(picture(r.get(key("a"))) != nil, "cached")
    try equal(fake.asked.count, 2)
    // whatever changes the look, or the article a note stands in, is another key
    var v = key("a"); v.article = 2
    try expect(r.get(key("a", dark: true)) == nil && r.get(v) == nil, "its own")
    try expect(Renders(nil).get(key("a")) == nil, "no source")
  }
  calm("render: arrived finds it cached and may ask for more") {
    let fake = FakeRenderer(), r = Renders(fake)
    var found = false
    r.arrived = { k in
      if k == key("a") { found = r.get(k) != nil; _ = r.get(key("b")) }
    }
    _ = r.get(key("a"))
    try expect(wait { r.get(key("b")) != nil }, "b")
    try expect(found, "a was in the cache")
    try equal(fake.asked, [key("a"), key("b")])
  }
  calm("render: want drops and orders what waits") {
    let fake = FakeRenderer(delay: 0.02), r = Renders(fake)
    for s in ["a", "b", "c", "d"] { _ = r.get(key(s)) }
    r.want([key("d"), key("never asked"), key("b"), key("d")])
    try expect(wait { r.get(key("b")) != nil }, "b")
    wait(0.1) { false }
    try equal(fake.asked, [key("a"), key("d"), key("b")])
    try expect(r.get(key("a")) != nil, "what was under way is kept")
    try expect(r.get(key("c")) == nil && fake.asked.last == key("c"), "asked for again when somebody wants it again")
  }
  calm("render: the least used go first") {
    let fake = FakeRenderer(), r = Renders(fake, most: (10, 1 << 30))
    for i in 0..<10 { _ = r.get(key("\(i)")) }
    try expect(wait { r.get(key("9")) != nil }, "ten")
    _ = r.get(key("0"))
    _ = r.get(key("more"))
    try expect(wait { fake.asked.count == 11 && r.get(key("more")) != nil }, "one more")
    try expect(r.get(key("0")) != nil, "used lately")
    try equal(fake.asked.count, 11)
    try expect(r.get(key("1")) == nil, "the oldest went")
    // by size: one that is too big alone still stays, or it would be asked for ever
    let big = Renders(FakeRenderer(), most: (100, 10))
    _ = big.get(key("a")); _ = big.get(key("b"))
    try expect(wait { big.get(key("b")) != nil }, "the newest stays")
    try expect(big.get(key("a")) == nil, "the other went")
  }
  calm("render: failed and gone are answers") {
    let fake = FakeRenderer(), r = Renders(fake)
    fake.instead = { $0.source == "bad" ? .failed("no") : .gone }
    _ = r.get(key("bad")); _ = r.get(key("away", .note))
    try expect(wait { r.get(key("away", .note)) != nil }, "both")
    guard case .failed("no")? = r.get(key("bad")), case .gone? = r.get(key("away", .note)) else { throw Failure(what: "as they were") }
    try equal(fake.asked.count, 2)
  }
  calm("render: no answer is asked for once more, then left alone") {
    let fake = FakeRenderer(), r = Renders(fake, patience: 0.05, pause: 1)
    fake.mute = { $0.source == "hang" }
    _ = r.get(key("hang")); _ = r.get(key("b"))
    try expect(wait { r.get(key("b")) != nil }, "the next gets its turn")
    try equal(fake.asked, [key("hang"), key("hang"), key("b")])
    try equal(fake.dropped, [key("hang"), key("hang")])
    try expect(r.get(key("hang")) == nil, "not cached")
    try equal(fake.asked.count, 3, "not at every draw")
    // nobody asks again, nothing on the screen has changed
    fake.mute = { _ in false }
    var came: [RenderKey] = []
    r.arrived = { came.append($0) }
    try expect(wait { !came.isEmpty }, "after the pause it is tried again")
    try equal(came, [key("hang")])
    try equal(fake.asked.count, 4)
  }
  calm("render: what was left alone is let go of") {
    let fake = FakeRenderer(), r = Renders(fake, patience: 0.02, pause: 1.5)
    let left = { (Mirror(reflecting: r).children.first { $0.label == "silent" }!.value as! [RenderKey: (timer: Timer, wanted: Bool)]).count }
    fake.mute = { _ in true }
    let keys = ["a", "b", "c"].map { key($0) }
    keys.forEach { _ = r.get($0) }
    try expect(wait { fake.asked.count == 6 && left() > 0 }, "each twice")
    // scrolled away, then one of them back
    r.want([])
    r.want([keys[2]])
    try expect(wait { fake.asked.count == 8 }, "the one on the screen")
    r.want([])
    try expect(wait { left() == 0 }, "\(left()) still kept")
    wait(1.8) { false }
    try equal(fake.asked, [keys[0], keys[0], keys[1], keys[1], keys[2], keys[2], keys[2], keys[2]])
    // an answer that comes in the meantime ends it as well
    let slow = FakeRenderer(delay: 0.3), s = Renders(slow, patience: 0.05, pause: 0.6)
    _ = s.get(key("a"))
    try expect(wait { s.get(key("a")) != nil }, "late")
    wait(1) { false }
    try equal(slow.asked.count, 2)
  }
  calm("render: é is not e + ´") {
    let one = "let s = \"é\"; 42", two = "let s = \"e\u{301}\"; 42"
    try expect(one == two, "(they are to Swift)")
    let fake = FakeRenderer(), r = Renders(fake)
    let a = key(one, .code(lang: "js")), b = key(two, .code(lang: "js"))
    _ = r.get(a); _ = r.get(b)
    try expect(wait { r.get(a) != nil && r.get(b) != nil }, "both")
    guard case .spans(let x)? = r.get(a), case .spans(let y)? = r.get(b) else { throw Failure(what: "spans") }
    try equal([x.last!.range.location, y.last!.range.location], [13, 14])
    var v = key("a"), w = key("a")
    (v.colour, w.colour) = ("é", "e\u{301}")
    try expect(v != w && key("", .mark("é")) != key("", .mark("e\u{301}")) && key("", .code(lang: "é")) != key("", .code(lang: "e\u{301}")), "wherever it is")
    try expect(a == key(one, .code(lang: "js")) && key("a", .note) != key("a", .diagram) && key("a") != key("a", .math(display: true)), "the rest as ever")
  }
  calm("render: a lost job nobody wants isn't asked again") {
    let fake = FakeRenderer(), r = Renders(fake, patience: 0.05)
    fake.mute = { $0.source == "hang" }
    _ = r.get(key("hang")); _ = r.get(key("b"))
    r.want([key("b")])
    try expect(wait { r.get(key("b")) != nil }, "b")
    try equal(fake.asked, [key("hang"), key("b")])
  }
  calm("render: an answer after all is taken") {
    let fake = FakeRenderer(delay: 0.12), r = Renders(fake, patience: 0.05)
    var came: [RenderKey] = []
    r.arrived = { came.append($0) }
    _ = r.get(key("a"))
    try expect(wait { r.get(key("a")) != nil }, "late, but right")
    wait(0.3) { false }
    try equal(came, [key("a")], "said once")
  }
  calm("render: forget") {
    let fake = FakeRenderer(delay: 0.03), r = Renders(fake)
    _ = r.get(key("a", .note)); _ = r.get(key("b"))
    try expect(wait { r.get(key("b")) != nil }, "both")
    r.forget { $0.kind == .note }
    try expect(r.get(key("a", .note)) == nil && r.get(key("b")) != nil, "only the notes")
    // forgotten while on its way: that answer is the old look
    r.forget { $0.kind == .note }
    try expect(wait { r.get(key("a", .note)) != nil }, "drawn anew")
    try equal(fake.asked, [key("a", .note), key("b"), key("a", .note), key("a", .note)])
  }
  calm("render: the fake draws every kind") {
    for (k, w) in [(RenderKey.Kind.math(display: true), 0), (.diagram, 300), (.note, 400), (.mark("pm-star"), 0)] as [(RenderKey.Kind, CGFloat)] {
      var q = key("x\ny", k); q.width = w
      let p = picture(FakeRenderer.draw(q)), again = picture(FakeRenderer.draw(q))
      try expect(p != nil && p!.size.width > 0 && p!.size == again!.size && (w == 0 || p!.size.width <= w), "\(k)")
    }
    let code = "let 甲 = \"😀\" // 12\nreturn 12"
    guard case .spans(let s) = FakeRenderer.draw(key(code, .code(lang: "js"))) else { throw Failure(what: "spans") }
    try equal(s.map { "\($0.tone.rawValue):\((code as NSString).substring(with: $0.range))" }, ["keyword:let", "string:\"😀\"", "comment:// 12", "keyword:return", "number:12"])
  }
  calm("render: web: measured and taken as a PDF") {
    let pages = Pages(), r = Renders(pages.source)
    var k = key("120x500"); k.colour = "rgb(255,0,0)"
    _ = r.get(k)
    try expect(wait { r.get(k) != nil }, "a picture")
    guard let p = picture(r.get(k)) else { throw Failure(what: "\(r.get(k)!)") }
    try equal(p.size, NSSize(width: 120, height: 500))
    try equal(p.image.size, p.size)
    try equal(p.descent, 4.5)
    try equal(p.spots.map(\.rect), [NSRect(x: 100, y: 5, width: 15, height: 15)])
    try equal(p.spots.map(\.action), ["note/7"])
    try expect(p.image.representations.first is NSPDFImageRep && p.bytes > 0, "a PDF")
    // (taller than the page's window: whole all the same)
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 240, pixelsHigh: 1000, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    p.image.draw(in: NSRect(x: 0, y: 0, width: 240, height: 1000))
    NSGraphicsContext.current = nil
    for y in [2, 998] { try expect((rep.colorAt(x: 120, y: y)?.redComponent ?? 0) > 0.9 && rep.colorAt(x: 120, y: y)!.alphaComponent > 0.9, "red at \(y): \(rep.colorAt(x: 120, y: y)!)") }
    try equal(pages.asks, [true])
  }
  calm("render: web: nothing under it") {
    let pages = Pages(), r = Renders(pages.source)
    var k = key("50x50"); k.colour = "transparent"
    _ = r.get(k)
    try expect(wait { r.get(k) != nil }, "a picture")
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 50, pixelsHigh: 50, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    picture(r.get(k))!.image.draw(in: NSRect(x: 0, y: 0, width: 50, height: 50))
    NSGraphicsContext.current = nil
    try equal(rep.colorAt(x: 25, y: 25)!.alphaComponent, 0)
  }
  calm("render: web: the other answers") {
    let pages = Pages(), r = Renders(pages.source)
    let keys = [key("bad"), key("gone"), key("abc de fgh", .code(lang: "js"))]
    keys.forEach { _ = r.get($0) }
    try expect(wait { r.get(keys[2]) != nil }, "all")
    guard case .failed("no such thing")? = r.get(keys[0]), case .gone? = r.get(keys[1]), case .spans(let s)? = r.get(keys[2]) else { throw Failure(what: "kinds") }
    try equal(s.map(\.range), [NSRange(location: 0, length: 3), NSRange(location: 6, length: 3)])
    try equal(s.map(\.tone), [.keyword, .string])
    let odd = ["odd", "size1e300", "size-1", "sizeNaN", "sizeInfinity"].map { key($0) }
    odd.forEach { _ = r.get($0) }
    try expect(wait { odd.allSatisfy { r.get($0) != nil } }, "the odd ones")
    guard case .spans(let some)? = r.get(odd[0]) else { throw Failure(what: "odd spans") }
    try equal(some.map(\.range), [NSRange(location: 0, length: 3)])
    for k in odd.dropFirst() { guard case .failed? = r.get(k) else { throw Failure(what: k.source) } }
  }
  calm("render: web: waits for the page, then one at a time") {
    let pages = Pages(late: 200)
    var got: [String] = []
    let ask = { (s: String) in pages.source.render(key(s)) { r in got.append(picture(r).map { "\($0.size.width)" } ?? "-") } }
    ask("slow"); ask("10x10")
    wait(0.1) { false }
    try equal(got, [])
    try expect(wait { pages.js("now") as? Int == 1 }, "under way")
    ask("20x20")
    // ("slow" says no size)
    try expect(wait { got.count == 3 }, "\(got)")
    try equal(got, ["-", "10.0", "20.0"])
    try equal(pages.js("[most, seen.join()].join('|')") as? String, "1|slow,10x10,20x20")
  }
  calm("render: web: a page that hangs is replaced") {
    let pages = Pages(), r = Renders(pages.source, patience: 2)
    _ = r.get(key("10x10"))
    try expect(wait { r.get(key("10x10")) != nil }, "a page")
    let first = pages.web
    _ = r.get(key("hang")); _ = r.get(key("20x20"))
    try expect(wait { r.get(key("20x20")) != nil }, "the next is drawn")
    try expect(pages.web !== first, "by another page")
    try equal(pages.asks, [true, false, true, false, true])
  }
  calm("render: web: a page whose process ended loads again") {
    let pages = Pages(), r = Renders(pages.source)
    _ = r.get(key("10x10"))
    try expect(wait { r.get(key("10x10")) != nil }, "a page")
    let first = pages.web
    // while it draws
    _ = r.get(key("slow")); _ = r.get(key("20x20"))
    wait(0.1) { false }
    pages.kill()
    try expect(wait { r.get(key("20x20")) != nil }, "goes on")
    try equal(pages.js("seen.join()") as? String, "slow,20x20", "the one it was drawing, again")
    // while it rests
    pages.kill()
    wait(0.3) { false }
    _ = r.get(key("30x30"))
    try expect(wait { r.get(key("30x30")) != nil }, "goes on after a rest")
    try expect(pages.web === first, "in the same window")
    try equal(pages.asks, [true])
  }
  calm("render: web: a page that keeps failing is given up") {
    let pages = Pages(), r = Renders(pages.source)
    _ = r.get(key("throw")); _ = r.get(key("20x20"))
    try expect(wait { r.get(key("20x20")) != nil }, "the next is drawn")
    try expect(r.get(key("throw")) == nil, "not cached")
  }
  calm("render: web: a window that closed or never opened") {
    let pages = Pages(), r = Renders(pages.source, patience: 2)
    _ = r.get(key("slow"))
    try expect(wait { pages.web?.isLoading == false }, "open")
    wait(0.1) { false }
    pages.web = nil
    pages.source.detach()
    try expect(wait { r.get(key("slow")) != nil }, "drawn in another")
    try equal(pages.asks, [true, true])
    pages.web = nil
    pages.source.detach()
    pages.opens = false
    _ = r.get(key("10x10"))
    pages.source.detach()
    try equal(pages.asks, [true, true, true, true], "at once: something waits")
    for _ in 0..<5 { pages.source.detach() }
    try equal(pages.asks.count, 4, "not on and on")
    try expect(wait { pages.asks.count > 4 }, "asked for again when its time is up")
    pages.opens = true
    _ = r.get(key("20x20"))
    try expect(wait { r.get(key("20x20")) != nil }, "drawn once one opens")
  }
  calm("render: web: the page goes after a rest, not before") {
    let pages = Pages(), r = Renders(pages.source)
    pages.source.idle = 1
    for i in 1...4 {
      _ = r.get(key("\(i)0x10"))
      try expect(wait { r.get(key("\(i)0x10")) != nil }, "\(i)")
      wait(0.1) { false }
    }
    _ = r.get(key("slow1500"))
    try expect(wait { r.get(key("slow1500")) != nil }, "a job longer than the rest")
    try equal(pages.asks, [true])
    try expect(wait { pages.asks.count == 2 }, "goes")
    try equal(pages.asks, [true, false])
    _ = r.get(key("50x10"))
    try expect(wait { r.get(key("50x10")) != nil }, "another one opens")
    try equal(pages.asks, [true, false, true])
  }
  calm("render: web: quitting ends it") {
    let pages = Pages(), r = Renders(pages.source, patience: 1)
    _ = r.get(key("slow"))
    try expect(wait { pages.web != nil }, "open")
    pages.source.stop()
    let asks = pages.asks
    _ = r.get(key("10x10"))
    pages.source.detach()
    wait(2.5) { false }
    try expect(r.get(key("slow")) == nil && r.get(key("10x10")) == nil, "nothing more")
    try equal(pages.asks, asks)
  }
}
