import AppKit
import WebKit
struct Step: Decodable { let js: String?; let wait: Double?; let shot: String? }
let a = CommandLine.arguments
let html = try! String(contentsOfFile: a[1], encoding: .utf8)
let size = NSSize(width: Double(a[2])!, height: Double(a[3])!)
let steps = try! JSONDecoder().decode([Step].self, from: Data(contentsOf: URL(fileURLWithPath: a[4])))
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let cfg = WKWebViewConfiguration()
cfg.userContentController.addUserScript(WKUserScript(source: "window.errs=[];addEventListener('error',e=>errs.push(e.message+' @'+e.lineno));window.sent=[];window.ipc={postMessage:m=>sent.push(m)};", injectionTime: .atDocumentStart, forMainFrameOnly: true))
if #available(macOS 14.0, *) { cfg.preferences.inactiveSchedulingPolicy = .none }
let onscreen = a.count > 5
let v = WKWebView(frame: NSRect(origin: .zero, size: size), configuration: cfg)
let w = NSWindow(contentRect: NSRect(origin: onscreen ? .zero : NSPoint(x: -6000, y: -6000), size: size), styleMask: .borderless, backing: .buffered, defer: false)
w.contentView = v
if onscreen { w.alphaValue = 0.02; w.ignoresMouseEvents = true; w.level = .floating; w.orderFrontRegardless() } else { w.orderBack(nil) }
@MainActor func run() async {
  v.loadHTMLString(html, baseURL: nil)
  while v.isLoading { try? await Task.sleep(nanoseconds: 20_000_000) }
  print("visibility:", (try? await v.evaluateJavaScript("document.visibilityState")) ?? "?")
  for s in steps {
    if let j = s.js { do { let r = try await v.evaluateJavaScript(j + "\n;(()=>{const o=''+(window.out??'');window.out='';return o})()"); if let t = r as? String, !t.isEmpty { print("out:", t) } } catch { print("JS failed:", error) } }
    if let ms = s.wait { try? await Task.sleep(nanoseconds: UInt64(ms * 1e6)) }
    if let p = s.shot, let img = try? await v.takeSnapshot(configuration: nil), let t = img.tiffRepresentation, let b = NSBitmapImageRep(data: t) {
      try? b.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: p)); print("saved", p)
    }
  }
  print("frames in 1 s:", (try? await v.callAsyncJavaScript("let r=0,t=0,go=1;const f=()=>{if(go){r++;requestAnimationFrame(f)}};requestAnimationFrame(f);const i=setInterval(()=>t++,16);await new Promise(d=>setTimeout(d,1000));go=0;clearInterval(i);return `animation ${r}, timer ${t}`", contentWorld: .page)) ?? "?")
  print("errors:", (try? await v.evaluateJavaScript("JSON.stringify(errs)")) ?? "?")
  exit(0)
}
Task { @MainActor in await run() }
DispatchQueue.main.asyncAfter(deadline: .now() + 50) { print("timed out"); exit(1) }
app.run()
