// How the article looks is the page's to say (设置, the palette, the light or the dark): NativeBody.tsx hands all of it at
// once, colours as they are now ([r, g, b, a], 0 to 1), and again when any of it changes. The words at the top of the window
// stay there; what is being composed or selected isn't touched, it is worn when that is done.
import AppKit

struct Worn: Decodable {
  var dark: Bool
  var size: Double, leading: Double, paragraph: Double
  /// null: as wide as there is room.
  var width: Double?
  /// By the names in `Theme.wear`; what isn't given is as in 柚儿园's own.
  var colours: [String: [Double]]
}

extension Theme {
  init(_ l: Worn) {
    self.init(size: l.size, leading: l.leading, paragraph: l.paragraph, width: l.width.map { CGFloat($0) } ?? 100_000)
    func c(_ name: String, _ to: inout NSColor) {
      if let v = l.colours[name], v.count == 4 { to = NSColor(srgbRed: v[0], green: v[1], blue: v[2], alpha: v[3]) }
    }
    c("text", &text); c("muted", &muted); c("pen", &pen); c("link", &link); c("pomelo", &pomelo); c("code", &code)
    c("border", &border); c("destructive", &destructive); c("marker", &marker); c("card", &card); c("chosen", &chosen)
    for k in tints.keys { c("tint-\(k)", &tints[k]!) }
    for k in callouts.keys { c("box-\(k)", &callouts[k]!.tint); c("bar-\(k)", &callouts[k]!.bar) }
    for k in tone.keys { c("tone-\(k.rawValue)", &tone[k]!) }
  }
}

extension EditorView {
  func wear(_ look: Worn) { wear(Theme(look), dark: look.dark) }
  func wear(_ t: Theme, dark: Bool) {
    guard !text.busy else { text.after = { [weak self] in self?.wear(t, dark: dark) }; return }
    text.after = nil
    let line = places.waiting == nil ? spot() : nil, drawings = text.drawings
    // (what the page drew has its colours of then: with another palette it is another picture under the same key)
    if dark == drawings.dark, t.text != theme.text || t.pen != theme.pen { renders.forget { $0.colour.isEmpty } }
    drawings.dark = dark
    text.wear(t)
    tables.cell.wear(t)
    fit()
    text.drawAnew()
    tables.lay()
    for card in [bar, linkBox] as [BarCard?] { card?.wear(t) }
    placeFoot(anew: true)
    dressed?.restyle(t)
    if let line { scroll(to: line) }
  }
}
extension EditorTextView {
  fileprivate func wear(_ t: Theme) { (styler.theme, layout.theme) = (t, t) }
}
extension CellTextView {
  fileprivate func wear(_ t: Theme) {
    styler.theme = t
    (layoutManager as? EditorLayout)?.theme = t
  }
}
extension BarCard {
  fileprivate func wear(_ t: Theme) {
    theme = t
    for v in subviews {
      if let f = v as? BarField { f.textColor = t.text; f.editor.textColor = t.text; f.editor.insertionPointColor = t.text }
      else if let i = v as? NSImageView { i.contentTintColor = t.muted }
      else if let b = v as? NSButton { b.contentTintColor = t.muted }
    }
    needsDisplay = true
  }
}

extension EditorView {
  /// Nothing stays of an article that is no longer in it: not what was drawn, is being drawn, looked for, written in a cell or
  /// put into a link either. The next one may be in already: what it is drawn with is asked for again.
  func wipe() {
    if !finding { (bar, search) = (nil, Search()) }
    if linkBox?.superview == nil { linkBox = nil }
    if tables.active == nil { tables.cell.wipe() }
    text.drawings.wipe()
    text.arrivals = []
    tables.came(nil)
    text.drawAnew()
  }
}
