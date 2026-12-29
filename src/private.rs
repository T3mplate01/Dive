// Apps and sites the user keeps private: blacked out in every picture of the screen before it can leave the Mac.
use crate::engine::{lock, own_dir};
use crate::face::Rect;
use crate::ink::Picture;
use crate::{game, mac};
#[cfg(target_os = "macos")]
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
pub const USUAL: &str = "1Password, Bitwarden, LastPass, Dashlane, KeePassXC, Keychain Access, Passwords, Proton Pass, NordPass, Enpass";
#[cfg(windows)]
pub const USUAL: &str = "1Password, Bitwarden, LastPass, Dashlane, KeePass, KeePassXC, Proton Pass, NordPass, Enpass, RoboForm";
// What reads passwords, takes a picture and looks into other apps, in PowerShell.
#[cfg(windows)]
const READS: [&str; 14] = ["cmdkey", "vaultcmd", "get-storedcredential", "get-secret", "passwordvault", "credenumerate", "credread", "key4.db", "logins.json", "protecteddata", "cryptunprotect", "unprotect-", "mimikatz", "lsass"];
#[cfg(windows)]
const SHOOTS: [&str; 6] = ["copyfromscreen", "graphicscapture", "snippingtool", "screenclip", "bitblt", "printwindow"];
#[cfg(windows)]
const LOOKS: [&str; 5] = ["uiautomation", "automationelement", "getwindowtext", "mainwindowtitle", "invokepattern"];
#[cfg(target_os = "macos")]
const READS: [&str; 0] = [];
#[cfg(target_os = "macos")]
const SHOOTS: [&str; 1] = ["screencapture"];
#[cfg(target_os = "macos")]
const LOOKS: [&str; 4] = ["system events", "ui element", "entire contents", "static text"];
// A picture can be a little older than the list of windows.
const LINGERS: Duration = Duration::from_secs(3);

static APPS: Mutex<Option<Vec<String>>> = Mutex::new(None);
static SEEN: Mutex<Vec<([f64; 4], String, Instant)>> = Mutex::new(Vec::new());

pub fn set(list: &str) {
    *lock(&APPS) = Some(split(list));
}

fn split(list: &str) -> Vec<String> {
    list.split([',', '\n']).map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()).collect()
}

fn kept() -> Vec<String> {
    lock(&APPS)
        .get_or_insert_with(|| {
            // The tools run in a process of their own, which only has the file.
            let v = std::fs::read(own_dir().join("settings.json")).ok().and_then(|s| serde_json::from_slice::<serde_json::Value>(&s).ok());
            split(v.as_ref().and_then(|v| v["private_apps"].as_str()).unwrap_or(USUAL))
        })
        .clone()
}

// Which entry a window falls under: by its app, or by a part of its title, where sites put their name.
fn entry(all: &[String], app: &str, title: &str) -> Option<String> {
    let (app, mut title) = (app.to_lowercase(), title.to_lowercase());
    for mark in [" | ", " — ", " – ", " · ", ": "] {
        title = title.replace(mark, " - ");
    }
    let is = |name: &str, e: &str| name.strip_prefix(e).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '));
    all.iter().find(|e| is(&app, e) || title.split(" - ").any(|part| is(part.trim(), e))).cloned()
}

pub fn is(app: &str, title: &str) -> bool {
    entry(&kept(), app, title).is_some()
}

// Where they are on the screen, in points, and what they are.
pub fn areas() -> Vec<([f64; 4], String)> {
    let all = kept();
    let mut seen = lock(&SEEN);
    seen.retain(|s| s.2.elapsed() < LINGERS);
    let windows = mac::named_windows();
    let kept = windows.iter().filter_map(|w| Some((w.at, entry(&all, &w.app, &w.title)?)));
    for (at, e) in kept.chain(game::areas(&windows).into_iter().map(|at| (at, String::new()))) {
        seen.retain(|s| s.0 != at || s.1 != e);
        seen.push((at, e, Instant::now()));
    }
    seen.iter().map(|s| (s.0, s.1.clone())).collect()
}

pub fn cover(p: Picture) -> Option<Picture> {
    let all = areas();
    if all.is_empty() {
        return Some(p);
    }
    let (sx, sy, sw, _) = mac::screen();
    let k = p.w as f64 / sw;
    p.without(&all.iter().map(|([x, y, w, h], _)| Rect { x: (x - sx) * k, y: (y - sy) * k, w: w * k, h: h * k }).collect::<Vec<_>>())
}

// The same for a picture in a file, of which the top left is at a point of the screen.
#[cfg(target_os = "macos")]
pub fn cover_file(file: &Path) -> Result<(), String> {
    if areas().is_empty() {
        return Ok(());
    }
    let p = Picture::open(file).and_then(cover).and_then(|p| p.png()).ok_or("Could not see the screen");
    match p {
        Ok(d) => std::fs::write(file, d).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = std::fs::remove_file(file);
            Err(e.into())
        }
    }
}

pub fn note() -> String {
    let mut names: Vec<String> = areas().into_iter().map(|a| a.1).filter(|n| !n.is_empty()).collect();
    names.sort();
    names.dedup();
    let kept = if names.is_empty() { String::new() } else { format!(" Black on purpose, because the user keeps it private: {}.", names.join(", ")) };
    kept + &game::told()
}

// Ways to read what is private that do not go through a picture.
pub fn guards(tool: &str, script: &str) -> Result<(), String> {
    game::guards(tool, script)?;
    let showing = ["shell", "applescript"].contains(&tool) && !areas().is_empty();
    guarded(&kept(), showing, tool, script)
}

fn guarded(all: &[String], showing: bool, tool: &str, script: &str) -> Result<(), String> {
    if !["shell", "applescript"].contains(&tool) {
        return Ok(());
    }
    let t = script.to_lowercase();
    let runs = |c: &str| t.split(['\n', ';', '|', '&', '(', '`', '"', '\'']).any(|p| p.trim().strip_prefix(c).is_some_and(|r| r.is_empty() || r.starts_with(' ')));
    if tool == "shell" && (["security find-generic-password", "security find-internet-password", "security dump-keychain", "security export", "op read", "op item", "bw get", "bw list"].iter().any(|c| runs(c)) || t.contains("login data") || t.contains("login.keychain") || READS.iter().any(|w| t.contains(w))) {
        return Err("Not done: that reads passwords, which stay with the user. Tell them".into());
    }
    if SHOOTS.iter().any(|w| t.contains(w)) && showing {
        return Err("Not done: something the user keeps private is on the screen. Use the screenshot tool, which leaves it out".into());
    }
    let reads = LOOKS.iter().any(|w| t.contains(w));
    match all.iter().find(|e| reads && (t.contains(&format!("\"{e}\"")) || cfg!(windows) && t.contains(e.as_str()))) {
        Some(e) => Err(format!("Not done: the user keeps {e} private. Tell them they can change that in Dive's Details")),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_is_private() {
        let all = split("1Password, ING ,Keychain Access\nPasswords,");
        let is = |app: &str, title: &str| entry(&all, app, title).is_some();
        assert!(is("1Password", "") && is("1Password 7", "All Items") && is("Comet", "Mijn ING - Comet") == is("Comet", "x") && is("Comet", "ING - Overview") && is("Google Chrome", "Overview | ING") && is("Keychain Access", ""));
        assert!(!is("Comet", "Shopping - Comet") && !is("Ingredients", "") && !is("Comet", "How to reset passwords - Google") && !is("Finder", ""));
        assert_eq!(split(USUAL).len(), 10);
    }

    #[cfg(windows)]
    #[test]
    fn no_other_way_around() {
        let all = split(USUAL);
        let no = |showing: bool, tool: &str, t: &str| guarded(&all, showing, tool, t).is_err();
        assert!(no(false, "shell", "cmdkey /list") && no(false, "shell", "cd x; op item get y") && no(false, "shell", "gc \"$env:LOCALAPPDATA\\Google\\Chrome\\User Data\\Default\\Login Data\""));
        assert!(no(true, "shell", "$g.CopyFromScreen(0,0,0,0,$s)") && !no(false, "shell", "$g.CopyFromScreen(0,0,0,0,$s)") && no(false, "shell", "Get-Process 1Password | select MainWindowTitle"));
        assert!(!no(true, "shell", "ls ~\\Desktop") && !no(true, "shell", "Start-Process notepad") && !no(true, "type_text", "op read"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn no_other_way_around() {
        let all = split(USUAL);
        let no = |showing: bool, tool: &str, t: &str| guarded(&all, showing, tool, t).is_err();
        assert!(no(false, "shell", "security find-generic-password -w -s wifi") && no(false, "shell", "cd x; op item get y") && no(true, "shell", "screencapture -x a.png") && !no(false, "shell", "screencapture -x a.png"));
        assert!(no(false, "applescript", "tell application \"System Events\" to tell process \"1Password\" to get entire contents of window 1") && !no(false, "applescript", "tell application \"1Password\" to activate"));
        assert!(!no(true, "shell", "ls ~/Desktop") && !no(true, "shell", "open -a Notes") && !no(true, "type_text", "op read"));
    }
}
