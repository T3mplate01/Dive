import AppKit
// A picture of what a list of things says is on the screen: swiftc things.swift, then things LIST.json PICTURE.png
let a = CommandLine.arguments, all = try! JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: a[1]))) as! [[String: Any]]
let r = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 1280, pixelsHigh: 831, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: r)
NSGraphicsContext.current!.cgContext.scaleBy(x: 1280.0 / 1512, y: 831.0 / 982)
NSColor(white: 0.95, alpha: 1).setFill(); NSRect(x: 0, y: 0, width: 1512, height: 982).fill()
for t in all { let b = t["at"] as! [Double], f = NSRect(x: b[0], y: 982 - b[1] - b[3], width: b[2], height: b[3]), k = t["kind"] as! String
  if k != "text" { (k == "button" ? NSColor.systemGreen : .white).setFill(); f.fill() }
  (t["name"] as! String).draw(in: f.insetBy(dx: 4, dy: 2), withAttributes: [.font: NSFont.systemFont(ofSize: 13)]) }
try! r.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: a[2]))
