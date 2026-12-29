// A harmless window that notes, with the time, everything that happens to it: plan-target LOG ORDERS [secret|mouse|late|busy|hands]
import AppKit
import AudioToolbox
let log = FileHandle(forWritingAtPath: CommandLine.arguments[1])!, orders = CommandLine.arguments[2], kind = CommandLine.arguments.dropFirst(3).first, secret = kind == "secret"
func now() -> Double { Date().timeIntervalSince1970 * 1000 }
func note(_ d: [String: Any]) { var d = d; d["at"] = now(); log.seekToEndOfFile(); log.write(try! JSONSerialization.data(withJSONObject: d) + "\n".data(using: .utf8)!) }
var down = false
final class Hits: NSObject, NSTextFieldDelegate, NSWindowDelegate {
  @objc func hit(_ b: NSButton) {
    note(["hit": b.title, "mouse": app.currentEvent?.type == .leftMouseUp && down])
    if b.title == "Mover" { w.setFrameOrigin(NSPoint(x: w.frame.minX - 170, y: w.frame.minY)) }
    if b.title == "Tide" { tide() }
    if b.title == "Late" {
      let ms = [30, 60, 90, 120, 150, 180, 220][lates % 7]; lates += 1; note(["late": ms])
      DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(ms)) { v.addSubview(cover); note(["cover": true]) }
    }
  }
  func controlTextDidChange(_ n: Notification) { note(["text": (n.object as! NSTextField).stringValue]) }
}
// No press action, as in apps that draw their own buttons, so only the mouse works.
class Drawn: NSView {
  let name: String
  var role: NSAccessibility.Role { .button }
  init(_ n: String, _ r: NSRect) { name = n; super.init(frame: r) }
  required init?(coder: NSCoder) { nil }
  override func draw(_ r: NSRect) { NSColor.systemTeal.setFill(); bounds.fill(); (name as NSString).draw(at: NSPoint(x: 14, y: 10), withAttributes: [.font: NSFont.systemFont(ofSize: 16)]) }
  override func mouseDown(with e: NSEvent) { note(["hit": name, "mouse": true]) }
  override func isAccessibilityElement() -> Bool { true }
  override func accessibilityRole() -> NSAccessibility.Role? { role }
  override func accessibilityLabel() -> String? { name }
  override func isAccessibilitySelectorAllowed(_ s: Selector) -> Bool { s != #selector(accessibilityPerformPress) && super.isAccessibilitySelectorAllowed(s) }
}
// An email in a list, as Outlook names it.
final class Letter: Drawn { override var role: NSAccessibility.Role { .cell } }
final class Parcel: NSView, NSDraggingSource {
  override func draw(_ r: NSRect) { NSColor.systemOrange.setFill(); bounds.fill() }
  override func mouseDragged(with e: NSEvent) {
    let i = NSPasteboardItem(); i.setString("parcel", forType: .string); let d = NSDraggingItem(pasteboardWriter: i); d.setDraggingFrame(bounds, contents: NSImage(size: bounds.size)); beginDraggingSession(with: [d], event: e, source: self); note(["lifted": true])
  }
  func draggingSession(_ s: NSDraggingSession, sourceOperationMaskFor c: NSDraggingContext) -> NSDragOperation { .copy }
}
final class Box: NSView {
  override func draw(_ r: NSRect) { NSColor.systemPurple.setFill(); bounds.fill() }
  override func draggingEntered(_ s: NSDraggingInfo) -> NSDragOperation { .copy }
  override func performDragOperation(_ s: NSDraggingInfo) -> Bool { note(["dropped": s.draggingPasteboard.string(forType: .string) ?? ""]); return true }
}
final class Film: NSView {
  var phase = CGFloat(0)
  override func draw(_ r: NSRect) {
    NSColor.systemGray.setFill(); bounds.fill(); NSColor.systemTeal.setFill()
    for x in stride(from: phase - 32, to: bounds.width, by: 32) { NSRect(x: x, y: 0, width: 16, height: bounds.height).fill() }
  }
}
var lates = 0
let app = NSApplication.shared, hits = Hits(); app.setActivationPolicy(.regular)
let size = secret ? NSRect(x: 0, y: 0, width: 420, height: 260) : NSRect(x: 0, y: 0, width: 820, height: 600)
let w = NSWindow(contentRect: size, styleMask: [.titled, .resizable], backing: .buffered, defer: false)
w.title = secret ? "Secret Test Window" : "Testing Dive"; w.delegate = hits
let v = w.contentView!, wave = NSView(frame: NSRect(x: 40, y: 360, width: 60, height: 14)), field = NSTextField(frame: NSRect(x: 40, y: 380, width: 740, height: 30)), scroll = NSScrollView(frame: NSRect(x: 40, y: 20, width: 740, height: 330))
func button(_ n: String, _ x: CGFloat, _ y: CGFloat) { let b = NSButton(title: n, target: hits, action: #selector(Hits.hit)); b.frame = NSRect(x: x, y: y, width: 120, height: 40); b.bezelStyle = .regularSquare; b.font = .systemFont(ofSize: 16); v.addSubview(b) }
func tide() { wave.frame.origin.x = 40; NSAnimationContext.runAnimationGroup { $0.duration = 1; wave.animator().frame.origin.x = 700 } }
let cover = Drawn("Cover", NSRect(x: 30, y: 450, width: 150, height: 60)), film = Film(frame: NSRect(x: 460, y: 40, width: 256, height: 192))
let bar = NSMenu(), edit = NSMenuItem(), all = NSMenu(title: "Edit"); all.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a"); edit.submenu = all; bar.addItem(NSMenuItem()); bar.addItem(edit); app.mainMenu = bar
let middle = { let s = NSScreen.screens[0].visibleFrame; w.setFrame(NSRect(x: s.midX - size.width / 2, y: s.midY - size.height / 2, width: size.width, height: size.height + 28), display: true) }
middle()
if secret {
  let red = NSView(frame: size); red.wantsLayer = true; red.layer!.backgroundColor = NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1).cgColor; v.addSubview(red); button("Vault", 150, 110)
} else {
  for (i, n) in ["Lantern", "Anchor", "Violin", "Garden", "Tide", "Mover"].enumerated() { button(n, 40 + CGFloat(i) * 124, 530) }
  v.addSubview(Drawn("Harbor", NSRect(x: 40, y: 460, width: 120, height: 40)))
  if kind == "mouse" { v.addSubview(Drawn("Island", NSRect(x: 40, y: 415, width: 120, height: 40))) }
  if kind == "late" { button("Late", 40, 415) }
  if kind == "hands" {
    v.addSubview(Drawn("Island", NSRect(x: 40, y: 415, width: 120, height: 40))); scroll.frame = NSRect(x: 40, y: 20, width: 240, height: 330)
    for (i, n) in ["Leah", "Tom", "Support"].enumerated() { v.addSubview(Letter("Unread, Sender: \(n), Subject: What we said about the trip on Thursday", NSRect(x: 300, y: 280 - CGFloat(i) * 70, width: 480, height: 64))) }
    let box = Box(frame: NSRect(x: 640, y: 30, width: 100, height: 70)); box.registerForDraggedTypes([.string]); v.addSubview(box); v.addSubview(Parcel(frame: NSRect(x: 320, y: 30, width: 60, height: 60)))
  }
  let l = NSTextField(labelWithString: "This is only a test. Please leave the mouse alone, it closes by itself."); l.frame = NSRect(x: 190, y: 465, width: 590, height: 26); l.font = .systemFont(ofSize: 15); v.addSubview(l)
  field.placeholderString = "Title"; field.setAccessibilityLabel("Title"); field.font = .systemFont(ofSize: 15); field.delegate = hits; v.addSubview(field)
  wave.wantsLayer = true; wave.layer!.backgroundColor = NSColor.systemBlue.cgColor; v.addSubview(wave)
  let t = NSTextView(frame: NSRect(x: 0, y: 0, width: 720, height: 290)); t.isEditable = false; t.font = .systemFont(ofSize: 14); t.string = (1...300).map { "Row \($0)" }.joined(separator: "\n"); t.isVerticallyResizable = true; t.maxSize = NSSize(width: 720, height: 1e6); t.sizeToFit(); scroll.documentView = t; scroll.hasVerticalScroller = true; v.addSubview(scroll)
  if kind == "busy" {
    v.addSubview(film)
    Timer.scheduledTimer(withTimeInterval: 1 / 60, repeats: true) { _ in film.phase = (film.phase + 1).truncatingRemainder(dividingBy: 32); film.needsDisplay = true }
  }
  scroll.contentView.postsBoundsChangedNotifications = true
  NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: scroll.contentView, queue: .main) { _ in note(["scrolled": scroll.contentView.bounds.minY]) }
}
NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .leftMouseUp, .scrollWheel]) { e in if e.type == .scrollWheel { note(["wheel": e.scrollingDeltaY]) } else if e.type == .leftMouseDown { down = true; note(["down": true]) } else { DispatchQueue.main.async { down = false } }; return e }
func volume() -> Float {
  var id = AudioDeviceID(0), n = UInt32(MemoryLayout<AudioDeviceID>.size), a = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDefaultOutputDevice, mScope: kAudioObjectPropertyScopeGlobal, mElement: 0)
  AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &a, 0, nil, &n, &id)
  var x = Float(-1); n = 4; a = AudioObjectPropertyAddress(mSelector: kAudioHardwareServiceDeviceProperty_VirtualMainVolume, mScope: kAudioDevicePropertyScopeOutput, mElement: 0)
  AudioObjectGetPropertyData(id, &a, 0, nil, &n, &x); return x
}
var loud = volume(), frame = NSRect.zero, pointer = CGEvent(source: nil)!.location, active = false
Timer.scheduledTimer(withTimeInterval: 0.005, repeats: true) { _ in
  let p = CGEvent(source: nil)!.location
  if hypot(p.x - pointer.x, p.y - pointer.y) > 3 { note(["pointer": [p.x, p.y]]) }
  pointer = p
  if w.frame != frame {
    frame = w.frame; let h = NSScreen.screens[0].frame.height; var all: [String: Any] = [:]
    for s in v.subviews { let r = w.convertToScreen(s.convert(s.bounds, to: nil)); if let n = (s as? NSButton)?.title ?? (s as? Drawn)?.name ?? (s is Parcel ? "Parcel" : s is Box ? "Box" : nil) { all[n] = [r.midX, h - r.midY] } }
    note(["frame": [frame.minX, h - frame.maxY, frame.width, frame.height], "places": all])
  }
  if app.isActive != active { active = app.isActive; note(["front": active]) }
}
Timer.scheduledTimer(withTimeInterval: 0.02, repeats: true) { _ in
  if !secret { let l = volume(); if abs(l - loud) > 0.003 { loud = l; note(["volume": Double(l)]) } }
  guard let s = try? String(contentsOfFile: orders, encoding: .utf8), !s.isEmpty else { return }
  try? "".write(toFile: orders, atomically: false, encoding: .utf8)
  if s == "quit" { exit(0) }
  cover.removeFromSuperview(); field.stringValue = ""; w.makeFirstResponder(nil); middle(); if !secret { scroll.contentView.scroll(to: .zero) }
  w.makeKeyAndOrderFront(nil); app.activate(ignoringOtherApps: true); note(["ready": true])
}
w.makeKeyAndOrderFront(nil); app.activate(ignoringOtherApps: true); note(["volume": Double(loud)])
app.run()
