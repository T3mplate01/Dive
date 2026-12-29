ObjC.import('AppKit');
ObjC.import('PDFKit');

function pictured(url) {
  const img = $.NSImage.alloc.initWithContentsOfURL(url);
  if (img.isNil()) return null;
  const doc = $.PDFDocument.alloc.init;
  doc.insertPageAtIndex($.PDFPage.alloc.initWithImage(img), 0);
  return doc;
}

function printed(url, tmp) {
  const text = $.NSAttributedString.alloc.initWithURLOptionsDocumentAttributesError(url, $({}), null, null);
  if (text.isNil()) return null;
  const info = $.NSPrintInfo.alloc.init;
  info.setHorizontalPagination(1);
  info.setVerticalPagination(0);
  const wide = info.paperSize.width - info.leftMargin - info.rightMargin;
  const view = $.NSTextView.alloc.initWithFrame($.NSMakeRect(0, 0, wide, 100));
  view.textStorage.setAttributedString(text);
  view.sizeToFit;
  info.dictionary.setObjectForKey($.NSPrintSaveJob, $.NSPrintJobDisposition);
  info.dictionary.setObjectForKey($.NSURL.fileURLWithPath(tmp), $.NSPrintJobSavingURL);
  const job = $.NSPrintOperation.printOperationWithViewPrintInfo(view, info);
  job.showsPrintPanel = false;
  job.showsProgressPanel = false;
  return job.runOperation ? $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(tmp)) : null;
}

function run([out, tmp, ...files]) {
  const all = $.PDFDocument.alloc.init;
  for (const f of files) {
    const url = $.NSURL.fileURLWithPath(f);
    const pdf = /\.pdf$/i.test(f), picture = /\.(png|jpe?g|heic|tiff?|gif|bmp|webp)$/i.test(f);
    const doc = pdf ? $.PDFDocument.alloc.initWithURL(url) : picture ? pictured(url) : printed(url, tmp);
    if (!doc || doc.isNil() || doc.isLocked) throw new Error('could not read ' + f);
    for (let i = 0; i < doc.pageCount; i++) all.insertPageAtIndex(doc.pageAtIndex(i).copy, all.pageCount);
  }
  if (!all.writeToFile(out)) throw new Error('could not write ' + out);
  return String(all.pageCount);
}
