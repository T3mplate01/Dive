use super::Rect;
use crate::ink::Picture;
use crate::os;
use std::path::Path;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::FaceAnalysis::FaceDetector;
use windows::Storage::Streams::DataWriter;

// The faces Windows finds in a picture, as shares of its width and height from the top left.
pub fn find(picture: &Path) -> Vec<Rect> {
    Picture::open(picture).and_then(|p| faces(&p)).unwrap_or_default()
}

fn faces(p: &Picture) -> Option<Vec<Rect>> {
    // More than this makes it slow, and finds no more faces that are worth a close-up.
    const ENOUGH: f64 = 1600.0;
    os::ready();
    let k = (ENOUGH / p.w.max(p.h) as f64).min(1.0);
    let p = p.smaller(((p.w as f64 * k) as usize).max(1), ((p.h as f64 * k) as usize).max(1));
    let gray: Vec<u8> = p.px.as_chunks::<4>().0.iter().map(|c| ((u32::from(c[0]) * 77 + u32::from(c[1]) * 150 + u32::from(c[2]) * 29) >> 8) as u8).collect();
    let to = DataWriter::new().ok()?;
    to.WriteBytes(&gray).ok()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&to.DetachBuffer().ok()?, BitmapPixelFormat::Gray8, p.w as i32, p.h as i32).ok()?;
    let found = FaceDetector::CreateAsync().ok()?.join().ok()?.DetectFacesAsync(&bitmap).ok()?.join().ok()?;
    let (w, h) = (p.w as f64, p.h as f64);
    Some(found.into_iter().filter_map(|f| f.FaceBox().ok()).map(|b| Rect { x: f64::from(b.X) / w, y: f64::from(b.Y) / h, w: f64::from(b.Width) / w, h: f64::from(b.Height) / h }).collect())
}

pub fn cut(picture: &Path, r: Rect, wide: usize, to: &Path) -> Option<()> {
    let p = Picture::open(picture)?;
    let (w, h) = (p.w as f64, p.h as f64);
    let part = p.part(Rect { x: r.x * w, y: r.y * h, w: r.w * w, h: r.h * h })?;
    std::fs::write(to, part.sized(wide, (wide * part.h / part.w.max(1)).max(1))?).ok()
}
