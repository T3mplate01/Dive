use super::{Patch, Word};
use crate::face::Rect;
use crate::os;
use std::path::Path;
use std::sync::OnceLock;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat32bppPRGBA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::{IPropertyBag2, PROPBAG2};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::PWSTR;

// A picture's pixels: red, green, blue and alpha, a byte each.
#[derive(Clone)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

fn factory() -> Option<IWICImagingFactory> {
    os::ready();
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }
}

fn stream() -> Option<IStream> {
    unsafe { SHCreateMemStream(None) }
}

fn taken(s: &IStream) -> Option<Vec<u8>> {
    unsafe {
        let mut about = STATSTG::default();
        s.Stat(&mut about, STATFLAG_NONAME).ok()?;
        let mut all = vec![0u8; about.cbSize as usize];
        s.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut n = 0;
        s.Read(all.as_mut_ptr().cast(), all.len() as u32, Some(&mut n)).ok().ok()?;
        all.truncate(n as usize);
        Some(all)
    }
}

// The pixels as a file. Small prints of the screen are for reading, so the JPEG is a good one.
fn file(w: usize, h: usize, px: &[u8], jpeg: bool) -> Option<Vec<u8>> {
    const GOOD: f32 = 0.82;
    let (kind, mut format, each) = if jpeg { (GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR, 3) } else { (GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, 4) };
    let mut row = vec![0u8; w * each * h];
    for (to, from) in row.chunks_exact_mut(each).zip(px.as_chunks::<4>().0) {
        to[..3].copy_from_slice(&[from[2], from[1], from[0]]);
        if each == 4 {
            to[3] = from[3];
        }
    }
    unsafe {
        let (wic, out) = (factory()?, stream()?);
        let encoder = wic.CreateEncoder(&kind, std::ptr::null()).ok()?;
        encoder.Initialize(&out, WICBitmapEncoderNoCache).ok()?;
        let (mut frame, mut how) = (None, None::<IPropertyBag2>);
        encoder.CreateNewFrame(&mut frame, &mut how).ok()?;
        let frame = frame?;
        if jpeg && let Some(bag) = &how {
            let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
            let option = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
            let _ = bag.Write(1, &option, &VARIANT::from(GOOD));
        }
        frame.Initialize(how.as_ref()).ok()?;
        frame.SetSize(w as u32, h as u32).ok()?;
        frame.SetPixelFormat(&mut format).ok()?;
        frame.WritePixels(h as u32, (w * each) as u32, &row).ok()?;
        frame.Commit().ok()?;
        encoder.Commit().ok()?;
        taken(&out)
    }
}

// How much of each old pixel goes into a new one, along one side.
struct Share {
    from: usize,
    much: Vec<u32>,
}

fn shares(from: usize, to: usize) -> Vec<Share> {
    let k = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            let (a, b) = if k >= 1.0 { (i as f64 * k, (i + 1) as f64 * k) } else { let m = ((i as f64 + 0.5) * k - 0.5).max(0.0); (m, m + 1.0) };
            let first = (a as usize).min(from - 1);
            let last = (b.ceil() as usize).clamp(first + 1, from);
            let much: Vec<f64> = (first..last).map(|x| ((x + 1) as f64).min(b) - (x as f64).max(a)).map(|v| v.max(0.0)).collect();
            let sum: f64 = much.iter().sum::<f64>().max(1e-9);
            Share { from: first, much: much.iter().map(|v| (v / sum * 4096.0).round() as u32).collect() }
        })
        .collect()
}

fn scaled(px: &[u8], w: usize, h: usize, to_w: usize, to_h: usize) -> Vec<u8> {
    if (w, h) == (to_w, to_h) {
        return px.to_vec();
    }
    let (across, down) = (shares(w, to_w), shares(h, to_h));
    let mut out = vec![0u8; to_w * to_h * 4];
    let hands = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 6);
    let each = to_h.div_ceil(hands).max(1);
    std::thread::scope(|s| {
        for (part, rows) in out.chunks_mut(each * to_w * 4).zip(down.chunks(each)) {
            let across = &across;
            s.spawn(move || {
                let mut sum = vec![0u32; w * 4];
                for (line, d) in part.chunks_exact_mut(to_w * 4).zip(rows) {
                    sum.fill(0);
                    for (i, m) in d.much.iter().enumerate() {
                        let row = &px[(d.from + i) * w * 4..][..w * 4];
                        sum.iter_mut().zip(row).for_each(|(s, v)| *s += u32::from(*v) * m);
                    }
                    for (to, a) in line.as_chunks_mut::<4>().0.iter_mut().zip(across) {
                        let mut c = [1u64 << 23; 4];
                        for (i, m) in a.much.iter().enumerate() {
                            let p = &sum[(a.from + i) * 4..][..4];
                            (0..4).for_each(|k| c[k] += u64::from(p[k]) * u64::from(*m));
                        }
                        *to = c.map(|v| (v >> 24).min(255) as u8);
                    }
                }
            });
        }
    });
    out
}

impl Picture {
    // From the order in which Windows keeps them on the screen.
    pub fn bgr(w: usize, h: usize, all: &[u8], row: usize) -> Self {
        let mut px = vec![255u8; w * h * 4];
        for (to, from) in px.chunks_exact_mut(w * 4).zip(all.chunks(row)) {
            for (t, f) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0) {
                *t = [f[2], f[1], f[0], 255];
            }
        }
        Picture { w, h, px }
    }

    pub fn open(path: &Path) -> Option<Self> {
        Self::from(&std::fs::read(path).ok()?)
    }

    pub fn from(file: &[u8]) -> Option<Self> {
        unsafe {
            let wic = factory()?;
            let s = SHCreateMemStream(Some(file))?;
            let decoder = wic.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let plain = wic.CreateFormatConverter().ok()?;
            plain.Initialize(&frame, &GUID_WICPixelFormat32bppPRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            let (mut w, mut h) = (0, 0);
            plain.GetSize(&mut w, &mut h).ok()?;
            let mut px = vec![0u8; w as usize * h as usize * 4];
            plain.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
            Some(Picture { w: w as usize, h: h as usize, px })
        }
    }

    pub fn jpeg(&self) -> Option<Vec<u8>> {
        file(self.w, self.h, &self.px, true)
    }

    // As a JPEG of another size.
    pub fn sized(&self, w: usize, h: usize) -> Option<Vec<u8>> {
        if w == 0 || h == 0 || self.px.is_empty() {
            return None;
        }
        file(w, h, &scaled(&self.px, self.w, self.h, w, h), true)
    }

    pub fn smaller(&self, w: usize, h: usize) -> Picture {
        Picture { w, h, px: scaled(&self.px, self.w, self.h, w, h) }
    }

    pub fn part(&self, area: Rect) -> Option<Picture> {
        let (xs, ys) = self.bounds(area);
        if xs.is_empty() || ys.is_empty() {
            return None;
        }
        let (w, h) = (xs.len(), ys.len());
        Some(Picture { w, h, px: ys.flat_map(|y| &self.px[(y * self.w + xs.start) * 4..(y * self.w + xs.end) * 4]).copied().collect() })
    }

    // The same part of each, from left to right and then down, as one JPEG. The part is in fractions of the whole, from the top left.
    pub fn sheet(all: &[Picture], [x, y, w, h]: [f64; 4], across: usize, wide: usize) -> Option<Vec<u8>> {
        let first = all.first()?;
        let (tw, rows) = (wide / across, all.len().div_ceil(across));
        let th = (tw as f64 * h * first.h as f64 / (w * first.w as f64)).round().max(1.0) as usize;
        let (sw, sh) = (tw * across, th * rows);
        let mut px = vec![0u8; sw * sh * 4];
        for (i, p) in all.iter().enumerate() {
            let (pw, ph) = (p.w as f64, p.h as f64);
            let Some(cut) = p.part(Rect { x: x * pw, y: y * ph, w: w * pw, h: h * ph }) else { continue };
            // A thin line stays between them.
            let (iw, ih) = (tw.saturating_sub(2).max(1), th.saturating_sub(2).max(1));
            let small = scaled(&cut.px, cut.w, cut.h, iw, ih);
            let (left, top) = (i % across * tw + 1, i / across * th + 1);
            for (r, line) in small.chunks_exact(iw * 4).enumerate().take(sh.saturating_sub(top)) {
                px[((top + r) * sw + left) * 4..][..iw * 4].copy_from_slice(line);
            }
        }
        file(sw, sh, &px, true)
    }

    // The same with these areas black, counted from the top left.
    pub fn without(&self, areas: &[Rect]) -> Option<Picture> {
        let mut p = self.clone();
        for a in areas {
            let (xs, ys) = self.bounds(*a);
            for y in ys {
                p.px[(y * self.w + xs.start) * 4..(y * self.w + xs.end) * 4].as_chunks_mut::<4>().0.fill([0, 0, 0, 255]);
            }
        }
        Some(p)
    }

    pub fn png(&self) -> Option<Vec<u8>> {
        file(self.w, self.h, &self.px, false)
    }
}

impl Patch {
    pub fn png(&self, _like: &Picture) -> Option<Vec<u8>> {
        file(self.w, self.h, &self.px, false)
    }
}

fn engine() -> Option<&'static OcrEngine> {
    static READS: OnceLock<Option<OcrEngine>> = OnceLock::new();
    READS
        .get_or_init(|| {
            os::ready();
            OcrEngine::TryCreateFromUserProfileLanguages().ok().or_else(|| OcrEngine::AvailableRecognizerLanguages().ok()?.into_iter().find_map(|l| OcrEngine::TryCreateFromLanguage(&l).ok()))
        })
        .as_ref()
}

// The words Windows reads in a picture, in reading order. It misses small print, so that is read from a bigger copy: twice as big when read carefully.
pub fn words(p: &Picture, careful: bool) -> Vec<Word> {
    read(p, careful).unwrap_or_default()
}

fn read(p: &Picture, careful: bool) -> Option<Vec<Word>> {
    let reads = engine()?;
    let most = OcrEngine::MaxImageDimension().unwrap_or(2600) as f64;
    let small = os::factor() < 1.75;
    let want = if careful { 2.0 } else if small { 1.5 } else { 1.0 };
    let k = f64::min(want, most / p.w.max(p.h).max(1) as f64);
    let (w, h) = (((p.w as f64 * k).round() as usize).max(1), ((p.h as f64 * k).round() as usize).max(1));
    let px = if k == 1.0 { std::borrow::Cow::Borrowed(&p.px) } else { std::borrow::Cow::Owned(scaled(&p.px, p.w, p.h, w, h)) };
    let gray: Vec<u8> = px.as_chunks::<4>().0.iter().map(|c| ((u32::from(c[0]) * 77 + u32::from(c[1]) * 150 + u32::from(c[2]) * 29) >> 8) as u8).collect();
    let to = DataWriter::new().ok()?;
    to.WriteBytes(&gray).ok()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&to.DetachBuffer().ok()?, BitmapPixelFormat::Gray8, w as i32, h as i32).ok()?;
    let found = reads.RecognizeAsync(&bitmap).ok()?.join().ok()?;
    let mut all = Vec::new();
    for (line, l) in found.Lines().ok()?.into_iter().enumerate() {
        for word in l.Words().ok()? {
            let (Ok(t), Ok(b)) = (word.Text(), word.BoundingRect()) else { continue };
            all.push(Word { text: t.to_string_lossy(), line, at: Rect { x: f64::from(b.X) / k, y: f64::from(b.Y) / k, w: f64::from(b.Width) / k, h: f64::from(b.Height) / k } });
        }
    }
    Some(all)
}

pub fn xml_error(text: &str) -> Option<String> {
    os::ready();
    let doc = windows::Data::Xml::Dom::XmlDocument::new().ok()?;
    doc.LoadXml(&windows::core::HSTRING::from(text)).err().map(|e| e.message().trim().to_string()).map(|m| if m.is_empty() { "It is not valid XML".into() } else { m })
}
