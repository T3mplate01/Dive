// The PC itself: what opens when it starts, Wi-Fi, and what keeps it busy.
use crate::engine::cmd;
use crate::files::size;
use crate::{mac, os};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegEnumValueW, RegOpenKeyExW, RegSetKeyValueW};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Shell::{ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA, ASSOC_FILTER_RECOMMENDED, SHAppBarMessage, SHAssocEnumHandlers};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, GetDesktopWindow, HWND_BROADCAST, IsWindowVisible, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COMMAND, WM_SETTINGCHANGE};
use windows::core::{HSTRING, PWSTR, w};

pub fn act(a: &Value) -> Result<String, String> {
    let on = a["on"].as_bool();
    match a["do"].as_str().unwrap_or("") {
        "dock" => {
            on.ok_or("Give on: true puts it on the taskbar, false takes it off")?;
            Err("Windows lets only the user's own hand change the taskbar. Open the app, right-click its button there, and choose Pin to taskbar or Unpin from taskbar".into())
        }
        "dark" => dark(on.ok_or("Give on: true for dark, false for light")?),
        "taskbar" => taskbar(on.ok_or("Give on: true keeps it on the screen, false lets it hide itself")?),
        "icons" => icons(on.ok_or("Give on: true shows them, false hides them")?),
        "login" => login(a, on),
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

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
// Where Windows keeps what the user switched off, by the place it stands in.
const ALLOWED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";

fn values(root: HKEY, path: &str) -> Vec<(String, Vec<u8>)> {
    let mut all = Vec::new();
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_err() {
            return all;
        }
        for i in 0.. {
            let (mut name, mut n) = ([0u16; 16384], 16384u32);
            let (mut data, mut d) = (vec![0u8; 8192], 8192u32);
            if RegEnumValueW(k, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, Some(data.as_mut_ptr()), Some(&mut d)).is_err() {
                break;
            }
            data.truncate(d as usize);
            all.push((String::from_utf16_lossy(&name[..n as usize]), data));
        }
        let _ = RegCloseKey(k);
    }
    all
}

fn put(path: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<(), String> {
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), kind.0, Some(data.as_ptr().cast()), data.len() as u32) }.ok().map_err(|e| e.message())
}

struct Start {
    name: String,
    // What it is switched on and off by: the place, and the name there.
    at: (HKEY, &'static str, String),
    on: bool,
    runs: String,
}

// What opens when the user signs in. Off is an odd first byte, the way the Task Manager writes it.
fn starts() -> Vec<Start> {
    let mut all = Vec::new();
    let mut add = |root: HKEY, place: &'static str, found: Vec<(String, String)>| {
        let allowed = values(root, &format!("{ALLOWED}\\{place}"));
        all.extend(found.into_iter().map(|(name, runs)| {
            let on = allowed.iter().find(|(n, _)| *n == name).is_none_or(|(_, d)| d.first().is_none_or(|b| b & 1 == 0));
            Start { name: name.trim_end_matches(".lnk").to_string(), at: (root, place, name), on, runs }
        }));
    };
    let said = |d: Vec<u8>| os::text(&d.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect::<Vec<_>>());
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        add(root, "Run", values(root, RUN).into_iter().map(|(n, d)| (n, said(d))).collect());
    }
    let inside = |d: Option<PathBuf>| -> Vec<(String, String)> {
        let files = d.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|f| f.path());
        files.filter(|f| f.file_name().is_some_and(|n| n != "desktop.ini")).filter_map(|f| Some((f.file_name()?.to_string_lossy().to_string(), f.display().to_string()))).collect()
    };
    add(HKEY_CURRENT_USER, "StartupFolder", inside(os::known("startup")));
    add(HKEY_LOCAL_MACHINE, "StartupFolder", inside(std::env::var_os("ProgramData").map(|d| PathBuf::from(d).join("Microsoft\\Windows\\Start Menu\\Programs\\Startup"))));
    all
}

const LOOKS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";

fn dark(on: bool) -> Result<String, String> {
    for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
        put(LOOKS, name, REG_DWORD, &u32::from(!on).to_le_bytes())?;
    }
    // Every window is told, one after the other, and some take their time.
    std::thread::spawn(|| {
        let what = os::wide("ImmersiveColorSet");
        unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None) };
    });
    Ok(format!("Dark mode is {}", if on { "on" } else { "off" }))
}

fn taskbar(on: bool) -> Result<String, String> {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    unsafe {
        d.lParam = LPARAM(if on { ABS_ALWAYSONTOP } else { ABS_AUTOHIDE } as isize);
        SHAppBarMessage(ABM_SETSTATE, &mut d);
        d.lParam = LPARAM(0);
        let now = SHAppBarMessage(ABM_GETSTATE, &mut d) as u32 & ABS_AUTOHIDE != 0;
        if now == on { Err("Windows did not change the taskbar".into()) } else { Ok(if on { "The taskbar stays on the screen" } else { "The taskbar hides itself" }.into()) }
    }
}

// The window with the icons stands in one of two others, and is told to switch the way its own menu does.
fn icons(on: bool) -> Result<String, String> {
    const SWITCH: usize = 0x7402;
    let view = unsafe {
        let inside = |h| FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).ok();
        FindWindowW(w!("Progman"), None).ok().and_then(inside).or_else(|| os::children(GetDesktopWindow()).into_iter().filter(|h| os::class(*h) == "WorkerW").find_map(inside)).ok_or("The desktop was not found")?
    };
    let shown = || unsafe { FindWindowExW(Some(view), None, w!("SysListView32"), None).is_ok_and(|l| IsWindowVisible(l).as_bool()) };
    if shown() != on {
        os::ask(view, WM_COMMAND, SWITCH, 0, Duration::from_secs(1));
    }
    if shown() == on { Ok(format!("The icons of the desktop are {}", if on { "shown" } else { "hidden" })) } else { Err("The desktop did not change".into()) }
}

fn login(a: &Value, on: Option<bool>) -> Result<String, String> {
    let all = starts();
    let Some(on) = on else {
        let names: Vec<&str> = all.iter().filter(|x| x.on).map(|x| x.name.as_str()).collect();
        return Ok(format!("Opens when the PC starts: {}. Apps from the Microsoft Store are only listed in Settings, Apps, Startup", if names.is_empty() { "nothing".into() } else { names.join(", ") }));
    };
    let want = s(a, "app").ok_or("Which app?")?;
    let found = mac::find_app(want);
    let name = found.as_ref().map_or(want, |f| f.0.as_str()).to_string();
    let app = found.and_then(|(_, p)| os::apps().into_iter().find(|x| x.path() == p));
    let exe = app.as_ref().and_then(|x| x.exe.as_ref()).map(|e| e.display().to_string().to_lowercase());
    let item = all.iter().find(|x| x.name.eq_ignore_ascii_case(&name) || exe.as_ref().is_some_and(|e| x.runs.to_lowercase().contains(e)));
    let switch = |x: &Start| {
        let (root, place, called) = &x.at;
        if *root == HKEY_LOCAL_MACHINE {
            return Err(format!("{} opens for everyone on this PC, so only Settings can change it. Go on with open settings startup, and switch it there", x.name));
        }
        // Behind the first byte stands when it was switched off.
        let mut d = [0u8; 12];
        d[0] = if on { 2 } else { 3 };
        put(&format!("{ALLOWED}\\{place}"), called, REG_BINARY, &d)
    };
    match (on, item) {
        (true, Some(x)) if x.on => Ok(format!("{name} already opens when the PC starts")),
        (true, Some(x)) => switch(x).map(|()| format!("{name} opens when the PC starts from now on")),
        (true, None) => {
            let app = app.ok_or(format!("There is no app called {want} on this PC"))?;
            let runs = match &app.exe {
                Some(e) => format!("\"{}\"", e.display()),
                None => format!("explorer.exe {}", app.path().display()),
            };
            let data: Vec<u8> = os::wide(&runs).iter().flat_map(|u| u.to_le_bytes()).collect();
            put(RUN, &name, REG_SZ, &data)?;
            Ok(format!("{name} opens when the PC starts from now on"))
        }
        (false, Some(x)) if x.on => switch(x).map(|()| format!("{name} does not open when the PC starts any more")),
        (false, Some(_)) => Ok(format!("{name} did not open when the PC starts")),
        (false, None) => Err(format!("{name} is not in the list that can be changed from here. Go on with open settings startup, and switch it off there")),
    }
}

fn wireless() -> Result<Radio, String> {
    let said = |e: windows::core::Error| e.message();
    if Radio::RequestAccessAsync().and_then(|a| a.join()).map_err(said)? != RadioAccessStatus::Allowed {
        return Err("Windows does not let Dive switch Wi-Fi. That can be allowed in Settings, Privacy, Radios".into());
    }
    let all = Radio::GetRadiosAsync().and_then(|a| a.join()).map_err(said)?;
    all.into_iter().find(|r| r.Kind() == Ok(RadioKind::WiFi)).ok_or("This PC has no Wi-Fi".into())
}

fn switch(r: &Radio, on: bool) -> Result<(), String> {
    let done = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|a| a.join()).map_err(|e| e.message())?;
    if done == RadioAccessStatus::Allowed { Ok(()) } else { Err("Windows would not switch Wi-Fi".into()) }
}

// What Dive runs of itself, so Wi-Fi comes back also when Dive is closed meanwhile.
pub fn wifi_back(after: &str) {
    os::ready();
    std::thread::sleep(Duration::from_secs(after.parse().unwrap_or(0)));
    let _ = wireless().and_then(|r| switch(&r, true));
}

fn wifi(on: Option<bool>, minutes: Option<f64>) -> Result<String, String> {
    os::ready();
    let r = wireless()?;
    let Some(on) = on else { return Ok(format!("Wi-Fi is {}", if r.State() == Ok(RadioState::On) { "on" } else { "off" })) };
    let back = minutes.filter(|m| *m > 0.0 && !on);
    if let Some(m) = back {
        const APART: u32 = 0x0000_0008 | 0x0000_0200;
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        std::process::Command::new(me).args(["wifi-back", &format!("{:.0}", (m * 60.0).min(86400.0))]).creation_flags(APART).spawn().map_err(|e| e.to_string())?;
    }
    switch(&r, on)?;
    match back {
        Some(m) => Ok(format!("Wi-Fi is off, and comes back by itself in {m} minutes")),
        None if on => Ok("Wi-Fi is on".into()),
        None => Ok("Wi-Fi is off. Dive's AI needs it, but \"turn Wi-Fi on\" also works without".into()),
    }
}

// How long every program has worked so far, in seconds, and its memory.
fn work() -> HashMap<u32, (String, f64, u64)> {
    let mut all = HashMap::new();
    for (pid, _, name) in os::processes() {
        unsafe {
            let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { continue };
            let mut t = [FILETIME::default(); 4];
            let [made, gone, own, system] = &mut t;
            let mut m = PROCESS_MEMORY_COUNTERS::default();
            if GetProcessTimes(p, made, gone, own, system).is_ok() && GetProcessMemoryInfo(p, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32).is_ok() {
                let secs = |t: &FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) as f64 / 1e7;
                all.insert(pid, (name, secs(own) + secs(system), m.WorkingSetSize as u64));
            }
            let _ = CloseHandle(p);
        }
    }
    all
}

// Everything a program runs, under one name: what share of a core it used, and its memory.
fn grouped(before: &HashMap<u32, (String, f64, u64)>, after: HashMap<u32, (String, f64, u64)>, secs: f64) -> Vec<(String, f64, u64)> {
    let mut all: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    for (pid, (file, worked, memory)) in after {
        let was = before.get(&pid).filter(|b| b.0 == file && b.1 <= worked).map_or(0.0, |b| b.1);
        let name = file.strip_suffix(".exe").unwrap_or(&file).to_string();
        let e = all.entry(name).or_default();
        *e = (e.0 + (worked - was) / secs * 100.0, e.1 + memory);
    }
    all.into_iter().map(|(n, (c, m))| (n, c, m)).collect()
}

fn busy() -> Result<String, String> {
    let (start, before) = (Instant::now(), work());
    std::thread::sleep(Duration::from_millis(500));
    let mut all = grouped(&before, work(), start.elapsed().as_secs_f64());
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    let cpu: Vec<String> = all.iter().take(8).map(|(n, c, _)| format!("{n} {c:.0}%")).collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.2));
    let mem: Vec<String> = all.iter().take(8).map(|(n, _, m)| format!("{n} {}", size(*m))).collect();
    let load = std::thread::available_parallelism().map_or(1, |n| n.get());
    Ok(format!("Processor, where 100% is one of its {load} cores: {}\nMemory: {}", cpu.join(", "), mem.join(", ")))
}

// Several at once, as one connection does not fill a fast line. In bits per second, and how long the first answer took.
fn line(args: &[&str]) -> Result<(f64, f64), String> {
    let one = |_| {
        let mut c = cmd("C:\\Windows\\System32\\curl.exe");
        c.args(["-s", "-o", "NUL", "--max-time", "8", "-w", "%{speed_download} %{speed_upload} %{time_connect} %{time_namelookup}"]).args(args);
        // Out of time is not a failure: the speed until then counts.
        std::thread::spawn(move || c.output().ok().map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().filter_map(|n| n.parse::<f64>().ok()).collect::<Vec<_>>()))
    };
    let all: Vec<Vec<f64>> = (0..6).map(one).collect::<Vec<_>>().into_iter().filter_map(|t| t.join().ok().flatten()).filter(|n| n.len() == 4).collect();
    let speed: f64 = all.iter().map(|n| n[0].max(n[1])).sum::<f64>() * 8.0;
    let wait = all.iter().map(|n| n[2] - n[3]).fold(f64::MAX, f64::min) * 1000.0;
    if speed > 0.0 { Ok((speed, wait)) } else { Err("Could not measure it: is there internet?".into()) }
}

fn speed() -> Result<String, String> {
    let (down, wait) = line(&["https://speed.cloudflare.com/__down?bytes=100000000"])?;
    let full = crate::files::Hold::new()?;
    let file = full.0.join("up");
    std::fs::write(&file, vec![0u8; 25_000_000]).map_err(|e| e.to_string())?;
    let (up, _) = line(&["--data-binary", &format!("@{}", file.display()), "https://speed.cloudflare.com/__up"])?;
    Ok(format!("Internet speed: {:.0} Mbit/s down, {:.0} Mbit/s up, {wait:.0} ms to answer", down / 1e6, up / 1e6))
}

fn openers(ext: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    unsafe {
        let Ok(list) = SHAssocEnumHandlers(&HSTRING::from(ext), ASSOC_FILTER_RECOMMENDED) else { return all };
        loop {
            let mut one = [None];
            if list.Next(&mut one, None).is_err() {
                break;
            }
            let Some(h) = one[0].take() else { break };
            if let Some(n) = h.GetUIName().ok().and_then(|p| os::taken(p)).filter(|n| !all.contains(n)) {
                all.push(n);
            }
        }
    }
    all
}

fn apps(a: &Value) -> Result<String, String> {
    let Some(f) = s(a, "file").map(mac::expand) else {
        return Ok(format!("Installed: {}", mac::apps().into_iter().map(|x| x.0).collect::<Vec<_>>().join(", ")));
    };
    if !f.exists() {
        return Err(format!("Not there: {}", f.display()));
    }
    os::ready();
    let all = openers(&format!(".{}", f.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()));
    if all.is_empty() { Err("No app says that it can open this".into()) } else { Ok(format!("Can open it: {}", all.join(", "))) }
}

// Windows' own shortcuts, by what people call them.
const HOT: [(&[&str], &str); 16] = [
    (&["mission control", "all windows overview", "task view", "app expose", "app exposé", "application windows", "app windows"], "win+tab"),
    (&["show desktop"], "win+d"),
    (&["space left", "previous space", "left space", "previous desktop", "desktop left"], "win+ctrl+left"),
    (&["space right", "next space", "right space", "next desktop", "desktop right"], "win+ctrl+right"),
    (&["spotlight", "spotlight search", "windows search"], "win+s"),
    (&["notification center", "notification centre", "notifications"], "win+n"),
    (&["quick settings", "control center", "control centre", "action center"], "win+a"),
    (&["previous input source", "previous keyboard language"], "win+shift+space"),
    (&["next input source", "next keyboard language"], "win+space"),
    (&["next window"], "alt+tab"),
    (&["menu bar"], "f10"),
    (&["go to dock", "dock", "go to taskbar", "taskbar"], "win+t"),
    (&["zoom the screen", "screen zoom", "magnifier"], "win+="),
    (&["voiceover", "narrator"], "win+ctrl+return"),
    (&["accessibility controls", "accessibility shortcuts"], "win+u"),
    (&["apps", "launchpad", "start menu"], "win"),
];

pub fn hotkey(name: &str) -> Option<Result<(u16, u64), String>> {
    let want = name.trim().to_lowercase();
    HOT.iter().find(|h| h.0.contains(&want.as_str())).map(|h| mac::key_combo(h.1))
}

pub fn tool() -> Value {
    json!({
        "do": { "type": "string", "enum": ["dark", "taskbar", "icons", "dock", "login", "wifi", "busy", "speed", "apps"], "description": "dark: dark mode on or off. taskbar: on keeps it on the screen, off lets it hide itself. icons: those of the desktop, on or off. dock: how an app gets on the taskbar or off it. login: what opens when the PC starts; without on it lists them. wifi: on or off. busy: which apps use the processor and memory. speed: measure the internet, about 20 seconds. apps: which installed apps can open file, or without file all of them, to find one for a job." },
        "app": { "type": "string" },
        "on": { "type": "boolean" },
        "minutes": { "type": "number", "description": "For wifi off: it comes back by itself after this long. You cannot do anything while it is off." },
        "file": { "type": "string" }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_has_its_keys() {
        assert!(HOT.iter().flat_map(|h| h.0).all(|n| hotkey(n).unwrap().is_ok()));
        assert_eq!(hotkey("Mission Control"), Some(mac::key_combo("win+tab")));
        assert!(hotkey("ctrl+t").is_none() && hotkey("return").is_none() && hotkey("space").is_none());
    }

    #[test]
    fn adds_up_what_an_app_runs() {
        let at = |all: &[(u32, &str, f64, u64)]| all.iter().map(|(p, n, c, m)| (*p, (n.to_string(), *c, *m))).collect::<HashMap<_, _>>();
        let all = grouped(&at(&[(1, "chrome.exe", 10.0, 5), (2, "old.exe", 1.0, 1)]), at(&[(1, "chrome.exe", 10.5, 6), (2, "chrome.exe", 0.25, 4), (3, "x.exe", 0.0, 2)]), 0.5);
        assert_eq!(all, [("chrome".to_string(), 150.0, 10), ("x".to_string(), 0.0, 2)]);
    }

    #[test]
    fn lists_what_is_there() {
        assert!(login(&json!({}), None).unwrap().starts_with("Opens when"));
        assert!(busy().unwrap().contains("Memory: "));
        assert!(!apps(&json!({})).unwrap().ends_with(": "));
    }
}
