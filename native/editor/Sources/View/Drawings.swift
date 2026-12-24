// The pictures the words are drawn with: what the web renders (`Renders`: formulas, diagrams, notes, stickers, code's
// colours) and the article's own files. A file's size is read at once from its head (its place is right before it is
// seen); the picture itself is decoded behind, no larger than it is shown. Whatever arrives is only told: when the view
// takes it in is the view's.
import AppKit
import ImageIO

/// Something a click opens.
enum LinkTarget: Equatable {
  case url(String)
  /// What `[[…]]` names, as links.rs reads it.
  case wiki(String)
  /// An attachment.
  case file(String)
  case tag(String)
  case note(Int)
}

/// What a `[[…]]` turned out to name: nothing; a note, and how that begins.
struct Linked: Equatable { var gone = false; var hint: String? }

final class Drawings {
  enum Come: Hashable { case render(RenderKey), file(String), link(NSString) }
  /// Main thread, never while something is being asked for here.
  var arrived: ((Come) -> Void)?
  var renders = Renders(nil) {
    didSet {
      oldValue.arrived = nil
      (asked, untaken) = ([], [])
      renders.arrived = { [weak self] k in
        guard let self else { return }
        asked.remove(k)
        untaken.insert(k)
        arrived?(.render(k))
      }
    }
  }
  /// Asked for and not there yet.
  private(set) var asked = Set<RenderKey>()
  /// There, but the view hasn't taken them in yet: until it does nobody is to see them.
  var untaken = Set<RenderKey>()
  /// The article's attachments: what each is called → the file. (`NSString`: to `String` an accent is the same however it is
  /// written, and an article may have one of each.)
  var files: [NSString: URL] = [:] { didSet { (keys, meant) = (nil, [:]) } }
  /// Those whose file isn't on this Mac: they are attachments all the same.
  var missing = Set<NSString>() { didSet { (keys, meant) = (nil, [:]) } }
  func attached(_ name: String) -> Bool { named(name) != nil }

  private var keys: [String: NSString]?
  /// What names that aren't an attachment's own were found to stand for: asked with every line and every drawing.
  private var meant: [NSString: NSString?] = [:]
  /// The attachment a name written in the text stands for (attachments.rs `Names`).
  private func named(_ name: String) -> NSString? {
    let n = name as NSString
    if files[n] != nil || missing.contains(n) { return n }
    if files.isEmpty && missing.isEmpty { return nil }
    if let m = meant[n] { return m }
    func key(_ n: NSString) -> String { n.precomposedStringWithCanonicalMapping.lowercased().replacingOccurrences(of: "ς", with: "σ") }
    if keys == nil {
      keys = [:]
      for n in missing.union(files.keys) {
        let k = key(n)
        if let had = keys![k], had.compare(n as String, options: .literal) == .orderedAscending { continue }
        keys![k] = n
      }
    }
    let m = keys![key(n)]
    meant[n] = .some(m)
    return m
  }
  /// (as the system is, till the view is in a window: else all of a text is drawn twice)
  var dark = NSApplication.shared.effectiveAppearance.isDark
  /// What `[[…]]` names, as the page found it (Links.swift `linkKey`); one that isn't here isn't known yet: drawn as if it were there.
  private(set) var links: [NSString: Linked] = [:]
  func linked(_ target: String) -> Linked? { links.isEmpty ? nil : links[linkKey(target)] }
  func learn(_ found: [NSString: Linked]) {
    for (t, l) in found where links.updateValue(l, forKey: t) ?? Linked() != l { arrived?(.link(t)) }
  }
  /// (another text is coming in)
  func forgetLinks() { links = [:] }

  /// Which version of a set-in note is asked for (its target → anything that changes with it).
  var versions: [String: String] = [:]

  /// It is asked for the first time only: what had to make room for others would push those out again, and so on.
  func get(_ k: RenderKey) -> Rendered? {
    if untaken.contains(k) { return nil }
    if let r = renders.kept(k) { return r }
    if renders.fallen.contains(k) { return nil }
    asked.insert(k)
    return renders.get(k)
  }
  /// Asked for once more since the article was scrolled.
  private var again = Set<RenderKey>()
  /// What is near the window of that comes back, once each until the next `scrolled`.
  func bringBack(_ near: [RenderKey], scrolled: Bool) {
    if scrolled { again = [] }
    for k in near where renders.fallen.contains(k) && again.insert(k).inserted {
      asked.insert(k)
      _ = renders.get(k)
    }
  }
  func want(_ keys: [RenderKey]) {
    renders.want(keys)
    asked.formIntersection(keys)
  }

  /// Nothing stays of an article that is gone; the files of the one there is now (`files`) are still its.
  func wipe() {
    renders.wipe()
    (asked, untaken, again) = ([], [], [])
    let own = Set(files.values)
    heads = heads.filter { own.contains($0.key) }
    cutting = cutting.filter { own.contains($0.key.file) }
    cuts.removeAllObjects()
  }

  // MARK: files

  private struct Head { var size: NSSize; var changed: Date? }
  private var heads: [URL: Head?] = [:]
  private struct Cut: Hashable { var file: URL; var width: Int }
  private let cuts = NSCache<NSString, NSImage>()
  /// Being decoded, and the names it is waited for under.
  private var cutting: [Cut: Set<String>] = [:]
  private let queue = DispatchQueue(label: "pictures", qos: .userInitiated)
  /// (the tests hold the decoding back)
  var delay: TimeInterval = 0

  init() { cuts.totalCostLimit = 192 << 20 }

  /// A file by its name may be another one now.
  func forgetHeads() { heads = [:] }

  /// As large as it is, in pt; nil: no such picture.
  func size(_ name: String) -> NSSize? {
    guard let url = named(name).flatMap({ files[$0] }) else { return nil }
    if let h = heads[url] { return h?.size }
    let h = head(url)
    heads[url] = .some(h)
    return h?.size
  }
  private func head(_ url: URL) -> Head? {
    let changed = (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate
    if let s = CGImageSourceCreateWithURL(url as CFURL, nil), let p = CGImageSourceCopyPropertiesAtIndex(s, 0, nil) as? [CFString: Any], let w = p[kCGImagePropertyPixelWidth] as? CGFloat, let h = p[kCGImagePropertyPixelHeight] as? CGFloat, w > 0, h > 0 {
      let turned = (p[kCGImagePropertyOrientation] as? Int ?? 1) >= 5
      return Head(size: turned ? NSSize(width: h, height: w) : NSSize(width: w, height: h), changed: changed)
    }
    // (SVG, which ImageIO doesn't read)
    guard let i = NSImage(contentsOf: url), i.size.width > 0, i.size.height > 0, i.size.width.isFinite, i.size.height.isFinite else { return nil }
    // (it may say it is any size: one that is but a line has no picture, and as wide as the page would be higher than numbers go)
    guard (1e-5...1e5).contains(i.size.height / i.size.width) else { return nil }
    return Head(size: i.size, changed: changed)
  }

  /// The picture for a place this wide on the screen (in its pixels); nil: it is coming.
  func image(_ name: String, width: Int) -> NSImage? {
    guard let url = named(name).flatMap({ files[$0] }), let h = heads[url] ?? nil else { return nil }
    let key = "\(width) \(h.changed?.timeIntervalSince1970 ?? 0) \(url.path)" as NSString
    if let i = cuts.object(forKey: key) { return i }
    let cut = Cut(file: url, width: width)
    cutting[cut, default: []].insert(name)
    guard cutting[cut]!.count == 1 else { return nil }
    let most = max(CGFloat(width), CGFloat(width) * h.size.height / h.size.width)
    queue.asyncAfter(deadline: .now() + delay) { [weak self] in
      var image: NSImage?
      if let s = CGImageSourceCreateWithURL(url as CFURL, nil), let c = CGImageSourceCreateThumbnailAtIndex(s, 0, [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceShouldCacheImmediately: true, kCGImageSourceThumbnailMaxPixelSize: most.rounded(.up)] as CFDictionary) {
        image = NSImage(cgImage: c, size: .zero)
      } else { image = NSImage(contentsOf: url) }
      DispatchQueue.main.async {
        guard let self else { return }
        // (none: its article was wiped meanwhile)
        guard let names = self.cutting.removeValue(forKey: cut), let image else { return }
        self.cuts.setObject(image, forKey: key, cost: width * Int(most) * 4)
        for name in names { self.arrived?(.file(name)) }
      }
    }
    return nil
  }

  /// One of the article's pictures: round corners, a thin edge; a light block until it is decoded.
  func draw(_ name: String, _ theme: Theme, _ r: NSRect) {
    let round = min(10, r.width / 4, r.height / 4), path = NSBezierPath(roundedRect: r, xRadius: round, yRadius: round)
    if let i = image(name, width: Int(r.width * (NSGraphicsContext.current.map { abs($0.cgContext.userSpaceToDeviceSpaceTransform.a) } ?? 2).rounded(.up))) {
      NSGraphicsContext.saveGraphicsState()
      path.addClip()
      i.draw(in: r, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.high.rawValue])
      NSGraphicsContext.restoreGraphicsState()
    } else {
      theme.code.setFill()
      path.fill()
    }
    theme.border.setStroke()
    NSBezierPath(roundedRect: r.insetBy(dx: 0.5, dy: 0.5), xRadius: round, yRadius: round).stroke()
  }

  // MARK: colours

  private var css: [NSColor: String] = [:]
  private var cssDark = false
  /// As the web writes it, in the light or the dark we are in.
  func css(_ c: NSColor) -> String {
    if cssDark != dark { css = [:]; cssDark = dark }
    if let s = css[c] { return s }
    var s = ""
    NSAppearance(named: dark ? .darkAqua : .aqua)!.performAsCurrentDrawingAppearance {
      guard let x = c.usingColorSpace(.sRGB) else { return }
      s = "rgba(\(Int((x.redComponent * 255).rounded())), \(Int((x.greenComponent * 255).rounded())), \(Int((x.blueComponent * 255).rounded())), \((x.alphaComponent * 1000).rounded() / 1000))"
    }
    css[c] = s
    return s
  }
}

extension NSAppearance {
  var isDark: Bool { bestMatch(from: [.aqua, .darkAqua]) == .darkAqua }
}
