import CoreGraphics
import Foundation
let pid = Int32(CommandLine.arguments[1])!
var n: UInt32 = 0
CGGetEventTapList(0, nil, &n)
var taps = [CGEventTapInformation](repeating: CGEventTapInformation(), count: Int(n))
CGGetEventTapList(n, &taps, &n)
let mine = taps.filter { $0.tappingProcess == pid }
print("event taps on this Mac:", n, "owned by Dive:", mine.count)
for t in mine { print("  enabled", t.enabled, "mask", String(t.eventsOfInterest, radix: 16), "options", t.options.rawValue) }
let ws = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? []
for w in ws where (w[kCGWindowOwnerPID as String] as? Int32) == pid {
  print("window layer", w[kCGWindowLayer as String] ?? "-", "onscreen", w[kCGWindowIsOnscreen as String] ?? 0, "sharing", w[kCGWindowSharingState as String] ?? "-", "bounds", w[kCGWindowBounds as String] ?? "-")
}
let b = CGDisplayBounds(CGMainDisplayID()); print("main display", b)
