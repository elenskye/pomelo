// The bar, the menus and the suggestions meet the page here (NativeTools.tsx): what the editor can't do itself is said to
// it (`native-opened`), what it answers comes in by `pomelo_editor_do`.
import AppKit

extension EditorHost {
  func equip() {
    let b = editor.bars
    b.target = editor
    b.asked = { [weak self] a in
      switch a {
      case .attach: self?.choose()
      case .pin: self?.say(["kind": "pin"])
      default: break
      }
    }
    b.menuAsked = { [weak self] in self?.ask($0) }
    b.suggests.ask = { [weak self] kind, query, done in
      guard let self, self.open != 0 else { return done([]) }
      self.wondered += 1
      self.wonder = (self.wondered, done)
      self.say(["kind": "suggest", "no": self.wondered, "what": kind == .link ? "link" : "tag", "query": query])
    }
    let stepped = editor.text.stepped
    editor.text.stepped = { [weak self] in
      stepped?($0)
      if case .nothing = $0 { return }
      self?.aimLater()
    }
  }

  /// What the article links to now; the page looks it up (`things`) and is told when it is something else, a moment after
  /// the last letter.
  func aim() -> [String] {
    let now = editor.document.parsed.targets
    aimed = Set(now.map { $0 as NSString })
    return now
  }
  private func aimLater() {
    aiming?.invalidate()
    aiming = Timer(timeInterval: 0.4, repeats: false) { [weak self] _ in
      guard let self, self.open != 0 else { return }
      let was = self.aimed, now = self.aim()
      if self.aimed != was { self.say(["kind": "targets", "to": now]) }
    }
    RunLoop.main.add(aiming!, forMode: .common)
  }
  func suggested(_ no: Int, _ items: [Suggestion]) {
    guard let w = wonder, w.no == no else { return }
    wonder = nil
    w.done(items)
  }

  /// With what is selected, where that is on the page, and the revision it is so in.
  private func ask(_ a: MenuAsk) {
    // (what is still composed is in the text it is asked about: put in later it would be another one)
    guard let web, editor.finish() else { return }
    let place = editor.text.caret, r = place.selection, s = editor.document.text, input: NSTextView = place.cell == nil ? editor.text : editor.tables.cell
    lent = lent.filter { $0.revision == editor.document.revision } + [(editor.document.revision, place)]
    editor.bars.lend()
    var said: [String: Any] = ["kind": "ask", "from": r.location, "to": NSMaxRange(r), "rev": editor.document.revision, "words": s.substring(with: r)]
    switch a {
    case .clip: said["what"] = "clip"
    case .link: said["what"] = "link"
    case .polish: said["what"] = "polish"
    case .more:
      said["what"] = "more"
      said["before"] = s.substring(to: NSMaxRange(r))
      said["after"] = s.substring(from: NSMaxRange(r))
    case .icons: said["what"] = "icons"
    case .siteIcons: said["what"] = "siteIcons"
    }
    // (out of the window: the box goes by its edge)
    let box = (editor.rect(input.selectedRange(), input) ?? .zero), seen = editor.bounds, q = web.convert(box, from: editor)
    let top = web.isFlipped ? q.minY : web.bounds.height - q.maxY, low = web.convert(seen, from: editor), least = web.isFlipped ? low.minY : web.bounds.height - low.maxY
    said["left"] = q.minX
    said["top"] = min(max(top, least), least + seen.height)
    said["bottom"] = min(max(top + q.height, least), least + seen.height)
    say(said)
  }
  /// What a box of the page's has for the text it was opened over (`r`: in what was selected then, in the cell that was in).
  /// False: that isn't the text any more. What is composed meanwhile goes in first: it may move the words, or be over them.
  func write(_ words: String, _ r: NSRange, _ rev: Int, pick: Bool) -> Bool {
    guard !editor.readOnly, !editor.frozen, editor.finish(), editor.document.revision == rev, NSMaxRange(r) <= editor.document.text.length else { return false }
    guard let from = lent.last(where: { $0.revision == rev && NSUnionRange($0.place.selection, r) == $0.place.selection })?.place else { return false }
    let cell = from.cell
    if let cell { guard let words = editor.tables.spot(cell)?.words, r.location >= words.location, NSMaxRange(r) <= NSMaxRange(words) else { return false } }
    func there() -> Bool { editor.text.caret.selection == r && editor.text.caret.cell == cell }
    if !there() {
      editor.tables.quiet = (window?.firstResponder as? NSView)?.isDescendant(of: self) != true
      editor.text.go(Place(selection: r, cell: cell), stay: true)
      editor.tables.quiet = false
      guard there(), editor.document.revision == rev else { return false }
    }
    editor.document.history.cut()
    editor.format(.insert(words))
    editor.document.history.cut()
    guard editor.document.revision != rev else { return words == editor.document.text.substring(with: r) }
    if pick, cell == nil {
      let new = NSRange(location: r.location, length: words.utf16.count)
      if NSMaxRange(new) <= editor.document.text.length, same(editor.document.text.substring(with: new), words) { editor.text.go(Place(selection: new)) }
    }
    return true
  }

  private func choose() {
    guard let window else { return }
    let p = NSOpenPanel(), at = open
    p.allowsMultipleSelection = true
    p.canChooseDirectories = false
    p.beginSheetModal(for: window) { [weak self] r in
      guard let self, r == .OK, self.open == at, !p.urls.isEmpty else { return }
      self.window?.makeFirstResponder(self.writer)
      self.editor.add(.files(p.urls))
    }
  }
}
