// The render page (render.html, src/render/main.ts) as a source: `pomeloRender(job)` puts the thing at the page's top-left
// and says how big it is, then that box is taken as a PDF, sharp at any scale. The page's window is Rust's (render.rs):
// `ask(true)` when there is work and no page, `ask(false)` when a page may go. All on the main thread. Rules:
// - Nothing is sent before the page says it is ready. One job at a time, from its JavaScript to its PDF: the page shows
//   one thing. An answer counts only for the page (`page`) and the job (`no`) it was asked of.
// - Any error from WebKit means the page is gone (what can't be drawn comes back as an answer): the job is lost, the page
//   loads again. A page that hangs (`drop`) can't be reloaded, so another window is asked for.
// - After an encrypted article (`wipe`) the page goes as an idle one does: what it drew last and what it keeps go with it.
import AppKit
import WebKit

final class WebRenderer: NSObject, RenderSource, WKScriptMessageHandler {
  var lost: ((RenderKey) -> Void)?
  var ask: ((Bool) -> Void)?
  /// With no work for this long the page goes.
  var idle: TimeInterval = 300

  private weak var web: WKWebView?
  private var page = 0
  private var ready = false
  private var asked = false
  /// Asked again for one that went before it was ready, and none has been ready since.
  private var askedAgain = false
  private var stopped = false
  /// The first is the one the page has while `busy`.
  private var jobs: [(no: Int, key: RenderKey, done: (Rendered) -> Void)] = []
  private var no = 0
  private var busy = false
  private var rest: Timer?

  func attach(_ web: WKWebView) {
    guard !stopped else { return }
    letGo()
    self.web = web
    web.setValue(false, forKey: "drawsBackground")
    let c = web.configuration.userContentController
    c.removeScriptMessageHandler(forName: "pomeloRender")
    c.add(self, name: "pomeloRender")
    greet()
    lose()
  }

  /// The page is gone, or couldn't be opened. What waits asks for another at once, but once only: where none can be opened
  /// this is called again straight away, and the next one is asked for when the job's time is up.
  func detach() {
    letGo()
    lose()
    if !jobs.isEmpty, !asked, !askedAgain {
      askedAgain = true
      pump()
    }
  }

  /// Pomelo quits.
  func stop() {
    stopped = true
    letGo()
    jobs = []
  }

  func render(_ key: RenderKey, done: @escaping (Rendered) -> Void) {
    guard !stopped else { return }
    no += 1
    jobs.append((no, key, done))
    pump()
  }

  func drop(_ key: RenderKey) {
    guard let i = jobs.firstIndex(where: { $0.key == key }) else { return }
    jobs.remove(at: i)
    // the first: the page hangs, or never came
    if i == 0 {
      busy = false
      letGo()
      ask?(false)
    }
    pump()
  }

  func wipe() {
    let had = web != nil || asked
    jobs = []
    busy = false
    askedAgain = false
    letGo()
    if had, !stopped { ask?(false) }
  }

  /// The page says it is ready, at every load; or it was before anyone listened (`greet`).
  func userContentController(_ c: WKUserContentController, didReceive message: WKScriptMessage) {
    if message.webView === web { greeted() }
  }
  private func greet() {
    web?.evaluateJavaScript("typeof window.pomeloRender === 'function'") { [weak self, page] r, _ in
      if let self, self.page == page, r as? Bool == true { self.greeted() }
    }
  }
  private func greeted() {
    ready = web != nil
    askedAgain = false
    pump()
  }

  /// Whatever the page there was still says isn't listened to.
  private func letGo() {
    page += 1
    web = nil
    ready = false
    asked = false
    rest?.invalidate()
    rest = nil
  }

  /// The job under way ends without an answer.
  private func lose() {
    guard busy else { return }
    busy = false
    lost?(jobs.removeFirst().key)
  }

  private func pump() {
    guard !busy, !stopped else { return }
    rest?.invalidate()
    rest = nil
    guard let job = jobs.first else {
      guard web != nil else { return }
      let t = Timer(timeInterval: idle, repeats: false) { [weak self] _ in
        guard let self, self.jobs.isEmpty, !self.busy else { return }
        self.letGo()
        self.ask?(false)
      }
      RunLoop.main.add(t, forMode: .common)
      rest = t
      return
    }
    guard let web else {
      if !asked {
        asked = true
        ask?(true)
      }
      return
    }
    guard ready else { return }
    busy = true
    web.callAsyncJavaScript("return await window.pomeloRender(job)", arguments: ["job": Self.written(job.key)], in: nil, in: .page) { [weak self, page] r in
      guard let self, self.waits(page, job.no) else { return }
      switch r {
      case .success(let answer): self.take(answer as? [String: Any] ?? [:], web, job.no)
      case .failure: self.crashed()
      }
    }
  }
  private func waits(_ page: Int, _ no: Int) -> Bool { page == self.page && busy && jobs.first?.no == no }

  private func crashed() {
    page += 1
    ready = false
    // once WebKit is through with the end of the process (sooner it is ignored); Tauri's windows do it by themselves
    DispatchQueue.main.async { [weak self, page] in
      if let self, self.page == page, let web = self.web, !web.isLoading { web.reload() }
    }
    lose()
  }

  private func finish(_ value: Rendered) {
    busy = false
    jobs.removeFirst().done(value)
    pump()
  }

  private func take(_ a: [String: Any], _ web: WKWebView, _ no: Int) {
    if a["gone"] != nil { return finish(.gone) }
    if let e = a["error"] as? String { return finish(.failed(e)) }
    if let spans = a["spans"] as? [[Any]] {
      return finish(.spans(spans.compactMap { s in
        guard s.count == 3, let from = s[0] as? Int, let to = s[1] as? Int, 0 <= from, from <= to, let tone = (s[2] as? String).flatMap(CodeTone.init) else { return nil }
        return (NSRange(location: from, length: to - from), tone)
      }))
    }
    guard let w = a["w"] as? Double, let h = a["h"] as? Double, w > 0, h > 0, max(w, h) < 1e6 else { return finish(.failed("画不出来")) }
    let size = NSSize(width: w, height: h)
    let pdf = WKPDFConfiguration()
    let scale = a["scale"] as? Double ?? 1
    pdf.rect = NSRect(x: 0, y: 0, width: w * scale, height: h * scale)
    web.createPDF(configuration: pdf) { [weak self, page] r in
      guard let self, self.waits(page, no) else { return }
      guard case .success(let data) = r else { return self.crashed() }
      guard let image = NSImage(data: data) else { return self.finish(.failed("画不出来")) }
      image.size = size
      let spots = (a["spots"] as? [[String: Any]] ?? []).compactMap { s -> (rect: NSRect, action: String)? in
        guard let x = s["x"] as? Double, let y = s["y"] as? Double, let w = s["w"] as? Double, let h = s["h"] as? Double, let action = s["action"] as? String else { return nil }
        return (NSRect(x: x, y: y, width: w, height: h), action)
      }
      self.finish(.picture(Picture(image: image, size: size, descent: a["descent"] as? Double ?? 0, spots: spots, bytes: data.count)))
    }
  }

  /// main.ts `Job`.
  private static func written(_ key: RenderKey) -> [String: Any] {
    var kind = "", lang = "", mark = "", display = false
    switch key.kind {
    case .math(let d): (kind, display) = ("math", d)
    case .diagram: kind = "diagram"
    case .code(let l): (kind, lang) = ("code", l)
    case .note: kind = "note"
    case .mark(let m): (kind, mark) = ("mark", m)
    }
    return ["kind": kind, "source": key.source, "display": display, "lang": lang, "mark": mark, "size": Double(key.size), "width": Double(key.width), "dark": key.dark, "colour": key.colour, "article": key.article]
  }
}
