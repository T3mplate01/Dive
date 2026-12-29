// Covers the main screen with one plain window and checks what gets through Dive's logo: clicks on the logo must arrive here,
// clicks on a reply card, its ✕ and the stop button must not. Run by Dive's own shell tool, so it has Dive's permission to click.
import AppKit
let log = FileHandle(forWritingAtPath: CommandLine.arguments[1])!
func note(_ s: String) { log.seekToEndOfFile(); log.write("\(s)\n".data(using: .utf8)!) }
var hits = 0
final class Cover: NSView {
  override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
  override func mouseDown(with event: NSEvent) { hits += 1 }
}
let app = NSApplication.shared; app.setActivationPolicy(.accessory)
let screen = NSScreen.screens[0].frame
let w = NSWindow(contentRect: screen, styleMask: [.borderless], backing: .buffered, defer: false)
w.level = .floating; w.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]; w.contentView = Cover(frame: screen); w.backgroundColor = NSColor(white: 0.16, alpha: 1)
let t = NSTextField(labelWithString: "Testing Dive. Please leave the mouse alone, this closes by itself in about a minute.")
t.font = .systemFont(ofSize: 20); t.textColor = .white; t.sizeToFit(); t.setFrameOrigin(NSPoint(x: (screen.width - t.frame.width) / 2, y: screen.height / 2)); w.contentView!.addSubview(t)

func windows() -> [[String: Any]] { CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? [] }
func layer(_ i: [String: Any]) -> Int { i[kCGWindowLayer as String] as? Int ?? 0 }
func owner(_ i: [String: Any]) -> String { i[kCGWindowOwnerName as String] as? String ?? "" }
func box(_ i: [String: Any]) -> CGRect { CGRect(dictionaryRepresentation: i[kCGWindowBounds as String] as! CFDictionary)! }
func logo() -> CGRect { windows().first { owner($0) == "Dive" && layer($0) == 5 }.map(box) ?? .zero }
func locked() -> Bool { (CGSessionCopyCurrentDictionary() as? [String: Any])?["CGSSessionScreenIsLocked"] as? Bool ?? false }
// Never click someone else's window: apart from Dive's own, the top one there must be this one.
func mine(_ p: CGPoint) -> Bool {
  let top = windows().first { owner($0) != "Dive" && owner($0) != "Dock" && layer($0) < 1000 && box($0).contains(p) }
  return top?[kCGWindowOwnerPID as String] as? Int32 == getpid()
}
func send(_ k: CGEventType, _ p: CGPoint) { CGEvent(mouseEventSource: nil, mouseType: k, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap) }
func finish(_ s: String) -> Never { note(s); note("finished"); exit(0) }
func until(_ secs: Double, _ ok: () -> Bool) -> Bool {
  let end = Date().addingTimeInterval(secs)
  while Date() < end { if ok() { return true }; usleep(50_000) }
  return false
}
func check(_ what: String, _ ok: Bool) { note((ok ? "ok    " : "WRONG ") + what) }
func click(_ what: String, _ p: CGPoint, arrives: Bool) {
  if locked() || !mine(p) {
    let there = windows().first { owner($0) != "Dive" && box($0).contains(p) }.map { "\(owner($0)), layer \(layer($0))" } ?? "nothing"
    finish("\(what): not clicked, \(locked() ? "the Mac is locked" : "\(there) is in the way")")
  }
  let before = hits
  send(.mouseMoved, p); usleep(350_000); send(.leftMouseDown, p); usleep(40_000); send(.leftMouseUp, p); usleep(400_000)
  check("\(what) (\(Int(p.x)),\(Int(p.y)))", (hits > before) == arrives)
}
// From fit() and place() in ui/island.html: the window is as wide as the card needs on both sides, and a pill alone makes it 93 high.
let small = 62.0, pill = 93.0
func card() -> CGRect? { let r = logo(); return r.height > pill + 5 ? CGRect(x: r.midX - (r.width - 86) / 2, y: r.minY + 62, width: r.width - 86, height: r.height - 78) : nil }

Thread.detachNewThread {
  if locked() { finish("the Mac is locked") }
  if !AXIsProcessTrusted() { finish("not allowed to click") }
  let hands: [CGEventType] = [.mouseMoved, .leftMouseDown, .leftMouseDragged, .scrollWheel, .keyDown]
  if !until(45, { !hands.contains { CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: $0) < 8 } }) { finish("the user was busy, so nothing was clicked") }
  let home = CGEvent(source: nil)!.location
  DispatchQueue.main.sync { w.orderFrontRegardless() }
  usleep(600_000)
  let r = logo(); note("logo at \(r)")
  if r == .zero { finish("WRONG the logo is not on the screen") }
  click("a click on the logo reaches what is behind it", CGPoint(x: r.midX, y: r.minY + 26), arrives: true)
  if until(40, { card() != nil }) {
    sleep(2)
    let c = card()!, x = CGPoint(x: c.minX + 2, y: c.minY + 2)
    click("a click beside the card goes through", CGPoint(x: logo().minX + 4, y: c.minY - 20), arrives: true)
    click("a click on the ✕ stays with Dive", x, arrives: false)
    check("the ✕ closed the card", until(1.5) { logo().height <= small })
    click("the same spot lets clicks through again", x, arrives: true)
  } else { note("WRONG no reply card came") }
  if until(40, { card() != nil }) {
    sleep(2)
    let c = card()!
    click("a click on a card stays with Dive", CGPoint(x: c.midX, y: c.midY), arrives: false)
    check("that click closed the card", until(1.5) { logo().height <= small })
  } else { note("WRONG no second reply card came") }
  if until(40, { abs(logo().height - pill) < 1 }) {
    usleep(700_000)
    let r = logo()
    click("a click on the stop button stays with Dive", CGPoint(x: r.midX + (r.width - 36) / 2 - 13, y: r.minY + 71), arrives: false)
    check("the stop button ended the look", until(2) { logo().height <= small })
  } else { note("WRONG no pill came") }
  let l = logo()
  click("the logo still lets clicks through", CGPoint(x: l.midX, y: l.minY + 26), arrives: true)
  send(.mouseMoved, home)
  finish("all steps done")
}
app.run()
