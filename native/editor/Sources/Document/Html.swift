// A small HTML reader for what other programs put on the clipboard: every tag, attribute and entity it needs, none of the
// parser's error rules but the ones that matter (a `<p>`, `<li>` or cell left open, `</b>` across blocks). Never fails:
// whatever can't be read is words. Not a browser: nothing is loaded and no style sheet is read.
import Foundation

final class HtmlNode {
  /// "": words.
  let tag: String
  let attributes: [String: String]
  let text: [unichar]
  fileprivate(set) var kids: [HtmlNode] = []
  init(_ tag: String, _ attributes: [String: String] = [:], text: [unichar] = []) { (self.tag, self.attributes, self.text) = (tag, attributes, text) }

  subscript(_ name: String) -> String? { attributes[name] }
  private(set) lazy var classes: [String] = (self["class"] ?? "").split(whereSeparator: \.isWhitespace).map(String.init)
  /// Its own `style`, names and values in lower case; the last of a name counts.
  private(set) lazy var style: [String: String] = {
    var out: [String: String] = [:]
    var depth = 0, quote: Character?, name = "", value = "", inValue = false
    func end() {
      let n = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
      if inValue, !n.isEmpty { out[n] = value.replacingOccurrences(of: "!important", with: "", options: .caseInsensitive).trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }
      (name, value, inValue) = ("", "", false)
    }
    for c in self["style"] ?? "" {
      if let q = quote { if c == q { quote = nil } }
      else if c == "\"" || c == "'" { quote = c }
      else if c == "(" { depth += 1 }
      else if c == ")" { depth = max(0, depth - 1) }
      else if c == ";", depth == 0 { end(); continue }
      else if c == ":", !inValue { inValue = true; continue }
      if inValue { value.append(c) } else { name.append(c) }
    }
    end()
    return out
  }()

  /// The first of its descendants `is` holds for.
  func first(_ is: (HtmlNode) -> Bool) -> HtmlNode? {
    for k in kids { if `is`(k) { return k }; if let x = k.first(`is`) { return x } }
    return nil
  }
  var words: String { tag.isEmpty ? String(decoding: text, as: UTF16.self) : kids.map(\.words).joined() }
}

func parseHtml(_ html: String) -> HtmlNode {
  var r = HtmlReader(Array(html.utf16))
  return r.read()
}

private struct HtmlReader {
  let s: [unichar]
  var i = 0
  let root = HtmlNode("#root")
  var open: [HtmlNode]
  /// Deeper than this nothing nests (what walks the tree does it by recursion).
  static let depth = 256

  init(_ s: [unichar]) {
    self.s = s
    open = [root]
  }

  static let void: Set = ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"]
  static let raw: Set = ["script", "style", "title", "textarea", "xmp", "iframe", "noembed", "noframes", "noscript"]
  static let closesP: Set = ["address", "article", "aside", "blockquote", "center", "details", "div", "dl", "fieldset", "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "main", "nav", "ol", "p", "pre", "section", "table", "ul"]

  func letter(_ k: Int) -> Bool { k < s.count && (s[k] | 0x20) >= 0x61 && (s[k] | 0x20) <= 0x7A }
  func space(_ k: Int) -> Bool { s[k] == 0x20 || (s[k] >= 0x09 && s[k] <= 0x0D) }
  func string(_ a: Int, _ b: Int) -> String { String(decoding: s[a..<b], as: UTF16.self) }
  /// Where `c` is next, the end when nowhere.
  func next(_ c: unichar, from k: Int) -> Int { s[min(k, s.count)...].firstIndex(of: c) ?? s.count }

  mutating func read() -> HtmlNode {
    var from = 0
    func words(_ r: inout HtmlReader, _ to: Int) {
      if to > from { r.open.last!.kids.append(HtmlNode("", text: decoded(r.s[from..<to], attribute: false))) }
    }
    while i < s.count {
      guard s[i] == 0x3C, i + 1 < s.count else { i += 1; continue }
      let c = s[i + 1]
      if letter(i + 1) {
        words(&self, i)
        start()
      } else if c == 0x2F, letter(i + 2) {
        words(&self, i)
        let a = i + 2
        i = a
        while i < s.count, !space(i), s[i] != 0x3E, s[i] != 0x2F { i += 1 }
        end(string(a, i).lowercased())
        i = min(s.count, next(0x3E, from: i) + 1)
      } else if c == 0x21 || c == 0x3F || c == 0x2F {
        words(&self, i)
        if i + 3 < s.count, c == 0x21, s[i + 2] == 0x2D, s[i + 3] == 0x2D {
          i += 4
          while i < s.count, !(s[i] == 0x3E && s[i - 1] == 0x2D && s[i - 2] == 0x2D) { i += 1 }
          i = min(s.count, i + 1)
        } else { i = min(s.count, next(0x3E, from: i) + 1) }
      } else { i += 1; continue }
      from = i
    }
    words(&self, s.count)
    return root
  }

  private mutating func start() {
    var a = i + 1
    i = a
    while i < s.count, !space(i), s[i] != 0x3E, s[i] != 0x2F { i += 1 }
    let tag = string(a, i).lowercased()
    var attributes: [String: String] = [:], closed = false
    while i < s.count, s[i] != 0x3E {
      if space(i) || s[i] == 0x2F { closed = s[i] == 0x2F; i += 1; continue }
      closed = false
      a = i
      i += 1
      while i < s.count, !space(i), s[i] != 0x3E, s[i] != 0x2F, s[i] != 0x3D { i += 1 }
      let name = string(a, i).lowercased()
      var k = i
      while k < s.count, space(k) { k += 1 }
      var value: ArraySlice<unichar> = []
      if k < s.count, s[k] == 0x3D {
        k += 1
        while k < s.count, space(k) { k += 1 }
        if k < s.count, s[k] == 0x22 || s[k] == 0x27 {
          let e = next(s[k], from: k + 1)
          value = s[(k + 1)..<e]
          i = min(s.count, e + 1)
        } else {
          i = k
          while i < s.count, !space(i), s[i] != 0x3E { i += 1 }
          value = s[k..<i]
        }
      }
      if attributes[name] == nil { attributes[name] = String(decoding: decoded(value, attribute: true), as: UTF16.self) }
    }
    i = min(s.count, i + 1)

    if Self.raw.contains(tag) { // nothing in it is a tag, and none of them reads
      let close = Array("</\(tag)".utf16)
      while i < s.count, !(s[i] == 0x3C && i + close.count <= s.count && zip(s[i...], close).allSatisfy({ $0 == $1 || $0 | 0x20 == $1 })) { i += 1 }
      i = min(s.count, next(0x3E, from: i) + 1)
      return
    }
    switch tag {
    case "body": while open.count > 1, open.last!.tag == "head" { open.removeLast() }
    case "li": pop(to: ["li"], within: ["ul", "ol", "menu", "table"])
    case "dt", "dd": pop(to: ["dt", "dd"], within: ["dl", "table"])
    case "tr": pop(to: ["tr"], within: ["table"])
    case "td", "th": pop(to: ["td", "th"], within: ["tr", "table"])
    case "thead", "tbody", "tfoot": pop(to: ["thead", "tbody", "tfoot", "tr", "caption"], within: ["table"])
    default: break
    }
    if Self.closesP.contains(tag) { pop(to: ["p"], within: ["td", "th", "table", "li", "blockquote", "div", "section"]) }
    let node = HtmlNode(tag, attributes)
    open.last!.kids.append(node)
    // (`<o:p/>` and MathML's `<mspace/>`; HTML's own tags have no such form)
    let empty = Self.void.contains(tag) || closed && (tag.contains(":") || open.contains { $0.tag == "math" || $0.tag == "svg" } || tag == "svg")
    if !empty, open.count < Self.depth { open.append(node) }
    // a line break right after `<pre>` isn't part of it
    if tag == "pre" { if i < s.count, s[i] == 0x0D { i += 1 }; if i < s.count, s[i] == 0x0A { i += 1 } }
  }

  /// Closes up to the outermost of `tags` that is open inside the nearest of `within`.
  private mutating func pop(to tags: Set<String>, within: Set<String>) {
    var k = open.count - 1, found: Int?
    while k > 0, !within.contains(open[k].tag) { if tags.contains(open[k].tag) { found = k }; k -= 1 }
    if let found { open.removeSubrange(found...) }
  }

  private mutating func end(_ tag: String) {
    if tag == "br" { open.last!.kids.append(HtmlNode("br")); return }
    var k = open.count - 1
    while k > 0, open[k].tag != tag {
      // a cell's or a table's inside can't close what is around it
      if ["td", "th", "table"].contains(open[k].tag), !["td", "th", "tr", "table", "thead", "tbody", "tfoot"].contains(tag) { return }
      if open[k].tag == "table" { return }
      k -= 1
    }
    if k > 0 { open.removeSubrange(k...) }
  }
}

// ---------- entities ----------

private func decoded(_ s: ArraySlice<unichar>, attribute: Bool) -> [unichar] {
  guard s.contains(0x26) else { return Array(s) }
  var out: [unichar] = []
  out.reserveCapacity(s.count)
  var i = s.startIndex
  func digit(_ c: unichar, _ hex: Bool) -> UInt32? { UnicodeScalar(c).flatMap { Character($0).hexDigitValue }.flatMap { (hex || $0 < 10) && c < 0x80 ? UInt32($0) : nil } }
  func name(_ c: unichar) -> Bool { c < 0x80 && (digit(c, false) != nil || ((c | 0x20) >= 0x61 && (c | 0x20) <= 0x7A)) }
  while i < s.endIndex {
    guard s[i] == 0x26 else { out.append(s[i]); i += 1; continue }
    var k = i + 1
    if k < s.endIndex, s[k] == 0x23 {
      k += 1
      let hex = k < s.endIndex && s[k] | 0x20 == 0x78
      if hex { k += 1 }
      var n: UInt32 = 0
      let first = k
      while k < s.endIndex, let d = digit(s[k], hex) { n = min(0x110000, n * (hex ? 16 : 10) + d); k += 1 }
      if k > first {
        // 0x80–0x9F were always meant as Windows' letters
        if n >= 0x80, n < 0xA0 { n = windows[Int(n) - 0x80] }
        out += Array(String(UnicodeScalar(n == 0 ? 0xFFFD : n).map(Character.init) ?? "\u{FFFD}").utf16)
        i = k < s.endIndex && s[k] == 0x3B ? k + 1 : k
        continue
      }
    } else {
      while k < s.endIndex, name(s[k]) { k += 1 }
      let word = String(decoding: s[(i + 1)..<k], as: UTF16.self)
      if k < s.endIndex, s[k] == 0x3B, let v = entities[word] {
        out += Array(v.utf16)
        i = k + 1
        continue
      }
      // the old ones are read without their `;` too (in an address only where nothing follows: `?a=1&copy=2`)
      let ends = k == s.endIndex || s[k] != 0x3D
      if !attribute || ends, let old = (attribute ? [word.count] : Array(stride(from: min(6, word.count), to: 1, by: -1))).lazy.map({ String(word.prefix($0)) }).first(where: { oldEntities.contains($0) }) {
        out += Array(entities[old]!.utf16)
        i += 1 + old.utf16.count
        continue
      }
    }
    out.append(0x26)
    i += 1
  }
  return out
}

private let windows: [UInt32] = [
  0x20AC, 0x81, 0x201A, 0x192, 0x201E, 0x2026, 0x2020, 0x2021, 0x2C6, 0x2030, 0x160, 0x2039, 0x152, 0x8D, 0x17D, 0x8F,
  0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x2DC, 0x2122, 0x161, 0x203A, 0x153, 0x9D, 0x17E, 0x178,
]
/// U+00A0 to U+00FF, in order.
private let latin = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml".split(separator: " ").map(String.init)
private let oldEntities = Set(latin + ["amp", "lt", "gt", "quot", "AMP", "LT", "GT", "QUOT", "COPY", "REG"])
/// HTML 4's, and those of HTML 5's that turn up in what people copy (a browser itself only writes amp, lt, gt, quot, nbsp).
private let entities: [String: String] = {
  var out: [String: String] = [:]
  for (k, n) in latin.enumerated() { out[n] = String(UnicodeScalar(UInt8(0xA0 + k))) }
  let rest = """
    amp & lt < gt > quot " apos ' AMP & LT < GT > QUOT " COPY © REG ® TRADE ™ num # dollar $ percnt % lpar ( rpar ) ast * plus + comma , period . sol / colon : semi ; equals = quest ? commat @ lsqb [ lbrack [ rsqb ] rbrack ] bsol \\ Hat ^ lowbar _ grave ` lcub { lbrace { rcub } rbrace } verbar | vert | excl !
    OElig Œ oelig œ Scaron Š scaron š Yuml Ÿ fnof ƒ circ ˆ tilde ˜ Alpha Α Beta Β Gamma Γ Delta Δ Epsilon Ε Zeta Ζ Eta Η Theta Θ Iota Ι Kappa Κ Lambda Λ Mu Μ Nu Ν Xi Ξ Omicron Ο Pi Π Rho Ρ Sigma Σ Tau Τ Upsilon Υ Phi Φ Chi Χ Psi Ψ Omega Ω
    alpha α beta β gamma γ delta δ epsilon ε zeta ζ eta η theta θ iota ι kappa κ lambda λ mu μ nu ν xi ξ omicron ο pi π rho ρ sigmaf ς sigma σ tau τ upsilon υ phi φ chi χ psi ψ omega ω thetasym ϑ upsih ϒ piv ϖ
    ndash – mdash — horbar ― lsquo ‘ rsquo ’ sbquo ‚ ldquo “ rdquo ” bdquo „ dagger † Dagger ‡ bull • bullet • hellip … mldr … permil ‰ prime ′ Prime ″ lsaquo ‹ rsaquo › oline ‾ frasl ⁄ euro € image ℑ weierp ℘ real ℜ trade ™ alefsym ℵ numero № hyphen ‐ dash ‐
    larr ← uarr ↑ rarr → darr ↓ harr ↔ crarr ↵ lArr ⇐ uArr ⇑ rArr ⇒ dArr ⇓ hArr ⇔ varr ↕ nearr ↗ searr ↘ swarr ↙ nwarr ↖ map ↦
    forall ∀ part ∂ exist ∃ empty ∅ nabla ∇ isin ∈ notin ∉ ni ∋ prod ∏ sum ∑ minus − lowast ∗ radic √ prop ∝ infin ∞ ang ∠ and ∧ or ∨ cap ∩ cup ∪ int ∫ there4 ∴ because ∵ sim ∼ cong ≅ asymp ≈ approx ≈ ne ≠ equiv ≡ le ≤ leq ≤ ge ≥ geq ≥ ll ≪ gg ≫ sub ⊂ sup ⊃ nsub ⊄ sube ⊆ supe ⊇ oplus ⊕ otimes ⊗ perp ⊥ sdot ⋅ pm ± mp ∓ div ÷ ell ℓ hbar ℏ
    lceil ⌈ rceil ⌉ lfloor ⌊ rfloor ⌋ lang ⟨ rang ⟩ loz ◊ spades ♠ clubs ♣ hearts ♥ diams ♦ check ✓ checkmark ✓ cross ✗ star ☆ starf ★ bigstar ★ squ □ square □ blacksquare ■ squf ▪ cir ○ utri ▵ dtri ▿ rtri ▹ phone ☎ female ♀ male ♂ sung ♪ flat ♭ natural ♮ sharp ♯
    """.split(whereSeparator: \.isWhitespace)
  for k in stride(from: 0, to: rest.count - 1, by: 2) { out[String(rest[k])] = String(rest[k + 1]) }
  let blank: [(String, UInt32)] = [("ensp", 0x2002), ("emsp", 0x2003), ("emsp13", 0x2004), ("emsp14", 0x2005), ("numsp", 0x2007), ("puncsp", 0x2008), ("thinsp", 0x2009), ("hairsp", 0x200A), ("zwnj", 0x200C), ("zwj", 0x200D), ("lrm", 0x200E), ("rlm", 0x200F), ("ZeroWidthSpace", 0x200B), ("NoBreak", 0x2060), ("Tab", 9), ("NewLine", 10)]
  for (n, c) in blank { out[n] = String(UnicodeScalar(c)!) }
  return out
}()
