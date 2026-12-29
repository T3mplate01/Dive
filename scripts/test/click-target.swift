import AppKit
let log = FileHandle(forWritingAtPath: CommandLine.arguments[1])!
let t0 = Date()
func note(_ s: String) { log.seekToEndOfFile(); log.write(String(format: "%.2f %@\n", Date().timeIntervalSince(t0), s).data(using: .utf8)!) }
final class T: NSObject, NSWindowDelegate, NSTextFieldDelegate {
  @objc func hit(_ b: NSButton) { note("button \(b.title) clicked; front app \(NSWorkspace.shared.frontmostApplication?.localizedName ?? "?")"); b.title = b.title.hasSuffix("✓") ? b.title : b.title + " ✓" }
  @objc func pick(_ m: NSMenuItem) { note("menu \(m.title) chosen") }
  func controlTextDidChange(_ n: Notification) { note("text now: \((n.object as! NSTextField).stringValue)") }
  func windowWillClose(_ n: Notification) { note("closed"); exit(0) }
}
let app = NSApplication.shared; app.setActivationPolicy(.regular)
let t = T()
let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 620, height: 380), styleMask: [.titled, .closable], backing: .buffered, defer: false)
w.title = "Dive click test"; w.center(); w.level = .floating; w.collectionBehavior = [.canJoinAllSpaces]; w.delegate = t
let v = w.contentView!
for (i, n) in ["Apple", "Banana", "Cherry"].enumerated() {
  let b = NSButton(title: n, target: t, action: #selector(T.hit)); b.frame = NSRect(x: 40 + i * 190, y: 280, width: 150, height: 50); b.bezelStyle = .regularSquare; b.font = .systemFont(ofSize: 18); v.addSubview(b)
}
let p = NSPopUpButton(frame: NSRect(x: 40, y: 210, width: 220, height: 32)); for n in ["Red", "Green", "Blue"] { let m = NSMenuItem(title: n, action: #selector(T.pick), keyEquivalent: ""); m.target = t; p.menu!.addItem(m) }; v.addSubview(p)
let f = NSTextField(frame: NSRect(x: 40, y: 150, width: 540, height: 32)); f.placeholderString = "Type here"; f.font = .systemFont(ofSize: 16); f.delegate = t; v.addSubview(f)
let h = NSTextField(wrappingLabelWithString: "A test window for Dive. Nothing here does anything. Close it when you're done."); h.frame = NSRect(x: 40, y: 40, width: 540, height: 60); h.font = .systemFont(ofSize: 15); h.textColor = .secondaryLabelColor; v.addSubview(h)
NotificationCenter.default.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main) { _ in DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { note("lost focus to \(NSWorkspace.shared.frontmostApplication?.localizedName ?? "?")") } }
NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .scrollWheel]) { e in if e.type == .leftMouseDown { note("mouse down at \(NSEvent.mouseLocation)") }; return e }
// Where things are in Dive's own screenshot pixels, logged again whenever the window moves.
var told = NSRect.zero
Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { _ in
  guard w.frame != told else { return }
  told = w.frame
  let b = CGDisplayBounds(CGMainDisplayID()), k = b.width / min(1280, b.width)
  let at = v.subviews.filter { !($0 === h) }.map { s -> String in
    let r = w.convertToScreen(s.convert(s.bounds, to: nil))
    let name = (s as? NSPopUpButton)?.titleOfSelectedItem ?? (s as? NSButton)?.title ?? "text field"
    return "\(name) (\(Int(r.midX / k)),\(Int((b.height - r.midY) / k)))"
  }
  note("in screenshot pixels: " + at.joined(separator: ", "))
}
var last = CGEvent(source: nil)!.location, home = last, jumped = Date()
Timer.scheduledTimer(withTimeInterval: 0.004, repeats: true) { _ in
  let p = CGEvent(source: nil)!.location, d = hypot(p.x - last.x, p.y - last.y)
  if d > 60 { note("pointer jumped (\(Int(last.x)),\(Int(last.y))) to (\(Int(p.x)),\(Int(p.y))) after \(Int(Date().timeIntervalSince(jumped) * 1000)) ms"); jumped = Date() }
  last = p
}
let alone = CommandLine.arguments.count > 3 && CommandLine.arguments[2] == "self"
if !alone { w.makeKeyAndOrderFront(nil); app.activate(ignoringOtherApps: true) }
note("ready, window \(w.frame)")
// "self <hand.py>": run by Dive's own shell tool, so it has Dive's permission. Clicks a circled button, then the circle's ✕,
// then presses Esc twice, as a person would: these events carry no Dive mark. The window only shows once the real hands have been still for 8 s.
if alone {
  let hand = CommandLine.arguments[3]
  func ask(_ m: String) { let p = Process(); p.executableURL = URL(fileURLWithPath: "/usr/bin/python3"); p.arguments = [hand, m]; p.standardOutput = FileHandle.nullDevice; try? p.run(); p.waitUntilExit() }
  func send(_ k: CGEventType, _ p: CGPoint) { CGEvent(mouseEventSource: nil, mouseType: k, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap) }
  func press(_ p: CGPoint) { send(.mouseMoved, p); usleep(350_000); send(.leftMouseDown, p); usleep(40_000); send(.leftMouseUp, p); usleep(300_000) }
  // Never click or type into someone else's window: the top one there, apart from Dive's see-through layer, must be this one.
  func mine(_ p: CGPoint) -> Bool {
    let ws = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    let top = ws.first { i in (i[kCGWindowLayer as String] as? Int ?? 0) < 1000 && i[kCGWindowOwnerName as String] as? String != "Dock" && CGRect(dictionaryRepresentation: i[kCGWindowBounds as String] as! CFDictionary)!.contains(p) }
    return top?[kCGWindowOwnerPID as String] as? Int32 == getpid()
  }
  func safePress(_ p: CGPoint) { if mine(p) { press(p) } else { note("another window is there, so nothing was clicked"); exit(0) } }
  func front() -> String { NSWorkspace.shared.frontmostApplication?.localizedName ?? "?" }
  Thread.detachNewThread {
    note("allowed to click: \(AXIsProcessTrusted())")
    let hands: [CGEventType] = [.mouseMoved, .leftMouseDown, .leftMouseDragged, .scrollWheel, .keyDown], until = Date().addingTimeInterval(45)
    while hands.contains(where: { CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: $0) < 8 }) { if Date() > until { note("the user was busy, gave up"); exit(0) }; usleep(200_000) }
    DispatchQueue.main.sync { w.orderFrontRegardless() }
    usleep(500_000)
    var box = CGRect.zero
    DispatchQueue.main.sync { let r = w.convertToScreen(v.subviews[0].convert(v.subviews[0].bounds, to: nil)); box = CGRect(x: r.minX, y: CGDisplayBounds(CGMainDisplayID()).height - r.maxY, width: r.width, height: r.height) }
    let home = CGEvent(source: nil)!.location
    ask("{\"show\":{\"kind\":\"circle\",\"x\":\(box.minX),\"y\":\(box.minY),\"w\":\(box.width),\"h\":\(box.height)}}"); sleep(1)
    note("STEP click inside the circle"); safePress(CGPoint(x: box.midX, y: box.midY)); note("front app: \(front())")
    let x = CGPoint(x: box.minX - 14, y: box.minY - 12)
    note("STEP click the ✕ (nothing should reach this window)"); safePress(x); note("front app: \(front())")
    note("STEP click the same spot again (the drawing is gone, so this should arrive)"); safePress(x); note("front app: \(front())")
    send(.mouseMoved, home)
    let before = NSWorkspace.shared.frontmostApplication
    DispatchQueue.main.sync { w.makeKeyAndOrderFront(nil); app.activate(ignoringOtherApps: true) }
    usleep(500_000)
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == getpid() else { note("not in front, so no Esc"); exit(0) }
    note("STEP Esc Esc")
    for _ in 0..<2 { for d in [true, false] { CGEvent(keyboardEventSource: nil, virtualKey: 53, keyDown: d)?.post(tap: .cghidEventTap); usleep(40_000) }; usleep(120_000) }
    DispatchQueue.main.async { w.orderOut(nil); app.hide(nil); before?.activate() }
    sleep(12); note("still running 12 s after Esc Esc"); exit(0)
  }
}
app.run()
