// The screen as a film or a picture, for the user to keep.
use crate::engine::{Shared, apart, cmd, lock, own_dir};
#[cfg(target_os = "macos")]
use crate::engine::run;
use crate::files::{free, short, size};
use crate::film::clock;
use crate::{list, mac, private};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LONGEST: f64 = 4.0 * 3600.0;
const KIND: &str = if cfg!(windows) { "mp4" } else { "mov" };

struct Take {
    child: Child,
    file: PathBuf,
    since: Instant,
}

static NOW: Mutex<Option<Take>> = Mutex::new(None);

pub fn act(sh: &Arc<Shared>, a: &Value) -> Result<String, String> {
    match a["do"].as_str().unwrap_or("") {
        "start" => start(sh, a),
        "stop" => stop(),
        "clip" => clip(sh, a),
        other => Err(format!("Unknown: {other}")),
    }
}

fn named(sh: &Shared, a: &Value, what: &str, end: &str) -> Result<PathBuf, String> {
    let now = crate::engine::date(None, "%Y-%m-%d %H.%M.%S");
    let to = a["into"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(mac::expand).or_else(|| Some(PathBuf::from(lock(&sh.cfg).more.get("folder"))).filter(|p| p.is_dir())).unwrap_or_else(mac::screenshots);
    let to = if to.extension().is_some_and(|e| e.eq_ignore_ascii_case(end)) { to } else { to.join(format!("{what} {now}.{end}")) };
    if let Some(d) = to.parent() {
        fs::create_dir_all(d).map_err(|e| format!("Could not make {}: {e}", short(d)))?;
    }
    Ok(free(&to))
}

// In points: a part they named in pixels of the screenshot, or the window in front.
fn area(a: &Value) -> Result<Option<[f64; 4]>, String> {
    if a["window"] == true {
        return list::front_area().map(Some);
    }
    let n = |k: &str| a[k].as_f64();
    let Some((((x, y), w), h)) = n("x").zip(n("y")).zip(n("w")).zip(n("h")) else { return Ok(None) };
    let ((left, top), k) = (mac::to_points(x - w / 2.0, y - h / 2.0), mac::scale());
    if w * k < 8.0 || h * k < 8.0 { Err("That part is too small".into()) } else { Ok(Some([left, top, w * k, h * k])) }
}

#[cfg(target_os = "macos")]
fn recorder(secs: f64, sound: bool, clicks: bool, part: Option<[f64; 4]>) -> Result<Command, String> {
    let mut c = cmd("screencapture");
    c.args(["-v", "-x", "-V", &format!("{secs:.0}")]);
    if sound {
        c.arg("-g");
    }
    if clicks {
        c.arg("-k");
    }
    match part {
        Some(p) => c.arg("-R").arg(p.map(|v| v.round().to_string()).join(",")),
        None => c.args(["-D", "1"]),
    };
    Ok(c)
}

#[cfg(windows)]
fn recorder(secs: f64, sound: bool, clicks: bool, part: Option<[f64; 4]>) -> Result<Command, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = cmd(&me.display().to_string());
    c.args(["film", &format!("{secs:.0}"), &sound.to_string(), &clicks.to_string(), &part.map_or(String::new(), |p| p.map(|v| v.to_string()).join(","))]);
    Ok(c)
}

fn start(sh: &Arc<Shared>, a: &Value) -> Result<String, String> {
    let mut now = lock(&NOW);
    if now.as_mut().is_some_and(|t| matches!(t.child.try_wait(), Ok(None))) {
        return Err("It is being recorded already".into());
    }
    let part = area(a)?;
    let file = named(sh, a, "Recording", KIND)?;
    let secs = a["seconds"].as_f64().unwrap_or(LONGEST).clamp(1.0, LONGEST);
    if crate::mcp::dry() {
        return Ok("Recording the screen".into());
    }
    mac::may_see()?;
    let mut c = recorder(secs, a["sound"] == true, a["clicks"] == true, part)?;
    let child = apart(c.arg(&file)).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let id = child.id();
    *now = Some(Take { child, file: file.clone(), since: Instant::now() });
    drop(now);
    let sh = sh.clone();
    std::thread::spawn(move || {
        let mut hides = false;
        loop {
            // What the AI must not see on the screen, it must not see in the film either.
            if !hides && !private::areas().is_empty() {
                hides = true;
                keep_from_ai(&file);
            }
            std::thread::sleep(Duration::from_millis(700));
            let mut now = lock(&NOW);
            let Some(t) = now.as_mut().filter(|t| t.child.id() == id) else { return };
            if !matches!(t.child.try_wait(), Ok(None)) {
                let said = ended(now.take());
                drop(now);
                sh.log(said.unwrap_or_else(|e| e));
                return;
            }
        }
    });
    Ok(match a["seconds"].as_f64() {
        Some(s) => format!("Recording for {}", clock(s)),
        None => "Recording. It goes on until they say stop recording".into(),
    })
}

fn ended(t: Option<Take>) -> Result<String, String> {
    let t = t.ok_or("Nothing is being recorded")?;
    match fs::metadata(&t.file) {
        Ok(m) if m.len() > 0 => Ok(format!("Recorded {} in {}, {}", clock(t.since.elapsed().as_secs_f64()), short(&t.file), size(m.len()))),
        _ => Err("The recording did not work: there is no film".into()),
    }
}

// The film is only whole once the recorder has closed it.
pub fn stop() -> Result<String, String> {
    let Some(mut t) = lock(&NOW).take() else { return if crate::mcp::dry() { Ok("Recorded".into()) } else { Err("Nothing is being recorded".into()) } };
    #[cfg(target_os = "macos")]
    {
        let mut c = cmd("kill");
        c.args(["-INT", &t.child.id().to_string()]);
        let _ = run(c, None, Duration::from_secs(5));
    }
    #[cfg(windows)]
    drop(t.child.stdin.take());
    let end = Instant::now() + Duration::from_secs(20);
    while matches!(t.child.try_wait(), Ok(None)) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    if matches!(t.child.try_wait(), Ok(None)) {
        let _ = t.child.kill();
    }
    ended(Some(t))
}

pub fn on() -> bool {
    lock(&NOW).is_some()
}

fn clip(sh: &Shared, a: &Value) -> Result<String, String> {
    let part = match area(a)? {
        Some(p) => p,
        None => list::front_area()?,
    };
    if crate::mcp::dry() {
        return Ok("Made a clip".into());
    }
    let shot = mac::grab_area(part)?;
    let to = named(sh, a, "Clip", "png")?;
    fs::copy(&shot, &to).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&shot);
    #[cfg(target_os = "macos")]
    mac::applescript(&format!("set the clipboard to (read (POSIX file {}) as «class PNGf»)", mac::quote(&to.display().to_string())))?;
    #[cfg(windows)]
    mac::copy_picture(&to)?;
    Ok(format!("Made {}, and it is copied", short(&to)))
}

fn hidden() -> PathBuf {
    own_dir().join("unseen-films.json")
}

fn films() -> Vec<String> {
    fs::read(hidden()).ok().and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok()).unwrap_or_default()
}

// By what macOS calls the file on the disk, which stays the same when it is renamed.
#[cfg(target_os = "macos")]
fn mark(p: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(p).ok().map(|m| format!("{}-{}", m.dev(), m.ino()))
}

#[cfg(windows)]
fn mark(p: &Path) -> Option<String> {
    crate::os::mark(p).map(|(disk, file)| format!("{disk}-{file}"))
}

fn keep_from_ai(p: &Path) {
    let end = Instant::now() + Duration::from_secs(10);
    let mark = loop {
        if let Some(m) = mark(p) {
            break m;
        }
        if Instant::now() > end {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut all = films();
    all.push(p.display().to_string());
    all.push(mark);
    let _ = fs::write(hidden(), json!(all).to_string());
}

// What is made of such a film is no different.
pub fn hide_like(from: &Path, to: &Path) {
    if unseen(from) {
        keep_from_ai(to);
    }
}

pub fn unseen(p: &Path) -> bool {
    let all = films();
    all.contains(&p.display().to_string()) || mark(p).is_some_and(|m| all.contains(&m))
}

pub fn tool() -> Value {
    json!({
        "do": { "type": "string", "enum": ["start", "stop", "clip"], "description": "start: record the screen as a film, until stop or for seconds. clip: a picture of the window in front, or of a part of the screen, saved and copied so they can paste it." },
        "seconds": { "type": "number" },
        "sound": { "type": "boolean", "description": "true also records the microphone. Only when they ask for it." },
        "clicks": { "type": "boolean", "description": "true shows where is clicked." },
        "window": { "type": "boolean", "description": "true: only where the window in front is." },
        "x": { "type": "number", "description": "The middle of a part of the screen, in pixels from the latest screenshot." }, "y": { "type": "number" }, "w": { "type": "number" }, "h": { "type": "number" },
        "into": { "type": "string", "description": "A folder or file, if they name one." }
    })
}
