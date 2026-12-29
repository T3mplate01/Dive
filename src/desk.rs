// The Mac itself: the Dock, what opens at login, shortcuts, Wi-Fi, and what keeps it busy.
use crate::engine::{cmd, run};
use crate::files::{Hold, size};
use crate::mac::{self, quote};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const SOON: Duration = Duration::from_secs(15);

pub fn act(a: &Value) -> Result<String, String> {
    let on = a["on"].as_bool();
    match a["do"].as_str().unwrap_or("") {
        "dock" => dock(a, on.ok_or("Give on: true puts it in the Dock, false takes it out")?),
        "login" => login(a, on),
        "shortcut" => shortcut(a),
        "wifi" => wifi(on, a["minutes"].as_f64()),
        "busy" => busy(),
        "speed" => speed(),
        "apps" => apps(a),
        other => Err(format!("Unknown: {other}")),
    }
}

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a[k].as_str().map(str::trim).filter(|v| !v.is_empty())
}

fn out(name: &str, args: &[&str], most: Duration) -> Result<String, String> {
    let mut c = cmd(name);
    c.args(args);
    run(c, None, most).map(|t| t.trim().to_string())
}

fn buddy(file: &str, order: &str) -> Result<String, String> {
    out("/usr/libexec/PlistBuddy", &["-c", order, file], SOON)
}

fn xml(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn docked(file: &str, name: &str) -> Option<usize> {
    (0..200).map_while(|i| buddy(file, &format!("Print :persistent-apps:{i}")).ok().map(|t| (i, t))).find_map(|(i, t)| {
        let label = t.lines().find_map(|l| l.trim().strip_prefix("file-label = "))?;
        label.eq_ignore_ascii_case(name).then_some(i)
    })
}

// In a copy of the Dock's settings: whether anything changed.
fn change_dock(file: &str, name: &str, path: &Path, on: bool) -> Result<bool, String> {
    let there = docked(file, name);
    if on == there.is_some() {
        return Ok(false);
    }
    if let Some(i) = there {
        buddy(file, &format!("Delete :persistent-apps:{i}"))?;
        return Ok(true);
    }
    let tile = format!(
        "<dict><key>tile-data</key><dict><key>file-data</key><dict><key>_CFURLString</key><string>{}</string><key>_CFURLStringType</key><integer>0</integer></dict><key>file-label</key><string>{}</string></dict><key>tile-type</key><string>file-tile</string></dict>",
        xml(&path.display().to_string()), xml(name)
    );
    out("defaults", &["write", file, "persistent-apps", "-array-add", &tile], SOON).map(|_| true)
}

fn dock(a: &Value, on: bool) -> Result<String, String> {
    let want = s(a, "app").ok_or("Which app?")?;
    let (name, path) = match mac::find_app(want) {
        Some(found) => found,
        // What is no longer installed can still have a place there.
        None if !on => (want.to_string(), Path::new("/").to_path_buf()),
        None => return Err(format!("There is no app called {want} on this Mac")),
    };
    let hold = Hold::new()?;
    let file = hold.0.join("dock.plist").display().to_string();
    out("defaults", &["export", "com.apple.dock", &file], SOON)?;
    if !change_dock(&file, &name, &path, on)? {
        return Ok(format!("{name} {} in the Dock", if on { "is already" } else { "is not" }));
    }
    out("defaults", &["import", "com.apple.dock", &file], SOON)?;
    out("killall", &["Dock"], SOON)?;
    Ok(format!("{name} is {} the Dock", if on { "in" } else { "out of" }))
}

fn login(a: &Value, on: Option<bool>) -> Result<String, String> {
    let all = || mac::applescript("tell application \"System Events\" to get the name of every login item");
    let Some(on) = on else {
        let said = all()?;
        return Ok(format!("Opens at login: {}. Newer apps are only listed in System Settings, under login items", if said == "Done" { "nothing".into() } else { said }));
    };
    let want = s(a, "app").ok_or("Which app?")?;
    let found = mac::find_app(want);
    let name = found.as_ref().map_or(want, |f| f.0.as_str());
    let there: Vec<String> = all()?.split(", ").map(String::from).collect();
    let item = there.iter().find(|n| n.eq_ignore_ascii_case(name));
    match (on, item) {
        (true, Some(_)) => Ok(format!("{name} already opens at login")),
        (true, None) => {
            let path = found.as_ref().ok_or(format!("There is no app called {want} on this Mac"))?.1.display().to_string();
            mac::applescript(&format!("tell application \"System Events\" to make login item at end with properties {{path:{}, hidden:false}}", quote(&path)))?;
            Ok(format!("{name} opens at login from now on"))
        }
        (false, Some(n)) => {
            mac::applescript(&format!("tell application \"System Events\" to delete login item {}", quote(n)))?;
            Ok(format!("{name} does not open at login any more"))
        }
        (false, None) => Err(format!("{name} is not in the list that can be changed from here. Go on with open settings login items, and switch it off there")),
    }
}

// "cmd+shift+e" the way macOS keeps it for a menu item: "@$e".
fn kept(keys: &str) -> Result<String, String> {
    let mut parts: Vec<String> = keys.split('+').map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()).collect();
    let key = parts.pop().filter(|k| k.chars().count() == 1).ok_or("Give keys like cmd+shift+e, ending in a letter, a number or a sign")?;
    let mut all = String::new();
    for p in &parts {
        all.push(match p.as_str() {
            "cmd" | "command" => '@',
            "shift" => '$',
            "opt" | "option" | "alt" => '~',
            "ctrl" | "control" => '^',
            other => return Err(format!("Unknown key {other}")),
        });
    }
    if !all.contains(['@', '^']) {
        return Err("A shortcut needs cmd or ctrl in it".into());
    }
    Ok(all + &key)
}

fn shortcut(a: &Value) -> Result<String, String> {
    let (item, keys) = (s(a, "item").ok_or("For which menu item? Give item, exactly as it stands in the menu")?, s(a, "keys").ok_or("Which keys?")?);
    let k = kept(keys)?;
    let (domain, who) = match s(a, "app") {
        None => ("-g".to_string(), "every app".to_string()),
        Some(app) => {
            let (name, path) = mac::find_app(app).ok_or(format!("There is no app called {app} on this Mac"))?;
            (buddy(&path.join("Contents/Info.plist").display().to_string(), "Print :CFBundleIdentifier")?, name)
        }
    };
    out("defaults", &["write", &domain, "NSUserKeyEquivalents", "-dict-add", item, &k], SOON)?;
    Ok(format!("{keys} is \"{item}\" in {who} from the next time it is opened. It can be taken away in System Settings, Keyboard, Keyboard Shortcuts, App Shortcuts"))
}

fn port(list: &str) -> Option<&str> {
    let mut lines = list.lines();
    lines.find(|l| l.trim() == "Hardware Port: Wi-Fi")?;
    lines.next()?.trim().strip_prefix("Device: ")
}

fn wifi(on: Option<bool>, minutes: Option<f64>) -> Result<String, String> {
    let list = out("networksetup", &["-listallhardwareports"], SOON)?;
    let port = port(&list).ok_or("This Mac has no Wi-Fi")?;
    let Some(on) = on else { return out("networksetup", &["-getairportpower", port], SOON) };
    let set = |on: bool| if on { "on" } else { "off" };
    out("networksetup", &["-setairportpower", port, set(on)], SOON)?;
    match minutes.filter(|m| *m > 0.0 && !on) {
        Some(m) => {
            use std::os::unix::process::CommandExt;
            // On its own, so it comes back also when Dive is closed meanwhile.
            Command::new("/bin/sh").args(["-c", "sleep \"$1\"; /usr/sbin/networksetup -setairportpower \"$2\" on", "sh", &format!("{:.0}", (m * 60.0).min(86400.0)), port]).process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
            Ok(format!("Wi-Fi is off, and comes back by itself in {m} minutes"))
        }
        None if on => Ok("Wi-Fi is on".into()),
        None => Ok("Wi-Fi is off. Dive's AI needs it, but \"turn Wi-Fi on\" also works without".into()),
    }
}

// Everything an app runs, under its own name.
fn grouped(ps: &str) -> Vec<(String, f64, u64)> {
    let mut all: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    for l in ps.lines() {
        let mut w = l.trim().splitn(2, char::is_whitespace);
        let Some(cpu) = w.next().and_then(|n| n.replace(',', ".").parse::<f64>().ok()) else { continue };
        let mut w = w.next().unwrap_or("").trim().splitn(2, char::is_whitespace);
        let Some(rss) = w.next().and_then(|n| n.parse::<u64>().ok()) else { continue };
        let path = w.next().unwrap_or("").trim();
        let name = path.split_once(".app/").map_or(path, |p| p.0).rsplit('/').next().unwrap_or(path);
        let e = all.entry(name.to_string()).or_default();
        *e = (e.0 + cpu, e.1 + rss * 1024);
    }
    all.into_iter().map(|(n, (c, m))| (n, c, m)).collect()
}

fn busy() -> Result<String, String> {
    let mut all = grouped(&out("ps", &["-Axo", "pcpu=,rss=,comm="], SOON)?);
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    let cpu: Vec<String> = all.iter().take(8).map(|(n, c, _)| format!("{n} {c:.0}%")).collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.2));
    let mem: Vec<String> = all.iter().take(8).map(|(n, _, m)| format!("{n} {}", size(*m))).collect();
    let load = out("sysctl", &["-n", "hw.ncpu"], SOON).unwrap_or_default();
    Ok(format!("Processor, where 100% is one of its {load} cores: {}\nMemory: {}", cpu.join(", "), mem.join(", ")))
}

fn measured(v: &Value) -> Option<String> {
    let (down, up) = (v["dl_throughput"].as_f64()? / 1e6, v["ul_throughput"].as_f64()? / 1e6);
    let wait = v["base_rtt"].as_f64().map(|m| format!(", {m:.0} ms to answer")).unwrap_or_default();
    Some(format!("Internet speed: {down:.0} Mbit/s down, {up:.0} Mbit/s up{wait}"))
}

fn speed() -> Result<String, String> {
    let t = out("networkQuality", &["-c", "-M", "20"], Duration::from_secs(60)).map_err(|e| format!("Could not measure it: {e}"))?;
    serde_json::from_str(&t).ok().and_then(|v| measured(&v)).ok_or("Could not measure it: is there internet?".into())
}

fn apps(a: &Value) -> Result<String, String> {
    let mut c = cmd("osascript");
    c.args(["-l", "JavaScript", "-e", include_str!("js/apps.js")]);
    let file = s(a, "file").map(mac::expand);
    match &file {
        Some(f) if !f.exists() => return Err(format!("Not there: {}", f.display())),
        Some(f) => c.arg(f),
        None => c.arg("").args(mac::apps().into_iter().map(|x| x.1)),
    };
    let t = run(c, None, Duration::from_secs(20))?;
    Ok(if file.is_some() { format!("Can open it: {}", t.trim()) } else { format!("Installed, by kind:\n{}", t.trim()) })
}

// macOS's own shortcuts: what they are called, their number in the user's settings, and what they are when the user never changed them.
type Hot = (&'static [&'static str], u32, u16, u64, bool);
const FN: u64 = 0x80_0000;
const HOT: [Hot; 24] = [
    (&["mission control", "all windows overview"], 32, 126, FN | 0x4_0000, true),
    (&["app expose", "app exposé", "application windows", "app windows"], 33, 125, FN | 0x4_0000, true),
    (&["show desktop"], 36, 103, FN, true),
    (&["space left", "previous space", "left space", "previous desktop", "desktop left"], 79, 123, FN | 0x4_0000, true),
    (&["space right", "next space", "right space", "next desktop", "desktop right"], 81, 124, FN | 0x4_0000, true),
    (&["desktop 1", "space 1"], 118, 18, 0x4_0000, false),
    (&["desktop 2", "space 2"], 119, 19, 0x4_0000, false),
    (&["desktop 3", "space 3"], 120, 20, 0x4_0000, false),
    (&["desktop 4", "space 4"], 121, 21, 0x4_0000, false),
    (&["spotlight", "spotlight search"], 64, 49, 0x10_0000, true),
    (&["finder search"], 65, 49, 0x18_0000, true),
    (&["hide dock", "show dock", "dock hiding"], 52, 2, 0x18_0000, true),
    (&["notification center", "notification centre", "notifications"], 163, 45, FN, true),
    (&["do not disturb"], 175, 0, 0, false),
    (&["quick note"], 190, 12, FN, true),
    (&["previous input source", "previous keyboard language"], 60, 49, 0x4_0000, true),
    (&["next input source", "next keyboard language"], 61, 49, 0xC_0000, true),
    (&["next window of the app", "next window"], 27, 50, 0x10_0000, true),
    (&["menu bar"], 7, 120, FN | 0x4_0000, true),
    (&["go to dock", "dock"], 8, 99, FN | 0x4_0000, true),
    (&["zoom the screen", "screen zoom"], 15, 28, 0x18_0000, false),
    (&["voiceover"], 59, 96, FN | 0x10_0000, true),
    (&["accessibility controls", "accessibility shortcuts"], 162, 96, FN | 0x18_0000, true),
    (&["apps", "launchpad"], 160, 0, 0, false),
];

pub fn hot(name: &str) -> Option<&'static Hot> {
    let want = name.trim().to_lowercase();
    HOT.iter().find(|h| h.0.contains(&want.as_str()))
}

// The key and what is held with it, as the user has set it.
fn set_to(h: &Hot, v: &Value) -> Result<(u16, u64), String> {
    let off = || format!("The shortcut for {} is switched off. It can be switched on in System Settings, Keyboard, Keyboard Shortcuts", h.0[0]);
    let e = &v[h.1.to_string()];
    let on = e["enabled"].as_bool().or(e["enabled"].as_i64().map(|n| n != 0)).unwrap_or(h.4);
    let own = e["value"]["parameters"].as_array().and_then(|p| Some((p.get(1)?.as_u64()? as u16, p.get(2)?.as_u64()?)));
    // 65535 stands for no key.
    let (key, held) = own.or(h.4.then_some((h.2, h.3))).ok_or_else(off)?;
    if on && key != 65535 { Ok((key, held)) } else { Err(off()) }
}

pub fn hotkey(name: &str) -> Option<Result<(u16, u64), String>> {
    let h = hot(name)?;
    let hold = Hold::new().ok()?;
    let file = hold.0.join("keys.plist").display().to_string();
    let read = || {
        out("defaults", &["export", "com.apple.symbolichotkeys", &file], SOON)?;
        out("plutil", &["-extract", "AppleSymbolicHotKeys", "json", "-o", "-", &file], SOON)
    };
    Some(set_to(h, &read().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()))
}

pub fn tool() -> Value {
    json!({
        "do": { "type": "string", "enum": ["dock", "login", "shortcut", "wifi", "busy", "speed", "apps"], "description": "dock: put an app in the Dock or take it out. login: what opens at login; without on it lists them. shortcut: give a menu item of an app a key shortcut. wifi: on or off. busy: which apps use the processor and memory. speed: measure the internet, about 20 seconds. apps: which installed apps can open file, or without file all of them by kind, to find one for a job." },
        "app": { "type": "string" },
        "on": { "type": "boolean" },
        "item": { "type": "string", "description": "For shortcut: the menu item, exactly as it is written there." },
        "keys": { "type": "string", "description": "For shortcut, like cmd+shift+e." },
        "minutes": { "type": "number", "description": "For wifi off: it comes back by itself after this long. You cannot do anything while it is off." },
        "file": { "type": "string" }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_as_the_user_has_set_it() {
        let v = json!({ "32": { "enabled": true, "value": { "parameters": [65535, 111, 8388608] } }, "36": { "enabled": false }, "118": { "enabled": true, "value": { "parameters": [49, 18, 262144] } }, "160": { "enabled": 1 } });
        let k = |n: &str| set_to(hot(n).unwrap(), &v);
        assert_eq!(k("Mission Control"), Ok((111, 8388608)));
        assert!(k("show desktop").unwrap_err().contains("switched off"));
        assert_eq!(k("desktop 1"), Ok((18, 0x4_0000)));
        assert!(k("desktop 2").is_err() && k("launchpad").is_err());
        assert_eq!(k("spotlight"), Ok((49, 0x10_0000)));
        assert!(hot("cmd+t").is_none() && hot("return").is_none() && hot("space").is_none());
    }

    #[test]
    fn a_menu_shortcut_as_macos_keeps_it() {
        assert_eq!(kept("cmd+shift+E").as_deref(), Ok("@$e"));
        assert_eq!(kept("ctrl + opt + 5").as_deref(), Ok("^~5"));
        assert!(kept("e").is_err() && kept("shift+e").is_err() && kept("cmd+f5").is_err() && kept("cmd+hyper+e").is_err());
    }

    #[test]
    fn puts_an_app_in_the_dock_and_takes_it_out() {
        let hold = Hold::new().unwrap();
        let file = hold.0.join("d.plist").display().to_string();
        let notes = Path::new("/System/Applications/Notes & more.app");
        assert_eq!(change_dock(&file, "Notes & more", notes, true), Ok(true));
        assert_eq!(change_dock(&file, "Mail", Path::new("/System/Applications/Mail.app"), true), Ok(true));
        assert_eq!(change_dock(&file, "notes & more", notes, true), Ok(false));
        assert_eq!((docked(&file, "Notes & more"), docked(&file, "Mail")), (Some(0), Some(1)));
        assert_eq!(buddy(&file, "Print :persistent-apps:0:tile-data:file-data:_CFURLString").as_deref(), Ok("/System/Applications/Notes & more.app"));
        assert_eq!(change_dock(&file, "Notes & more", notes, false), Ok(true));
        assert_eq!((docked(&file, "Notes & more"), docked(&file, "Mail")), (None, Some(0)));
        assert_eq!(change_dock(&file, "Notes & more", notes, false), Ok(false));
    }

    #[test]
    fn adds_up_what_an_app_runs() {
        let all = grouped("  1.5  1000 /Applications/Comet.app/Contents/MacOS/Comet\n 20,5  2000 /Applications/Comet.app/Contents/Frameworks/X.framework/Helpers/Comet Helper.app/Contents/MacOS/Comet Helper\n  3.0   500 /usr/libexec/some thing\n");
        assert_eq!(all, [("Comet".to_string(), 22.0, 3000 * 1024), ("some thing".to_string(), 3.0, 500 * 1024)]);
        assert_eq!(port("Hardware Port: Ethernet\nDevice: en4\n\nHardware Port: Wi-Fi\nDevice: en0\nEthernet Address: x"), Some("en0"));
        assert_eq!(measured(&json!({ "dl_throughput": 512345678, "ul_throughput": 45678901, "base_rtt": 17.3 })).unwrap(), "Internet speed: 512 Mbit/s down, 46 Mbit/s up, 17 ms to answer");
    }
}
