// Main-run-loop delivery is independent of Tao's event dispatch (including AppKit's modal loops).
import AppKit
import ObjectiveC.runtime

@_cdecl("pomelo_main_post")
func mainPost(_ context: UnsafeMutableRawPointer?, _ callback: @convention(c) (UnsafeMutableRawPointer?) -> Void) {
  let loop = CFRunLoopGetMain()!
  let modes = [CFRunLoopMode.defaultMode.rawValue, RunLoop.Mode.modalPanel.rawValue as CFString, RunLoop.Mode.eventTracking.rawValue as CFString, CFRunLoopMode.commonModes.rawValue] as CFArray
  CFRunLoopPerformBlock(loop, modes) { callback(context) }
  CFRunLoopWakeUp(loop)
}

private var shouldQuit: (@convention(c) () -> UInt)?
@_cdecl("pomelo_quit_hook")
func quitHook(_ callback: @convention(c) () -> UInt) {
  guard let delegate = NSApp.delegate, let cls = object_getClass(delegate) else { return }
  let sel = NSSelectorFromString("applicationShouldTerminate:")
  guard class_getInstanceMethod(cls, sel) == nil else { fputs("[native] termination delegate already implemented\n", stderr); return }
  shouldQuit = callback
  let imp: @convention(c) (AnyObject, Selector, AnyObject) -> UInt = { _, _, _ in shouldQuit?() ?? 1 }
  if !class_addMethod(cls, sel, unsafeBitCast(imp, to: IMP.self), "Q@:@") { fputs("[native] cannot add termination delegate\n", stderr) }
}

@_cdecl("pomelo_quit_request")
func quitRequest() { NSApp.terminate(nil) }
@_cdecl("pomelo_quit_reply")
func quitReply(_ ok: Bool) { NSApp.reply(toApplicationShouldTerminate: ok) }
@_cdecl("pomelo_quit_alert")
func quitAlert() -> Bool {
  NSApp.activate(ignoringOtherApps: true)
  (NSApp.mainWindow ?? NSApp.windows.first(where: { $0.canBecomeKey }))?.makeKeyAndOrderFront(nil)
  let a = NSAlert()
  a.messageText = "没存上"
  a.addButton(withTitle: "留下") // the first is the default: ↩
  a.addButton(withTitle: "丢掉并退出").keyEquivalent = ""
  // (a button has one key of its own: Esc stays too, by way of ↩'s button)
  let esc = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { e in
    guard e.keyCode == 53, e.window === a.window else { return e }
    a.buttons[0].performClick(nil)
    return nil
  }
  defer { esc.map(NSEvent.removeMonitor) }
  return a.runModal() == .alertSecondButtonReturn
}
