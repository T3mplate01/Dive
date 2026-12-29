// osascript -l JavaScript draw.js OUT.png SUBJECT BODY ZOOM: the pretend mail window of mail.png with something typed in it.
// osascript -l JavaScript draw.js OUT.png ADDRESS TEXT ZOOM APP left|: a plain window of another app instead.
ObjC.import("AppKit");
function run([out, subject, body, zoom, app, half]) {
  const W = 1280, H = 831, z = Number(zoom), rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(null, W, H, 8, 4, true, false, $.NSDeviceRGBColorSpace, 0, 0);
  $.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
  const rgb = h => $.NSColor.colorWithDeviceRedGreenBlueAlpha(...[1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255), 1);
  const box = (x, y, w, h, c) => { rgb(c).setFill; $.NSBezierPath.fillRect($.NSMakeRect(x, H - y - h, w, h)); };
  const text = (t, x, y, c, size, bold) => $(t).drawAtPointWithAttributes($.NSMakePoint(x, H - y - size * 0.62), $({ NSFont: bold ? $.NSFont.boldSystemFontOfSize(size) : $.NSFont.systemFontOfSize(size), NSColor: rgb(c) }));
  const save = () => rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $({})).writeToFileAtomically(out, true);
  box(0, 0, W, H, "#dfe5ee"); box(0, 0, W, 34, "#f3f3f3");
  if (app) {
    const [x, y, w, h] = half ? [0, 34, 640, 740] : [60, 60, 1160, 700];
    text(app, 12, 13, "#000000", 13, true); ["File", "Edit", "Format", "View"].forEach((t, i) => text(t, 110 + i * 55, 13, "#222222", 13));
    box(x, y, w, h, "#ffffff"); box(x, y, w, 42, "#e8e8e8");
    ["#ff5f57", "#febc2e", "#28c840"].forEach((c, i) => box(x + 14 + i * 20, y + 15, 12, 12, c));
    text(subject || app, x + 90, y + 21, "#333333", 15, true);
    body.split("\n").forEach((l, i) => l && text(l, x + 24, y + 70 + i * 26, "#000000", 17));
    return save();
  }
  box(60, 60, 1160, 700, "#ffffff"); box(60, 60, 1160, 42, "#0f6cbd");
  [160, 207, 254].forEach(y => box(60, y, 1160, 1, "#dddddd")); box(78, 114, 81, 34, "#0f6cbd");
  text("Outlook", 12, 13, "#000000", 13, true); [["File", 70], ["Edit", 102], ["View", 137], ["Message", 176]].forEach(([t, x]) => text(t, x, 13, "#222222", 13));
  text("New message", 78, 81, "#ffffff", 15, true); text("Send", 100, 131, "#ffffff", 15, true); [["Discard", 175], ["Attach file", 243], ["Signature", 328]].forEach(([t, x]) => text(t, x, 131, "#444444", 15));
  const s = 15 * z;
  text("To:", 78, 184, "#555555", s); text("Leah Brandt", 78 + 28 * z, 184, "#000000", s);
  text("Subject:", 78, 231, "#555555", s); text(subject || "Add a subject", 78 + 61 * z, 231, subject ? "#000000" : "#aaaaaa", s);
  text(body || "Type your message here", 78, 284, body ? "#000000" : "#999999", s);
  save();
}
