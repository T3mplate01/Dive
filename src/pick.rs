// Puts files into another app through the file window it opened, with the keys a person would use.
use crate::{ax, mac};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

#[cfg(windows)]
#[path = "win/pick.rs"]
mod system;
#[cfg(windows)]
pub use system::choose;

const MANY: usize = 200;
// An upload may still read them for a while after the file window has closed.
const KEEP: Duration = Duration::from_secs(24 * 3600);

fn shelf() -> PathBuf {
    std::env::temp_dir().join("dive-import")
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

// The files meant, in the order given. A folder stands for the files in it.
pub fn files(a: &Value) -> Result<Vec<PathBuf>, String> {
    let given: Vec<PathBuf> = a["files"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).map(mac::expand).collect();
    if given.is_empty() {
        return Err("Give files: one or more paths, starting with / or ~/".into());
    }
    let gone: Vec<String> = given.iter().filter(|p| !p.is_absolute() || !p.exists()).map(|p| p.display().to_string()).collect();
    if !gone.is_empty() {
        return Err(format!("Not there: {}. Look for the right path with the shell", gone.join(", ")));
    }
    if let Some(p) = given.iter().find(|p| p.strip_prefix(crate::engine::home()).unwrap_or(p).components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) || crate::files::veiled(p)) {
        return Err(format!("{} is a hidden file, which is not put into apps. Tell the user", p.display()));
    }
    let mut all = Vec::new();
    for p in given {
        // "song.band" is a file to the user, "Album v1.2" a folder.
        if !p.is_dir() || p.extension().is_some_and(|e| e.to_string_lossy().chars().all(|c| c.is_ascii_alphabetic())) {
            all.push(p);
            continue;
        }
        let mut inside: Vec<PathBuf> = fs::read_dir(&p).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).filter(|f| f.is_file() && !name(f).starts_with('.') && !crate::files::veiled(f)).collect();
        inside.sort();
        all.extend(inside);
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|p| seen.insert(p.clone()));
    match all.len() {
        0 => Err("There are no files in that folder".into()),
        n if n > MANY => Err(format!("That is {n} files; pick at most {MANY}")),
        _ => Ok(all),
    }
}

// What to type in the file window. Several files are put together in a folder of their own, so they can all be selected at once.
fn spot(all: &[PathBuf], shelf: &Path) -> Result<PathBuf, String> {
    if let [one] = all {
        return Ok(one.clone());
    }
    let old = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > KEEP));
    fs::read_dir(shelf).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| old(p)).for_each(|p| drop(fs::remove_dir_all(p)));
    let ms = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = shelf.join(ms.to_string());
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    copy(all, &dir).inspect_err(|_| drop(fs::remove_dir_all(&dir)))?;
    Ok(dir)
}

pub fn copy(all: &[PathBuf], dir: &Path) -> Result<(), String> {
    for (i, p) in all.iter().enumerate() {
        let mut to = dir.join(name(p));
        if to.exists() {
            to = dir.join(format!("{} {}", i + 1, name(p)));
        }
        if p.is_dir() {
            let ok = crate::files::duplicate("-cR", p, &to).unwrap_or(false);
            ok.then_some(()).ok_or(format!("Could not read {}", p.display()))?;
        } else {
            // On the same disk this takes no room: macOS shares the contents until one of them changes.
            fs::copy(p, &to).map_err(|e| format!("Could not read {}: {e}", p.display()))?;
        }
    }
    Ok(())
}

fn until(most: u64, stop: &dyn Fn() -> bool, yes: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(most);
    loop {
        if yes() {
            return true;
        }
        if stop() || Instant::now() > end {
            return false;
        }
        sleep(Duration::from_millis(40));
    }
}

const STOPPED: &str = "Stopped: the user stopped Dive";

// The app has just been told to open its file window, which takes a moment.
pub fn opened(stop: &dyn Fn() -> bool) -> Result<(), String> {
    if until(6000, stop, || ax::picker().is_some()) {
        return Ok(());
    }
    let how = if cfg!(windows) { "alt+n, ctrl+a, the full path, return" } else { "cmd+shift+g, cmd+a, the path, return, a screenshot, return" };
    Err(if stop() { STOPPED.into() } else { format!("No file window was found. Take a screenshot, and call this again with where the app's own Import, Upload, Attach or Open button is. If you see one open, pick the file yourself with press_keys and type_text, one at a time: {how}") })
}

#[cfg(target_os = "macos")]
pub fn choose(all: &[PathBuf], stop: &dyn Fn() -> bool) -> Result<String, String> {
    let to = spot(all, &shelf())?;
    let key = |k: &str| if stop() { Err(STOPPED.to_string()) } else { mac::press_keys(k, 1).map(drop) };
    key("cmd+shift+g")?;
    // The user may have gone to another app just now, where these keys would land.
    if !until(2500, stop, || ax::typing() && ax::picker().is_some()) {
        return Err("The file window did not let a path be typed. Take a screenshot".into());
    }
    sleep(Duration::from_millis(150));
    key("cmd+a")?;
    mac::type_text(&to.to_string_lossy())?;
    // It looks the path up while it is typed.
    sleep(Duration::from_millis(500));
    key("return")?;
    until(2500, stop, || !ax::typing());
    sleep(Duration::from_millis(500));
    if all.len() > 1 {
        key("cmd+a")?;
        sleep(Duration::from_millis(250));
    }
    if !until(1500, stop, || ax::picker() != Some(false)) {
        return Err(if stop() { STOPPED.into() } else { format!("This app does not take {} here: its Open button stays grey. The file window is still open", if all.len() > 1 { "these files together" } else { "this file" }) });
    }
    key("return")?;
    if !until(4000, stop, || ax::picker().is_none()) {
        return Err("The file window is still open. Take a screenshot to see why".into());
    }
    let names: Vec<String> = all.iter().take(8).map(|p| name(p)).collect();
    let more = if all.len() > names.len() { format!(" and {} more", all.len() - names.len()) } else { String::new() };
    Ok(format!("Put in {}{more}. Take a screenshot to see how the app took it", names.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn gathers_the_files_that_were_meant() {
        let root = std::env::temp_dir().join(format!("dive-pick-{}", std::process::id()));
        let (a, b) = (root.join("song"), root.join("other"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        for f in ["2 bass.mid", "1 drums.mid", ".hidden"] {
            fs::write(a.join(f), f).unwrap();
        }
        fs::write(b.join("1 drums.mid"), "another").unwrap();
        let s = |p: &Path| p.to_string_lossy().to_string();
        let names = |v: &[PathBuf]| v.iter().map(|p| name(p)).collect::<Vec<_>>();
        let all = files(&json!({ "files": [s(&a), s(&b.join("1 drums.mid")), s(&a.join("2 bass.mid"))] })).unwrap();
        assert_eq!(names(&all), ["1 drums.mid", "2 bass.mid", "1 drums.mid"]);
        let dir = spot(&all, &root.join("shelf")).unwrap();
        let mut there: Vec<String> = fs::read_dir(&dir).unwrap().flatten().map(|e| name(&e.path())).collect();
        there.sort();
        assert_eq!(there, ["1 drums.mid", "2 bass.mid", "3 1 drums.mid"]);
        assert_eq!(fs::read_to_string(dir.join("3 1 drums.mid")).unwrap(), "another");
        assert_eq!(spot(&all[..1], &root.join("shelf")).unwrap(), a.join("1 drums.mid"));
        assert!(files(&json!({ "files": [s(&root.join("nope.wav"))] })).unwrap_err().contains("nope.wav") && files(&json!({})).is_err() && files(&json!({ "files": ["song.mid"] })).is_err());
        // A folder with a dot in its name is still a folder, and what is hidden stays out.
        for (d, n) in [("Album v1.2", 2), ("song.band", 1)] {
            fs::create_dir_all(root.join(d)).unwrap();
            for f in ["a.mid", "b.mid"] {
                fs::write(root.join(d).join(f), f).unwrap();
            }
            assert_eq!(files(&json!({ "files": [s(&root.join(d))] })).unwrap().len(), n, "{d}");
        }
        assert!(files(&json!({ "files": [s(&a.join(".hidden"))] })).unwrap_err().contains("hidden"));
        // What cannot be read leaves nothing behind.
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(b.join("1 drums.mid"), fs::Permissions::from_mode(0o000)).unwrap();
        }
        #[cfg(windows)]
        fs::remove_file(b.join("1 drums.mid")).unwrap();
        let left = root.join("left");
        assert!(spot(&all, &left).is_err() && fs::read_dir(&left).unwrap().count() == 0);
        fs::remove_dir_all(&root).unwrap();
    }
}
