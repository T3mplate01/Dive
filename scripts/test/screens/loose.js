// osascript -l JavaScript loose.js OUT.png THINGS.json N: a pretend window with everything of the list in its place, and a panel that is different for every N.
ObjC.import("AppKit");
function run([out, things, n]) {
  const W = 1280, H = 831, S = W / 1512, rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(null, W, H, 8, 4, true, false, $.NSDeviceRGBColorSpace, 0, 0);
  $.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
  const rgb = h => $.NSColor.colorWithDeviceRedGreenBlueAlpha(...[1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255), 1);
  const box = (x, y, w, h, c) => { rgb(c).setFill; $.NSBezierPath.fillRect($.NSMakeRect(x, H - y - h, w, h)); };
  const all = JSON.parse($.NSString.stringWithContentsOfFileEncodingError(things, 4, null).js), color = { button: "#dbe7f7", field: "#f4f4f4", tab: "#e3e3e3" };
  box(0, 0, W, H, "#ffffff"); box(0, 0, W, 26, "#ececec"); box(960, 720, 300, 90, ["#cfe8cf", "#e8cfcf", "#cfcfe8", "#e8e4b8"][n % 4]);
  for (const t of all) {
    const [x, y, w, h] = t.at.map(v => v * S);
    if (color[t.kind]) box(x, y, w, h, color[t.kind]);
    $(t.value || t.name).drawAtPointWithAttributes($.NSMakePoint(x + 3, H - y - h / 2 - 8), $({ NSFont: $.NSFont.systemFontOfSize(12), NSColor: rgb(t.kind === "link" ? "#0b57d0" : "#222222") }));
  }
  rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $({})).writeToFileAtomically(out, true);
}
