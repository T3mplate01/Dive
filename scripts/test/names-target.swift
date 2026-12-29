// A window with named things in it, for checking that Dive finds and clicks them by their name. It only notes what is clicked.
import AppKit
let log = FileHandle(forWritingAtPath: CommandLine.arguments[1])!
func note(_ s: String) { log.seekToEndOfFile(); log.write("\(s)\n".data(using: .utf8)!) }
final class Hits: NSObject {
  @objc func hit(_ b: NSControl) { note("clicked \(b.accessibilityTitle() ?? b.stringValue)") }
}
let app = NSApplication.shared, hits = Hits(); app.setActivationPolicy(.regular)
// Only a panel shows over another app's full screen.
let w = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 760, height: 420), styleMask: [.titled, .nonactivatingPanel], backing: .buffered, defer: false)
w.title = "Testing Dive"; w.center(); w.level = .floating; w.hidesOnDeactivate = false; w.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
func seen() -> Bool { (CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []).contains { $0[kCGWindowNumber as String] as? Int == w.windowNumber } }
let v = w.contentView!
func put(_ c: NSView, _ x: CGFloat, _ y: CGFloat) { c.setFrameOrigin(NSPoint(x: x, y: y)); v.addSubview(c) }
let t = NSTextField(labelWithString: "Testing Dive. Please leave the mouse alone, this closes by itself in about half a minute.")
t.sizeToFit(); put(t, 80, 360)
for (i, name) in ["Lantern", "Anchor…", "Violin", "Pencil", "Pencil"].enumerated() {
  let b = NSButton(title: name, target: hits, action: #selector(Hits.hit)); b.sizeToFit(); put(b, 60 + CGFloat(i) * 130, 220)
}
let c = NSButton(checkboxWithTitle: "Garden", target: hits, action: #selector(Hits.hit)); c.sizeToFit(); put(c, 60, 120)
let hands: [CGEventType] = [.mouseMoved, .leftMouseDown, .leftMouseDragged, .scrollWheel, .keyDown]
var tries = 0
Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { timer in
  tries += 1
  if tries > 90 { note("the user was busy"); exit(0) }
  if hands.contains(where: { CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: $0) < 8 }) { return }
  timer.invalidate()
  w.makeKeyAndOrderFront(nil); app.activate(ignoringOtherApps: true)
  DispatchQueue.main.asyncAfter(deadline: .now() + 1) { note(!seen() ? "not in sight" : app.isActive ? "ready" : "not in front") }
  // Dive starts after this and may take the front.
  Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { _ in
    if !app.isActive { note("was not in front any more"); app.activate(ignoringOtherApps: true); w.makeKeyAndOrderFront(nil) }
  }
  DispatchQueue.main.asyncAfter(deadline: .now() + 50) { exit(0) }
}
app.run()
