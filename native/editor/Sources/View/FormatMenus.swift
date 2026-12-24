// The menus: the format bar's three (articles/Editor.tsx `menuItems`) and the right-click one (bear.ts `formats`, Editor.tsx
// `extra`). The system's own menus; while one is open the text keeps its look and its selection. What the page does is only
// asked for (`MenuAsk`).
import AppKit

enum MenuAsk: CaseIterable {
  /// 记到念念不忘, 柚子链接…, 柚子润色, 柚子续写, 柚儿园图标…, 网站图标….
  case clip, link, polish, more, icons, siteIcons
}

final class MenuRow: NSMenuItem {
  private var run: () -> Void = {}
  convenience init(_ title: String, _ key: (String, NSEvent.ModifierFlags)? = nil, badge: String? = nil, image: NSImage? = nil, on: Bool = false, can: Bool = true, _ run: @escaping () -> Void) {
    self.init(title: title, action: #selector(go), keyEquivalent: key?.0 ?? "")
    keyEquivalentModifierMask = key?.1 ?? []
    self.run = run
    self.image = image
    if let badge { self.badge = NSMenuItemBadge(string: badge) }
    target = self
    state = on ? .on : .off
    isEnabled = can
  }
  @objc func go() { run() }
}

struct FormatMenus {
  let dress: Dress, theme: Theme
  var can: (Format) -> Bool
  var on: (Format) -> Bool
  var act: (BarAction) -> Void
  var ask: (MenuAsk) -> Void

  static let highlights: [(name: String, patch: String, tint: String?)] = [("默认", "", nil), ("绿", "🟢", "mint"), ("红", "🔴", "pink"), ("蓝", "🔵", "sky"), ("黄", "🟡", "yuzu"), ("紫", "🟣", "grape")]
  static let callouts: [(name: String, key: String)] = [("备注", "note"), ("提示", "tip"), ("重要", "important"), ("注意", "warning"), ("小心", "caution")]

  private func menu(_ items: [NSMenuItem?], _ title: String = "") -> NSMenu {
    let m = NSMenu(title: title)
    m.autoenablesItems = false
    m.allowsContextMenuPlugIns = false
    m.automaticallyInsertsWritingToolsItems = false
    m.items = items.map { $0 ?? .separator() }
    return m
  }
  private func row(_ title: String, _ f: Format, _ key: (String, NSEvent.ModifierFlags)? = nil, badge: String? = nil, image: NSImage? = nil) -> NSMenuItem {
    MenuRow(title, key, badge: badge, image: image, on: on(f), can: can(f)) { [act] in act(.format(f)) }
  }
  private func group(_ title: String, _ items: [NSMenuItem?]) -> NSMenuItem {
    let i = NSMenuItem(title: title, action: nil, keyEquivalent: "")
    i.submenu = menu(items, title)
    i.isEnabled = items.contains { $0?.isEnabled == true }
    return i
  }
  private var boxes: NSMenuItem { group("提示框", Self.callouts.map { c in row(c.name, .callout(c.key), image: dress.icon(theme.callouts[c.key]!.icon, 16)) }) }

  func headings() -> NSMenu {
    menu((1...6).map { row("标题 \($0)", .heading($0), ("\($0)", [.option, .command])) } + [nil, row("正文", .heading(0), ("0", [.option, .command]))])
  }

  func colours() -> NSMenu {
    menu(Self.highlights.map { h in row(h.name, .highlight(h.patch), h.patch.isEmpty ? ("h", [.command, .shift]) : nil, image: dot(h.tint)) })
  }
  /// (the full colours the pale ones on the text are made of: two boxes' bars have them, and yuzu is the marker's)
  private func dot(_ tint: String?) -> NSImage {
    let bar = ["mint": "tip", "pink": "caution", "sky": "note", "grape": "important"]
    let c = tint == nil ? theme.marker : bar[tint!].map { theme.callouts[$0]!.bar } ?? theme.tints[tint!]!.withAlphaComponent(1), edge = theme.border
    return NSImage(size: NSSize(width: 12, height: 12), flipped: false) { r in
      let p = NSBezierPath(ovalIn: r.insetBy(dx: 0.5, dy: 0.5))
      c.setFill()
      p.fill()
      edge.setStroke()
      p.stroke()
      return true
    }
  }

  /// `narrow`: with what the bar has no room for.
  func more(narrow: Int) -> NSMenu {
    var top: [NSMenuItem?] = []
    if narrow > 1 { top += [row("列表", .list), row("编号列表", .ordered), row("待办", .task, ("l", [.command, .shift]))] }
    if narrow > 0 { top += [row("引用", .quote), row("行内代码", .code, ("c", [.command, .shift])), row("柚子链接", .wiki, badge: "[["), nil] }
    return menu(top + [
      row("代码块", .codeBlock), row("表格", .table, ("t", [.option, .command])), boxes, row("分隔线", .rule), row("公式", .math), row("流程图", .diagram), row("脚注", .footnote), nil,
      MenuRow("全部折起来") { [act] in act(.foldAll(true)) }, MenuRow("全部展开") { [act] in act(.foldAll(false)) },
    ])
  }

  /// `assist`: nil without 柚子, else whether there are words to polish. `plain`, `code`: there is something to paste so, here.
  func context(assist: Bool?, plain: Bool, code: Bool) -> NSMenu {
    func asks(_ title: String, _ a: MenuAsk, _ icon: String? = nil, can: Bool = true) -> NSMenuItem { MenuRow(title, image: icon.flatMap { dress.icon($0, 16) }, can: can) { [ask] in ask(a) } }
    var out: [NSMenuItem?] = [
      asks("记到念念不忘", .clip, "feather"), asks("柚子链接…", .link, "wikilink"), nil,
      group("文字", [
        row("加粗", .bold, ("b", .command)), row("斜体", .italic, ("i", .command)), row("下划线", .underline, ("u", .command)), row("删除线", .strike, ("e", [.command, .shift])),
        row("高亮", .highlight(""), ("h", [.command, .shift])), row("行内代码", .code, ("c", [.command, .shift])), row("链接", .link, ("k", [.command, .shift])),
      ]),
      group("段落", [
        row("大标题", .heading(1), ("1", [.option, .command])), row("中标题", .heading(2), ("2", [.option, .command])), row("小标题", .heading(3), ("3", [.option, .command])),
        row("列表", .list), row("编号列表", .ordered), row("待办", .task, ("l", [.command, .shift])), row("引用", .quote),
      ]),
      group("插入", [row("代码块", .codeBlock), row("表格", .table, ("t", [.option, .command])), row("分隔线", .rule), row("公式", .math), row("流程图", .diagram), row("脚注", .footnote)]),
      boxes,
      nil, MenuRow("粘贴为纯文本", ("v", [.shift, .option, .command]), can: plain) { [act] in act(.pastePlain) },
      MenuRow("粘贴为代码块", can: code) { [act] in act(.pasteAsCode) },
    ]
    if let words = assist { out += [nil, asks("柚子润色", .polish, can: words), asks("柚子续写", .more)] }
    return menu(out + [nil, asks("柚儿园图标…", .icons), asks("网站图标…", .siteIcons)])
  }

  /// What can only be read.
  static func reading(_ copy: (() -> Void)?) -> NSMenu {
    let m = NSMenu()
    (m.autoenablesItems, m.allowsContextMenuPlugIns, m.automaticallyInsertsWritingToolsItems) = (false, false, false)
    m.addItem(MenuRow("拷贝", ("c", .command), can: copy != nil) { copy?() })
    return m
  }
  /// Where a menu opens for a button, from the button's top left, y down: over it in the lower half of the window, else under it.
  static func origin(_ menu: NSSize, button: NSRect, in area: NSSize) -> NSPoint {
    NSPoint(x: button.minX, y: button.midY > area.height / 2 ? button.minY - 8 - menu.height : button.maxY + 8)
  }
}
