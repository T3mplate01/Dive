use crate::os::{self, App, MAGIC, wide};
use crate::engine::{home, lock, run_all};
use crate::face::{CloseUp, close_ups};
use crate::ink::Picture;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Players;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HDC, ReleaseDC, SRCCOPY, SelectObject};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, LASTINPUTINFO, MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_LBUTTON, VK_RBUTTON, VkKeyScanW,
};
use windows::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_APPID, ASSOCSTR_EXECUTABLE, AssocQueryStringW, DROPFILES};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, CallNextHookEx, DI_NORMAL, DispatchMessageW, DrawIconEx, GetCursorInfo, GetCursorPos, GetForegroundWindow, GetIconInfo, GetMessageW, GetSystemMetrics, HC_ACTION, ICONINFO, IsWindow, KBDLLHOOKSTRUCT, LLKHF_UP,
    MSG, MSLLHOOKSTRUCT, PostMessageW, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPI_GETWORKAREA, SetTimer, SetWindowsHookExW, SystemParametersInfoW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_CLOSE, WM_ENDSESSION, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUERYENDSESSION, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER,
};
use windows::core::{HSTRING, PWSTR};

const PANES: [(&str, &str); 45] = [
    ("general", ""),
    ("system", "system"),
    ("wifi", "network-wifi"),
    ("network", "network-status"),
    ("vpn", "network-vpn"),
    ("mobile hotspot", "network-mobilehotspot"),
    ("bluetooth", "bluetooth"),
    ("devices", "connecteddevices"),
    ("sound", "sound"),
    ("displays", "display"),
    ("night light", "nightlight"),
    ("notifications", "notifications"),
    ("focus", "quiethours"),
    ("battery", "batterysaver"),
    ("power", "powersleep"),
    ("keyboard", "easeofaccess-keyboard"),
    ("typing", "typing"),
    ("desktop", "personalization"),
    ("taskbar", "taskbar"),
    ("start menu", "personalization-start"),
    ("themes", "themes"),
    ("accessibility", "easeofaccess"),
    ("privacy", "privacy"),
    ("microphone", "privacy-microphone"),
    ("camera", "privacy-webcam"),
    ("location", "privacy-location"),
    ("storage", "storagesense"),
    ("appearance", "personalization-colors"),
    ("wallpaper", "personalization-background"),
    ("mouse", "mousetouchpad"),
    ("trackpad", "devices-touchpad"),
    ("lock screen", "lockscreen"),
    ("search", "search-permissions"),
    ("printers", "printers"),
    ("sharing", "crossdevice"),
    ("software update", "windowsupdate"),
    ("windows update", "windowsupdate"),
    ("login items", "startupapps"),
    ("apps", "appsfeatures"),
    ("default apps", "defaultapps"),
    ("backup", "backup"),
    ("users", "otherusers"),
    ("date and time", "dateandtime"),
    ("language", "regionlanguage"),
    ("about", "about"),
];
const RUNS: [&str; 26] = [
    "exe", "com", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "scr", "pif", "msi", "msp", "msix", "msixbundle", "appx", "appinstaller", "reg", "hta", "cpl", "msc", "jar", "py",
];

pub fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

pub fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

pub fn find_app_in(list: &[(String, PathBuf)], want: &str) -> Option<(String, PathBuf)> {
    let w = norm(want.trim().trim_end_matches(".exe"));
    let ww = words(want);
    if w.is_empty() {
        return None;
    }
    if let Some(hit) = list.iter().find(|(n, _)| norm(n) == w) {
        return Some(hit.clone());
    }
    // Helpers named like "com.avast.av.uninstaller" only open by their exact name: "com" alone once opened one.
    let mut best: Vec<&(String, PathBuf)> = list.iter().filter(|(n, _)| {
        let nw = words(n);
        !n.contains('.') && ww.iter().all(|x| nw.contains(x))
    }).collect();
    best.sort_by_key(|(n, _)| n.len());
    best.first().map(|h| (*h).clone())
}

pub fn apps() -> Vec<(String, PathBuf)> {
    os::apps().iter().map(|a| (a.name.clone(), a.path())).collect()
}

pub fn find_app(want: &str) -> Option<(String, PathBuf)> {
    let all = apps();
    find_app_in(&all, want).or_else(|| {
        // What people say for it, next to what Windows calls it.
        const ALSO: [(&str, &str); 14] = [
            ("finder", "File Explorer"),
            ("explorer", "File Explorer"),
            ("files", "File Explorer"),
            ("edge", "Microsoft Edge"),
            ("system settings", "Settings"),
            ("windows settings", "Settings"),
            ("activity monitor", "Task Manager"),
            ("text edit", "Notepad"),
            ("textedit", "Notepad"),
            ("powershell", "Windows PowerShell"),
            ("console", "Terminal"),
            ("mail", "Outlook"),
            ("calendar", "Outlook"),
            ("app store", "Microsoft Store"),
        ];
        let w = want.trim().to_lowercase();
        ALSO.iter().filter(|a| a.0 == w).find_map(|a| find_app_in(&all, a.1))
    })
}

pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

pub fn expand(p: &str) -> PathBuf {
    os::expand(p)
}

pub fn open_app(name: &str) -> Result<String, String> {
    let (n, p) = find_app(name).ok_or(format!("There is no app called {name} on this PC"))?;
    let app = os::app_at(&p).ok_or(format!("There is no app called {name} on this PC"))?;
    if let Some(h) = os::windows_of(&app).first() {
        os::raise(*h);
        return Ok(format!("Opened {n}"));
    }
    let was = os::tops();
    os::launch(&p.to_string_lossy(), None).map_err(|e| format!("Could not open {n}: {e}"))?;
    os::follow(was, move |h| os::runs(os::owner(h), &app));
    Ok(format!("Opened {n}"))
}

fn opens_pages(what: windows::Win32::UI::Shell::ASSOCSTR) -> Option<String> {
    let (mut buf, mut n) = ([0u16; 1024], 1024u32);
    unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, what, &HSTRING::from("https"), &HSTRING::from("open"), Some(PWSTR(buf.as_mut_ptr())), &mut n) }.is_ok().then(|| os::text(&buf)).filter(|t| !t.is_empty())
}

// The browser that web pages open in on this PC.
pub fn browser() -> Option<(String, PathBuf)> {
    let all = os::apps();
    let (exe, id) = (opens_pages(ASSOCSTR_EXECUTABLE).map(PathBuf::from), opens_pages(ASSOCSTR_APPID));
    let app = all.iter().find(|a| a.exe.as_ref().zip(exe.as_ref()).is_some_and(|(a, b)| os::same(a, b))).or_else(|| all.iter().find(|a| id.as_ref().is_some_and(|i| a.id.eq_ignore_ascii_case(i))))?;
    Some((app.name.clone(), app.path()))
}

fn start_with(app: &App, what: &str) -> Result<(), String> {
    let program = app.exe.as_ref().map_or_else(|| app.path().display().to_string(), |e| e.display().to_string());
    let was = os::tops();
    os::launch(&program, Some(&os::quoted(what)))?;
    let (app, open) = (app.clone(), os::windows_of(app));
    match open.first() {
        // The page comes in a window that is there already.
        Some(h) => drop(os::raise(*h)),
        None => os::follow(was, move |h| os::runs(os::owner(h), &app)),
    }
    Ok(())
}

pub fn open_in(url: &str, app: Option<&str>) -> Result<String, String> {
    let (n, p) = match app {
        Some(a) => find_app(a).ok_or(format!("There is no app called {a}"))?,
        None => match browser() {
            Some(b) => b,
            None => return os::launch(url, None).map(|_| format!("Opened {url}")),
        },
    };
    start_with(&os::app_at(&p).ok_or(format!("There is no app called {n}"))?, url).map(|()| format!("Opened {url} in {n}"))
}

pub fn open_path(path: &str, app: Option<&str>) -> Result<String, String> {
    if let Some((_, name)) = [("shell:RecycleBinFolder", "the Recycle Bin"), ("shell:AppsFolder", "the apps")].iter().find(|f| f.0 == path) {
        let was = os::tops();
        os::launch("explorer.exe", Some(path))?;
        os::follow(was, |h| os::class(h) == "CabinetWClass");
        return Ok(format!("Opened {name}"));
    }
    let full = expand(path.trim());
    if !full.is_absolute() {
        return Err("A path must start with a drive, like C:\\, or with ~/".into());
    }
    let meta = std::fs::metadata(&full).map_err(|_| format!("{} does not exist", full.display()))?;
    let ext = full.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if meta.is_file() && (RUNS.contains(&ext.as_str()) || ["lnk", "url"].contains(&ext.as_str())) {
        return Err("That file would run a program, so Dive does not open it".into());
    }
    let shown = full.to_string_lossy().to_string();
    let short = full.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| shown.clone());
    if let Some(a) = app {
        let (n, p) = find_app(a).ok_or(format!("There is no app called {a}"))?;
        return start_with(&os::app_at(&p).ok_or(format!("There is no app called {a}"))?, &shown).map(|()| format!("Opened {short} in {n}"));
    }
    let was = os::tops();
    os::launch(&shown, None)?;
    let name = short.clone();
    os::follow(was, move |h| os::title(h).contains(name.rsplit_once('.').map_or(name.as_str(), |n| n.0)));
    Ok(format!("Opened {short}"))
}

// "Wi-Fi", "display" and "notification" are pages too.
pub fn pane(name: &str) -> Option<&'static str> {
    let bare = |t: &str| norm(t).trim_end_matches('s').to_string();
    PANES.iter().map(|(k, _)| *k).find(|k| bare(k) == bare(name))
}

pub fn settings(name: &str) -> Result<String, String> {
    let k = pane(name).ok_or(format!("Known settings: {}", PANES.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")))?;
    let id = PANES.iter().find(|(n, _)| *n == k).map_or("", |(_, id)| *id);
    let was = os::tops().into_iter().filter(|h| os::program(os::owner(*h)) != "systemsettings").collect();
    os::launch(&format!("ms-settings:{id}"), None)?;
    os::follow(was, |h| os::program(os::owner(h)) == "systemsettings");
    Ok(format!("Opened {k} settings"))
}

pub fn quit_app(name: &str) -> Result<String, String> {
    let (n, p) = find_app(name).ok_or(format!("There is no app called {name}"))?;
    let app = os::app_at(&p).ok_or(format!("There is no app called {name}"))?;
    let own: Vec<u32> = os::processes().into_iter().map(|p| p.0).filter(|p| os::runs(*p, &app)).collect();
    if own.is_empty() {
        return Ok(format!("{n} is not open"));
    }
    let shell = os::program(own[0]) == "explorer";
    let left = || os::windows_of(&app).into_iter().filter(|h| !shell || os::class(*h) == "CabinetWClass").collect::<Vec<_>>();
    let runs = || !shell && own.iter().any(|p| os::exe(*p).is_some());
    let was = left();
    was.iter().for_each(|h| drop(unsafe { PostMessageW(Some(*h), WM_CLOSE, WPARAM(0), LPARAM(0)) }));
    let (asked, mut told) = (Instant::now(), false);
    loop {
        let open = !left().is_empty();
        if !open && !runs() {
            return Ok(format!("Quit {n}"));
        }
        // Many only hide next to the clock when their window is closed. This is how Windows itself asks them to end.
        if !open && !shell && !told && asked.elapsed() > Duration::from_millis(if was.is_empty() { 0 } else { 700 }) {
            told = true;
            const CLOSE_APP: isize = 1;
            for h in os::tops().into_iter().filter(|h| own.contains(&os::owner(*h))) {
                if os::ask(h, WM_QUERYENDSESSION, 0, CLOSE_APP, Duration::from_millis(500)) {
                    unsafe {
                        let _ = PostMessageW(Some(h), WM_ENDSESSION, WPARAM(1), LPARAM(CLOSE_APP));
                    }
                }
            }
        }
        if asked.elapsed() > QUITS {
            return Ok(if open { format!("Asked {n} to quit, but it is still open, maybe with a question of its own") } else { format!("Closed {n}. A part of it still runs next to the clock") });
        }
        sleep(Duration::from_millis(30));
    }
}

const QUITS: Duration = Duration::from_millis(2500);

pub fn volume(level: Option<i64>, by: Option<i64>, mute: Option<bool>) -> Result<String, String> {
    os::ready();
    let no = |_| "The speakers in use do not let Dive change their volume".to_string();
    let none = std::ptr::null();
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(no)?;
        let speakers: IAudioEndpointVolume = all.GetDefaultAudioEndpoint(eRender, eConsole).and_then(|d| d.Activate(CLSCTX_ALL, None)).map_err(|_| "This PC has no speakers on right now")?;
        if let Some(m) = mute {
            speakers.SetMute(m, none).map_err(no)?;
            if level.or(by).is_none() {
                return Ok(if m { "Muted the sound".into() } else { "Unmuted the sound".into() });
            }
        }
        let l = match (level, by) {
            (Some(l), _) => l,
            (None, Some(by)) => (speakers.GetMasterVolumeLevelScalar().map_err(no)? * 100.0).round() as i64 + by,
            _ => return Err("Give a level from 0 to 100, by, or mute".into()),
        }
        .clamp(0, 100);
        speakers.SetMasterVolumeLevelScalar(l as f32 / 100.0, none).map_err(no)?;
        if level.is_none() && by > Some(0) {
            let _ = speakers.SetMute(false, none);
        }
        Ok(format!("Volume set to {l}"))
    }
}

// The keys that change others, by the bits the rest of Dive knows them by. Command is Control here.
const CMD: u64 = 0x10_0000;
const SHIFT: u64 = 0x2_0000;
const ALT: u64 = 0x8_0000;
const CTRL: u64 = 0x4_0000;
pub const WIN: u64 = 0x100_0000;
const HELD: [(u64, u16); 4] = [(CMD | CTRL, 0xA2), (SHIFT, 0xA0), (ALT, 0xA4), (WIN, 0x5B)];

fn down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}

fn held_now() -> u64 {
    [(0x11, CTRL), (0x10, SHIFT), (0x12, ALT), (0x5B, WIN), (0x5C, WIN)].iter().filter(|(k, _)| down(*k)).fold(0, |f, (_, bit)| f | bit)
}

// Whether the user holds one of them, as in the middle of a shortcut.
pub fn keys_held() -> bool {
    let own = kept_down();
    held_now() & !(own | if own & CMD != 0 { CTRL } else { 0 }) != 0
}

// Keys that stay down while other steps are done, until they are let go: their codes, and the bits of those that change others.
static DOWN: Mutex<(u64, Vec<u16>, u64)> = Mutex::new((0, Vec::new(), 0));
// Nothing stays down longer, whatever goes wrong.
const DOWN_MOST: Duration = Duration::from_secs(30);

fn kept_down() -> u64 {
    lock(&DOWN).2
}

// Gives way while the user is in the middle of a shortcut or a drag; a key that seems stuck is not waited for forever.
fn give_way() {
    let t = Instant::now();
    while (keys_held() || button_held()) && t.elapsed() < Duration::from_secs(5) && !crate::mcp::taken_back() {
        sleep(Duration::from_millis(20));
    }
}

fn post(all: &[INPUT]) {
    unsafe { SendInput(all, size_of::<INPUT>() as i32) };
}

fn key(vk: u16, up: bool) -> INPUT {
    // The arrows and their neighbours share their number with the keys of the number pad.
    let more = matches!(vk, 0x21..=0x28 | 0x2C..=0x2E | 0x5B..=0x5D | 0x6F | 0xA3 | 0xA5 | 0xAD..=0xB7);
    let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) } | if more { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    // Games look at the place of the key instead of at its name.
    let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16;
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, dwExtraInfo: MAGIC, ..Default::default() } } }
}

fn holding(flags: u64, up: bool) -> Vec<INPUT> {
    let kept = kept_down();
    let mut all: Vec<INPUT> = HELD.iter().filter(|(bits, _)| flags & bits != 0 && kept & bits == 0).map(|(_, vk)| key(*vk, up)).collect();
    if up {
        all.reverse();
    }
    all
}

// Whether Dive may see the screen and click and type: Windows asks nobody.
pub fn access() -> (bool, bool) {
    (true, true)
}

pub fn allow(what: &str) {
    if what == "mic" {
        let _ = os::launch("ms-settings:privacy-microphone", None);
    }
}

pub fn can_control() -> Result<(), String> {
    if std::env::var_os("DIVE_DRY_RUN").is_some() {
        return Ok(());
    }
    os::ready();
    let front = os::owner(unsafe { GetForegroundWindow() });
    if front != 0 && front != std::process::id() && os::above(front) {
        return Err(format!("{} runs as administrator, and Windows keeps Dive's clicks and keys away from it. The user has to do this one", os::name_of(front)));
    }
    Ok(())
}

// Screenshots are at most this wide, which keeps them quick for the AI to read; clicks use the same pixels.
pub const SHOT_W: f64 = 1280.0;

// A screen of w x h points becomes a picture of (width, height) pixels, each pixel `points` points wide.
pub fn shot_size(w: f64, h: f64) -> (u32, u32, f64) {
    let width = w.clamp(1.0, SHOT_W).round();
    let points = w / width;
    (width as u32, (h / points).round().max(1.0) as u32, points)
}

fn display() -> (f64, (u32, u32, f64)) {
    let k = os::factor();
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    (k, shot_size(f64::from(w) / k, f64::from(h) / k))
}

// The main screen's place and size, in points. Its top left is where Windows counts from.
pub fn screen() -> (f64, f64, f64, f64) {
    let k = os::factor();
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    (0.0, 0.0, f64::from(w) / k, f64::from(h) / k)
}

// Screen points per screenshot pixel.
pub fn scale() -> f64 {
    display().1.2
}

pub fn to_points(x: f64, y: f64) -> (f64, f64) {
    let (_, (w, h, k)) = display();
    (x.clamp(0.0, f64::from(w) - 1.0) * k, y.clamp(0.0, f64::from(h) - 1.0) * k)
}

pub fn pointer() -> (f64, f64) {
    let (p, k) = (mouse_now(), os::factor());
    (f64::from(p.x) / k, f64::from(p.y) / k)
}

fn mouse_now() -> POINT {
    os::ready();
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}

// Where the mouse is, in the pixels of the pictures the AI sees.
pub fn mouse_seen() -> (i64, i64) {
    to_picture(pointer())
}

pub fn to_picture((x, y): (f64, f64)) -> (i64, i64) {
    let k = scale();
    ((x / k).round() as i64, (y / k).round() as i64)
}

fn mouse(flags: MOUSE_EVENT_FLAGS, (x, y): (i32, i32), data: i32) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: x, dy: y, mouseData: data as u32, dwFlags: flags, dwExtraInfo: MAGIC, ..Default::default() } } }
}

// Windows wants the place as a share of all screens together, in 65536 parts.
fn share(p: POINT) -> (i32, i32) {
    let side = |v: i32, from, size| {
        let (from, size) = unsafe { (i64::from(GetSystemMetrics(from)), i64::from(GetSystemMetrics(size)).max(1)) };
        (((i64::from(v) - from) * 65536 + size / 2) / size) as i32
    };
    (side(p.x, SM_XVIRTUALSCREEN, SM_CXVIRTUALSCREEN), side(p.y, SM_YVIRTUALSCREEN, SM_CYVIRTUALSCREEN))
}

fn go(p: POINT) {
    post(&[mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, share(p), 0)]);
}

static LAST_INPUT: AtomicU64 = AtomicU64::new(0);
static ACTING_UNTIL: AtomicU64 = AtomicU64::new(0);
static ESC_AT: AtomicU64 = AtomicU64::new(0);
static ON_ESC: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static HEARD: AtomicU32 = AtomicU32::new(0);
// The key that went down last and is not up yet: Windows does not tell when one repeats.
static LAST_DOWN: AtomicU32 = AtomicU32::new(0);

// When the user last moved, clicked, scrolled or typed, in ms since 1970; 0 if that can't be seen.
pub fn last_input() -> u64 {
    LAST_INPUT.load(SeqCst)
}

pub fn button_held() -> bool {
    down(VK_LBUTTON.0) || down(VK_RBUTTON.0)
}

// While Dive's own action runs, what happens is Dive's, even if its events lose their mark on the way.
pub fn acting(on: bool) {
    crate::field::lend(on);
    ACTING_UNTIL.store(if on { crate::engine::now() + 5000 } else { 0 }, SeqCst);
}

// The kinds have the numbers macOS gives them, as the rest of Dive knows them.
fn heard(kind: u32, at: POINT, code: i64, again: bool, own: bool) {
    match kind {
        5 => {}
        10 | 12 => drop(KEYS.fetch_add(1, SeqCst)),
        22 => drop(SCROLLS.fetch_add(1, SeqCst)),
        _ => drop(CLICKS.fetch_add(1, SeqCst)),
    }
    HEARD.store(unsafe { GetTickCount() }, SeqCst);
    if own {
        return;
    }
    let t = crate::engine::now();
    if t >= ACTING_UNTIL.load(SeqCst) {
        LAST_INPUT.store(t, SeqCst);
        let k = os::factor();
        // The key for special letters says that it is Control and Alt.
        let flags = Some(held_now()).filter(|f| f & (CTRL | ALT) != CTRL | ALT || !down(0xA5)).unwrap_or(0);
        crate::learn::touch(kind, (f64::from(at.x) / k, f64::from(at.y) / k), code, flags);
    }
    // Escape twice within a second stops what Dive is doing.
    if kind == 10 && code == 53 && !again && t.saturating_sub(ESC_AT.swap(t, SeqCst)) < 1000 {
        ESC_AT.store(0, SeqCst);
        if let Some(f) = ON_ESC.get() {
            std::thread::spawn(f);
        }
    }
}

extern "system" fn on_mouse(code: i32, what: WPARAM, more: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let m = unsafe { &*(more.0 as *const MSLLHOOKSTRUCT) };
        let kind = match what.0 as u32 {
            WM_MOUSEMOVE if button_held() => 6,
            WM_MOUSEMOVE => 5,
            WM_LBUTTONDOWN => 1,
            WM_LBUTTONUP => 2,
            WM_RBUTTONDOWN => 3,
            WM_RBUTTONUP => 4,
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => 22,
            _ => 25,
        };
        heard(kind, m.pt, 0, false, m.dwExtraInfo == MAGIC);
    }
    unsafe { CallNextHookEx(None, code, what, more) }
}

extern "system" fn on_key(code: i32, what: WPARAM, more: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = unsafe { &*(more.0 as *const KBDLLHOOKSTRUCT) };
        if k.flags.contains(LLKHF_UP) {
            let _ = LAST_DOWN.compare_exchange(k.vkCode, 0, SeqCst, SeqCst);
        } else {
            let again = LAST_DOWN.swap(k.vkCode, SeqCst) == k.vkCode;
            let changes = matches!(k.vkCode, 0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0xA0..=0xA5);
            heard(if changes { 12 } else { 10 }, mouse_now(), i64::from(code_of(k.vkCode as u16)), again, k.dwExtraInfo == MAGIC);
        }
    }
    unsafe { CallNextHookEx(None, code, what, more) }
}

// Watches the user's mouse and keyboard without changing anything.
pub fn watch(on_esc: Box<dyn Fn() + Send + Sync>, say: impl Fn(&str)) {
    os::ready();
    let _ = ON_ESC.set(on_esc);
    let (mut told, mut failed) = (false, false);
    loop {
        unsafe {
            let hooks = [SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0), SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0)];
            if hooks.iter().all(Result::is_ok) {
                HEARD.store(GetTickCount(), SeqCst);
                if !std::mem::replace(&mut told, true) {
                    say("Watching for your hands on the mouse and keyboard, and for Esc Esc");
                }
                SetTimer(None, 0, 2000, None);
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).as_bool() {
                    if m.message == WM_TIMER {
                        // Windows quietly takes a watcher away when the PC was too busy for a moment. Then it is put back.
                        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
                        if GetLastInputInfo(&mut last).as_bool() && last.dwTime.wrapping_sub(HEARD.load(SeqCst)) as i32 > 3000 {
                            break;
                        }
                    }
                    DispatchMessageW(&m);
                }
            } else if !std::mem::replace(&mut failed, true) {
                say("Windows won't let Dive see when you use the mouse and keyboard yet");
                sleep(Duration::from_secs(5));
            }
            for h in hooks.into_iter().flatten() {
                let _ = UnhookWindowsHookEx(h);
            }
        }
        sleep(Duration::from_millis(20));
    }
}

fn glide(from: POINT, to: POINT, drags: bool) {
    let (dx, dy, k) = (f64::from(to.x - from.x), f64::from(to.y - from.y), os::factor());
    let steps = (dx.hypot(dy) / k / 40.0).ceil().clamp(1.0, 25.0) as u32;
    for i in 1..=steps {
        let t = f64::from(i) / f64::from(steps);
        go(POINT { x: from.x + (dx * t).round() as i32, y: from.y + (dy * t).round() as i32 });
        // Only what is being dragged along has to keep up.
        sleep(Duration::from_millis(if drags { 5 } else { 2 }));
    }
}

// False if "stop" came before that long was over.
fn held(secs: f64) -> bool {
    let end = Instant::now() + Duration::from_secs_f64(secs.clamp(0.0, 30.0));
    while Instant::now() < end {
        if crate::mcp::taken_back() {
            return false;
        }
        sleep(Duration::from_millis(10));
    }
    true
}

pub fn click(x: f64, y: f64, button: &str, clicks: i64, keys: &str, hold: f64) -> Result<String, String> {
    click_at(to_points(x, y), button, clicks, keys, hold).map(|what| format!("{what} at {x:.0},{y:.0}"))
}

const COVERED: &str = "Not clicked: something else came to that spot just now. Take a screenshot and look again";

fn sides(button: &str) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    let (left, right) = ((MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP), (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP));
    // Windows presses the button itself, also when the user has them the other way round.
    let turned = unsafe { GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_SWAPBUTTON) } != 0;
    match button {
        "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        "right" if !turned => right,
        "right" => left,
        _ if turned => right,
        _ => left,
    }
}

// The same at a point of the screen instead of a pixel of the picture.
pub fn click_at((x, y): (f64, f64), button: &str, clicks: i64, keys: &str, hold: f64) -> Result<&'static str, String> {
    let (press, lift) = sides(button);
    let flags = mod_flags(keys)?;
    can_control()?;
    let (at, back) = (os::pixels((x, y)), mouse_now());
    go(at);
    // One picture of a screen that shows 60 a second.
    sleep(Duration::from_millis(17));
    // What the click before this one opened may come at any moment.
    if crate::ax::covered((x, y)) {
        go(back);
        return Err(COVERED.into());
    }
    let n = clicks.clamp(1, 3);
    post(&holding(flags, false));
    for _ in 1..=n {
        // "Stop" may have come while the pointer was on its way.
        if crate::mcp::taken_back() {
            post(&holding(flags, true));
            go(back);
            return Err("Stopped: the user stopped Dive".into());
        }
        post(&[mouse(press, (0, 0), 0)]);
        sleep(Duration::from_millis(8));
        held(hold);
        post(&[mouse(lift, (0, 0), 0)]);
        sleep(Duration::from_millis(10));
    }
    post(&holding(flags, true));
    go(back);
    Ok(match (button, n) {
        ("right", _) => "Right-clicked",
        (_, 2) => "Double-clicked",
        (_, 3) => "Triple-clicked",
        _ => "Clicked",
    })
}

pub fn move_mouse(x: f64, y: f64) -> Result<String, String> {
    can_control()?;
    glide(mouse_now(), os::pixels(to_points(x, y)), false);
    Ok(format!("Moved the mouse to {x:.0},{y:.0}"))
}

pub fn look_around(x: f64, y: f64) -> Result<String, String> {
    can_control()?;
    let steps = (x.hypot(y) / 20.0).ceil().clamp(1.0, 200.0);
    let mut gone = (0.0f64, 0.0f64);
    for i in 1..=steps as u32 {
        if crate::mcp::taken_back() {
            break;
        }
        let to = ((x * f64::from(i) / steps).round(), (y * f64::from(i) / steps).round());
        post(&[mouse(MOUSEEVENTF_MOVE, ((to.0 - gone.0) as i32, (to.1 - gone.1) as i32), 0)]);
        gone = to;
        sleep(Duration::from_millis(4));
    }
    Ok(format!("Moved the mouse by {x:.0},{y:.0}"))
}

// Along these points of the picture, with the button down all the way.
pub fn drag(line: &[(f64, f64)], button: &str, keys: &str) -> Result<String, String> {
    let (press, lift) = sides(button);
    let flags = mod_flags(keys)?;
    let (first, last) = line.first().zip(line.last()).ok_or("Drag from where to where?")?;
    can_control()?;
    let start = to_points(first.0, first.1);
    let (mut at, back) = (os::pixels(start), mouse_now());
    go(at);
    sleep(Duration::from_millis(17));
    if crate::ax::covered(start) {
        go(back);
        return Err(COVERED.replace("clicked", "dragged"));
    }
    post(&holding(flags, false));
    post(&[mouse(press, (0, 0), 0)]);
    let left = !["right", "middle"].contains(&button);
    // Picking something up takes a moment. A pen does not, and turning a view only a picture or two.
    let rest = Duration::from_millis(if line.len() > 2 { 8 } else if left { 50 } else { 17 });
    sleep(rest);
    let mut whole = true;
    for (x, y) in &line[1..] {
        whole = !crate::mcp::taken_back();
        if !whole {
            break;
        }
        let to = os::pixels(to_points(*x, *y));
        glide(at, to, left);
        at = to;
    }
    sleep(rest);
    post(&[mouse(lift, (0, 0), 0)]);
    post(&holding(flags, true));
    sleep(Duration::from_millis(10));
    go(back);
    if !whole {
        return Err("Stopped: the user stopped Dive".into());
    }
    Ok(format!("Dragged from {:.0},{:.0} to {:.0},{:.0}", first.0, first.1, last.0, last.1))
}

// The lines of an SVG path as points close together, one list for each time the pen goes down.
pub fn strokes(path: &str) -> Result<Vec<Vec<(f64, f64)>>, String> {
    let wrong = || "Give path as an SVG path that starts with M and has only M, L, H, V, C, Q and Z, in capitals".to_string();
    let apart: String = path.chars().flat_map(|c| if c.is_ascii_alphabetic() { [' ', c, ' '] } else if c == '-' { [' ', c, '\0'] } else { [if c == ',' { ' ' } else { c }, '\0', '\0'] }).filter(|c| *c != '\0').collect();
    let (mut parts, mut all, mut kind) = (apart.split_whitespace().peekable(), Vec::<Vec<(f64, f64)>>::new(), ' ');
    while let Some(p) = parts.peek() {
        if let Some(c) = p.chars().next().filter(char::is_ascii_alphabetic) {
            kind = c;
            parts.next();
        }
        let mut n = || parts.next().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).ok_or_else(wrong);
        if kind == 'M' {
            all.push(vec![(n()?, n()?)]);
            kind = 'L';
            continue;
        }
        let line = all.last_mut().ok_or_else(wrong)?;
        let a = line[line.len() - 1];
        // Every line is a curve whose handles lie on its ends.
        let (b, c, d) = match kind {
            'L' => {
                let d = (n()?, n()?);
                (a, d, d)
            }
            'H' => {
                let d = (n()?, a.1);
                (a, d, d)
            }
            'V' => {
                let d = (a.0, n()?);
                (a, d, d)
            }
            'C' => ((n()?, n()?), (n()?, n()?), (n()?, n()?)),
            'Q' => {
                let (q, d) = ((n()?, n()?), (n()?, n()?));
                let near = |e: (f64, f64)| (e.0 + (q.0 - e.0) * 2.0 / 3.0, e.1 + (q.1 - e.1) * 2.0 / 3.0);
                (near(a), near(d), d)
            }
            'Z' => {
                kind = ' ';
                (a, line[0], line[0])
            }
            _ => return Err(wrong()),
        };
        let far = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        let steps = ((far(a, b) + far(b, c) + far(c, d)) / 10.0).ceil().clamp(if matches!(kind, 'C' | 'Q') { 6.0 } else { 1.0 }, 400.0);
        for i in 1..=steps as u32 {
            let (t, u) = (f64::from(i) / steps, 1.0 - f64::from(i) / steps);
            let on = |a: f64, b: f64, c: f64, d: f64| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
            line.push((on(a.0, b.0, c.0, d.0), on(a.1, b.1, c.1, d.1)));
        }
    }
    all.retain(|l| l.len() > 1);
    if all.is_empty() || all.len() > 80 { Err(wrong()) } else { Ok(all) }
}

pub fn scroll(at: Option<(f64, f64)>, down: i64, right: i64) -> Result<String, String> {
    can_control()?;
    let back = at.map(|_| mouse_now());
    if let Some((x, y)) = at {
        go(os::pixels(to_points(x, y)));
        sleep(Duration::from_millis(17));
    }
    // One step is one notch of a mouse wheel, sent one by one so pages scroll smoothly instead of jumping.
    const NOTCH: i32 = 120;
    let steps = down.abs().max(right.abs()).clamp(1, 40);
    for _ in 0..steps {
        if crate::mcp::taken_back() {
            break;
        }
        if down != 0 {
            post(&[mouse(MOUSEEVENTF_WHEEL, (0, 0), -(down.signum() as i32) * NOTCH)]);
        }
        if right != 0 {
            post(&[mouse(MOUSEEVENTF_HWHEEL, (0, 0), right.signum() as i32 * NOTCH)]);
        }
        sleep(Duration::from_millis((100 / steps as u64).clamp(2, 8)));
    }
    if let Some(b) = back {
        sleep(Duration::from_millis(17));
        go(b);
    }
    Ok(match (down, right) {
        (d, 0) if d > 0 => format!("Scrolled down {d}"),
        (d, 0) => format!("Scrolled up {}", -d),
        _ => format!("Scrolled {down} down, {right} right"),
    })
}

fn mod_flags(keys: &str) -> Result<u64, String> {
    let mut f = 0;
    for m in keys.split(['+', ' ', ',']).map(|m| m.trim().to_lowercase()).filter(|m| !m.is_empty()) {
        f |= match m.as_str() {
            "cmd" | "command" | "⌘" => CMD,
            "shift" | "⇧" => SHIFT,
            "opt" | "option" | "alt" | "⌥" => ALT,
            "ctrl" | "control" | "⌃" => CTRL,
            "win" | "windows" | "super" | "start" => WIN,
            "fn" => 0,
            other => return Err(format!("Unknown key {other}")),
        };
    }
    Ok(f)
}

// Keys have the numbers they have on a Mac, as the rest of Dive knows them. From 200 on are those a Mac does not have.
const LETTERS: &str = "asdfhgzxcv bqweryt123465=97-80]ou[ip lj'k;\\,/nm.";
const NAMED: [(&str, u16, u16); 38] = [
    ("return", 36, 0x0D), ("enter", 36, 0x0D), ("tab", 48, 0x09), ("space", 49, 0x20), ("backspace", 51, 0x08), ("escape", 53, 0x1B), ("esc", 53, 0x1B),
    ("left", 123, 0x25), ("right", 124, 0x27), ("down", 125, 0x28), ("up", 126, 0x26), ("delete", 117, 0x2E), ("del", 117, 0x2E), ("forwarddelete", 117, 0x2E),
    ("home", 115, 0x24), ("end", 119, 0x23), ("pageup", 116, 0x21), ("pagedown", 121, 0x22),
    ("f1", 122, 0x70), ("f2", 120, 0x71), ("f3", 99, 0x72), ("f4", 118, 0x73), ("f5", 96, 0x74), ("f6", 97, 0x75), ("f7", 98, 0x76), ("f8", 100, 0x77), ("f9", 101, 0x78), ("f10", 109, 0x79), ("f11", 103, 0x7A), ("f12", 111, 0x7B),
    ("insert", 200, 0x2D), ("printscreen", 201, 0x2C), ("menu", 202, 0x5D), ("win", 203, 0x5B), ("windows", 203, 0x5B), ("start", 203, 0x5B), ("capslock", 204, 0x14), ("pause", 205, 0x13),
];

pub fn key_name(code: u16) -> Option<String> {
    NAMED.iter().find(|n| n.1 == code).map(|n| n.0.to_string()).or(if code == 50 { Some("`".into()) } else { None }).or_else(|| LETTERS.chars().nth(code as usize).filter(|c| *c != ' ').map(String::from))
}

pub fn key_code(k: &str) -> Option<u16> {
    let mut one = k.chars();
    if let (Some(c), None) = (one.next(), one.next()) {
        return LETTERS.chars().position(|x| x == c && c != ' ').map(|i| i as u16).or(if c == '`' { Some(50) } else { None });
    }
    NAMED.iter().find(|n| n.0 == k).map(|n| n.1)
}

// What Windows calls the key, and Shift if this keyboard needs it for that sign.
fn vk(code: u16) -> (u16, u64) {
    if let Some(n) = NAMED.iter().find(|n| n.1 == code) {
        return (n.2, 0);
    }
    match code {
        55 | 59 => return (0xA2, 0),
        56 => return (0xA0, 0),
        58 => return (0xA4, 0),
        _ => {}
    }
    let c = if code == 50 { '`' } else { LETTERS.chars().nth(code as usize).unwrap_or(' ') };
    if c.is_ascii_alphanumeric() {
        return (c.to_ascii_uppercase() as u16, 0);
    }
    let at = unsafe { VkKeyScanW(c as u16) };
    if at == -1 { (0, 0) } else { (at as u16 & 0xFF, if at & 0x100 != 0 { SHIFT } else { 0 }) }
}

fn code_of(k: u16) -> u16 {
    if let Some(n) = NAMED.iter().find(|n| n.2 == k) {
        return n.1;
    }
    match k {
        0x30..=0x39 | 0x41..=0x5A => key_code(&(k as u8 as char).to_ascii_lowercase().to_string()).unwrap_or(u16::MAX),
        _ => {
            let c = char::from_u32(unsafe { MapVirtualKeyW(u32::from(k), windows::Win32::UI::Input::KeyboardAndMouse::MAPVK_VK_TO_CHAR) } & 0x7FFF).unwrap_or(' ');
            key_code(&c.to_ascii_lowercase().to_string()).unwrap_or(u16::MAX)
        }
    }
}

// The codes of keys that go down together, and the bits of those that change others.
fn together(keys: &str) -> Result<(Vec<u16>, u64), String> {
    let (mut codes, mut flags) = (Vec::new(), 0);
    for k in keys.split('+').map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()) {
        let held = mod_flags(&k).unwrap_or(0);
        flags |= held;
        codes.push(match held {
            CMD => 55,
            SHIFT => 56,
            ALT => 58,
            CTRL => 59,
            _ => key_code(&k).ok_or(format!("Unknown key {k}"))?,
        });
    }
    if codes.is_empty() { Err("Say which keys, like w or shift+w".into()) } else { Ok((codes, flags)) }
}

fn send(code: u16, down: bool) {
    post(&[key(vk(code).0, !down)]);
}

// Presses keys and leaves them down for the steps after this one, like W while looking around, or shift while clicking.
pub fn keep_down(keys: &str) -> Result<String, String> {
    let (codes, flags) = together(keys)?;
    can_control()?;
    let_go();
    give_way();
    static ROUND: AtomicU64 = AtomicU64::new(0);
    let round = ROUND.fetch_add(1, SeqCst) + 1;
    let last = codes[codes.len() - 1];
    *lock(&DOWN) = (round, codes.clone(), flags);
    codes.iter().for_each(|c| send(*c, true));
    std::thread::spawn(move || {
        let start = Instant::now();
        sleep(Duration::from_millis(400));
        while lock(&DOWN).0 == round {
            if start.elapsed() > DOWN_MOST || crate::mcp::taken_back() {
                let_go();
                return;
            }
            if !(55..=59).contains(&last) {
                send(last, true);
            }
            sleep(Duration::from_millis(40));
        }
    });
    Ok(format!("{keys} stays down until it is let go"))
}

// True if any was down.
pub fn let_go() -> bool {
    let (_, codes, _) = std::mem::take(&mut *lock(&DOWN));
    codes.iter().rev().for_each(|c| send(*c, false));
    !codes.is_empty()
}

// Holds keys down together, like "w" or "shift+w", as in a game.
pub fn hold_keys(keys: &str, secs: f64) -> Result<String, String> {
    let (codes, _) = together(keys)?;
    let last = codes[codes.len() - 1];
    can_control()?;
    give_way();
    codes.iter().for_each(|c| send(*c, true));
    // A key that is held also repeats, which is what moves a text cursor or deletes on.
    let (secs, mut gone) = (secs.clamp(0.05, 30.0), 0.0);
    while gone < secs {
        let part = if gone == 0.0 { 0.4f64 } else { 0.04 }.min(secs - gone);
        if !held(part) {
            break;
        }
        gone += part;
        if gone < secs && !(55..=59).contains(&last) {
            send(last, true);
        }
    }
    codes.iter().rev().for_each(|c| send(*c, false));
    if gone < secs {
        return Err("Stopped: the user stopped Dive".into());
    }
    Ok(format!("Held {keys} for {secs} s"))
}

// What a shortcut of a Mac is on Windows, where that is not the same key with Control.
const ELSE: [(&str, &str); 24] = [
    ("cmd+[", "alt+left"), ("cmd+]", "alt+right"), ("cmd+shift+z", "ctrl+y"), ("cmd+q", "alt+f4"), ("cmd+up", "ctrl+home"), ("cmd+down", "ctrl+end"), ("cmd+left", "home"), ("cmd+right", "end"),
    ("cmd+shift+up", "ctrl+shift+home"), ("cmd+shift+down", "ctrl+shift+end"), ("cmd+shift+left", "shift+home"), ("cmd+shift+right", "shift+end"), ("option+left", "ctrl+left"), ("option+right", "ctrl+right"),
    ("option+shift+left", "ctrl+shift+left"), ("option+shift+right", "ctrl+shift+right"), ("cmd+ctrl+f", "f11"), ("cmd+tab", "alt+tab"), ("cmd+space", "win+s"), ("cmd+shift+3", "win+printscreen"), ("cmd+shift+4", "win+shift+s"),
    ("cmd+shift+5", "win+shift+s"), ("cmd+ctrl+q", "win+l"), ("cmd+ctrl+space", "win+."),
];

// "cmd+shift+t" becomes the key's code and the held modifiers.
pub fn key_combo(keys: &str) -> Result<(u16, u64), String> {
    let parts: Vec<String> = keys.split('+').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect();
    let (key, mods) = parts.split_last().ok_or("Say which keys, like ctrl+t")?;
    let Some(code) = key_code(key) else {
        // "Task view" and the others Windows has a name for.
        return crate::desk::hotkey(keys).unwrap_or_else(|| Err(format!("Unknown key {key}")));
    };
    let held = mod_flags(&mods.join("+"))?;
    let other = ELSE.iter().find(|(mac, _)| mac.rsplit_once('+').is_some_and(|(m, k)| k == key && mod_flags(m) == Ok(held)));
    match other {
        Some((_, here)) => here.rsplit_once('+').map_or_else(|| Ok((key_code(here).unwrap_or(code), 0)), |(m, k)| Ok((key_code(k).unwrap_or(code), mod_flags(m)?))),
        None => Ok((code, held)),
    }
}

fn tap(code: u16, flags: u64) {
    let (k, shift) = vk(code);
    let flags = flags | shift;
    let mut first = holding(flags, false);
    first.push(key(k, false));
    post(&first);
    // A key by itself may be for a game, which only looks now and then.
    sleep(Duration::from_millis(if flags == 0 { 6 } else { 3 }));
    let mut then = vec![key(k, true)];
    then.extend(holding(flags, true));
    post(&then);
    sleep(Duration::from_millis(3));
}

pub fn type_text(text: &str) -> Result<String, String> {
    can_control()?;
    let front = || unsafe { GetForegroundWindow() };
    let (at, mut typed) = (os::owner(front()), 0);
    give_way();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            tap(36, 0);
        }
        for some in line.trim_end_matches('\r').chars().collect::<Vec<_>>().chunks(12) {
            let sign = |u: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: u, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, dwExtraInfo: MAGIC, ..Default::default() } } };
            let mut buf = [0u16; 2];
            let all: Vec<INPUT> = some.iter().flat_map(|c| c.encode_utf16(&mut buf).iter().flat_map(|u| [sign(*u, false), sign(*u, true)]).collect::<Vec<_>>()).collect();
            post(&all);
            typed += some.len();
            if some.len() == 12 {
                give_way();
                if crate::mcp::taken_back() {
                    return Err("Stopped typing".into());
                }
                if typed % 48 == 0 && os::owner(front()) != at {
                    return Err(format!("Stopped typing after {typed} characters: another app came to the front. Take a screenshot, then type the rest"));
                }
                sleep(Duration::from_millis(2));
            }
        }
    }
    Ok("Typed it".into())
}

pub fn press_keys(keys: &str, times: u64) -> Result<String, String> {
    let (code, flags) = key_combo(keys)?;
    if (code, flags) == (37, WIN) {
        // Windows takes this one from a real keyboard only.
        unsafe { windows::Win32::System::Shutdown::LockWorkStation() }.map_err(|e| e.message())?;
        return Ok("Locked the screen".into());
    }
    can_control()?;
    for _ in 0..times.clamp(1, 1000) {
        if crate::mcp::taken_back() {
            return Err("Stopped pressing".into());
        }
        give_way();
        tap(code, flags);
    }
    Ok(if times > 1 { format!("Pressed {keys} {times} times") } else { format!("Pressed {keys}") })
}

const UNICODE: u32 = 13;
const FILES: u32 = 15;
const BITMAP: u32 = 8;

// One program at a time may have the clipboard.
fn board<T>(f: impl FnOnce() -> Option<T>) -> Option<T> {
    unsafe {
        let t = Instant::now();
        while OpenClipboard(None).is_err() {
            if t.elapsed() > Duration::from_millis(600) {
                return None;
            }
            sleep(Duration::from_millis(4));
        }
        let r = f();
        let _ = CloseClipboard();
        r
    }
}

fn put(kind: u32, data: &[u8]) -> Option<()> {
    unsafe {
        let m = GlobalAlloc(GMEM_MOVEABLE, data.len()).ok()?;
        let to = GlobalLock(m);
        if to.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), to.cast(), data.len());
        let _ = GlobalUnlock(m);
        if SetClipboardData(kind, Some(HANDLE(m.0))).is_err() {
            let _ = GlobalFree(Some(m));
            return None;
        }
        Some(())
    }
}

fn kind(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) }
}

// How often something was copied on this PC; asking that reads nothing.
pub fn copies() -> isize {
    unsafe { GetClipboardSequenceNumber() as isize }
}

// The text that was copied last, unless the app it came from marked it as secret or as not to be kept.
pub fn copied() -> Option<String> {
    if crate::mcp::dry() {
        return None;
    }
    board(|| unsafe {
        let there = |k: u32| IsClipboardFormatAvailable(k).is_ok();
        let bytes = |k: u32| {
            let m = HGLOBAL(GetClipboardData(k).ok()?.0);
            let from = GlobalLock(m);
            if from.is_null() {
                return None;
            }
            let all = std::slice::from_raw_parts(from as *const u8, GlobalSize(m)).to_vec();
            let _ = GlobalUnlock(m);
            Some(all)
        };
        let not = |n: &str| Some(kind(n)).filter(|k| there(*k)).is_some_and(|k| bytes(k).is_none_or(|b| b.iter().all(|x| *x == 0)));
        if there(kind("ExcludeClipboardContentFromMonitorProcessing")) || there(kind("Clipboard Viewer Ignore")) || not("CanIncludeInClipboardHistory") {
            return None;
        }
        let all = bytes(UNICODE)?;
        Some(os::text(&all.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect::<Vec<_>>()).replace("\r\n", "\n"))
    })
}

pub fn copy(text: &str) -> Result<(), String> {
    if crate::mcp::dry() {
        return Ok(());
    }
    let text = text.replace('\0', "").replace("\r\n", "\n").replace('\n', "\r\n");
    let data: Vec<u8> = wide(&text).iter().flat_map(|u| u.to_le_bytes()).collect();
    board(|| unsafe { EmptyClipboard().ok().and_then(|()| put(UNICODE, &data)) }).ok_or("Windows would not take the text".into())
}

// Copies the file itself, to be pasted into a chat, a mail or a folder.
pub fn copy_file(path: &Path) -> Result<(), String> {
    if crate::mcp::dry() {
        return Ok(());
    }
    let head = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
    let mut data = unsafe { std::slice::from_raw_parts((&raw const head).cast::<u8>(), size_of::<DROPFILES>()) }.to_vec();
    data.extend(wide(&path.to_string_lossy()).into_iter().chain([0]).flat_map(u16::to_le_bytes));
    board(|| unsafe { EmptyClipboard().ok().and_then(|()| put(FILES, &data)) }).ok_or("Windows would not take the file".into())
}

// The picture itself, to be pasted into a document or a chat.
pub fn copy_picture(path: &Path) -> Result<(), String> {
    if crate::mcp::dry() {
        return Ok(());
    }
    let png = std::fs::read(path).map_err(|e| e.to_string())?;
    let p = Picture::from(&png).ok_or("That is not a picture")?;
    let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: p.w as i32, biHeight: p.h as i32, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut data = unsafe { std::slice::from_raw_parts((&raw const head).cast::<u8>(), size_of::<BITMAPINFOHEADER>()) }.to_vec();
    data.extend(p.px.chunks_exact(p.w * 4).rev().flat_map(|row| row.as_chunks::<4>().0).flat_map(|c| [c[2], c[1], c[0], c[3]]));
    board(|| unsafe {
        EmptyClipboard().ok()?;
        put(kind("PNG"), &png)?;
        put(BITMAP, &data)
    })
    .ok_or("Windows would not take the picture".into())
}

pub fn screenshots() -> PathBuf {
    os::known("screenshots").unwrap_or_else(|| home().join("Pictures\\Screenshots"))
}

pub fn may_see() -> Result<(), String> {
    Ok(())
}

// A part of the screens in their own pixels, without what Dive itself draws there.
pub fn capture([x, y, w, h]: [i32; 4], pointer: bool) -> Option<Picture> {
    os::ready();
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        let to = CreateCompatibleDC(Some(screen));
        let how = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let made = CreateDIBSection(Some(screen), &how, DIB_RGB_COLORS, &mut bits, None, 0).ok();
        let mut p = None;
        if let Some(b) = made {
            let old = SelectObject(to, b.into());
            if BitBlt(to, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT).is_ok() {
                if pointer {
                    draw_pointer(to, (x, y));
                }
                let _ = GdiFlush();
                let all = std::slice::from_raw_parts(bits as *const u8, w as usize * h as usize * 4);
                p = Some(Picture::bgr(w as usize, h as usize, all, w as usize * 4));
            }
            SelectObject(to, old);
            let _ = DeleteObject(b.into());
        }
        let _ = DeleteDC(to);
        ReleaseDC(None, screen);
        p
    }
}

pub fn draw_pointer(to: HDC, (x, y): (i32, i32)) {
    unsafe {
        let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut c).is_err() || c.flags != CURSOR_SHOWING {
            return;
        }
        let mut i = ICONINFO::default();
        if GetIconInfo(c.hCursor.into(), &mut i).is_ok() {
            let _ = DrawIconEx(to, c.ptScreenPos.x - i.xHotspot as i32 - x, c.ptScreenPos.y - i.yHotspot as i32 - y, c.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
            for b in [i.hbmColor, i.hbmMask] {
                let _ = DeleteObject(b.into());
            }
        }
    }
}

fn whole(pointer: bool) -> Result<Picture, String> {
    let size = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    capture([0, 0, size.0, size.1], pointer).and_then(crate::private::cover).ok_or("Could not see the screen".into())
}

fn saved(p: &Picture, name: String) -> Result<PathBuf, String> {
    let file = std::env::temp_dir().join(name);
    std::fs::write(&file, p.png().ok_or("Could not see the screen")?).map_err(|e| e.to_string())?;
    Ok(file)
}

// The pointer on a picture of the whole main screen.
pub fn put_pointer(p: &mut Picture) {
    const HALF: i32 = 80;
    unsafe {
        let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut c).is_err() || c.flags != CURSOR_SHOWING {
            return;
        }
        let (x, y) = (c.ptScreenPos.x.max(HALF) - HALF, c.ptScreenPos.y.max(HALF) - HALF);
        let (w, h) = ((p.w as i32 - x).min(HALF * 2), (p.h as i32 - y).min(HALF * 2));
        if w <= 0 || h <= 0 {
            return;
        }
        let to = CreateCompatibleDC(None);
        let how = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        if let Ok(b) = CreateDIBSection(None, &how, DIB_RGB_COLORS, &mut bits, None, 0) {
            let part = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (w * h) as usize);
            let at = |i: usize| ((y as usize + i / w as usize) * p.w + x as usize + i % w as usize) * 4;
            part.iter_mut().enumerate().for_each(|(i, d)| *d = [p.px[at(i) + 2], p.px[at(i) + 1], p.px[at(i)], 255]);
            let old = SelectObject(to, b.into());
            draw_pointer(to, (x, y));
            let _ = GdiFlush();
            let now = part.to_vec();
            now.iter().enumerate().for_each(|(i, d)| p.px[at(i)..at(i) + 3].copy_from_slice(&[d[2], d[1], d[0]]));
            SelectObject(to, old);
            let _ = DeleteObject(b.into());
        }
        let _ = DeleteDC(to);
    }
}

pub fn grab() -> Result<PathBuf, String> {
    os::ready();
    saved(&whole(false)?, format!("dive-look-{}.png", std::process::id()))
}

// A part of the screen, in points.
pub fn grab_area(a: [f64; 4]) -> Result<PathBuf, String> {
    if crate::private::areas().iter().any(|(p, _)| a[0] < p[0] + p[2] && p[0] < a[0] + a[2] && a[1] < p[1] + p[3] && p[1] < a[1] + a[3]) {
        return Err("The user keeps that private".into());
    }
    static TAKEN: AtomicU32 = AtomicU32::new(0);
    let k = os::factor();
    let p = capture(a.map(|v| (v * k).round() as i32), false).ok_or("Could not see the screen")?;
    saved(&p, format!("dive-spot-{}-{}.png", std::process::id(), TAKEN.fetch_add(1, SeqCst)))
}

// An ordinary window: its number, its app and its place on the screen, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Win {
    pub id: u32,
    pub pid: i32,
    pub at: [f64; 4],
}

// The ordinary windows on the screen, front to back; menus, the taskbar and Dive's own layers are not among them.
pub fn windows() -> Vec<Win> {
    listed(false)
}

// Also panels that float above the ordinary windows, and pop-ups.
pub fn all_windows() -> Vec<Win> {
    listed(true)
}

fn listed(floating: bool) -> Vec<Win> {
    let me = std::process::id();
    let front = unsafe { GetForegroundWindow() };
    os::shown().into_iter().filter(|t| t.hwnd == front || (floating || !os::pops(t.hwnd) && (!t.floating || !os::title(t.hwnd).is_empty())) && !(t.floating && t.pid == me)).map(|t| Win { id: os::number(t.hwnd), pid: t.pid as i32, at: os::points(t.at) }).filter(|w| w.at[2] > 30.0 && w.at[3] > 30.0).collect()
}

pub struct Named {
    pub pid: i32,
    pub app: String,
    pub title: String,
    pub at: [f64; 4],
}

// Everything that shows a window, menus and system questions too, with the names of its app and of the window itself.
pub fn named_windows() -> Vec<Named> {
    os::shown().into_iter().map(|t| Named { pid: t.pid as i32, app: os::name_of(t.pid), title: os::title(t.hwnd), at: os::points(t.at) }).collect()
}

// A question Windows itself puts on the screen, about permissions, passwords or safety, by the part of it that asks.
pub fn question() -> Option<Named> {
    const ASKERS: [&str; 7] = ["consent", "credentialuibroker", "smartscreen", "securityhealthhost", "securityhealthsystray", "lockapp", "pickerhost"];
    os::shown().into_iter().filter(|t| ASKERS.contains(&os::program(t.pid).as_str())).map(|t| Named { pid: t.pid as i32, app: os::name_of(t.pid), title: os::title(t.hwnd), at: os::points(t.at) }).find(|w| w.at[2] > 120.0 && w.at[3] > 80.0)
}

// The apps that have windows, also hidden and minimized ones, the ones in front first.
pub fn owners() -> Vec<(i32, String)> {
    let me = std::process::id();
    let mut all: Vec<(i32, String)> = Vec::new();
    for h in os::tops().into_iter().filter(|h| os::proper(*h)) {
        let p = os::owner(h);
        if p != me && all.iter().all(|a| a.0 != p as i32) {
            all.push((p as i32, os::name_of(p)));
        }
    }
    all.retain(|a| !a.1.is_empty());
    all
}

// The app that gets the keys.
pub fn front_app() -> Option<i32> {
    let h = unsafe { GetForegroundWindow() };
    Some(os::owner(h) as i32).filter(|p| *p > 0)
}

// Whether this app is in front.
pub fn is_front(app: &Path) -> bool {
    front_app().zip(os::app_at(app)).is_some_and(|(p, a)| os::runs(p as u32, &a) && os::proper(unsafe { GetForegroundWindow() }))
}

// The main screen without the taskbar, in points from the top left.
pub fn visible() -> (f64, f64, f64, f64) {
    os::ready();
    let mut r = windows::Win32::Foundation::RECT::default();
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), Default::default()) }.is_ok();
    let [x, y, w, h] = os::points(r);
    if ok && w > 100.0 { (x, y, w, h) } else { screen() }
}

// Also when it is hidden, minimized or on another desktop.
pub fn window_exists(id: u32) -> bool {
    unsafe { IsWindow(Some(os::hwnd(id))).as_bool() }
}

// How often keys were pressed, the mouse was clicked or dragged, and anything was scrolled, by the user or by Dive.
static KEYS: AtomicU64 = AtomicU64::new(0);
static CLICKS: AtomicU64 = AtomicU64::new(0);
static SCROLLS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq)]
pub struct Stirs {
    pub keys: u64,
    pub clicks: u64,
    pub scrolls: u64,
}

pub fn stirred() -> Stirs {
    Stirs { keys: KEYS.load(SeqCst), clicks: CLICKS.load(SeqCst), scrolls: SCROLLS.load(SeqCst) }
}

// The size of the pictures the AI sees.
pub fn shot() -> (u32, u32) {
    let (_, (w, h, _)) = display();
    (w, h)
}

pub fn about_screen() -> String {
    let ((w, h), (mx, my)) = (shot(), to_picture(pointer()));
    format!("The screen, {w}x{h} pixels. The mouse is at {mx},{my}. Use these pixels for click, drag, scroll and move_mouse.{}", crate::private::note())
}

// For when there is no feed: a picture of the main screen as JPEG, with a line saying its size and where the mouse is.
pub fn screenshot(faces: bool) -> Result<(Vec<u8>, String, Vec<CloseUp>), String> {
    os::ready();
    let p = whole(true)?;
    let (w, h) = shot();
    let data = p.sized(w as usize, h as usize).ok_or("Could not see the screen")?;
    let mut found = Vec::new();
    if faces {
        let raw = saved(&p, format!("dive-shot-{}.png", std::process::id()))?;
        found = close_ups(&raw, &std::env::temp_dir());
        let _ = std::fs::remove_file(&raw);
    }
    Ok((data, about_screen(), found))
}

// The few commands that would wipe the PC or need an administrator are refused outright; everything else is up to the AI and the user.
pub fn dangerous(command: &str) -> Option<String> {
    let l = command.to_lowercase().replace('/', "\\").replace("\\\\", "\\");
    let me = home().display().to_string().to_lowercase();
    let precious = |t: &str| {
        let t = t.trim_matches(['"', '\'', ',']).trim_end_matches("*.*").trim_end_matches('*');
        let t = if t.len() > 1 { t.trim_end_matches('\\') } else { t };
        let t = ["$env:userprofile", "%userprofile%", "${env:userprofile}", "$home", "${home}", "~"].iter().find_map(|h| t.strip_prefix(h).map(|r| format!("{me}{r}"))).unwrap_or_else(|| t.to_string());
        let drive = t.len() == 2 && t.ends_with(':');
        let system = ["", ".", "..", "\\", "$env:systemdrive", "%systemdrive%", "$env:windir", "%windir%", "$env:systemroot", "%systemroot%", "$env:programfiles", "%programfiles%", "$env:appdata", "%appdata%", "$env:localappdata", "%localappdata%"];
        let roots = ["users", "windows", "windows\\system32", "program files", "program files (x86)", "programdata"];
        let mine = ["appdata", "appdata\\local", "appdata\\roaming", "documents", "desktop", "downloads", "pictures", "music", "videos", "onedrive"];
        drive || system.contains(&t.as_str()) || t == me || roots.iter().any(|r| t.get(1..).is_some_and(|x| x == format!(":\\{r}"))) || mine.iter().any(|d| t == format!("{me}\\{d}"))
    };
    for part in l.split([';', '|', '&', '\n', '(', ')', '{', '}']) {
        let toks: Vec<&str> = part.split_whitespace().map(|t| t.trim_matches(['"', '\''])).collect();
        let at = |names: &[&str]| toks.iter().position(|t| names.contains(&t.rsplit('\\').next().unwrap_or(t).trim_end_matches(".exe")));
        if at(&["runas", "sudo", "gsudo"]).is_some() || part.contains("-verb") && part.contains("runas") {
            return Some("That needs an administrator, which Dive is not".into());
        }
        if let Some(i) = at(&["remove-item", "rm", "ri", "del", "erase", "rd", "rmdir", "icacls", "takeown", "clear-content"]) {
            let rest = &toks[i + 1..];
            // Naming the folder itself is enough for some of them.
            let deep = matches!(toks[i], "rd" | "rmdir" | "icacls" | "takeown") || rest.iter().any(|t| t.starts_with("-r") || *t == "\\s" || t.ends_with('*'));
            if deep && rest.iter().filter(|t| !t.starts_with('-') && !matches!(**t, "\\s" | "\\q" | "\\f")).any(|t| precious(t)) {
                return Some("Dive will not run that: it would wipe a whole folder like your home folder or the system".into());
            }
        }
        if at(&["format", "diskpart", "format-volume", "clear-disk", "initialize-disk", "remove-partition", "set-partition", "resize-partition", "cipher"]).is_some_and(|i| toks[i] != "cipher" || part.contains("\\w")) {
            return Some("Dive will not erase or partition disks".into());
        }
        if at(&["bcdedit", "bootrec", "vssadmin", "wbadmin", "reagentc", "set-mppreference", "disable-computerrestore"]).is_some() || at(&["reg", "remove-item", "remove-itemproperty"]).is_some() && ["hklm", "hkey_local_machine"].iter().any(|k| part.contains(k)) && (part.contains("delete") || part.contains("remove-")) {
            return Some("Dive will not run that: it changes disks or the system's protection".into());
        }
    }
    // A command that hides what it is.
    (l.contains("-encodedcommand") || l.contains(" -enc ") || l.contains("frombase64string") && (l.contains("iex") || l.contains("invoke-expression"))).then(|| "Dive will not run that".into())
}

// Windows' shell takes a third of a second to start, so one stands ready for the next command.
static SPARE: Mutex<Option<std::process::Child>> = Mutex::new(None);
const TAKES: &str = "$ProgressPreference='SilentlyContinue'; $OutputEncoding=[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); $dive=[IO.StreamReader]::new([Console]::OpenStandardInput(),[Text.UTF8Encoding]::new($false)).ReadToEnd(); $global:LASTEXITCODE=0; try { & ([ScriptBlock]::Create($dive)) | Out-String -Stream -Width 300; if (-not $? -or $LASTEXITCODE) { exit 1 } } catch { [Console]::Error.WriteLine($_.ToString()); exit 1 }";

pub fn shell_command() -> std::process::Command {
    let mut c = crate::engine::cmd("powershell");
    c.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", TAKES]).current_dir(home());
    c
}

pub fn shell(command: &str, secs: u64) -> Result<String, String> {
    if let Some(why) = dangerous(command) {
        return Err(why);
    }
    let text = shorten(&powershell(command, secs)?, 8000);
    Ok(if text.is_empty() { "Done, no output".into() } else { text })
}

// The same for what Dive itself asks: all of what it says.
pub fn powershell(command: &str, secs: u64) -> Result<String, String> {
    let ready = lock(&SPARE).take();
    std::thread::spawn(|| {
        let next = crate::engine::piped(shell_command()).ok();
        *lock(&SPARE) = next;
    });
    let limit = Duration::from_secs(secs.clamp(1, 300));
    let (ok, out, err) = match ready {
        Some(c) => crate::engine::run_child(c, Some(command), limit, &crate::engine::stopped),
        None => run_all(shell_command(), Some(command), limit),
    }
    .map_err(|e| format!("The command {e}"))?;
    let mut text = out.trim_end().replace("\r\n", "\n");
    if !err.trim().is_empty() {
        text = format!("{text}\n{}", err.trim_end().replace("\r\n", "\n")).trim().to_string();
    }
    if ok { Ok(text) } else { Err(if text.is_empty() { "The command failed".into() } else { shorten(&text, 8000) }) }
}

// So the first command does not wait either.
pub fn shell_ready() {
    let mut spare = lock(&SPARE);
    if spare.is_none() {
        *spare = crate::engine::piped(shell_command()).ok();
    }
}

pub fn applescript(_script: &str) -> Result<String, String> {
    Err("There is no AppleScript on Windows. Use the shell, which is PowerShell".into())
}

// Keeps the start and the end of long output, where the useful lines usually are.
fn shorten(t: &str, most: usize) -> String {
    if t.len() <= most {
        return t.to_string();
    }
    let cut = |i: usize| (0..=i).rev().find(|j| t.is_char_boundary(*j)).unwrap_or(0);
    let head = &t[..cut(most * 2 / 3)];
    let tail = &t[cut(t.len() - most / 3)..];
    format!("{head}\n… ({} characters left out) …\n{tail}", t.len() - head.len() - tail.len())
}

pub fn media(action: &str) -> Result<String, String> {
    os::ready();
    let verb = match action.trim().to_lowercase().as_str() {
        "play" => "play",
        "pause" => "pause",
        "playpause" | "toggle" => "playpause",
        "next" | "skip" => "next track",
        "previous" | "back" => "previous track",
        other => return Err(format!("Unknown media action {other}")),
    };
    let none = |_| "Nothing that plays music or video is open".to_string();
    let player = Players::RequestAsync().and_then(|r| r.join()).and_then(|p| p.GetCurrentSession()).map_err(none)?;
    let done = match verb {
        "play" => player.TryPlayAsync(),
        "pause" => player.TryPauseAsync(),
        "playpause" => player.TryTogglePlayPauseAsync(),
        "next track" => player.TrySkipNextAsync(),
        _ => player.TrySkipPreviousAsync(),
    }
    .and_then(|r| r.join())
    .map_err(|e| e.message())?;
    let id = player.SourceAppUserModelId().map(|i| i.to_string_lossy()).unwrap_or_default();
    let name = os::apps().into_iter().find(|a| a.id.eq_ignore_ascii_case(&id) || a.exe.as_ref().is_some_and(|e| e.file_name().is_some_and(|f| f.eq_ignore_ascii_case(&id)))).map_or(id, |a| a.name);
    if done { Ok(format!("{name}: {verb}")) } else { Err(format!("{name} does not take that right now")) }
}

// The flows of Power Automate, which comes with Windows 11.
pub fn shortcut(name: &str) -> Result<String, String> {
    let name = name.trim();
    let safe: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    os::launch(&format!("ms-powerautomate:/console/flow/run?workflowName={safe}"), None).map(|_| format!("Asked Power Automate to run {name}")).map_err(|_| "Power Automate is not on this PC".into())
}
