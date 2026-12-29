// Pictures and videos as files: smaller, cut, converted, and looked through. The first file always stays as it is.
use crate::engine::{b64, cmd, one_line, run};
use crate::files::{self, Hold, free, name, short, size};
use crate::{mac, record};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(windows)]
#[path = "win/film.rs"]
mod system;
#[cfg(windows)]
use system::{measure, sips, start};

const LONG: Duration = Duration::from_secs(900);
const SHOTS: usize = 20;
const ROW: usize = 5;

pub fn act(a: &Value) -> Result<String, String> {
    match a["do"].as_str().unwrap_or("") {
        "picture" => pictures(a),
        "video" => video(a),
        "sound" => sound(a),
        "still" => still(a),
        "look" => look(a).map(|l| l.0),
        "play" => play(a),
        other => Err(format!("Unknown: {other}")),
    }
}

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a[k].as_str().map(str::trim).filter(|v| !v.is_empty())
}

fn ending(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn one(a: &Value) -> Result<PathBuf, String> {
    let p = s(a, "file").map(mac::expand).or_else(|| files::chosen(a).ok()?.into_iter().next()).ok_or("Which file? Give file, its full path")?;
    if p.is_file() { Ok(p) } else { Err(format!("Not there: {}", p.display())) }
}

// 75, "1:15" or "0:01:15.5".
pub fn seconds(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return Some(n).filter(|n| *n >= 0.0);
    }
    let t = v.as_str()?.trim();
    let parts: Vec<f64> = t.split(':').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    (parts.len() <= 3 && parts.iter().all(|p| *p >= 0.0)).then(|| parts.iter().fold(0.0, |all, p| all * 60.0 + p))
}

pub fn clock(t: f64) -> String {
    let n = t.round() as u64;
    if n >= 3600 { format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60) } else { format!("{}:{:02}", n / 60, n % 60) }
}

// Where the new file goes: a place they named, or beside the first one.
fn target(a: &Value, from: &Path, what: &str, end: &str, many: bool) -> Result<PathBuf, String> {
    let stem = from.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let to = match s(a, "into").map(mac::expand) {
        Some(d) if !many && ["mp4", "mov", "m4a", "mp3", "wav", "png", "jpg", "jpeg", "heic", "tiff", "gif", "pdf"].contains(&ending(&d).as_str()) => {
            if ending(&d) != end && !(ending(&d) == "jpeg" && end == "jpg") {
                return Err(format!("That becomes a {end} file, so end the name with .{end}"));
            }
            d
        }
        Some(d) => d.join(format!("{stem}.{end}")),
        None if many => from.with_file_name(if what.is_empty() { end.to_uppercase() } else { what.into() }).join(format!("{stem}.{end}")),
        None => from.with_file_name(if what.is_empty() { format!("{stem}.{end}") } else { format!("{stem} {}.{end}", what.to_lowercase()) }),
    };
    if let Some(d) = to.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    Ok(free(&to))
}

#[cfg(target_os = "macos")]
fn measure(p: &Path) -> Result<(f64, f64), String> {
    let mut c = cmd("sips");
    c.args(["-g", "pixelWidth", "-g", "pixelHeight"]).arg(p);
    let t = run(c, None, Duration::from_secs(20))?;
    let of = |k: &str| t.lines().find_map(|l| l.trim().strip_prefix(k)?.trim().parse::<f64>().ok());
    of("pixelWidth:").zip(of("pixelHeight:")).ok_or(format!("{} is not a picture", name(p)))
}

// "16:9", "square" or "800x600": what to keep around the middle, never more than there is.
fn cut(crop: &str, (w, h): (f64, f64)) -> Option<(f64, f64)> {
    let low = crop.to_lowercase();
    if let Some((x, y)) = low.split_once('x').and_then(|(x, y)| Some((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?))) {
        return (x > 0.0 && y > 0.0).then_some((x.min(w), y.min(h)));
    }
    let (x, y) = if low == "square" { (1.0, 1.0) } else { low.split_once([':', '/']).and_then(|(x, y)| Some((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?)))? };
    let k = (w / x).min(h / y);
    (x > 0.0 && y > 0.0).then(|| ((x * k).round(), (y * k).round()))
}

#[cfg(target_os = "macos")]
fn sips(args: &[String], from: &Path, to: &Path) -> Result<(), String> {
    let mut c = cmd("sips");
    c.args(args).arg(from).arg("--out").arg(to);
    let said = run(c, None, Duration::from_secs(60)).map_err(|e| format!("Could not change {}: {e}", name(from)))?;
    if to.is_file() { Ok(()) } else { Err(format!("Could not change {}: {}", name(from), one_line(&said, 120))) }
}

fn pictures(a: &Value) -> Result<String, String> {
    let given = |k: &str| a[k].as_f64().filter(|n| *n > 0.0);
    let (w, h, percent, kb) = (given("w"), given("h"), given("percent"), given("kb"));
    let (crop, to) = (s(a, "crop"), s(a, "to").map(|t| t.trim_start_matches('.').to_lowercase().replace("jpeg", "jpg")));
    let info: Vec<String> = ["description", "artist", "copyright"].iter().filter_map(|k| Some(["-s".to_string(), k.to_string(), s(a, k)?.to_string()])).flatten().collect();
    if to.as_ref().is_some_and(|t| !["png", "jpg", "heic", "tiff", "gif", "pdf", "bmp"].contains(&t.as_str())) {
        return Err("Pictures can become png, jpg, heic, tiff, gif, bmp or pdf".into());
    }
    if w.or(h).or(percent).or(kb).is_none() && crop.is_none() && to.is_none() && info.is_empty() {
        return Err("Say what to change: w, h, percent, crop, to, kb or description".into());
    }
    let all = match s(a, "file") {
        Some(_) => vec![one(a)?],
        None => files::chosen(a)?.into_iter().filter(|p| ["png", "jpg", "jpeg", "heic", "tif", "tiff", "gif", "bmp", "webp", "dng", "cr2", "cr3", "nef", "arw", "psd", "avif"].contains(&ending(p).as_str())).collect(),
    };
    if all.is_empty() {
        return Err("There are no pictures there".into());
    }
    let what = if crop.is_some() { "Cropped" } else if w.or(h).or(percent).or(kb).is_some() { "Smaller" } else if info.is_empty() { "" } else { "Described" };
    let hold = Hold::new()?;
    let (mut before, mut after, mut last) = (0, 0, PathBuf::new());
    for (i, p) in all.iter().enumerate() {
        if crate::mcp::taken_back() {
            return Err(format!("Stopped after {i} pictures"));
        }
        let was = ending(p).replace("jpeg", "jpg");
        let end = to.clone().unwrap_or_else(|| if kb.is_some() && !["jpg", "heic"].contains(&was.as_str()) || !["png", "jpg", "heic", "tiff", "gif", "bmp"].contains(&was.as_str()) { "jpg".into() } else { was });
        let kind = if end == "jpg" { "jpeg" } else { &end };
        let mut size = measure(p)?;
        let mut args = info.clone();
        if let Some(c) = crop {
            size = cut(c, size).ok_or(format!("Unknown crop {c}: use square, 16:9 or 800x600"))?;
            args.extend(["-c".into(), format!("{}", size.1), format!("{}", size.0)]);
        }
        let k = match (w, h, percent) {
            (Some(w), Some(h), _) => (w / size.0).min(h / size.1),
            (Some(w), None, _) => w / size.0,
            (None, Some(h), _) => h / size.1,
            (None, None, Some(p)) => p / 100.0,
            _ => 1.0,
        };
        let out = target(a, p, what, &end, all.len() > 1)?;
        // A crop comes first, so the size is that of what is left.
        let from = if args.is_empty() || crop.is_none() || (k - 1.0).abs() < 1e-6 { p.clone() } else {
            let part = hold.0.join(format!("{i}.png"));
            sips(&[std::mem::take(&mut args), vec!["-s".into(), "format".into(), "png".into()]].concat(), p, &part)?;
            args.clone_from(&info);
            part
        };
        let scaled = |k: f64| if (k - 1.0).abs() < 1e-6 { Vec::new() } else { vec!["--resampleHeightWidth".into(), format!("{}", (size.1 * k).round().max(1.0)), format!("{}", (size.0 * k).round().max(1.0))] };
        let write = |k: f64, quality: u32| sips(&[args.clone(), scaled(k), vec!["-s".into(), "format".into(), kind.into(), "-s".into(), "formatOptions".into(), quality.to_string()]].concat(), &from, &out);
        write(k, 88)?;
        if let Some(most) = kb.map(|k| (k * 1000.0) as u64) {
            let weigh = || fs::metadata(&out).map_or(0, |m| m.len());
            let (mut k, mut quality) = (k, 88);
            while weigh() > most {
                if quality > 50 { quality -= 13 } else { k *= 0.8 }
                if k * size.0.min(size.1) < 40.0 {
                    let _ = fs::remove_file(&out);
                    return Err(format!("{} cannot be made that small", name(p)));
                }
                write(k, quality)?;
            }
        }
        before += fs::metadata(p).map_or(0, |m| m.len());
        after += fs::metadata(&out).map_or(0, |m| m.len());
        last = out;
    }
    let (bw, bh) = measure(&last).unwrap_or_default();
    Ok(if all.len() == 1 {
        format!("Made {}, {bw} by {bh}, {} (was {})", short(&last), size(after), size(before))
    } else {
        format!("Made {} pictures in {}, {} together (was {})", all.len(), short(last.parent().unwrap_or(&last)), size(after), size(before))
    })
}

#[derive(Debug, Default)]
struct Film {
    long: f64,
    wide: f64,
    high: f64,
    rate: f64,
    sound: Option<String>,
    // Brighter than an ordinary screen: that needs ten bits to stay so.
    bright: bool,
}

#[cfg(target_os = "macos")]
const NO_TOOL: &str = "This needs ffmpeg, which is not on this Mac. Ask the user if it may be installed";
#[cfg(windows)]
const NO_TOOL: &str = "This needs ffmpeg, which is not on this PC. Ask the user if it may be installed, with: winget install Gyan.FFmpeg";

// Who writes the film: the Mac has a part for it that takes no time from the rest.
#[cfg(target_os = "macos")]
const WRITES: [&[&str]; 2] = [&["-c:v", "h264_videotoolbox", "-pix_fmt", "yuv420p"], &["-c:v", "hevc_videotoolbox", "-profile:v", "main10", "-pix_fmt", "p010le", "-tag:v", "hvc1"]];
#[cfg(windows)]
const WRITES: [&[&str]; 2] = [&["-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p"], &["-c:v", "libx265", "-preset", "veryfast", "-x265-params", "log-level=error", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1"]];

fn probe(p: &Path) -> Result<Film, String> {
    let mut c = cmd("ffprobe");
    c.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).arg(p);
    let t = run(c, None, Duration::from_secs(30)).map_err(|e| if e.contains("No such file") && !p.exists() || e.contains("os error 2") { NO_TOOL.into() } else { format!("{} cannot be read: {e}", name(p)) })?;
    let v: Value = serde_json::from_str(&t).map_err(|e| e.to_string())?;
    let of = |k: &str| v["streams"].as_array().into_iter().flatten().find(|s| s["codec_type"] == k && s["disposition"]["attached_pic"] != 1);
    let n = |v: &Value| v.as_str().and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0);
    let film = of("video");
    Ok(Film {
        long: n(&v["format"]["duration"]),
        wide: film.and_then(|f| f["width"].as_f64()).unwrap_or(0.0),
        high: film.and_then(|f| f["height"].as_f64()).unwrap_or(0.0),
        rate: film.map(|f| n(&f["bit_rate"])).filter(|r| *r > 0.0).unwrap_or_else(|| n(&v["format"]["bit_rate"])),
        sound: of("audio").map(|f| f["codec_name"].as_str().unwrap_or("").to_string()),
        bright: film.is_some_and(|f| ["arib-std-b67", "smpte2084"].contains(&f["color_transfer"].as_str().unwrap_or(""))),
    })
}

fn ffmpeg(args: &[String], to: &Path) -> Result<(), String> {
    let mut c = cmd("ffmpeg");
    c.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]).args(args).arg(to);
    run(c, None, LONG).map(drop).map_err(|e| {
        let _ = fs::remove_file(to);
        if e.contains("os error 2") { NO_TOOL.into() } else { format!("It did not work: {}", one_line(&e, 160)) }
    })
}

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|a| a.to_string()).collect()
}

// What is left of a film between two moments, checked against how long it is.
fn span(a: &Value, long: f64) -> Result<(f64, f64), String> {
    let at = |k: &str, d: f64| if a[k].is_null() { Ok(d) } else { seconds(&a[k]).ok_or(format!("Give {k} in seconds or like 1:20")) };
    let last = a["last"].as_f64().filter(|n| *n > 0.0);
    let (from, to) = (at("from", last.map_or(0.0, |n| (long - n).max(0.0)))?, at("until", long)?.min(long));
    if from >= to {
        return Err(format!("It is only {} long", clock(long)));
    }
    Ok((from, to))
}

fn video(a: &Value) -> Result<String, String> {
    let p = one(a)?;
    let f = probe(&p)?;
    if f.wide == 0.0 {
        return Err(format!("{} has no picture; use do sound", name(&p)));
    }
    let (from, to) = span(a, f.long)?;
    let speed = a["speed"].as_f64().unwrap_or(1.0);
    if !(0.25..=8.0).contains(&speed) {
        return Err("speed goes from 0.25 to 8".into());
    }
    let mb = a["mb"].as_f64().filter(|n| *n > 0.0);
    let (cuts, quiet) = (from > 0.0 || to < f.long, a["sound"] == false);
    if !cuts && speed == 1.0 && mb.is_none() && !quiet && a["high"].is_null() {
        return Err("Say what to change: from and until, last, mb, high, speed or sound false".into());
    }
    let long = (to - from) / speed;
    let voice = f.sound.is_some() && !quiet;
    let what = if mb.is_some() { "Smaller" } else if cuts { "Cut" } else if speed != 1.0 { "Faster" } else if quiet { "Silent" } else { "Smaller" };
    let out = target(a, &p, if speed < 1.0 && what == "Faster" { "Slower" } else { what }, "mp4", false)?;
    let mut high = a["high"].as_f64().map_or(f.high, |h| h.clamp(120.0, f.high));
    let tone = if mb.is_some() { 96_000.0 } else { 160_000.0 };
    let mut rate = mb.map_or((f.rate * 1.1).max(1_500_000.0) * (high / f.high).powi(2).max(0.2), |mb| mb * 8e6 * 0.94 / long - if voice { tone } else { 0.0 });
    if mb.is_some() {
        if rate < 60_000.0 {
            return Err(format!("{} of film does not fit in that; cut it first", clock(long)));
        }
        // Too few bits for so many dots only gives blocks.
        while rate / (high * high * f.wide / f.high * 30.0) < 0.045 && high > 240.0 {
            high = (high * 0.8 / 2.0).round() * 2.0;
        }
        rate = rate.min((f.rate * 1.05).max(200_000.0));
    }
    let mut sizes = Vec::new();
    if high < f.high {
        sizes.push(format!("scale=-2:{}", (high / 2.0).round() * 2.0));
    }
    if speed != 1.0 {
        sizes.push(format!("setpts=PTS/{speed}"));
    }
    // A film with an odd number of dots across cannot be written as it is.
    if sizes.is_empty() && (f.wide % 2.0 != 0.0 || f.high % 2.0 != 0.0) {
        sizes.push("crop=trunc(iw/2)*2:trunc(ih/2)*2".into());
    }
    for _ in 0..4 {
        let mut c = vec!["-ss".into(), format!("{from:.3}"), "-t".into(), format!("{:.3}", to - from), "-i".into(), p.display().to_string()];
        c.extend(words(&["-map", "0:v:0", "-map", "0:a:0?", "-map_metadata", "0"]));
        if !sizes.is_empty() {
            c.extend(["-vf".into(), sizes.join(",")]);
        }
        c.extend(words(WRITES[usize::from(f.bright)]));
        c.extend(["-b:v".into(), format!("{rate:.0}"), "-maxrate".into(), format!("{:.0}", rate * 1.5), "-bufsize".into(), format!("{:.0}", rate * 2.0)]);
        if voice {
            c.extend(["-c:a".into(), "aac".into(), "-b:a".into(), format!("{tone:.0}")]);
            if speed != 1.0 {
                c.extend(["-af".into(), tempo(speed)]);
            }
        } else {
            c.push("-an".into());
        }
        c.extend(words(&["-movflags", "+faststart"]));
        ffmpeg(&c, &out)?;
        let is = fs::metadata(&out).map_or(0, |m| m.len()) as f64;
        match mb.map(|m| m * 1e6) {
            Some(most) if is > most => rate *= most / is * 0.95,
            _ => break,
        }
    }
    record::hide_like(&p, &out);
    let is = fs::metadata(&out).map_or(0, |m| m.len());
    if mb.is_some_and(|m| is as f64 > m * 1e6) {
        let _ = fs::remove_file(&out);
        return Err("It cannot be made that small without falling apart; cut it, or allow more".into());
    }
    let now = probe(&out)?;
    Ok(format!("Made {}, {} long, {} by {}, {} (was {}, {})", short(&out), clock(now.long), now.wide, now.high, size(is), clock(f.long), size(fs::metadata(&p).map_or(0, |m| m.len()))))
}

// One step changes the pace by two at most.
fn tempo(speed: f64) -> String {
    let (mut left, mut all) = (speed, Vec::new());
    while !(0.5..=2.0).contains(&left) {
        let part = if left > 2.0 { 2.0 } else { 0.5 };
        all.push(format!("atempo={part}"));
        left /= part;
    }
    all.push(format!("atempo={left}"));
    all.join(",")
}

fn sound(a: &Value) -> Result<String, String> {
    let p = one(a)?;
    let f = probe(&p)?;
    let codec = f.sound.clone().ok_or(format!("{} has no sound", name(&p)))?;
    let (from, to) = span(a, f.long)?;
    let end = s(a, "to").map_or("m4a".into(), |t| t.trim_start_matches('.').to_lowercase());
    let how = match end.as_str() {
        "m4a" if codec == "aac" => words(&["-c:a", "copy"]),
        "m4a" => words(&["-c:a", "aac", "-b:a", "192k"]),
        "mp3" => words(&["-c:a", "libmp3lame", "-q:a", "2"]),
        "wav" => words(&["-c:a", "pcm_s16le"]),
        other => return Err(format!("Unknown kind {other}: use m4a, mp3 or wav")),
    };
    let same = ending(&p) == end;
    let out = target(a, &p, if same { "Cut" } else { "" }, &end, false)?;
    let mut c = vec!["-ss".into(), format!("{from:.3}"), "-t".into(), format!("{:.3}", to - from), "-i".into(), p.display().to_string(), "-vn".into(), "-map".into(), "0:a:0".into()];
    c.extend(how);
    ffmpeg(&c, &out)?;
    Ok(format!("Made {}, {} long, {}", short(&out), clock(to - from), size(fs::metadata(&out).map_or(0, |m| m.len()))))
}

fn still(a: &Value) -> Result<String, String> {
    let p = one(a)?;
    let f = probe(&p)?;
    let at = seconds(&a["at"]).ok_or("At which moment? Give at in seconds or like 1:20")?;
    if at > f.long {
        return Err(format!("It is only {} long", clock(f.long)));
    }
    let end = s(a, "to").map_or("png".into(), |t| t.trim_start_matches('.').to_lowercase().replace("jpeg", "jpg"));
    if !["png", "jpg"].contains(&end.as_str()) {
        return Err("A picture from a video can be png or jpg".into());
    }
    let out = target(a, &p, &format!("at {}", clock(at).replace(':', ".")), &end, false)?;
    // The very end has no picture of its own.
    ffmpeg(&["-ss".into(), format!("{:.3}", at.min((f.long - 0.15).max(0.0))), "-i".into(), p.display().to_string(), "-frames:v".into(), "1".into(), "-update".into(), "1".into(), "-q:v".into(), "2".into()], &out)?;
    if !out.is_file() {
        return Err("There is no picture at that moment".into());
    }
    record::hide_like(&p, &out);
    Ok(format!("Made {}, the picture at {}", short(&out), clock(at)))
}

// Pictures from all over a film on one sheet, and when each was: enough to find a moment, and then to look closer around it.
pub fn look(a: &Value) -> Result<(String, String), String> {
    let p = one(a)?;
    if record::unseen(&p) {
        return Err("Not done: something the user keeps private, or a game against somebody, is in that film".into());
    }
    let f = probe(&p)?;
    if f.wide == 0.0 {
        return Err(format!("{} has no picture", name(&p)));
    }
    let (from, to) = span(a, f.long)?;
    let n = SHOTS.min((((to - from) * 8.0) as usize).max(1));
    let gap = (to - from) / n as f64;
    let when: Vec<f64> = (0..n).map(|i| from + gap * (i as f64 + 0.5)).collect();
    let mut c = Vec::new();
    for t in &when {
        c.extend(["-ss".into(), format!("{t:.3}"), "-i".into(), p.display().to_string()]);
    }
    let parts: String = (0..n).map(|i| format!("[{i}:v:0]trim=end_frame=1,setpts=PTS-STARTPTS,scale=300:300:force_original_aspect_ratio=decrease:force_divisible_by=2,pad=300:ih,setsar=1[p{i}];")).collect();
    let names: String = (0..n).map(|i| format!("[p{i}]")).collect();
    c.extend(["-filter_complex".into(), format!("{parts}{names}concat=n={n}:v=1:a=0,tile={}x{}:padding=4,scale=out_range=full,format=yuvj420p", ROW.min(n), n.div_ceil(ROW)), "-frames:v".into(), "1".into(), "-update".into(), "1".into(), "-q:v".into(), "4".into()]);
    let hold = Hold::new()?;
    let sheet = hold.0.join("sheet.jpg");
    ffmpeg(&c, &sheet)?;
    let data = fs::read(&sheet).map_err(|e| e.to_string())?;
    let times = when.chunks(ROW).map(|r| r.iter().map(|t| if gap < 1.0 { format!("{t:.1} s") } else { clock(*t) }).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join("; ");
    Ok((format!("{n} pictures from {}, which is {} long, row by row from the top left: {times}. To find a moment exactly, look again with from and until around the closest one.", name(&p), clock(f.long)), b64(&data)))
}

#[cfg(target_os = "macos")]
fn start(p: &Path, at: f64, speed: f64) -> Result<(), String> {
    mac::applescript(&format!(
        "tell application \"QuickTime Player\"\nactivate\nset d to open (POSIX file {})\nset current time of d to {at}\nset rate of d to {speed}\nend tell",
        mac::quote(&p.display().to_string())
    ))
    .map(drop)
}

fn play(a: &Value) -> Result<String, String> {
    let p = one(a)?;
    let at = if a["at"].is_null() { 0.0 } else { seconds(&a["at"]).ok_or("Give at in seconds or like 1:20")? };
    let speed = a["speed"].as_f64().unwrap_or(1.0).clamp(0.25, 4.0);
    start(&p, at, speed)?;
    Ok(format!("Playing {} from {}{}", name(&p), clock(at), if speed == 1.0 { String::new() } else { format!(" at {speed} times the speed") }))
}

pub fn tool() -> Value {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let n = |d: &str| json!({ "type": "number", "description": d });
    json!({
        "do": { "type": "string", "enum": ["picture", "video", "sound", "still", "look", "play"], "description": "picture: resize, crop, convert or describe one or many. video: cut, shrink, speed up or silence one. sound: its sound as a file, or a piece of a sound file. still: one picture from a video. look: see pictures from all over a video, to find the moment that shows something. play: open a video or sound for the user at a moment or a speed." },
        "file": s("Full path."),
        "folder": s("For picture, instead of file: all pictures in it."),
        "files": { "type": "array", "items": { "type": "string" } },
        "match": s("For picture with folder: only these, like *.heic."),
        "w": n("Width in pixels; the shape stays the same."), "h": n("Height in pixels."), "percent": n("Instead of w and h."),
        "crop": s("square, 16:9 or 800x600, around the middle."),
        "to": s("Another kind of file: jpg, png, heic, tiff, gif or pdf; for sound m4a, mp3 or wav."),
        "kb": n("For picture: at most this many kilobytes."),
        "description": s("For picture: written inside the file, just like artist and copyright."), "artist": s("The maker."), "copyright": s("The rights."),
        "from": s("Where the piece begins, like 1:20."), "until": s("Where it ends."), "last": n("Instead: only the last so many seconds."),
        "mb": n("For video: at most this many megabytes."), "high": n("For video: height in pixels, like 720."),
        "speed": n("2 is twice as fast."),
        "sound": { "type": "boolean", "description": "For video: false takes the sound away." },
        "at": s("The moment, like 1:20."),
        "into": s("The folder or new file it goes to. Beside the first one if left out.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(dir: &Path, args: &[&str], name: &str) -> PathBuf {
        let p = dir.join(name);
        ffmpeg(&words(args), &p).unwrap();
        p
    }

    #[test]
    fn tells_time() {
        assert_eq!((seconds(&json!("1:20")), seconds(&json!("0:01:15.5")), seconds(&json!(75)), seconds(&json!("90")), seconds(&json!("x")), seconds(&json!(-1))), (Some(80.0), Some(75.5), Some(75.0), Some(90.0), None, None));
        assert_eq!((clock(75.2), clock(3725.0)), ("1:15".into(), "1:02:05".into()));
        assert_eq!((tempo(1.5), tempo(8.0), tempo(0.25)), ("atempo=1.5".into(), "atempo=2,atempo=2,atempo=2".into(), "atempo=0.5,atempo=0.5".into()));
    }

    #[test]
    fn cuts_around_the_middle() {
        assert_eq!(cut("square", (400.0, 300.0)), Some((300.0, 300.0)));
        assert_eq!(cut("16:9", (400.0, 300.0)), Some((400.0, 225.0)));
        assert_eq!(cut("800x200", (400.0, 300.0)), Some((400.0, 200.0)));
        assert_eq!((cut("big", (4.0, 3.0)), cut("0x5", (4.0, 3.0))), (None, None));
    }

    #[test]
    fn changes_pictures() {
        let hold = Hold::new().unwrap();
        let d = hold.0.join("Shots");
        fs::create_dir(&d).unwrap();
        for n in ["a.png", "b.png"] {
            made(&d, &["-f", "lavfi", "-i", "testsrc2=size=800x600", "-frames:v", "1"], n);
        }
        let go = |mut a: Value| {
            a["do"] = json!("picture");
            act(&a).unwrap()
        };
        let one = d.join("a.png");
        go(json!({ "file": one, "w": 400 }));
        assert_eq!(measure(&d.join("a smaller.png")), Ok((400.0, 300.0)));
        go(json!({ "file": one, "crop": "square", "w": 300, "to": "jpg", "into": hold.0.join("s.jpg") }));
        assert_eq!(measure(&hold.0.join("s.jpg")), Ok((300.0, 300.0)));
        go(json!({ "file": one, "kb": 30 }));
        assert!(fs::metadata(d.join("a smaller.jpg")).unwrap().len() <= 30_000);
        // Windows only writes HEIC with an extension that not every PC has.
        match act(&json!({ "do": "picture", "folder": d, "match": "a.png, b.png", "to": "heic" })) {
            Err(e) if cfg!(windows) && e.contains("HEVC") => {}
            r => assert!(r.is_ok() && d.join("HEIC/a.heic").exists() && d.join("HEIC/b.heic").exists() && measure(&one) == Ok((800.0, 600.0)), "{r:?}"),
        }
        go(json!({ "file": one, "to": "jpg", "description": "A dragon", "artist": "Leah" }));
        // sips writes them, but does not read them back.
        let inside = String::from_utf8_lossy(&fs::read(d.join("a described.jpg")).unwrap()).to_string();
        assert!(inside.contains("A dragon") && inside.contains("Leah"));
        assert!(act(&json!({ "do": "picture", "file": one })).is_err() && act(&json!({ "do": "picture", "file": one, "to": "webp" })).is_err());
    }

    #[test]
    fn changes_films() {
        let hold = Hold::new().unwrap();
        let clip = made(&hold.0, &["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=12", "-f", "lavfi", "-i", "sine=frequency=440:duration=12", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"], "clip.mp4");
        let near = |p: &str, long: f64| {
            let f = probe(&hold.0.join(p)).unwrap();
            assert!((f.long - long).abs() < 0.15, "{p}: {f:?}");
            f
        };
        let go = |a: Value| {
            let mut a = a;
            a["file"] = json!(clip);
            act(&a).unwrap()
        };
        go(json!({ "do": "video", "from": "0:02", "until": 5 }));
        assert!(near("clip cut.mp4", 3.0).sound.is_some());
        go(json!({ "do": "video", "last": 4, "sound": false, "into": hold.0.join("end.mp4") }));
        assert!(near("end.mp4", 4.0).sound.is_none());
        go(json!({ "do": "video", "speed": 2 }));
        near("clip faster.mp4", 6.0);
        go(json!({ "do": "video", "mb": 0.5 }));
        near("clip smaller.mp4", 12.0);
        assert!(fs::metadata(hold.0.join("clip smaller.mp4")).unwrap().len() <= 500_000);
        go(json!({ "do": "video", "high": 360, "into": hold.0.join("low.mp4") }));
        assert_eq!((near("low.mp4", 12.0).high, probe(&hold.0.join("low.mp4")).unwrap().wide), (360.0, 640.0));
        go(json!({ "do": "sound" }));
        go(json!({ "do": "sound", "to": "mp3", "from": 1, "until": 3 }));
        assert_eq!(near("clip.m4a", 12.0).wide, 0.0);
        near("clip.mp3", 2.0);
        go(json!({ "do": "still", "at": "0:12" }));
        go(json!({ "do": "still", "at": 3, "to": "jpg" }));
        assert_eq!(measure(&hold.0.join("clip at 0.03.jpg")), Ok((1280.0, 720.0)));
        let (said, data) = look(&json!({ "file": clip })).unwrap();
        assert!(said.starts_with("20 pictures from clip.mp4, which is 0:12 long") && data.len() > 10_000, "{said}");
        let (said, _) = look(&json!({ "file": clip, "from": 3, "until": 4 })).unwrap();
        assert!(said.starts_with("8 pictures"), "{said}");
        assert!(act(&json!({ "do": "video", "file": clip, "mb": 0.001 })).is_err() && act(&json!({ "do": "still", "file": clip, "at": 60 })).is_err() && act(&json!({ "do": "video", "file": clip })).is_err());
        assert_eq!(probe(&clip).unwrap().high, 720.0);
    }
}
