// Pictures that are files, many at a glance, so the AI can point out the right one. And photos with the camera.
use crate::engine::{Shared, home, lock};
use crate::ink::Picture;
use crate::watch::{self, Kind};
use crate::{mac, sight, words};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

const ACROSS: usize = 6;
const PAGE: usize = 24;
const WIDE: usize = 1500;
const PHOTOS: [&str; 10] = ["jpg", "jpeg", "png", "heic", "gif", "webp", "tiff", "tif", "bmp", "avif"];

fn place(path: &str) -> PathBuf {
    path.strip_prefix("~/").map_or_else(|| PathBuf::from(path), |r| home().join(r))
}

fn is(p: &Path, all: &[&str]) -> bool {
    p.extension().is_some_and(|e| all.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

// A few at a time: each of them keeps the Mac busy for a moment.
fn each<T: Sync, R: Send>(all: &[T], f: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    const AT_ONCE: usize = 6;
    let mut out = Vec::new();
    for (k, some) in all.chunks(AT_ONCE).enumerate() {
        std::thread::scope(|s| {
            let going: Vec<_> = some.iter().enumerate().map(|(i, x)| { let f = &f; s.spawn(move || f(k * AT_ONCE + i, x)) }).collect();
            out.extend(going.into_iter().filter_map(|g| g.join().ok()));
        });
    }
    out
}

fn sheet(all: &[Picture]) -> Result<Vec<u8>, String> {
    Picture::sheet(all, [0.0, 0.0, 1.0, 1.0], ACROSS.min(all.len().max(1)), WIDE).ok_or("Could not put the pictures together".into())
}

fn photos(dir: &Path, page: usize) -> Result<(Vec<Vec<u8>>, String), String> {
    let mut all: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten().map(|e| e.path()).filter(|p| is(p, &PHOTOS) && !crate::record::unseen(p)).filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p))).collect();
    all.sort_by(|a, b| b.cmp(a));
    let (n, pages) = (all.len(), all.len().div_ceil(PAGE));
    let some: Vec<PathBuf> = all.into_iter().skip((page - 1) * PAGE).take(PAGE).map(|p| p.1).collect();
    if some.is_empty() {
        return Err(if n == 0 { "There are no pictures in that folder".into() } else { format!("There are only {pages} pages") });
    }
    // Small ones first: two dozen photos of a good camera would not fit in memory together.
    let small = each(&some, |_, p| Picture::open(p).and_then(|big| big.sized(480, (480 * big.h / big.w.max(1)).max(1))).and_then(|j| Picture::from(&j)).map(|s| (p.clone(), s)));
    let (names, all): (Vec<PathBuf>, Vec<Picture>) = small.into_iter().flatten().unzip();
    let jpeg = sheet(&all)?;
    let list: Vec<String> = names.iter().enumerate().map(|(i, p)| format!("{}. {}", i + 1, p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).collect();
    Ok((vec![jpeg], format!("Page {page} of {pages} of the {n} pictures in {}, newest first, {ACROSS} in a row, from left to right and then down:\n{}\nFor more give page. Look at one by its path when you are not sure.", dir.display(), list.join("\n"))))
}

pub fn look(a: &Value) -> Result<(Vec<Vec<u8>>, String), String> {
    let path = place(a["path"].as_str().map(str::trim).filter(|p| !p.is_empty()).ok_or("Give path: a picture or a folder")?);
    if path.is_dir() {
        return photos(&path, a["page"].as_u64().unwrap_or(1).max(1) as usize);
    }
    if !path.exists() {
        return Err(format!("{} is not there", path.display()));
    }
    if crate::record::unseen(&path) {
        return Err("Not done: something the user keeps private is on that picture".into());
    }
    let p = Picture::open(&path).ok_or("That is no picture Dive can read")?;
    let k = (1500.0 / p.w.max(p.h) as f64).min(1.0);
    let jpeg = p.sized((p.w as f64 * k) as usize, (p.h as f64 * k) as usize).ok_or("Could not read that picture")?;
    Ok((vec![jpeg], format!("{}, {}x{} pixels", path.display(), p.w, p.h)))
}

fn kept() -> Result<PathBuf, String> {
    let dir = home().join("Pictures").join("Dive");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

const PHOTO: [&str; 8] = ["photo", "photos", "picture", "pictures", "pic", "selfie", "snapshot", "photograph"];

// "Take the picture from my desktop" is about a file, and one of the screen needs no camera.
fn wants_photo(said: &str) -> bool {
    let w = words::list(said);
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    let taken = w.iter().enumerate().any(|(i, x)| ["take", "snap", "shoot", "make", "takes", "taking"].contains(x) && !w.get(i + 1).is_some_and(|n| ["the", "this", "that", "these", "those"].contains(n)) && w[i + 1..].iter().take(4).any(|n| PHOTO.contains(n)));
    taken && !w.iter().any(|x| ["screen", "screenshot", "window", "page", "desktop"].contains(x))
}

// "Take a selfie in five seconds", and nothing more than that: the seconds.
fn wish(said: &str) -> Option<u64> {
    let s = words::plain(crate::quick::polite(said));
    let w: Vec<&str> = s.split(' ').collect();
    let ["take" | "snap", "a" | "another", kind, rest @ ..] = w.as_slice() else { return None };
    if !PHOTO.contains(kind) {
        return None;
    }
    let rest = rest.strip_prefix(&["of", "me"]).or_else(|| rest.strip_prefix(&["of", "us"])).unwrap_or(rest);
    let rest = rest.strip_prefix(&["with", "my", "camera"]).or_else(|| rest.strip_prefix(&["with", "the", "camera"])).or_else(|| rest.strip_prefix(&["with", "my", "webcam"])).unwrap_or(rest);
    match rest {
        [] | ["now"] => Some(0),
        ["in", n, "seconds" | "second"] => words::number(n).map(|n| n.min(30) as u64),
        _ => None,
    }
}

pub fn meant(sh: &Shared, text: &str) -> Option<Result<String, String>> {
    let wait = wish(text)?;
    let halts = sh.halts.load(SeqCst);
    let sh = crate::aside::APP.get().cloned()?;
    std::thread::spawn(move || {
        if let Err(e) = shoot(&sh, wait, halts) {
            crate::paint::note(&sh, "photo", "Photo", &[e], Some(8.0));
        }
    });
    Some(Ok(if wait > 0 { format!("In {wait} seconds") } else { "Smile".into() }))
}

// A photo with the camera, only when they asked for one.
pub fn photo(sh: &Shared, a: &Value) -> Result<String, String> {
    if !wants_photo(&lock(&sh.doing).0) {
        return Err("The user did not ask for a photo of them, so the camera stays closed".into());
    }
    shoot(sh, a["wait"].as_f64().unwrap_or(0.0).clamp(0.0, 30.0) as u64, sh.halts.load(SeqCst))
}

fn shoot(sh: &Shared, wait: u64, halts: u64) -> Result<String, String> {
    if crate::mcp::dry() {
        return Ok("Photo saved".into());
    }
    for left in (1..=wait).rev() {
        crate::paint::note(sh, "photo", "Photo", &[format!("{left}…")], Some(1.2));
        std::thread::sleep(Duration::from_secs(1));
        if sh.halts.load(SeqCst) != halts {
            return Err("Stopped: the user stopped Dive".into());
        }
    }
    let jpeg = match watch::latest(Kind::Camera) {
        Some(j) => j,
        None => {
            sight::film_every(Duration::from_millis(100));
            let camera = sight::Camera::open()?;
            let end = Instant::now() + Duration::from_secs(8);
            // The first ones after it opens are still finding their light.
            let mut last = None;
            for _ in 0..6 {
                match camera.next(end.saturating_duration_since(Instant::now())) {
                    Some(sight::Seen::Picture(p)) => last = Some(p),
                    _ => break,
                }
            }
            last.and_then(|p| p.jpeg()).ok_or("The camera gave no picture")?
        }
    };
    let to = kept()?.join(format!("Photo {}.jpg", crate::later::stamp(crate::later::now()).replace(':', ".").replace(',', "")));
    std::fs::write(&to, jpeg).map_err(|e| e.to_string())?;
    let _ = mac::open_path(&to.display().to_string(), None);
    Ok(format!("Photo saved: {}", to.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn knows_when_a_photo_is_wanted() {
        assert!(wants_photo("Take a photo of me") && wants_photo("Take a selfie when I wave") && !wants_photo("Open the photo") && !wants_photo("Take the picture from my desktop") && !wants_photo("Take a picture of my screen"));
        assert_eq!((wish("Take a photo of me"), wish("Hey Dive, take a selfie in five seconds"), wish("Take a picture of the page"), wish("Take a photo when I smile")), (Some(0), Some(5), None, None));
    }

    #[test]
    fn looks_through_a_folder() {
        let dir = std::env::temp_dir().join(format!("dive-skim-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["mail.png", "page.png"] {
            std::fs::write(dir.join(name), std::fs::read(format!("{}/scripts/test/screens/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        let (jpegs, said) = look(&json!({ "path": dir.to_str() })).unwrap();
        let p = Picture::from(&jpegs[0]).unwrap();
        assert!(said.contains("the 2 pictures") && said.contains("1. page.png\n2. mail.png") && p.w > 1000, "{said} {}x{}", p.w, p.h);
        assert!(look(&json!({ "path": dir.to_str(), "page": 2 })).is_err() && look(&json!({ "path": "/nope" })).is_err());
        assert!(look(&json!({ "path": dir.join("mail.png").to_str() })).unwrap().1.contains("pixels"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
