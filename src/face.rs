#[cfg(target_os = "macos")]
use crate::engine::{cmd, run};
#[cfg(target_os = "macos")]
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::time::Duration;

#[cfg(windows)]
#[path = "win/face.rs"]
mod system;
#[cfg(windows)]
use system::find;

#[cfg(target_os = "macos")]
pub type Obj = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[cfg(target_os = "macos")]
#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}

#[cfg(target_os = "macos")]
#[link(name = "objc")]
unsafe extern "C" {
    pub fn sel_registerName(name: *const c_char) -> Obj;
    pub fn objc_getClass(name: *const c_char) -> Obj;
    pub fn objc_msgSend();
    pub fn objc_autoreleasePoolPush() -> Obj;
    pub fn objc_autoreleasePoolPop(pool: Obj);
}

// The faces macOS finds in a picture, as shares of its width and height from the top left.
#[cfg(target_os = "macos")]
fn find(picture: &Path) -> Vec<Rect> {
    let Ok(path) = CString::new(picture.to_string_lossy().as_bytes()) else { return Vec::new() };
    unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let get: unsafe extern "C" fn(Obj, Obj) -> Obj = std::mem::transmute(raw);
        let with: unsafe extern "C" fn(Obj, Obj, Obj) -> Obj = std::mem::transmute(raw);
        let two: unsafe extern "C" fn(Obj, Obj, Obj, Obj) -> Obj = std::mem::transmute(raw);
        let nth: unsafe extern "C" fn(Obj, Obj, usize) -> Obj = std::mem::transmute(raw);
        let count: unsafe extern "C" fn(Obj, Obj) -> usize = std::mem::transmute(raw);
        let bounds: unsafe extern "C" fn(Obj, Obj) -> Rect = std::mem::transmute(raw);
        let class = |n: &CStr| objc_getClass(n.as_ptr());
        let sel = |n: &CStr| sel_registerName(n.as_ptr());
        let pool = objc_autoreleasePoolPush();
        let name = with(class(c"NSString"), sel(c"stringWithUTF8String:"), path.as_ptr() as Obj);
        let url = with(class(c"NSURL"), sel(c"fileURLWithPath:"), name);
        let options = get(class(c"NSDictionary"), sel(c"dictionary"));
        let handler = two(get(class(c"VNImageRequestHandler"), sel(c"alloc")), sel(c"initWithURL:options:"), url, options);
        let request = get(class(c"VNDetectFaceRectanglesRequest"), sel(c"new"));
        two(handler, sel(c"performRequests:error:"), with(class(c"NSArray"), sel(c"arrayWithObject:"), request), std::ptr::null_mut());
        let found = get(request, sel(c"results"));
        // Vision counts up from the bottom.
        let all = (0..count(found, sel(c"count"))).map(|i| bounds(nth(found, sel(c"objectAtIndex:"), i), sel(c"boundingBox"))).map(|r| Rect { y: 1.0 - r.y - r.h, ..r }).collect();
        get(request, sel(c"release"));
        get(handler, sel(c"release"));
        objc_autoreleasePoolPop(pool);
        all
    }
}

// The faces worth a close-up, left to right, with room for hair and chin. Small ones behind the main face are left out.
fn worth(mut all: Vec<Rect>) -> Vec<Rect> {
    all.sort_by(|a, b| b.w.total_cmp(&a.w));
    let least = all.first().map_or(0.0, |r| r.w / 3.0);
    all.retain(|r| r.w >= least);
    all.truncate(4);
    all.sort_by(|a, b| a.x.total_cmp(&b.x));
    all.into_iter()
        .map(|r| {
            let (x, y) = ((r.x - r.w * 0.25).max(0.0), (r.y - r.h * 0.4).max(0.0));
            Rect { x, y, w: (r.x + r.w * 1.25).min(1.0) - x, h: (r.y + r.h * 1.2).min(1.0) - y }
        })
        .collect()
}

pub struct CloseUp {
    pub file: PathBuf,
    // The middle of the face, as shares of the picture's width and height.
    pub at: (f64, f64),
}

// Cuts each face out of the full-size picture, so spots and marks stay visible after the AI's own shrinking.
pub fn close_ups(picture: &Path, dir: &Path) -> Vec<CloseUp> {
    let faces = worth(find(picture));
    let wide = if faces.len() > 1 { 700 } else { 1000 };
    faces
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let file = dir.join(format!("face-{}-{}.jpg", std::process::id(), i + 1));
            #[cfg(windows)]
            system::cut(picture, *r, wide, &file)?;
            #[cfg(target_os = "macos")]
            {
            let mut c = cmd("ffmpeg");
            c.args(["-loglevel", "error", "-y", "-i"]).arg(picture);
            c.args(["-vf", &format!("crop=iw*{:.4}:ih*{:.4}:iw*{:.4}:ih*{:.4},scale={wide}:-2:flags=lanczos", r.w, r.h, r.x, r.y), "-frames:v", "1", "-q:v", "2"]).arg(&file);
            run(c, None, Duration::from_secs(10)).ok()?;
            }
            Some(CloseUp { file, at: (r.x + r.w / 2.0, r.y + r.h / 2.0) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_main_faces_in_order() {
        let r = |x: f64, w: f64| Rect { x, y: 0.4, w, h: w };
        let kept = worth(vec![r(0.7, 0.2), r(0.5, 0.05), r(0.1, 0.25)]);
        assert_eq!(kept.len(), 2);
        assert!(kept[0].x < kept[1].x && kept[0].w > 0.25);
        let edge = worth(vec![r(0.9, 0.1)]);
        assert!(edge[0].x + edge[0].w <= 1.0 + 1e-9);
        assert!(worth(Vec::new()).is_empty());
    }

    #[test]
    fn finds_nothing_where_there_is_nothing() {
        assert!(find(Path::new("/nope/none.png")).is_empty());
        assert!(find(&Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/icon.png")).is_empty());
    }
}
