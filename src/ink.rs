// Finds words and letters in a picture of the screen, and works out their pixels in another color.
use crate::face::Rect;
#[cfg(target_os = "macos")]
use crate::face::{Obj, objc_autoreleasePoolPop, objc_autoreleasePoolPush, objc_getClass, objc_msgSend, sel_registerName};
#[cfg(target_os = "macos")]
use std::ffi::{CStr, CString, c_char};
use std::ops::Range;
#[cfg(target_os = "macos")]
use std::path::Path;

#[cfg(windows)]
#[path = "win/ink.rs"]
mod system;
#[cfg(windows)]
pub use system::{Picture, words, xml_error};

pub type Rgb = [f64; 3];

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: Obj;
    fn CGImageGetWidth(image: Obj) -> usize;
    fn CGImageGetHeight(image: Obj) -> usize;
    fn CGImageGetColorSpace(image: Obj) -> Obj;
    fn CGImageCreateWithImageInRect(image: Obj, rect: Rect) -> Obj;
    fn CGContextSetInterpolationQuality(context: Obj, quality: i32);
    fn CGColorSpaceGetModel(space: Obj) -> i32;
    fn CGColorSpaceCreateWithName(name: Obj) -> Obj;
    fn CGBitmapContextCreate(data: *mut u8, w: usize, h: usize, bits: usize, row: usize, space: Obj, info: u32) -> Obj;
    fn CGBitmapContextCreateImage(context: Obj) -> Obj;
    fn CGContextSetRGBFillColor(context: Obj, r: f64, g: f64, b: f64, a: f64);
    fn CGContextFillRect(context: Obj, rect: Rect);
    fn CGContextDrawImage(context: Obj, rect: Rect, image: Obj);
}

#[cfg(target_os = "macos")]
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageSourceCreateWithData(data: Obj, options: Obj) -> Obj;
    fn CGImageSourceCreateImageAtIndex(source: Obj, index: usize, options: Obj) -> Obj;
    fn CGImageDestinationCreateWithData(data: Obj, kind: Obj, count: usize, options: Obj) -> Obj;
    fn CGImageDestinationAddImage(destination: Obj, image: Obj, properties: Obj);
    fn CGImageDestinationFinalize(destination: Obj) -> bool;
}

#[cfg(target_os = "macos")]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRetain(v: Obj) -> Obj;
    fn CFRelease(v: Obj);
    fn CFDataCreate(alloc: Obj, bytes: *const u8, len: isize) -> Obj;
    fn CFStringCreateWithCString(alloc: Obj, text: *const c_char, encoding: u32) -> Obj;
    fn CFDataCreateMutable(alloc: Obj, capacity: isize) -> Obj;
    fn CFDataGetBytePtr(data: Obj) -> *const u8;
    fn CFDataGetLength(data: Obj) -> isize;
}

#[cfg(target_os = "macos")]
const NONE: Obj = std::ptr::null_mut();
// Red, green, blue and alpha, a byte each.
#[cfg(target_os = "macos")]
const RGBA: u32 = 1;

// A picture's pixels, in its own color space, so what is painted over the screen matches it exactly.
#[cfg(target_os = "macos")]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
    image: Obj,
    space: Obj,
}

// The two Core Graphics objects inside are never changed after they are made.
#[cfg(target_os = "macos")]
unsafe impl Send for Picture {}
#[cfg(target_os = "macos")]
unsafe impl Sync for Picture {}

#[cfg(target_os = "macos")]
impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            CFRelease(self.image);
            CFRelease(self.space);
        }
    }
}

#[cfg(target_os = "macos")]
impl Picture {
    pub fn open(path: &Path) -> Option<Self> {
        Self::from(&std::fs::read(path).ok()?)
    }

    pub fn from(file: &[u8]) -> Option<Self> {
        unsafe {
            let data = CFDataCreate(NONE, file.as_ptr(), file.len() as isize);
            let source = CGImageSourceCreateWithData(data, NONE);
            CFRelease(data);
            if source.is_null() {
                return None;
            }
            let image = CGImageSourceCreateImageAtIndex(source, 0, NONE);
            CFRelease(source);
            let p = Self::of(image);
            if !image.is_null() {
                CFRelease(image);
            }
            p
        }
    }

    // Keeps the image itself too, so it can be saved without drawing it again.
    pub fn of(image: Obj) -> Option<Self> {
        if image.is_null() {
            return None;
        }
        unsafe {
            let image = CFRetain(image);
            let own = CGImageGetColorSpace(image);
            let space = if !own.is_null() && CGColorSpaceGetModel(own) == 1 { CFRetain(own) } else { CGColorSpaceCreateWithName(kCGColorSpaceSRGB) };
            let (w, h) = (CGImageGetWidth(image), CGImageGetHeight(image));
            let mut p = Picture { w, h, px: vec![0; w * h * 4], image, space };
            let context = CGBitmapContextCreate(p.px.as_mut_ptr(), w, h, 8, w * 4, space, RGBA);
            if context.is_null() {
                return None;
            }
            CGContextDrawImage(context, Rect { x: 0.0, y: 0.0, w: w as f64, h: h as f64 }, image);
            CFRelease(context);
            Some(p)
        }
    }

    pub fn jpeg(&self) -> Option<Vec<u8>> {
        unsafe { saved(self.image, c"public.jpeg") }
    }

    // As a JPEG of another size.
    pub fn sized(&self, w: usize, h: usize) -> Option<Vec<u8>> {
        const HIGH: i32 = 3;
        unsafe {
            let context = CGBitmapContextCreate(NONE.cast(), w, h, 8, 0, self.space, RGBA);
            if context.is_null() {
                return None;
            }
            CGContextSetInterpolationQuality(context, HIGH);
            CGContextDrawImage(context, Rect { x: 0.0, y: 0.0, w: w as f64, h: h as f64 }, self.image);
            let small = CGBitmapContextCreateImage(context);
            CFRelease(context);
            if small.is_null() {
                return None;
            }
            let file = saved(small, c"public.jpeg");
            CFRelease(small);
            file
        }
    }

    pub fn part(&self, area: Rect) -> Option<Picture> {
        unsafe {
            let cut = CGImageCreateWithImageInRect(self.image, area);
            let p = Self::of(cut);
            if !cut.is_null() {
                CFRelease(cut);
            }
            p
        }
    }

    // The same part of each, from left to right and then down, as one JPEG. The part is in fractions of the whole, from the top left.
    pub fn sheet(all: &[Picture], [x, y, w, h]: [f64; 4], across: usize, wide: usize) -> Option<Vec<u8>> {
        let first = all.first()?;
        let (tw, rows) = (wide / across, all.len().div_ceil(across));
        let th = (tw as f64 * h * first.h as f64 / (w * first.w as f64)).round().max(1.0) as usize;
        unsafe {
            let context = CGBitmapContextCreate(NONE.cast(), tw * across, th * rows, 8, 0, first.space, RGBA);
            if context.is_null() {
                return None;
            }
            for (i, p) in all.iter().enumerate() {
                let (pw, ph) = (p.w as f64, p.h as f64);
                let cut = CGImageCreateWithImageInRect(p.image, Rect { x: x * pw, y: y * ph, w: w * pw, h: h * ph });
                if !cut.is_null() {
                    // A thin line stays between them.
                    CGContextDrawImage(context, Rect { x: (i % across * tw) as f64 + 1.0, y: ((rows - 1 - i / across) * th) as f64 + 1.0, w: tw as f64 - 2.0, h: th as f64 - 2.0 }, cut);
                    CFRelease(cut);
                }
            }
            let image = CGBitmapContextCreateImage(context);
            CFRelease(context);
            if image.is_null() {
                return None;
            }
            let file = saved(image, c"public.jpeg");
            CFRelease(image);
            file
        }
    }

    // The same with these areas black, counted from the top left.
    pub fn without(&self, areas: &[Rect]) -> Option<Picture> {
        unsafe {
            let context = CGBitmapContextCreate(NONE.cast(), self.w, self.h, 8, 0, self.space, RGBA);
            if context.is_null() {
                return None;
            }
            CGContextDrawImage(context, Rect { x: 0.0, y: 0.0, w: self.w as f64, h: self.h as f64 }, self.image);
            CGContextSetRGBFillColor(context, 0.0, 0.0, 0.0, 1.0);
            for a in areas {
                CGContextFillRect(context, Rect { x: a.x, y: self.h as f64 - a.y - a.h, w: a.w, h: a.h });
            }
            let image = CGBitmapContextCreateImage(context);
            CFRelease(context);
            let p = Self::of(image);
            if !image.is_null() {
                CFRelease(image);
            }
            p
        }
    }

    pub fn png(&self) -> Option<Vec<u8>> {
        unsafe { saved(self.image, c"public.png") }
    }
}

impl Picture {
    // An area as one number, to tell whether anything in it changed.
    pub fn fingerprint(&self, [x, y, w, h]: [f64; 4]) -> u64 {
        let within = |v: f64, most: usize| (v.max(0.0) as usize).min(most);
        let (left, right, top, bottom) = (within(x, self.w), within(x + w, self.w), within(y, self.h), within(y + h, self.h));
        (top..bottom).filter(|_| left < right).fold(0xcbf2_9ce4_8422_2325, |sum, row| {
            let line = &self.px[(row * self.w + left) * 4..(row * self.w + right) * 4];
            line.as_chunks::<4>().0.iter().fold(sum, |s, c| (s ^ u64::from(u32::from_le_bytes(*c))).wrapping_mul(0x0000_0100_0000_01b3))
        })
    }

    fn at(&self, x: usize, y: usize) -> Rgb {
        let i = (y * self.w + x) * 4;
        [self.px[i] as f64, self.px[i + 1] as f64, self.px[i + 2] as f64]
    }

    // The whole pixels an area covers.
    pub fn bounds(&self, r: Rect) -> (Range<usize>, Range<usize>) {
        let side = |from: f64, len: f64, max: usize| (from.floor().max(0.0) as usize).min(max)..((from + len).ceil().max(0.0) as usize).min(max);
        (side(r.x, r.w, self.w), side(r.y, r.h, self.h))
    }
}

// Pixels to lay over the screen; the see-through ones leave it as it is.
#[derive(Clone, PartialEq)]
pub struct Patch {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    px: Vec<u8>,
}

const TILE: usize = 64;
type Tile = Box<[[[i16; 3]; 2]]>;
const SAME: [i16; 3] = [i16::MIN; 3];

#[derive(Clone, Copy)]
enum Layer {
    Back = 0,
    Ink = 1,
}

// What every change does to the pixels, apart for the ink and for what is behind it, so a letter can change color on a background that changed too.
// A later change to the same letters or the same background takes the earlier one's place.
pub struct Canvas {
    across: usize,
    tiles: Vec<Option<Tile>>,
}

impl Canvas {
    pub fn new(p: &Picture) -> Self {
        let across = p.w.div_ceil(TILE);
        Canvas { across, tiles: vec![None; across * p.h.div_ceil(TILE)] }
    }

    fn put(&mut self, x: usize, y: usize, layer: Layer, much: f64, from: Rgb, to: Rgb) {
        let t = self.tiles[y / TILE * self.across + x / TILE].get_or_insert_with(|| vec![[SAME; 2]; TILE * TILE].into_boxed_slice());
        t[y % TILE * TILE + x % TILE][layer as usize] = [0, 1, 2].map(|k| (much * (to[k] - from[k])).round() as i16);
    }

    // A pixel as the user sees it, with the changes so far.
    fn seen(&self, p: &Picture, x: usize, y: usize) -> Rgb {
        let mut c = p.at(x, y);
        if let Some(t) = &self.tiles[y / TILE * self.across + x / TILE] {
            for d in t[y % TILE * TILE + x % TILE].iter().filter(|d| **d != SAME) {
                (0..3).for_each(|k| c[k] = (c[k] + f64::from(d[k])).clamp(0.0, 255.0));
            }
        }
        c
    }

    fn cover(&mut self, p: &Picture, x: usize, y: usize, to: Rgb) {
        self.put(x, y, Layer::Ink, 1.0, p.at(x, y), to);
        if let Some(t) = &mut self.tiles[y / TILE * self.across + x / TILE] {
            t[y % TILE * TILE + x % TILE][Layer::Back as usize] = SAME;
        }
    }

    // Neighbouring tiles go together, one patch for each run of them.
    pub fn patches(&self, p: &Picture) -> Vec<Patch> {
        let mut all = Vec::new();
        for (r, row) in self.tiles.chunks(self.across).enumerate() {
            let mut c = 0;
            for run in row.chunk_by(|a, b| a.is_some() == b.is_some()) {
                let (x, y) = (c * TILE, r * TILE);
                c += run.len();
                if run[0].is_none() {
                    continue;
                }
                let (w, h) = ((run.len() * TILE).min(p.w - x), TILE.min(p.h - y));
                let mut out = Patch { x, y, w, h, px: vec![0; w * h * 4] };
                for yy in 0..h {
                    for xx in 0..w {
                        let Some(t) = &run[xx / TILE] else { continue };
                        let cell = t[yy * TILE + xx % TILE];
                        if cell == [SAME; 2] {
                            continue;
                        }
                        let (from, to) = (((y + yy) * p.w + x + xx) * 4, (yy * w + xx) * 4);
                        for k in 0..3 {
                            let more: i16 = cell.iter().filter(|d| **d != SAME).map(|d| d[k]).sum();
                            out.px[to + k] = (p.px[from + k] as i16 + more).clamp(0, 255) as u8;
                        }
                        out.px[to + 3] = 255;
                    }
                }
                all.push(out);
            }
        }
        all
    }
}

#[cfg(target_os = "macos")]
impl Patch {
    pub fn png(&self, like: &Picture) -> Option<Vec<u8>> {
        let mut px = self.px.clone();
        unsafe {
            let context = CGBitmapContextCreate(px.as_mut_ptr(), self.w, self.h, 8, self.w * 4, like.space, RGBA);
            if context.is_null() {
                return None;
            }
            let image = CGBitmapContextCreateImage(context);
            CFRelease(context);
            let done = saved(image, c"public.png");
            CFRelease(image);
            done
        }
    }
}

#[cfg(target_os = "macos")]
unsafe fn saved(image: Obj, kind: &CStr) -> Option<Vec<u8>> {
    unsafe {
        let (data, kind) = (CFDataCreateMutable(NONE, 0), CFStringCreateWithCString(NONE, kind.as_ptr(), 0x0800_0100));
        let out = CGImageDestinationCreateWithData(data, kind, 1, NONE);
        CGImageDestinationAddImage(out, image, NONE);
        let done = CGImageDestinationFinalize(out).then(|| std::slice::from_raw_parts(CFDataGetBytePtr(data), CFDataGetLength(data) as usize).to_vec());
        for v in [out, kind, data] {
            CFRelease(v);
        }
        done
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub line: usize,
    // In pixels, from the top left.
    pub at: Rect,
}

// The words macOS reads in a picture, in reading order. Careful reading gets code and small print right;
// quick reading makes slips there, but needs no preparation.
#[cfg(target_os = "macos")]
pub fn words(p: &Picture, careful: bool) -> Vec<Word> {
    let mut all = Vec::new();
    unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let get: unsafe extern "C" fn(Obj, Obj) -> Obj = std::mem::transmute(raw);
        let with: unsafe extern "C" fn(Obj, Obj, Obj) -> Obj = std::mem::transmute(raw);
        let two: unsafe extern "C" fn(Obj, Obj, Obj, Obj) -> Obj = std::mem::transmute(raw);
        let nth: unsafe extern "C" fn(Obj, Obj, usize) -> Obj = std::mem::transmute(raw);
        let count: unsafe extern "C" fn(Obj, Obj) -> usize = std::mem::transmute(raw);
        let text: unsafe extern "C" fn(Obj, Obj) -> *const c_char = std::mem::transmute(raw);
        let bounds: unsafe extern "C" fn(Obj, Obj) -> Rect = std::mem::transmute(raw);
        let part: unsafe extern "C" fn(Obj, Obj, usize, usize, Obj) -> Obj = std::mem::transmute(raw);
        let class = |n: &CStr| objc_getClass(n.as_ptr());
        let sel = |n: &CStr| sel_registerName(n.as_ptr());
        let pool = objc_autoreleasePoolPush();
        let options = get(class(c"NSDictionary"), sel(c"dictionary"));
        let handler = two(get(class(c"VNImageRequestHandler"), sel(c"alloc")), sel(c"initWithCGImage:options:"), p.image, options);
        let request = get(class(c"VNRecognizeTextRequest"), sel(c"new"));
        nth(request, sel(c"setRecognitionLevel:"), !careful as usize);
        nth(request, sel(c"setUsesLanguageCorrection:"), 0);
        two(handler, sel(c"performRequests:error:"), with(class(c"NSArray"), sel(c"arrayWithObject:"), request), NONE);
        let lines = get(request, sel(c"results"));
        for line in 0..count(lines, sel(c"count")) {
            let best = get(nth(nth(lines, sel(c"objectAtIndex:"), line), sel(c"topCandidates:"), 1), sel(c"firstObject"));
            let read = if best.is_null() { std::ptr::null() } else { text(get(best, sel(c"string")), sel(c"UTF8String")) };
            if read.is_null() {
                continue;
            }
            let read = CStr::from_ptr(read).to_string_lossy();
            // macOS counts letters in UTF-16.
            let mut from = 0;
            for word in read.split(' ') {
                let len = word.encode_utf16().count();
                let found = if len > 0 { part(best, sel(c"boundingBoxForRange:error:"), from, len, NONE) } else { NONE };
                if !found.is_null() {
                    let b = bounds(found, sel(c"boundingBox"));
                    let (w, h) = (p.w as f64, p.h as f64);
                    all.push(Word { text: word.to_string(), line, at: Rect { x: b.x * w, y: (1.0 - b.y - b.h) * h, w: b.w * w, h: b.h * h } });
                }
                from += len + 1;
            }
        }
        get(request, sel(c"release"));
        get(handler, sel(c"release"));
        objc_autoreleasePoolPop(pool);
    }
    all
}

// Reads one line carefully, which makes macOS prepare for it.
pub fn get_ready() {
    if let Some(p) = Picture::from(include_bytes!("../scripts/ready.png")) {
        words(&p, true);
    }
}

// Letters of one word: which word, and which of its letters.
pub type Span = (usize, Range<usize>);

pub fn low(t: &str) -> Vec<char> {
    t.replace(['\u{2019}', '\u{2018}'], "'").replace(['\u{201c}', '\u{201d}'], "\"").chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
}

fn inside(word: &[char], part: &[char]) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = Vec::new();
    let mut i = 0;
    while !part.is_empty() && i + part.len() <= word.len() {
        if word[i..i + part.len()] == *part {
            all.push(i..i + part.len());
            i += part.len();
        } else {
            i += 1;
        }
    }
    all
}

// Without the quotes, brackets and stops around it.
fn bare(word: &[char]) -> Range<usize> {
    match (word.iter().position(|c| c.is_alphanumeric()), word.iter().rposition(|c| c.is_alphanumeric())) {
        (Some(a), Some(b)) => a..b + 1,
        _ => 0..word.len(),
    }
}

// How a word looks at a glance: what is easily read for something else counts as the same.
fn glance(word: &[char]) -> String {
    let same = |c: char| match c {
        '0' | 'q' => 'o',
        '1' | 'i' | '|' | '!' | 'j' => 'l',
        '5' => 's',
        '8' => 'b',
        '\u{2014}' | '\u{2013}' => '-',
        c => c,
    };
    word[bare(word)].iter().map(|c| same(*c)).collect::<String>().replace("rn", "m").replace("vv", "w").replace("cl", "d").replace("ll", "l")
}

// Every place the words are found, in reading order. "*" is every line. A word counts inside another ("more" in "anymore") only if it is nowhere on its own.
pub fn find(all: &[Word], what: &str) -> Vec<Vec<Span>> {
    let whole = |i: usize| (i, 0..all[i].text.chars().count());
    if what.trim() == "*" {
        let mut lines: Vec<Vec<Span>> = Vec::new();
        for i in 0..all.len() {
            match lines.last_mut() {
                Some(l) if all[l[0].0].line == all[i].line => l.push(whole(i)),
                _ => lines.push(vec![whole(i)]),
            }
        }
        return lines;
    }
    let want: Vec<Vec<char>> = what.split_whitespace().map(low).collect();
    let have: Vec<Vec<char>> = all.iter().map(|w| low(&w.text)).collect();
    let found = exact(&want, &have);
    if !found.is_empty() || want.is_empty() {
        return found;
    }
    // Small print is not always read right.
    let (seen, asked): (Vec<String>, Vec<String>) = (have.iter().map(|w| glance(w)).collect(), want.iter().map(|w| glance(w)).collect());
    let n = asked.len();
    (0..seen.len().saturating_sub(n - 1)).filter(|i| seen[*i..i + n] == asked[..]).map(|i| (i..i + n).map(|k| (k, bare(&have[k]))).collect()).collect()
}

fn exact(want: &[Vec<char>], have: &[Vec<char>]) -> Vec<Vec<Span>> {
    let whole = |i: usize| (i, 0..have[i].len());
    match want {
        [] => Vec::new(),
        [one] => {
            let hits: Vec<Span> = have.iter().enumerate().flat_map(|(i, w)| inside(w, one).into_iter().map(move |r| (i, r))).collect();
            let edge = |c: Option<&char>| !c.is_some_and(|c| c.is_alphanumeric());
            let alone = |(i, r): &&Span| edge(r.start.checked_sub(1).and_then(|k| have[*i].get(k))) && edge(have[*i].get(r.end));
            let own: Vec<Span> = hits.iter().filter(alone).cloned().collect();
            (if own.is_empty() { hits } else { own }).into_iter().map(|s| vec![s]).collect()
        }
        several => {
            let same = |a: &[char], b: &[char]| a[bare(a)] == b[bare(b)];
            let n = several.len();
            (0..have.len().saturating_sub(n - 1))
                .filter(|i| (0..n).all(|k| same(&have[i + k], &several[k])))
                .map(|i| {
                    let mut spans: Vec<Span> = (i..i + n).map(whole).collect();
                    spans[0].1.start = bare(&have[i]).start;
                    spans[n - 1].1.end = bare(&have[i + n - 1]).end;
                    spans
                })
                .collect()
        }
    }
}

// Only some letters of a place: a part of its text, one of those parts counted from 1, or with no part given, one letter counted from 1.
pub fn letters(all: &[Word], place: &[Span], part: &str, nth: Option<usize>) -> Vec<Span> {
    let want: Vec<char> = low(part).into_iter().filter(|c| !c.is_whitespace()).collect();
    let parts: Vec<Span> = place
        .iter()
        .flat_map(|(i, r)| {
            let word = low(&all[*i].text);
            let found = if want.is_empty() { r.clone().filter(|k| word[*k].is_alphanumeric()).map(|k| k..k + 1).collect() } else { inside(&word[r.clone()], &want).into_iter().map(|f| f.start + r.start..f.end + r.start).collect::<Vec<_>>() };
            found.into_iter().map(|f| (*i, f))
        })
        .collect();
    match nth {
        Some(n) => parts.into_iter().nth(n.max(1) - 1).into_iter().collect(),
        None => parts,
    }
}

fn apart(a: Rgb, b: Rgb) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

// The color most of the pixels have.
fn usual(px: impl Iterator<Item = Rgb>) -> Option<Rgb> {
    let mut bins: std::collections::HashMap<(u8, u8, u8), (f64, Rgb)> = std::collections::HashMap::new();
    for c in px {
        let b = bins.entry(((c[0] / 16.0) as u8, (c[1] / 16.0) as u8, (c[2] / 16.0) as u8)).or_insert((0.0, [0.0; 3]));
        b.0 += 1.0;
        (0..3).for_each(|k| b.1[k] += c[k]);
    }
    bins.into_values().max_by(|a, b| a.0.total_cmp(&b.0)).map(|(n, sum)| sum.map(|v| v / n))
}

fn ring(p: &Picture, xs: &Range<usize>, ys: &Range<usize>) -> Option<Rgb> {
    if xs.is_empty() || ys.is_empty() {
        return None;
    }
    let rows = [ys.start, ys.end - 1].into_iter().flat_map(|y| xs.clone().map(move |x| (x, y)));
    let sides = [xs.start, xs.end - 1].into_iter().flat_map(|x| ys.clone().map(move |y| (x, y)));
    usual(rows.chain(sides).map(|(x, y)| p.at(x, y)))
}

// A word's two colors: what is behind it and what it is written in.
fn two_colors(p: &Picture, xs: &Range<usize>, ys: &Range<usize>) -> Option<(Rgb, Rgb)> {
    let back = ring(p, xs, ys)?;
    let px = || ys.clone().flat_map(|y| xs.clone().map(move |x| (x, y))).map(|(x, y)| p.at(x, y));
    let far = px().map(|c| apart(c, back)).fold(0.0, f64::max);
    // Nothing is written here.
    if far < 24.0 {
        return None;
    }
    let (mut n, mut sum) = (0.0, [0.0; 3]);
    for c in px().filter(|c| apart(*c, back) > far * 0.8) {
        n += 1.0;
        (0..3).for_each(|k| sum[k] += c[k]);
    }
    Some((back, sum.map(|v| v / n)))
}

// How much of a pixel is ink: 0 for the background, 1 for the middle of a stroke, in between on its soft edge.
fn inked(c: Rgb, back: Rgb, ink: Rgb) -> f64 {
    let (mut dot, mut len) = (0.0, 0.0);
    for k in 0..3 {
        dot += (c[k] - back[k]) * (ink[k] - back[k]);
        len += (ink[k] - back[k]).powi(2);
    }
    (dot / len).clamp(0.0, 1.0)
}

// How wide letters usually are next to each other, in thousandths of the text size.
fn width(c: char) -> f64 {
    match c {
        'i' | 'j' | 'l' | '\'' | '|' => 222.0,
        'f' | 't' | 'I' | ' ' | '.' | ',' | ':' | ';' | '!' | '/' | '\\' | '[' | ']' => 278.0,
        'r' | '(' | ')' | '-' | '"' | '`' | '{' | '}' => 333.0,
        'c' | 'k' | 's' | 'v' | 'x' | 'y' | 'z' | 'J' => 500.0,
        'w' | 'C' | 'D' | 'H' | 'N' | 'R' | 'U' => 722.0,
        'm' | 'M' | '%' => 860.0,
        'G' | 'O' | 'Q' => 778.0,
        'W' | '@' => 960.0,
        'A' | 'B' | 'E' | 'K' | 'P' | 'S' | 'V' | 'X' | 'Y' | '&' => 667.0,
        'F' | 'T' | 'Z' => 611.0,
        c if (c as u32) > 0x2e80 => 1000.0,
        _ => 556.0,
    }
}

// Where each letter starts and ends: cut where there is least ink, near where the letters' usual widths put the cuts.
fn cuts(ink: &[f64], usual: &[f64]) -> (f64, Vec<usize>) {
    let (w, n) = (ink.len(), usual.len());
    let scale = w as f64 / usual.iter().sum::<f64>();
    let mean = w as f64 / n as f64;
    let mut cost = vec![vec![f64::INFINITY; w + 1]; n + 1];
    let mut from = vec![vec![0usize; w + 1]; n + 1];
    cost[0][0] = 0.0;
    for i in 1..=n {
        let e = usual[i - 1] * scale;
        let (least, most) = ((e * 0.35).max(1.0) as usize, (e * 2.2 + 2.0) as usize);
        for x in if i == n { w..w + 1 } else { 1..w } {
            let here = if i == n { 0.0 } else { ink[x - 1].min(ink[x]) };
            for a in x.saturating_sub(most)..(x + 1).saturating_sub(least) {
                let c = cost[i - 1][a] + here + 0.12 * (((x - a) as f64 - e) / mean).powi(2);
                if c < cost[i][x] {
                    (cost[i][x], from[i][x]) = (c, a);
                }
            }
        }
    }
    let mut all = vec![w; n + 1];
    for i in (1..=n).rev() {
        all[i - 1] = from[i][all[i]];
    }
    (cost[n][w], all)
}

// The columns some letters of a word stand in.
fn columns(p: &Picture, word: &Word, r: &Range<usize>) -> Option<Range<usize>> {
    let (xs, ys) = p.bounds(word.at);
    let text: Vec<char> = word.text.chars().collect();
    if *r == (0..text.len()) {
        return Some(xs);
    }
    let (back, ink) = two_colors(p, &xs, &ys)?;
    let sum = |x: usize| ys.clone().map(|y| inked(p.at(x, y), back, ink)).filter(|a| *a > 0.15).sum::<f64>();
    let per: Vec<f64> = xs.clone().map(|x| sum(x) / ys.len() as f64).collect();
    let (a, b) = (per.iter().position(|v| *v > 0.02)?, per.iter().rposition(|v| *v > 0.02)? + 1);
    // Big titles are looked at coarsely, which is still finer than any gap between their letters.
    let step = (b - a).div_ceil(500);
    let coarse: Vec<f64> = per[a..b].chunks(step).map(|c| c.iter().copied().fold(f64::INFINITY, f64::min)).collect();
    if coarse.len() < text.len() {
        return None;
    }
    let (varied, even) = (cuts(&coarse, &text.iter().map(|c| width(*c)).collect::<Vec<_>>()), cuts(&coarse, &vec![1.0; text.len()]));
    let at = if even.0 < varied.0 { even.1 } else { varied.1 };
    let place = |k: usize| xs.start + (a + at[k] * step).min(b);
    Some(place(r.start)..place(r.end))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    One(Rgb),
    Rainbow,
    // Goes through all the colors, over and over; painted red, which the screen layer then turns.
    Cycle,
}

impl Paint {
    // The color at a share of the way across.
    fn at(self, share: f64) -> Rgb {
        match self {
            Paint::One(c) => c,
            Paint::Cycle => [235.0, 20.0, 40.0],
            Paint::Rainbow => {
                let h = share.clamp(0.0, 1.0) * 5.0;
                [5.0, 3.0, 1.0].map(|n| 235.0 * (1.0 - (2.0 - (((n + h) % 6.0) - 2.0f64).abs().min(2.0)).clamp(0.0, 1.0)).max(0.05))
            }
        }
    }
}

// The new look of something: its own color, and the color behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub ink: Option<Paint>,
    pub back: Option<Paint>,
}

// The button, tag or card a word stands on, if it ends nearby on all sides: its columns, its rows, and how much of each pixel is its plain color.
// The color may slowly change across it.
fn shape(p: &Picture, xs: &Range<usize>, ys: &Range<usize>) -> Option<(Range<usize>, Range<usize>, Vec<f64>)> {
    const STEP: f64 = 7.0;
    let tall = ys.len();
    let (l, r) = (xs.start.saturating_sub(tall * 12), (xs.end + tall * 12).min(p.w));
    let (t, b) = (ys.start.saturating_sub(tall * 5), (ys.end + tall * 5).min(p.h));
    let w = r - l;
    let mut inside = vec![false; w * (b - t)];
    let (mut wide, mut high) = (xs.clone(), ys.clone());
    let mut next = vec![(xs.start, ys.start)];
    inside[(ys.start - t) * w + xs.start - l] = true;
    while let Some((x, y)) = next.pop() {
        if x < l + 3 || y < t + 3 || x + 3 >= r || y + 3 >= b {
            return None;
        }
        (wide, high) = (wide.start.min(x)..wide.end.max(x + 1), high.start.min(y)..high.end.max(y + 1));
        for (xx, yy) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
            let seen = &mut inside[(yy - t) * w + xx - l];
            if !*seen && apart(p.at(xx, yy), p.at(x, y)) < STEP {
                *seen = true;
                next.push((xx, yy));
            }
        }
    }
    // The holes in letters like o belong to it too: they have the color found just before them on their row.
    for y in high.clone() {
        let mut last = None;
        for x in wide.clone() {
            let i = (y - t) * w + x - l;
            if !inside[i] && last.is_some_and(|c| apart(p.at(x, y), c) < STEP * 2.0) {
                inside[i] = true;
            }
            if inside[i] {
                last = Some(p.at(x, y));
            }
        }
    }
    let (wide, high) = (wide.start - 2..wide.end + 2, high.start - 2..high.end + 2);
    let mut much = vec![0.0; wide.len() * high.len()];
    for y in high.start.max(t + 2)..high.end.min(b - 2) {
        for x in wide.start.max(l + 2)..wide.end.min(r - 2) {
            let near = || (y - 2..y + 3).flat_map(|yy| (x - 2..x + 3).map(move |xx| (xx, yy)));
            let is_in = |(xx, yy): (usize, usize)| inside[(yy - t) * w + xx - l];
            much[(y - high.start) * wide.len() + x - wide.start] = if is_in((x, y)) {
                1.0
            } else if let Some(own) = near().filter(|n| is_in(*n)).min_by_key(|n| n.0.abs_diff(x) + n.1.abs_diff(y)).map(|n| p.at(n.0, n.1)) {
                // The soft edge.
                let far = near().map(|n| apart(p.at(n.0, n.1), own)).fold(1.0, f64::max);
                1.0 - apart(p.at(x, y), own) / far
            } else {
                0.0
            };
        }
    }
    Some((wide, high, much))
}

// Some letters or words in their new colors. False if nothing is written there.
pub fn paint_text(p: &Picture, all: &[Word], spans: &[Span], look: Look, canvas: &mut Canvas) -> bool {
    let found: Vec<(usize, Range<usize>)> = spans.iter().filter_map(|(i, r)| Some((*i, columns(p, &all[*i], r)?))).collect();
    let first = found.iter().map(|f| f.1.start).min().unwrap_or(0) as f64;
    let across = (found.iter().map(|f| f.1.end).max().unwrap_or(1) as f64 - first).max(1.0);
    // Words side by side share one background, without a gap between them.
    let beside = |a: usize, b: usize| {
        let (a, b) = (&all[a], &all[b]);
        a.line == b.line && b.at.x - a.at.x - a.at.w < a.at.h.max(b.at.h)
    };
    let whole = |f: &(usize, Range<usize>)| f.1 == p.bounds(all[f.0].at).0;
    let joined = |a: &(usize, Range<usize>), b: &(usize, Range<usize>)| {
        a.0 + 1 == b.0 && a.1.end >= p.bounds(all[a.0].at).0.end && b.1.start <= p.bounds(all[b.0].at).0.start && beside(a.0, b.0)
    };
    let mut heights = Vec::new();
    for run in found.chunk_by(joined) {
        let (top, end) = run.iter().map(|f| all[f.0].at).fold((f64::MAX, 0.0f64), |(t, e), r| (t.min(r.y), e.max(r.y + r.h)));
        heights.extend(run.iter().map(|_| (top, end)));
    }
    let mut any = false;
    for (n, (i, cols)) in found.iter().enumerate() {
        let word = all[*i].at;
        let pad = (word.h * 0.14).max(1.0);
        // The two colors come from the whole word; one letter alone may be all ink.
        let (wx, near) = p.bounds(Rect { x: word.x - pad, y: word.y - pad, w: word.w + pad * 2.0, h: word.h + pad * 2.0 });
        let Some((back, ink)) = two_colors(p, &wx, &near) else { continue };
        let own = p.bounds(word).0;
        let before = n.checked_sub(1).map(|k| &found[k]).filter(|f| joined(f, &found[n]));
        let after = found.get(n + 1).filter(|f| joined(&found[n], f));
        let (top, end) = heights[n];
        let room = ((end - top) * 0.14).max(1.0);
        let wy = p.bounds(Rect { y: top - room, h: end - top + room * 2.0, ..word }).1;
        // A whole word's soft edges may stick out of its box; a letter must not reach into the next.
        let start = if before.is_some() || cols.start > own.start { cols.start } else { wx.start };
        let end = after.map_or(if cols.end >= own.end { wx.end } else { cols.end }, |f| f.1.start.max(cols.start));
        any = true;
        let under = look.back.filter(|_| whole(&found[n])).and_then(|to| Some((to, shape(p, &wx, &near)?)));
        if let Some((to, (wide, high, much))) = &under {
            for (k, a) in much.iter().enumerate().filter(|(_, a)| **a > 0.0) {
                let (x, y) = (wide.start + k % wide.len(), high.start + k / wide.len());
                canvas.put(x, y, Layer::Back, *a, back, to.at((x - wide.start) as f64 / wide.len() as f64));
            }
        }
        for y in wy {
            for x in start..end {
                let (a, share) = (inked(p.at(x, y), back, ink), (x as f64 - first) / across);
                if let Some(to) = look.ink.filter(|_| a > 0.04) {
                    canvas.put(x, y, Layer::Ink, a, ink, to.at(share));
                }
                if let Some(to) = look.back.filter(|_| under.is_none()) {
                    canvas.put(x, y, Layer::Back, 1.0 - a, back, to.at(share));
                }
            }
        }
    }
    any
}

// Makes an area look as if nothing was there, from what is right around it.
pub fn vanish(p: &Picture, xs: &Range<usize>, ys: &Range<usize>, canvas: &mut Canvas) {
    // Along each side, a little smoothed, so one stray letter beside it leaves no streak.
    let mix = |spots: Vec<(usize, usize)>, canvas: &Canvas| -> Vec<Rgb> {
        let c: Vec<Rgb> = spots.iter().map(|(x, y)| canvas.seen(p, *x, *y)).collect();
        (0..c.len())
            .map(|i| {
                let near = &c[i.saturating_sub(4)..(i + 5).min(c.len())];
                [0, 1, 2].map(|k| near.iter().map(|v| v[k]).sum::<f64>() / near.len() as f64)
            })
            .collect()
    };
    let top = ys.start.checked_sub(2).map(|y| mix(xs.clone().map(|x| (x, y)).collect(), canvas));
    let left = xs.start.checked_sub(2).map(|x| mix(ys.clone().map(|y| (x, y)).collect(), canvas));
    let below = (ys.end + 1 < p.h).then(|| mix(xs.clone().map(|x| (x, ys.end + 1)).collect(), canvas));
    let right = (xs.end + 1 < p.w).then(|| mix(ys.clone().map(|y| (xs.end + 1, y)).collect(), canvas));
    let sides = || [&top, &left, &below, &right].into_iter().flatten().flatten().copied();
    let Some(most) = usual(sides()) else { return };
    let (n, same) = sides().fold((0, 0), |(n, s), c| (n + 1, s + usize::from(apart(c, most) < 6.0)));
    let flat = same * 4 > n * 3;
    for y in ys.clone() {
        for x in xs.clone() {
            let to = if flat {
                most
            } else {
                let (i, j) = (x - xs.start, y - ys.start);
                let from = [(&top, i, j), (&left, j, i), (&below, i, ys.len() - 1 - j), (&right, j, xs.len() - 1 - i)];
                let (mut sum, mut all) = ([0.0; 3], 0.0);
                for (side, at, far) in from {
                    if let Some(c) = side {
                        let much = 1.0 / (far as f64 + 1.0);
                        all += much;
                        (0..3).for_each(|k| sum[k] += c[at][k] * much);
                    }
                }
                sum.map(|v| v / all)
            };
            canvas.cover(p, x, y, to);
        }
    }
}

// How words were written, to write others in their place.
#[derive(Clone, Debug)]
pub struct Written {
    // The ink itself, not the room around it.
    pub at: Rect,
    pub ink: Rgb,
    pub bold: bool,
    // How wide the new words may be, and whether they belong in the middle, like on a button.
    pub room: f64,
    pub mid: Option<f64>,
}

// Takes some words or letters away. Gives how the first line of them was written.
pub fn vanish_text(p: &Picture, all: &[Word], spans: &[Span], canvas: &mut Canvas) -> Option<Written> {
    let mut first = None;
    for run in spans.chunk_by(|a, b| all[a.0].line == all[b.0].line) {
        let cols: Vec<Range<usize>> = run.iter().filter_map(|(i, r)| columns(p, &all[*i], r)).collect();
        let (Some(from), Some(to)) = (cols.iter().map(|c| c.start).min(), cols.iter().map(|c| c.end).max()) else { continue };
        let (top, end) = run.iter().map(|s| all[s.0].at).fold((f64::MAX, 0.0f64), |(t, e), r| (t.min(r.y), e.max(r.y + r.h)));
        let tall = end - top;
        let (i, k) = (run[0].0, run[run.len() - 1].0);
        let word = all[i].at;
        let wide = p.bounds(Rect { x: word.x - tall * 0.12, y: word.y, w: word.w + tall * 0.24, h: word.h });
        let Some((back, ink)) = two_colors(p, &wide.0, &wide.1) else { continue };
        // Only up to halfway the words beside it, which stay.
        let line = all[i].line;
        let before = i.checked_sub(1).map(|b| &all[b]).filter(|b| b.line == line).map_or(0.0, |b| b.at.x + b.at.w);
        let after = all.get(k + 1).filter(|a| a.line == line).map_or(p.w as f64, |a| a.at.x);
        let pad = tall * 0.14;
        let some = run[0].1.start > 0 || run[run.len() - 1].1.end < all[k].text.chars().count();
        let (l, r) = if some { (from as f64, to as f64) } else { ((from as f64 - pad).max((from as f64 + before) / 2.0), (to as f64 + pad).min((to as f64 + after) / 2.0)) };
        let (xs, ys) = p.bounds(Rect { x: l, y: top - pad, w: r - l, h: tall + pad * 2.0 });
        if first.is_none() {
            let (wx, wy) = p.bounds(Rect { x: from as f64, y: top - pad, w: (to - from) as f64, h: tall + pad * 2.0 });
            let (mut n, mut sum, mut strokes) = (0.0, [0.0; 3], Vec::new());
            let (mut ix, mut iy) = (wx.end..wx.start, wy.end..wy.start);
            for y in wy {
                let mut long = 0;
                for x in wx.clone() {
                    let a = inked(p.at(x, y), back, ink);
                    if a > 0.85 {
                        let c = canvas.seen(p, x, y);
                        n += 1.0;
                        (0..3).for_each(|k| sum[k] += c[k]);
                    }
                    if a > 0.5 {
                        (ix, iy) = (ix.start.min(x)..ix.end.max(x + 1), iy.start.min(y)..iy.end.max(y + 1));
                        long += 1;
                    } else if long > 0 {
                        strokes.push(std::mem::take(&mut long));
                    }
                }
            }
            strokes.sort_unstable();
            let button = shape(p, &wide.0, &wide.1).map(|s| s.0);
            let gaps = button.as_ref().map(|b| (from as f64 - b.start as f64, b.end as f64 - to as f64));
            let centered = gaps.filter(|(a, b)| (a - b).abs() < tall * 0.5 && *a > 0.0);
            first = Some(Written {
                at: if ix.is_empty() || iy.is_empty() { Rect { x: from as f64, y: top, w: (to - from) as f64, h: tall } } else { Rect { x: ix.start as f64, y: iy.start as f64, w: ix.len() as f64, h: iy.len() as f64 } },
                ink: if n > 0.0 { sum.map(|v: f64| v / n) } else { ink },
                bold: strokes.get(strokes.len() / 2).is_some_and(|s| f64::from(*s) > tall * 0.125),
                room: match (&button, centered) {
                    (Some(b), Some(_)) => b.len() as f64 - tall * 0.6,
                    (Some(b), None) => (b.end as f64 - from as f64 - tall * 0.3).min(after - from as f64 - tall * 0.3),
                    _ => after - from as f64 - tall * 0.45,
                }
                .max((to - from) as f64),
                mid: centered.and(button).map(|b| (b.start + b.end) as f64 / 2.0),
            });
        }
        vanish(p, &xs, &ys, canvas);
    }
    first
}

// How strong a color is, apart from how light it is.
fn tint(c: Rgb) -> (f64, f64) {
    let light = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    ((c[2] - light) * 0.564, (c[0] - light) * 0.713)
}

// How much of a pixel is a given color: by its hue, in light and in shadow, or by closeness for black, white and grays.
fn is_color(c: Rgb, want: Rgb) -> f64 {
    let ((ax, ay), (bx, by)) = (tint(c), tint(want));
    let (a, b) = (ax.hypot(ay), bx.hypot(by));
    if b < 14.0 {
        return (1.0 - (apart(c, want) - 40.0) / 70.0).clamp(0.0, 1.0);
    }
    let turn = ((ax * bx + ay * by) / (a * b).max(1e-6)).clamp(-1.0, 1.0).acos().to_degrees();
    (a / b).min(1.0) * (1.0 - (turn - 22.0) / 16.0).clamp(0.0, 1.0)
}

// How much of a pixel is the plain color behind everything: all of it, none of it, or a share on the soft edge of a letter or shape.
fn plain(p: &Picture, (x, y): (usize, usize), back: Rgb) -> f64 {
    const NEAR: f64 = 26.0;
    let off = apart(p.at(x, y), back);
    if off < NEAR {
        return 1.0;
    }
    let (mut touches, mut most) = (false, off);
    for yy in y.saturating_sub(2)..(y + 3).min(p.h) {
        for xx in x.saturating_sub(2)..(x + 3).min(p.w) {
            let d = apart(p.at(xx, yy), back);
            touches |= d < NEAR;
            most = most.max(d);
        }
    }
    if touches { 1.0 - off / most } else { 0.0 }
}

// Anything in an area: only one of its colors, or whatever stands out from what is around it, or the plain color behind that. False if there is no such thing.
pub fn paint_area(p: &Picture, area: Rect, from: Option<Rgb>, look: Look, canvas: &mut Canvas) -> bool {
    let (xs, ys) = p.bounds(area);
    let Some(around) = ring(p, &xs, &ys) else { return false };
    // A new background for "the black part" is that part in a new color, unless it is the background.
    let (from, look) = match (from, look) {
        (Some(f), Look { ink: None, back }) if apart(f, around) < 70.0 => (None, Look { ink: None, back }),
        (Some(f), Look { ink: None, back }) => (Some(f), Look { ink: back, back: None }),
        same => same,
    };
    let spots = || ys.clone().flat_map(|y| xs.clone().map(move |x| (x, y)));
    let far = spots().map(|(x, y)| apart(p.at(x, y), around)).fold(0.0, f64::max);
    let thing = from.or_else(|| usual(spots().map(|(x, y)| p.at(x, y)).filter(|c| apart(*c, around) > (far * 0.3).max(20.0))));
    let reach = thing.map_or(1.0, |t| apart(t, around)).max(1.0);
    let mut any = false;
    for (x, y) in spots() {
        let (c, share) = (p.at(x, y), (x - xs.start) as f64 / xs.len() as f64);
        if let (Some(to), Some(t)) = (look.ink, thing) {
            let a = if from.is_some() { is_color(c, t) } else { (apart(c, around) / reach).min(1.0) };
            if a > 0.05 {
                canvas.put(x, y, Layer::Ink, a, t, to.at(share));
                any = true;
            }
        }
        if let Some(to) = look.back {
            let a = plain(p, (x, y), around);
            if a > 0.0 {
                canvas.put(x, y, Layer::Back, a, around, to.at(share));
                any = true;
            }
        }
    }
    any
}

// How a piece of a picture looks, from a few hundred of its pixels.
pub struct Sample {
    size: (usize, usize),
    ys: Range<usize>,
    spots: Vec<(usize, usize, Rgb)>,
}

pub fn remember(p: &Picture, area: Rect) -> Option<Sample> {
    let (xs, ys) = p.bounds(area);
    if xs.is_empty() || ys.is_empty() {
        return None;
    }
    let spots = (0..400).map(|i| (xs.start + (i * 7919) % xs.len(), ys.start + (i * 104_729) % ys.len())).map(|(x, y)| (x, y, p.at(x, y))).collect();
    Some(Sample { size: (p.w, p.h), ys, spots })
}

// Whether a piece still looks the same where it is expected.
pub fn still_there(p: &Picture, s: &Sample, shift: (isize, isize)) -> bool {
    let off: f64 = s
        .spots
        .iter()
        .map(|(x, y, was)| (x.checked_add_signed(shift.0), y.checked_add_signed(shift.1), was))
        .map(|(x, y, was)| x.zip(y).filter(|(x, y)| *x < p.w && *y < p.h).map_or(255.0, |(x, y)| apart(*was, p.at(x, y))))
        .sum();
    s.size == (p.w, p.h) && off < 6.0 * s.spots.len() as f64
}

// What is just around an area, without what is in it.
pub fn remember_around(p: &Picture, area: Rect) -> Option<Sample> {
    let (xs, ys) = p.bounds(area);
    let (ox, oy) = p.bounds(Rect { x: area.x - 14.0, y: area.y - 14.0, w: area.w + 28.0, h: area.h + 28.0 });
    let spots: Vec<_> = (0..1600).map(|i| (ox.start + (i * 7919) % ox.len().max(1), oy.start + (i * 104_729) % oy.len().max(1))).filter(|(x, y)| !(xs.contains(x) && ys.contains(y)) && *x < p.w && *y < p.h).map(|(x, y)| (x, y, p.at(x, y))).collect();
    (!spots.is_empty()).then_some(Sample { size: (p.w, p.h), ys, spots })
}

// How far down it is now, if it only moved up or down, as scrolling does, after its window moved by a shift.
pub fn follow(p: &Picture, s: &Sample, shift: (isize, isize)) -> Option<f64> {
    if s.size != (p.w, p.h) {
        return None;
    }
    let off = |dy: isize| {
        let mut sum = 0.0;
        for (k, (x, y, was)) in s.spots.iter().enumerate() {
            let (x, y) = (*x as isize + shift.0, *y as isize + dy);
            if x < 0 || y < 0 || x as usize >= p.w || y as usize >= p.h {
                return f64::INFINITY;
            }
            sum += apart(*was, p.at(x as usize, y as usize));
            if k > 20 && sum > 14.0 * s.spots.len() as f64 {
                return f64::INFINITY;
            }
        }
        sum / s.spots.len() as f64
    };
    if off(shift.1) < 6.0 {
        return Some(shift.1 as f64);
    }
    let best = (-(s.ys.start as isize)..=(p.h - s.ys.end) as isize).map(|dy| (off(dy), dy)).min_by(|a, b| a.0.total_cmp(&b.0))?;
    (best.0 < 6.0).then_some(best.1 as f64)
}

const NAMES: [(&str, u32); 44] = [
    ("black", 0x000000), ("white", 0xffffff), ("red", 0xe5202b), ("green", 0x16a34a), ("blue", 0x1d5fe0), ("yellow", 0xf5c400), ("orange", 0xf57c00), ("purple", 0x8e35d6), ("pink", 0xf0509b), ("brown", 0x8b5a2b),
    ("gray", 0x808080), ("grey", 0x808080), ("cyan", 0x00b8d9), ("magenta", 0xe0218a), ("lime", 0x7ed321), ("teal", 0x0d9488), ("navy", 0x1b2a6b), ("maroon", 0x7f1d1d), ("olive", 0x808000), ("silver", 0xc0c0c0),
    ("gold", 0xd4a017), ("turquoise", 0x2ec4b6), ("violet", 0x7c3aed), ("indigo", 0x4338ca), ("beige", 0xf5f0dc), ("coral", 0xff7f50), ("salmon", 0xfa8072), ("crimson", 0xdc143c), ("lavender", 0xb79cf0), ("mint", 0x5fd6a5),
    ("peach", 0xffb38a), ("tan", 0xd2b48c), ("khaki", 0xc3b073), ("lightblue", 0x7cc4ff), ("skyblue", 0x4db8ff), ("darkblue", 0x0b2a8a), ("lightgreen", 0x86e08a), ("darkgreen", 0x0b5d2a), ("darkred", 0x8b0000), ("hotpink", 0xff3fa4),
    ("lightgray", 0xd0d0d0), ("lightgrey", 0xd0d0d0), ("darkgray", 0x505050), ("darkgrey", 0x505050),
];

pub fn color(v: &str) -> Option<Paint> {
    let v: String = v.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    let of = |n: u32| Paint::One([(n >> 16 & 255) as f64, (n >> 8 & 255) as f64, (n & 255) as f64]);
    match v.as_str() {
        "rainbow" => return Some(Paint::Rainbow),
        "cycle" => return Some(Paint::Cycle),
        _ => {}
    }
    if let Some(hex) = v.strip_prefix('#') {
        let full: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.into() };
        return u32::from_str_radix(&full, 16).ok().filter(|_| full.len() == 6).map(of);
    }
    if let Some(list) = v.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')) {
        let n: Vec<f64> = list.split(',').filter_map(|n| n.parse().ok()).collect();
        return <Rgb>::try_from(n).ok().filter(|c| c.iter().all(|v| (0.0..=255.0).contains(v))).map(Paint::One);
    }
    NAMES.iter().find(|(n, _)| *n == v).map(|(_, c)| of(*c))
}

#[cfg(target_os = "macos")]
pub fn xml_error(text: &str) -> Option<String> {
    let Ok(raw_text) = CString::new(text) else { return Some("It holds a character that is not allowed".into()) };
    unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let get: unsafe extern "C" fn(Obj, Obj) -> Obj = std::mem::transmute(raw);
        let with: unsafe extern "C" fn(Obj, Obj, Obj) -> Obj = std::mem::transmute(raw);
        let read: unsafe extern "C" fn(Obj, Obj, Obj, usize, *mut Obj) -> Obj = std::mem::transmute(raw);
        let utf8: unsafe extern "C" fn(Obj, Obj) -> *const c_char = std::mem::transmute(raw);
        let (class, sel) = (|n: &CStr| objc_getClass(n.as_ptr()), |n: &CStr| sel_registerName(n.as_ptr()));
        let pool = objc_autoreleasePoolPush();
        let mut problem = NONE;
        // Nothing outside the text itself is loaded.
        const NEVER_LOAD: usize = 1 << 19;
        let document = read(get(class(c"NSXMLDocument"), sel(c"alloc")), sel(c"initWithXMLString:options:error:"), with(class(c"NSString"), sel(c"stringWithUTF8String:"), raw_text.as_ptr() as Obj), NEVER_LOAD, &mut problem);
        let why = if document.is_null() {
            let said = if problem.is_null() { std::ptr::null() } else { utf8(get(problem, sel(c"localizedDescription")), sel(c"UTF8String")) };
            Some(if said.is_null() { "It is not valid XML".into() } else { CStr::from_ptr(said).to_string_lossy().trim().to_string() })
        } else {
            get(document, sel(c"release"));
            None
        };
        objc_autoreleasePoolPop(pool);
        why
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use std::path::Path;

    fn word(text: &str, line: usize) -> Word {
        Word { text: text.into(), line, at: Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 } }
    }

    #[test]
    fn blacks_out_only_what_is_private() {
        let p = Picture::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/icon.png")).unwrap();
        let (x, y) = (p.w / 2, p.h / 4);
        let c = p.without(&[Rect { x: x as f64, y: y as f64, w: 60.0, h: 40.0 }]).unwrap();
        for (px, py) in [(x + 1, y + 1), (x + 58, y + 1), (x + 1, y + 38), (x + 58, y + 38)] {
            assert_eq!(c.at(px, py), [0.0; 3]);
            assert_ne!(p.at(px, py), [0.0; 3]);
        }
        for (px, py) in [(x - 3, y + 5), (x + 63, y + 5), (x + 5, y - 3), (x + 5, y + 43)] {
            assert_ne!(c.at(px, py), [0.0; 3]);
        }
    }

    #[test]
    fn finds_words_phrases_and_letters() {
        let all: Vec<Word> = [("There", 0), ("is", 0), ("More", 0), ("(more)", 1), ("anymore,", 1), ("Privacy", 2), ("&", 2), ("Security.", 2)].iter().map(|(t, l)| word(t, *l)).collect();
        assert_eq!(find(&all, "more"), vec![vec![(2, 0..4)], vec![(3, 1..5)]]);
        assert_eq!(find(&all, "any"), vec![vec![(4, 0..3)]]);
        assert_eq!(find(&all, "is more"), vec![vec![(1, 0..2), (2, 0..4)]]);
        assert_eq!(find(&all, "privacy & security"), vec![vec![(5, 0..7), (6, 0..1), (7, 0..8)]]);
        assert!(find(&all, "less").is_empty() && find(&all, " ").is_empty());
        assert_eq!(find(&all, "*").len(), 3);
        let misread = [word("Leam", 0), word("rnore", 0), word("He11o,", 1)];
        assert_eq!(find(&misread, "learn more"), vec![vec![(0, 0..4), (1, 0..5)]]);
        assert_eq!(find(&misread, "Hello"), vec![vec![(2, 0..5)]]);
        assert!(find(&misread, "lean").is_empty() && find(&misread, "learn less").is_empty());
        assert_eq!(letters(&all, &[(3, 1..5)], "O", None), vec![(3, 2..3)]);
        assert_eq!(letters(&all, &[(1, 0..2), (7, 0..8)], "s", None), vec![(1, 1..2), (7, 0..1)]);
        assert_eq!(letters(&all, &[(7, 0..9)], "", Some(3)), vec![(7, 2..3)]);
        assert_eq!(letters(&all, &[(0, 0..5)], "e", Some(2)), vec![(0, 4..5)]);
        assert!(letters(&all, &[(0, 0..5)], "z", None).is_empty());
    }

    #[test]
    fn cuts_fall_in_the_gaps() {
        // Four letters of 9, 5, 3 and 5 columns with one empty column between them, the first with a thin joint inside.
        let mut ink = vec![0.5; 25];
        for gap in [9, 15, 19] {
            ink[gap] = 0.0;
        }
        ink[4] = 0.1;
        let (_, at) = cuts(&ink, &"more".chars().map(width).collect::<Vec<_>>());
        assert_eq!((at[0], at[4]), (0, 25));
        assert!((9..=10).contains(&at[1]) && (15..=16).contains(&at[2]) && (19..=20).contains(&at[3]), "{at:?}");
    }

    #[test]
    fn reads_colors() {
        assert_eq!(color("#0f0"), Some(Paint::One([0.0, 255.0, 0.0])));
        assert_eq!(color(" RGB(1, 2,3) "), Some(Paint::One([1.0, 2.0, 3.0])));
        assert_eq!(color("Light Blue"), color("lightblue"));
        assert_eq!(color("rainbow"), Some(Paint::Rainbow));
        assert!(color("blurple").is_none() && color("#12345").is_none() && color("rgb(1,2)").is_none() && color("").is_none());
        let [r, g, b] = Paint::Rainbow.at(0.0);
        assert!(r > 200.0 && g < 30.0 && b < 30.0, "{r} {g} {b}");
        let [r, g, b] = Paint::Rainbow.at(0.4);
        assert!(g > 200.0 && r < 60.0 && b < 60.0, "{r} {g} {b}");
    }

    #[test]
    fn tells_colors_apart() {
        let blue = [30.0, 100.0, 220.0];
        assert!(is_color(blue, blue) > 0.99 && is_color([15.0, 50.0, 110.0], blue) > 0.4);
        assert!(is_color([255.0; 3], blue) < 0.01 && is_color([220.0, 40.0, 40.0], blue) < 0.01);
        assert!(is_color([250.0; 3], [255.0; 3]) > 0.99 && is_color(blue, [255.0; 3]) < 0.01);
    }

    #[test]
    fn checks_drawings() {
        assert_eq!(xml_error("<svg><circle r='3'/></svg>"), None);
        assert!(xml_error("<svg><circle r='3'></svg>").is_some());
    }

    // INK_IN=page.png INK_OUT=out.png INK_DO='more|o|2|red|;...' cargo test --release on_a_picture -- --ignored --nocapture
    #[test]
    #[ignore]
    fn on_a_picture() {
        let of = |k: &str| std::env::var(k).unwrap_or_default();
        let p = Picture::open(Path::new(&of("INK_IN"))).expect("a picture");
        let t = std::time::Instant::now();
        let all = words(&p, of("INK_FAST").is_empty());
        println!("{} words in {:?}", all.len(), t.elapsed());
        let mut canvas = Canvas::new(&p);
        let mut done = Patch { x: 0, y: 0, w: p.w, h: p.h, px: p.px.clone() };
        for job in of("INK_DO").split(';').filter(|j| !j.is_empty()) {
            let f: Vec<&str> = job.split('|').collect();
            let t = std::time::Instant::now();
            let look = Look { ink: color(f[3]), back: color(f[4]) };
            let n = if let Some(a) = f[0].strip_prefix('@') {
                let n: Vec<f64> = a.split(',').map(|v| v.parse().unwrap()).collect();
                let from = match color(f[1]) { Some(Paint::One(c)) => Some(c), _ => None };
                paint_area(&p, Rect { x: n[0], y: n[1], w: n[2], h: n[3] }, from, look, &mut canvas) as usize
            } else {
                let nth = f[2].parse().ok();
                find(&all, f[0]).iter().map(|s| if f[1].is_empty() && nth.is_none() { s.clone() } else { letters(&all, s, f[1], nth) }).filter(|s| paint_text(&p, &all, s, look, &mut canvas)).count()
            };
            println!("{job}: {n} places in {:?}", t.elapsed());
        }
        let t = std::time::Instant::now();
        let patches = canvas.patches(&p);
        let sizes: usize = patches.iter().map(|q| q.png(&p).unwrap().len()).sum();
        println!("{} patches, {sizes} bytes, in {:?}", patches.len(), t.elapsed());
        let k = 2.0;
        let all: Vec<_> = patches.iter().map(|q| serde_json::json!({ "x": q.x as f64 / k, "y": q.y as f64 / k, "w": q.w as f64 / k, "h": q.h as f64 / k, "src": format!("data:image/png;base64,{}", crate::engine::b64(&q.png(&p).unwrap())) })).collect();
        std::fs::write(format!("{}.json", of("INK_OUT")), serde_json::json!({ "t": "paint", "all": all }).to_string()).unwrap();
        {
            for q in patches {
                for y in 0..q.h {
                    for x in 0..q.w {
                        let i = (y * q.w + x) * 4;
                        if q.px[i + 3] > 0 {
                            let j = ((y + q.y) * p.w + x + q.x) * 4;
                            done.px[j..j + 4].copy_from_slice(&q.px[i..i + 4]);
                        }
                    }
                }
            }
        }
        std::fs::write(of("INK_OUT"), done.png(&p).unwrap()).unwrap();
    }
}
