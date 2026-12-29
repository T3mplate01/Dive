ObjC.import('AppKit');

function run([file, ...apps]) {
  const said = u => u.lastPathComponent.js.replace(/\.app$/, '');
  if (file) {
    const all = $.NSWorkspace.sharedWorkspace.URLsForApplicationsToOpenURL($.NSURL.fileURLWithPath(file));
    return [...new Set(Array.from({ length: all.count }, (_, i) => said(all.objectAtIndex(i))))].join(', ');
  }
  const kinds = {};
  for (const p of apps) {
    const b = $.NSBundle.bundleWithPath(p);
    const c = b.isNil() ? null : ObjC.unwrap(b.objectForInfoDictionaryKey('LSApplicationCategoryType'));
    const k = c ? c.replace('public.app-category.', '').replace(/-/g, ' ') : 'other';
    (kinds[k] ||= []).push(p.split('/').pop().replace(/\.app$/, ''));
  }
  return Object.keys(kinds).sort().map(k => k + ': ' + kinds[k].join(', ')).join('\n');
}
