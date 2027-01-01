use super::{NO_TOOL, name};
use crate::engine::{apart, cmd};
use crate::{mac, os};
use std::path::Path;
use std::process::Stdio;
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatBmp, GUID_ContainerFormatGif, GUID_ContainerFormatHeif, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_ContainerFormatTiff, GUID_WICPixelFormat8bppIndexed, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat32bppPBGRA, IWICBitmapFrameDecode, IWICBitmapFrameEncode, IWICBitmapSource, IWICImagingFactory, IWICMetadataBlockReader, IWICMetadataBlockWriter, WICBitmapCacheOnLoad, WICBitmapDitherTypeErrorDiffusion,
    WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapInterpolationModeHighQualityCubic, WICBitmapPaletteTypeCustom, WICBitmapTransformOptions, WICBitmapTransformRotate0, WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::StructuredStorage::{IPropertyBag2, PROPBAG2, PROPVARIANT, PropVariantToUInt32};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, HSTRING, Interface, PWSTR, Result as Win};

fn factory() -> Win<IWICImagingFactory> {
    os::ready();
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

fn opened(wic: &IWICImagingFactory, p: &Path) -> Win<(IWICBitmapFrameDecode, GUID)> {
    unsafe {
        let d = wic.CreateDecoderFromFilename(&HSTRING::from(p), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        Ok((d.GetFrame(0)?, d.GetContainerFormat()?))
    }
}

// How far a camera was turned: 1 is upright.
fn turned(f: &IWICBitmapFrameDecode) -> u32 {
    let read = |at: &str| unsafe {
        let mut v = PROPVARIANT::default();
        f.GetMetadataQueryReader().ok()?.GetMetadataByName(&HSTRING::from(at), &mut v).ok()?;
        PropVariantToUInt32(&v).ok()
    };
    ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"].iter().find_map(|at| read(at)).filter(|n| (1..=8).contains(n)).unwrap_or(1)
}

fn known(p: &Path, e: &windows::core::Error) -> String {
    const NO_PART: [u32; 3] = [0x88982F50, 0x88982F8B, 0xC00D5212];
    if NO_PART.contains(&(e.code().0 as u32)) { format!("Windows cannot read {}; it may need the HEIF or RAW extension from the Microsoft Store", name(p)) } else { format!("{} is not a picture", name(p)) }
}

pub fn measure(p: &Path) -> Result<(f64, f64), String> {
    let size = || unsafe {
        let (f, _) = opened(&factory()?, p)?;
        let (mut w, mut h) = (0, 0);
        f.GetSize(&mut w, &mut h)?;
        Win::Ok(if turned(&f) >= 5 { (f64::from(h), f64::from(w)) } else { (f64::from(w), f64::from(h)) })
    };
    size().map_err(|e| known(p, &e))
}

#[derive(Default)]
struct Wish {
    kind: String,
    quality: f32,
    cut: Option<(u32, u32)>,
    size: Option<(u32, u32)>,
    says: Vec<(&'static str, String)>,
}

// The words the Mac's own tool takes, so the rest of Dive asks for the same thing on both.
fn wish(args: &[String]) -> Wish {
    let mut w = Wish { quality: 0.88, ..Default::default() };
    let n = |i: usize| args.get(i).and_then(|a| a.parse::<f64>().ok()).map_or(1, |n| n.round().max(1.0) as u32);
    let mut i = 0;
    while i < args.len() {
        let next = args.get(i + 1).map_or("", String::as_str);
        let value = args.get(i + 2).cloned().unwrap_or_default();
        match (args[i].as_str(), next) {
            ("-c", _) => w.cut = Some((n(i + 2), n(i + 1))),
            ("--resampleHeightWidth", _) => w.size = Some((n(i + 2), n(i + 1))),
            ("-s", "format") => w.kind = value,
            ("-s", "formatOptions") => w.quality = n(i + 2) as f32 / 100.0,
            ("-s", "description") => w.says.push(("description", value)),
            ("-s", "artist") => w.says.push(("artist", value)),
            ("-s", "copyright") => w.says.push(("copyright", value)),
            _ => {}
        }
        i += 3;
    }
    w
}

struct Pixels {
    w: u32,
    h: u32,
    // Blue, green, red, alpha; the colors as much as they show.
    px: Vec<u8>,
}

fn change(wic: &IWICImagingFactory, frame: &IWICBitmapFrameDecode, w: &Wish) -> Win<Pixels> {
    unsafe {
        let plain = wic.CreateFormatConverter()?;
        plain.Initialize(frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut now: IWICBitmapSource = plain.cast()?;
        let turn = match turned(frame) {
            2 => 8,
            3 => 2,
            4 => 16,
            5 => 8 | 3,
            6 => 1,
            7 => 8 | 1,
            8 => 3,
            _ => WICBitmapTransformRotate0.0,
        };
        if turn != WICBitmapTransformRotate0.0 {
            // Read whole first, or turning it reads the file over again for each row.
            let whole = wic.CreateBitmapFromSource(&now, WICBitmapCacheOnLoad)?;
            let t = wic.CreateBitmapFlipRotator()?;
            t.Initialize(&whole, WICBitmapTransformOptions(turn))?;
            now = t.cast()?;
        }
        let size = |s: &IWICBitmapSource| {
            let (mut a, mut b) = (0, 0);
            s.GetSize(&mut a, &mut b).map(|()| (a, b))
        };
        if let Some((cw, ch)) = w.cut {
            let (a, b) = size(&now)?;
            let (cw, ch) = (cw.min(a), ch.min(b));
            let c = wic.CreateBitmapClipper()?;
            c.Initialize(&now, &WICRect { X: ((a - cw) / 2) as i32, Y: ((b - ch) / 2) as i32, Width: cw as i32, Height: ch as i32 })?;
            now = c.cast()?;
        }
        if let Some((sw, sh)) = w.size {
            let s = wic.CreateBitmapScaler()?;
            s.Initialize(&now, sw, sh, WICBitmapInterpolationModeHighQualityCubic)?;
            now = s.cast()?;
        }
        let (a, b) = size(&now)?;
        let mut px = vec![0u8; a as usize * b as usize * 4];
        now.CopyPixels(std::ptr::null(), a * 4, &mut px)?;
        Ok(Pixels { w: a, h: b, px })
    }
}

fn say(to: &IWICBitmapFrameEncode, kind: &str, w: &Wish, copied: bool) -> Win<()> {
    unsafe {
        let Ok(q) = to.GetMetadataQueryWriter() else { return Ok(()) };
        let ifd = if kind == "jpeg" { "/app1/ifd" } else { "/ifd" };
        if copied && kind != "png" {
            // It stands upright now.
            let _ = q.SetMetadataByName(&HSTRING::from(format!("{ifd}/{{ushort=274}}")), &PROPVARIANT::from(1u16));
        }
        for (what, t) in &w.says {
            let (tag, png) = match *what {
                "description" => (270, "Description"),
                "artist" => (315, "Author"),
                _ => (33432, "Copyright"),
            };
            let at = if kind == "png" { format!("/[0]iTXt/{{str={png}}}") } else { format!("{ifd}/{{ushort={tag}}}") };
            let value = if kind == "png" { PROPVARIANT::from(t.as_str()) } else { bytes(t) };
            if q.SetMetadataByName(&HSTRING::from(at.as_str()), &value).is_err() && kind == "png" {
                q.SetMetadataByName(&HSTRING::from(format!("/tEXt/{{str={png}}}")), &bytes(t))?;
            }
        }
        Ok(())
    }
}

// Plain letters, as these fields know no other.
fn bytes(t: &str) -> PROPVARIANT {
    use std::mem::ManuallyDrop;
    use windows::Win32::System::Com::CoTaskMemAlloc;
    use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
    use windows::Win32::System::Variant::VT_LPSTR;
    unsafe {
        let at = CoTaskMemAlloc(t.len() + 1).cast::<u8>();
        std::ptr::copy_nonoverlapping(t.as_ptr(), at, t.len());
        *at.add(t.len()) = 0;
        PROPVARIANT { Anonymous: PROPVARIANT_0 { Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 { vt: VT_LPSTR, Anonymous: PROPVARIANT_0_0_0 { pszVal: windows::core::PSTR(at) }, ..Default::default() }) } }
    }
}

fn write(wic: &IWICImagingFactory, from: &(IWICBitmapFrameDecode, GUID), mut p: Pixels, w: &Wish, to: &Path) -> Win<()> {
    let (format, mut pixels) = match w.kind.as_str() {
        "png" => (GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA),
        "tiff" => (GUID_ContainerFormatTiff, GUID_WICPixelFormat32bppBGRA),
        "gif" => (GUID_ContainerFormatGif, GUID_WICPixelFormat8bppIndexed),
        "heic" => (GUID_ContainerFormatHeif, GUID_WICPixelFormat32bppBGRA),
        "bmp" => (GUID_ContainerFormatBmp, GUID_WICPixelFormat24bppBGR),
        _ => (GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR),
    };
    if pixels == GUID_WICPixelFormat24bppBGR {
        // Nothing can be seen through here, so it gets a white page under it.
        p.px.as_chunks_mut::<4>().0.iter_mut().for_each(|c| *c = [c[0] + (255 - c[3]), c[1] + (255 - c[3]), c[2] + (255 - c[3]), 255]);
    }
    unsafe {
        let whole = wic.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, &p.px)?;
        let out = wic.CreateStream()?;
        out.InitializeFromFilename(&HSTRING::from(to), GENERIC_WRITE.0)?;
        let e = wic.CreateEncoder(&format, std::ptr::null())?;
        e.Initialize(&out, WICBitmapEncoderNoCache)?;
        let (mut f, mut how) = (None, None::<IPropertyBag2>);
        e.CreateNewFrame(&mut f, &mut how)?;
        let f = f.ok_or_else(windows::core::Error::empty)?;
        if ["jpeg", "heic"].contains(&w.kind.as_str()) && let Some(bag) = &how {
            let mut n: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
            let _ = bag.Write(1, &PROPBAG2 { pstrName: PWSTR(n.as_mut_ptr()), ..Default::default() }, &VARIANT::from(w.quality));
        }
        f.Initialize(how.as_ref())?;
        f.SetSize(p.w, p.h)?;
        f.SetPixelFormat(&mut pixels)?;
        // Without its colors' own meaning a photo of a phone looks dull.
        if w.kind != "gif" && w.kind != "bmp" {
            let mut n = 0;
            if from.0.GetColorContexts(&mut [], &mut n).is_ok() && n > 0 {
                let mut all: Vec<_> = (0..n).map(|_| wic.CreateColorContext().ok()).collect();
                if from.0.GetColorContexts(&mut all, &mut n).is_ok() {
                    let _ = f.SetColorContexts(&all);
                }
            }
        }
        let copied = from.1 == format && from.0.cast::<IWICMetadataBlockReader>().and_then(|r| f.cast::<IWICMetadataBlockWriter>()?.InitializeFromBlockReader(&r)).is_ok();
        say(&f, &w.kind, w, copied)?;
        let c = wic.CreateFormatConverter()?;
        if w.kind == "gif" {
            let colors = wic.CreatePalette()?;
            colors.InitializeFromBitmap(&whole, 256, p.px.as_chunks::<4>().0.iter().any(|c| c[3] < 128))?;
            f.SetPalette(&colors)?;
            c.Initialize(&whole, &pixels, WICBitmapDitherTypeErrorDiffusion, &colors, 50.0, WICBitmapPaletteTypeCustom)?;
        } else {
            c.Initialize(&whole, &pixels, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        }
        f.WriteSource(&c, std::ptr::null())?;
        f.Commit()?;
        e.Commit()
    }
}

pub fn sips(args: &[String], from: &Path, to: &Path) -> Result<(), String> {
    let w = wish(args);
    let failed = |e: windows::core::Error| format!("Could not change {}: {}", name(from), e.message());
    let wic = factory().map_err(failed)?;
    let first = opened(&wic, from).map_err(|e| known(from, &e))?;
    let p = change(&wic, &first.0, &w).map_err(failed)?;
    if w.kind == "pdf" {
        let px = p.px.as_chunks::<4>().0.iter().flat_map(|c| [c[2] + (255 - c[3]), c[1] + (255 - c[3]), c[0] + (255 - c[3]), 255]).collect();
        return crate::files::pictured(&crate::ink::Picture { w: p.w as usize, h: p.h as usize, px })?.save(to).map(drop).map_err(|e| e.to_string());
    }
    write(&wic, &first, p, &w, to).map_err(|e| {
        let _ = std::fs::remove_file(to);
        if w.kind == "heic" { "Windows cannot write HEIC here: it needs the HEVC extension from the Microsoft Store. Use jpg".into() } else { failed(e) }
    })
}

// By the user's own player, or where only a moment or a speed was asked for, by the one that takes those.
pub fn start(p: &Path, at: f64, speed: f64) -> Result<(), String> {
    if at == 0.0 && speed == 1.0 {
        return mac::open_path(&p.display().to_string(), None).map(drop);
    }
    let mut c = cmd("ffplay");
    c.args(["-hide_banner", "-loglevel", "quiet", "-window_title", &name(p), "-ss", &format!("{at}")]);
    if speed != 1.0 {
        c.args(["-vf", &format!("setpts=PTS/{speed}"), "-af", &super::tempo(speed)]);
    }
    apart(c.arg(p)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop).map_err(|_| NO_TOOL.into())
}
