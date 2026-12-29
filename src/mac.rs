use crate::echo::code;
use crate::face::{CloseUp, close_ups, objc_autoreleasePoolPop, objc_autoreleasePoolPush, objc_getClass, objc_msgSend, sel_registerName};
use crate::engine::{cmd, home, run, run_all};
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering::SeqCst};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

const PANES: [(&str, &str); 31] = [
    ("general", "com.apple.systempreferences.GeneralSettings"),
    ("wifi", "com.apple.wifi-settings-extension"),
    ("network", "com.apple.Network-Settings.extension"),
    ("bluetooth", "com.apple.BluetoothSettings"),
    ("sound", "com.apple.Sound-Settings.extension"),
    ("displays", "com.apple.Displays-Settings.extension"),
    ("notifications", "com.apple.Notifications-Settings.extension"),
    ("focus", "com.apple.Focus-Settings.extension"),
    ("battery", "com.apple.Battery-Settings.extension"),
    ("keyboard", "com.apple.Keyboard-Settings.extension"),
    ("desktop", "com.apple.Desktop-Settings.extension"),
    ("accessibility", "com.apple.Accessibility-Settings.extension"),
    ("privacy", "com.apple.settings.PrivacySecurity.extension"),
    ("storage", "com.apple.settings.Storage"),
    ("appearance", "com.apple.Appearance-Settings.extension"),
    ("wallpaper", "com.apple.Wallpaper-Settings.extension"),
    ("mouse", "com.apple.Mouse-Settings.extension"),
    ("trackpad", "com.apple.Trackpad-Settings.extension"),
    ("control center", "com.apple.ControlCenter-Settings.extension"),
    ("lock screen", "com.apple.Lock-Screen-Settings.extension"),
    ("spotlight", "com.apple.Spotlight-Settings.extension"),
    ("siri", "com.apple.Siri-Settings.extension"),
    ("printers", "com.apple.Print-Scan-Settings.extension"),
    ("sharing", "com.apple.Sharing-Settings.extension"),
    ("software update", "com.apple.Software-Update-Settings.extension"),
    ("login items", "com.apple.LoginItems-Settings.extension"),
    ("time machine", "com.apple.Time-Machine-Settings.extension"),
    ("screen time", "com.apple.Screen-Time-Settings.extension"),
    ("users", "com.apple.Users-Groups-Settings.extension"),
    ("date and time", "com.apple.Date-Time-Settings.extension"),
    ("language", "com.apple.Localization-Settings.extension"),
];
const RUNS: [&str; 22] = [
    "command", "sh", "bash", "zsh", "tool", "terminal", "scpt", "scptd", "applescript", "workflow", "action", "pkg", "mpkg", "dmg", "app", "jar", "py", "rb", "pl", "js", "exe", "bin",
];
const ACCESS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
const SCREEN: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

pub fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

pub fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

pub fn apps() -> Vec<(String, PathBuf)> {
    let h = home();
    let mut dirs: Vec<PathBuf> = ["/Applications", "/Applications/Utilities", "/System/Applications", "/System/Applications/Utilities", "/System/Library/CoreServices"].iter().map(PathBuf::from).collect();
    dirs.push(h.join("Applications"));
    let mut out = Vec::new();
    let add = |dir: &Path, deeper: bool, out: &mut Vec<(String, PathBuf)>| {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(n) = name.strip_suffix(".app") {
                out.push((n.to_string(), p));
            } else if deeper
                && p.is_dir()
                && let Ok(inner) = std::fs::read_dir(&p)
            {
                for f in inner.flatten() {
                    let fname = f.file_name().to_string_lossy().to_string();
                    if let Some(n) = fname.strip_suffix(".app") {
                        out.push((n.to_string(), f.path()));
                    }
                }
            }
        }
    };
    for d in &dirs {
        add(d, d.as_os_str() == "/Applications", &mut out);
    }
    out
}

pub fn find_app_in(list: &[(String, PathBuf)], want: &str) -> Option<(String, PathBuf)> {
    let w = norm(want.trim().trim_end_matches(".app"));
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

pub fn find_app(want: &str) -> Option<(String, PathBuf)> {
    find_app_in(&apps(), want)
}

fn osa(script: &str) -> Result<String, String> {
    let mut c = cmd("osascript");
    c.arg("-e").arg(script);
    run(c, None, Duration::from_secs(15)).map(|s| s.trim().to_string())
}

// Where the Calendar app puts a new event.
pub fn own_calendar() -> Option<String> {
    let mut c = cmd("defaults");
    c.args(["read", "com.apple.iCal", "defaultCalendarID"]);
    run(c, None, Duration::from_secs(1)).ok().map(|id| id.trim().to_string()).filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

pub fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn open_args(args: &[&str]) -> Result<(), String> {
    let mut c = cmd("open");
    c.args(args);
    run(c, None, Duration::from_secs(20)).map(|_| ())
}

pub fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None if p == "~" => home(),
        None => PathBuf::from(p),
    }
}

pub fn open_app(name: &str) -> Result<String, String> {
    match find_app(name) {
        Some((n, p)) => open_args(&["-a", &p.to_string_lossy()]).map(|_| format!("Opened {n}")),
        None => Err(format!("There is no app called {name} on this Mac")),
    }
}

// The browser that web pages open in on this Mac.
pub fn browser() -> Option<(String, PathBuf)> {
    let path = unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let get: unsafe extern "C" fn(Cf, Cf) -> Cf = std::mem::transmute(raw);
        let with: unsafe extern "C" fn(Cf, Cf, Cf) -> Cf = std::mem::transmute(raw);
        let utf8: unsafe extern "C" fn(Cf, Cf) -> *const std::ffi::c_char = std::mem::transmute(raw);
        let pool = objc_autoreleasePoolPush();
        let sel = |n: &std::ffi::CStr| sel_registerName(n.as_ptr());
        let page = with(objc_getClass(c"NSString".as_ptr()), sel(c"stringWithUTF8String:"), c"https://example.com".as_ptr() as Cf);
        let url = with(objc_getClass(c"NSURL".as_ptr()), sel(c"URLWithString:"), page);
        let space = get(objc_getClass(c"NSWorkspace".as_ptr()), sel(c"sharedWorkspace"));
        let text = utf8(get(with(space, sel(c"URLForApplicationToOpenURL:"), url), sel(c"path")), sel(c"UTF8String"));
        let path = (!text.is_null()).then(|| PathBuf::from(std::ffi::CStr::from_ptr(text).to_string_lossy().into_owned()));
        objc_autoreleasePoolPop(pool);
        path
    }?;
    Some((path.file_stem()?.to_string_lossy().into_owned(), path))
}

pub fn open_in(url: &str, app: Option<&str>) -> Result<String, String> {
    let (n, p) = match app {
        Some(a) => find_app(a).ok_or(format!("There is no app called {a}"))?,
        None => browser().ok_or("This Mac has no browser")?,
    };
    open_args(&["-a", &p.to_string_lossy(), url]).map(|_| format!("Opened {url} in {n}"))
}

pub fn open_path(path: &str, app: Option<&str>) -> Result<String, String> {
    let full = expand(path.trim());
    if !full.is_absolute() {
        return Err("A path must start with / or ~/".into());
    }
    let meta = std::fs::metadata(&full).map_err(|_| format!("{} does not exist", full.display()))?;
    let ext = full.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let runs = RUNS.contains(&ext.as_str()) || (meta.is_file() && ext.is_empty() && {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    });
    if runs {
        return Err("That file would run a program, so Dive does not open it".into());
    }
    let shown = full.to_string_lossy().to_string();
    let short = full.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| shown.clone());
    match app {
        Some(a) => {
            let (n, p) = find_app(a).ok_or(format!("There is no app called {a}"))?;
            open_args(&["-a", &p.to_string_lossy(), &shown]).map(|_| format!("Opened {short} in {n}"))
        }
        None => open_args(&[&shown]).map(|_| format!("Opened {short}")),
    }
}

// "Wi-Fi", "display" and "notification" are pages too.
pub fn pane(name: &str) -> Option<&'static str> {
    let bare = |t: &str| norm(t).trim_end_matches('s').to_string();
    PANES.iter().map(|(k, _)| *k).find(|k| bare(k) == bare(name))
}

pub fn settings(name: &str) -> Result<String, String> {
    let k = pane(name).ok_or(format!("Known settings: {}", PANES.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")))?;
    let id = PANES.iter().find(|(n, _)| *n == k).map_or("", |(_, id)| *id);
    open_args(&[&format!("x-apple.systempreferences:{id}")]).map(|_| format!("Opened {k} settings"))
}

pub fn quit_app(name: &str) -> Result<String, String> {
    let (n, p) = find_app(name).ok_or(format!("There is no app called {name}"))?;
    let mut c = cmd("pgrep");
    // The oldest is the app itself; what it started may stay a little longer.
    c.args(["-o", "-f"]).arg(format!("{}/Contents/MacOS/", p.display()));
    let Ok(pid) = run(c, None, Duration::from_secs(5)) else { return Ok(format!("{n} is not open")) };
    let open = || {
        let mut c = cmd("kill");
        c.args(["-0", pid.trim()]);
        run(c, None, Duration::from_secs(2)).is_ok()
    };
    // An app that first asks to save something kept Dive waiting for 15 seconds.
    osa(&format!("ignoring application responses\nquit app {}\nend ignoring", quote(&n)))?;
    let asked = Instant::now();
    while open() {
        if asked.elapsed() > QUITS {
            return Ok(format!("Asked {n} to quit, but it is still open, maybe with a question of its own"));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(format!("Quit {n}"))
}

const QUITS: Duration = Duration::from_millis(2500);

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(object: u32, what: *const [u32; 3], n: u32, extra: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
    fn AudioObjectSetPropertyData(object: u32, what: *const [u32; 3], n: u32, extra: *const c_void, size: u32, data: *const c_void) -> i32;
}

// Reads a setting of the sound, or changes it. AppleScript takes a fifth of a second for the same.
fn sound<T: Copy + Default>(object: u32, what: &[u8; 4], of: &[u8; 4], to: Option<T>) -> Result<T, String> {
    let (what, none) = ([code(what), code(of), 0], std::ptr::null());
    let (mut v, mut size) = (to.unwrap_or_default(), size_of::<T>() as u32);
    let err = unsafe {
        match to {
            Some(_) => AudioObjectSetPropertyData(object, &what, 0, none, size, (&raw const v).cast()),
            None => AudioObjectGetPropertyData(object, &what, 0, none, &mut size, (&raw mut v).cast()),
        }
    };
    if err == 0 { Ok(v) } else { Err("The speakers in use do not let Dive change their volume".into()) }
}

pub fn volume(level: Option<i64>, by: Option<i64>, mute: Option<bool>) -> Result<String, String> {
    let speakers: u32 = sound(1, b"dOut", b"glob", None)?;
    let loud = |to: Option<f32>| sound(speakers, b"vmvc", b"outp", to);
    let quiet = |on: bool| sound(speakers, b"mute", b"outp", Some(u32::from(on)));
    if let Some(m) = mute {
        // Some headphones have no switch of their own for it.
        quiet(m).map(drop).or_else(|_| osa(if m { "set volume with output muted" } else { "set volume without output muted" }).map(drop))?;
        if level.or(by).is_none() {
            return Ok(if m { "Muted the sound".into() } else { "Unmuted the sound".into() });
        }
    }
    let l = match (level, by) {
        (Some(l), _) => l,
        (None, Some(by)) => (loud(None)? * 100.0).round() as i64 + by,
        _ => return Err("Give a level from 0 to 100, by, or mute".into()),
    }
    .clamp(0, 100);
    loud(Some(l as f32 / 100.0))?;
    if level.is_none() && by > Some(0) {
        let _ = quiet(false);
    }
    Ok(format!("Volume set to {l}"))
}

fn accessibility_error(e: String) -> String {
    // Others look alike: a calendar that cannot be written to is -10025.
    if !AXIsProcessTrusted() && ["not allowed", "(1002)", "(-1719)", "(-25211)"].iter().any(|k| e.contains(k)) {
        let _ = open_args(&[ACCESS]);
        NEED_ACCESS.into()
    } else {
        e
    }
}

const NEED_ACCESS: &str = "Dive needs Accessibility permission to click and type. Turn Dive on in the settings window that just opened, then try again";
const NEED_SCREEN: &str = "Dive needs Screen Recording permission to see the screen. Turn Dive on in the settings window that just opened, then quit and reopen Dive";

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    origin: Point,
    size: Point,
}

type Cf = *mut c_void;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, window: u32) -> Cf;
    safe fn CGMainDisplayID() -> u32;
    safe fn CGDisplayBounds(display: u32) -> Rect;
    fn CGEventCreate(source: Cf) -> Cf;
    fn CGEventGetLocation(event: Cf) -> Point;
    fn CGEventCreateMouseEvent(source: Cf, kind: u32, at: Point, button: u32) -> Cf;
    fn CGEventCreateKeyboardEvent(source: Cf, key: u16, down: bool) -> Cf;
    fn CGEventKeyboardSetUnicodeString(event: Cf, len: usize, text: *const u16);
    fn CGEventCreateScrollWheelEvent2(source: Cf, units: u32, count: u32, y: i32, x: i32, z: i32) -> Cf;
    fn CGEventSetIntegerValueField(event: Cf, field: u32, value: i64);
    fn CGEventSetFlags(event: Cf, flags: u64);
    fn CGEventGetFlags(event: Cf) -> u64;
    safe fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventPost(tap: u32, event: Cf);
    fn CGEventGetIntegerValueField(event: Cf, field: u32) -> i64;
    safe fn CGPreflightScreenCaptureAccess() -> bool;
    safe fn CGRequestScreenCaptureAccess() -> bool;
    safe fn CGPreflightListenEventAccess() -> bool;
    safe fn CGWarpMouseCursorPosition(to: Point) -> i32;
    safe fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
    safe fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, callback: extern "C" fn(Cf, u32, Cf, Cf) -> Cf, info: Cf) -> Cf;
    fn CGEventTapEnable(tap: Cf, on: bool);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(r: Cf);
    fn CFMachPortCreateRunLoopSource(allocator: Cf, port: Cf, order: isize) -> Cf;
    fn CFRunLoopGetCurrent() -> Cf;
    fn CFRunLoopAddSource(rl: Cf, source: Cf, mode: Cf);
    fn CFRunLoopRun();
    static kCFRunLoopCommonModes: Cf;
    static kCFBooleanTrue: Cf;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFDictionaryCreate(allocator: Cf, keys: *const Cf, values: *const Cf, count: isize, on_keys: *const c_void, on_values: *const c_void) -> Cf;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    safe fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: Cf) -> bool;
    static kAXTrustedCheckOptionPrompt: Cf;
}

// Every event Dive sends carries this, so the app can tell Dive's own clicks and keys from the user's.
const MAGIC: i64 = 0x4449_5645;
const USER_DATA: u32 = 42;

// Command, Shift, Option and Control, and the bits that say on which side of the keyboard.
const HELD: u64 = 0x1E_0000;
const SIDES: u64 = 0x207F;

// Whether the user holds one of them, as in the middle of a shortcut.
pub fn keys_held() -> bool {
    CGEventSourceFlagsState(1) & HELD & !kept_down() != 0
}

// Keys that stay down while other steps are done, until they are let go: their codes, and the bits of those that change others.
static DOWN: std::sync::Mutex<(u64, Vec<u16>, u64)> = std::sync::Mutex::new((0, Vec::new(), 0));
// Nothing stays down longer, whatever goes wrong.
const DOWN_MOST: Duration = Duration::from_secs(30);

fn kept_down() -> u64 {
    crate::engine::lock(&DOWN).2
}

// Gives way while the user is in the middle of a shortcut or a drag; a key that seems stuck is not waited for forever.
fn give_way() {
    let t = std::time::Instant::now();
    while (keys_held() || button_held()) && t.elapsed() < Duration::from_secs(5) && !crate::mcp::taken_back() {
        sleep(Duration::from_millis(20));
    }
}

fn post(e: Cf, flags: u64) {
    if e.is_null() {
        return;
    }
    unsafe {
        // A new event starts with the keys the user holds at that moment: typing over their Command would become shortcuts.
        CGEventSetFlags(e, CGEventGetFlags(e) & !(HELD | SIDES) | flags | kept_down());
        CGEventSetIntegerValueField(e, USER_DATA, MAGIC);
        CGEventPost(0, e);
        CFRelease(e);
    }
}

// Whether this app may see the screen and click and type.
pub fn access() -> (bool, bool) {
    (CGPreflightScreenCaptureAccess(), AXIsProcessTrusted())
}

// Asking is what puts Dive in the Accessibility list; opening the page alone leaves the user nothing to switch on.
fn ask_for_control() {
    unsafe {
        let (k, v) = ([kAXTrustedCheckOptionPrompt], [kCFBooleanTrue]);
        let d = CFDictionaryCreate(std::ptr::null_mut(), k.as_ptr(), v.as_ptr(), 1, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks);
        AXIsProcessTrustedWithOptions(d);
        CFRelease(d);
    }
    let _ = open_args(&[ACCESS]);
}

pub fn allow(what: &str) {
    if what == "screen" {
        CGRequestScreenCaptureAccess();
        let _ = open_args(&[SCREEN]);
    } else if what == "mic" {
        let _ = open_args(&["x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"]);
    } else {
        ask_for_control();
    }
}

pub fn can_control() -> Result<(), String> {
    if std::env::var_os("DIVE_DRY_RUN").is_some() || AXIsProcessTrusted() {
        return Ok(());
    }
    ask_for_control();
    Err(NEED_ACCESS.into())
}

// Screenshots are at most this wide, which keeps them quick for the AI to read; clicks use the same pixels.
pub const SHOT_W: f64 = 1280.0;

// A screen of w x h points becomes a picture of (width, height) pixels, each pixel `points` points wide.
pub fn shot_size(w: f64, h: f64) -> (u32, u32, f64) {
    let width = w.clamp(1.0, SHOT_W).round();
    let points = w / width;
    (width as u32, (h / points).round().max(1.0) as u32, points)
}

fn display() -> (Point, (u32, u32, f64)) {
    let r = CGDisplayBounds(CGMainDisplayID());
    (r.origin, shot_size(r.size.x, r.size.y))
}

// The main screen's place and size, in points.
pub fn screen() -> (f64, f64, f64, f64) {
    let r = CGDisplayBounds(CGMainDisplayID());
    (r.origin.x, r.origin.y, r.size.x, r.size.y)
}

// Screen points per screenshot pixel.
pub fn scale() -> f64 {
    display().1.2
}

pub fn to_points(x: f64, y: f64) -> (f64, f64) {
    let p = to_screen(x, y);
    (p.x, p.y)
}

pub fn pointer() -> (f64, f64) {
    let p = mouse_now();
    (p.x, p.y)
}

fn to_screen(x: f64, y: f64) -> Point {
    let (o, (w, h, k)) = display();
    Point { x: o.x + x.clamp(0.0, w as f64 - 1.0) * k, y: o.y + y.clamp(0.0, h as f64 - 1.0) * k }
}

fn mouse_now() -> Point {
    unsafe {
        let e = CGEventCreate(std::ptr::null_mut());
        if e.is_null() {
            return Point { x: 0.0, y: 0.0 };
        }
        let p = CGEventGetLocation(e);
        CFRelease(e);
        p
    }
}

// Where the mouse is, in the pixels of the pictures the AI sees.
pub fn mouse_seen() -> (i64, i64) {
    to_picture(pointer())
}

pub fn to_picture((x, y): (f64, f64)) -> (i64, i64) {
    let (o, (_, _, k)) = display();
    (((x - o.x) / k).round() as i64, ((y - o.y) / k).round() as i64)
}

fn mouse(kind: u32, at: Point, button: u32, clicks: i64, flags: u64) {
    unsafe {
        let e = CGEventCreateMouseEvent(std::ptr::null_mut(), kind, at, button);
        if !e.is_null() && clicks > 0 {
            CGEventSetIntegerValueField(e, 1, clicks);
        }
        post(e, flags);
    }
}

const MOVED: u32 = 5;

// Dive borrows the user's pointer only for the instant of a click, then gives it back where it was.
fn give_back(p: Point) {
    CGWarpMouseCursorPosition(p);
    CGAssociateMouseAndMouseCursorPosition(1);
}

static LAST_INPUT: AtomicU64 = AtomicU64::new(0);
static ACTING_UNTIL: AtomicU64 = AtomicU64::new(0);
static ESC_AT: AtomicU64 = AtomicU64::new(0);
static ON_ESC: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static TAP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

// When the user last moved, clicked, scrolled or typed, in ms since 1970; 0 if that can't be seen.
pub fn last_input() -> u64 {
    LAST_INPUT.load(SeqCst)
}

pub fn button_held() -> bool {
    CGEventSourceButtonState(1, 0) || CGEventSourceButtonState(1, 1)
}

// While Dive's own action runs, what happens is Dive's, even if its events lose their mark on the way.
pub fn acting(on: bool) {
    crate::field::lend(on);
    ACTING_UNTIL.store(if on { crate::engine::now() + 5000 } else { 0 }, SeqCst);
}

extern "C" fn heard(_proxy: Cf, kind: u32, e: Cf, _info: Cf) -> Cf {
    // The system turns a watcher off if it is slow or when the user types a password; it is turned straight back on.
    if kind >= 0xFFFF_FFFE {
        let t = TAP.load(SeqCst);
        if !t.is_null() {
            unsafe { CGEventTapEnable(t, true) };
        }
        return e;
    }
    match kind {
        5 => {}
        10 | 12 => drop(KEYS.fetch_add(1, SeqCst)),
        22 => drop(SCROLLS.fetch_add(1, SeqCst)),
        _ => drop(CLICKS.fetch_add(1, SeqCst)),
    }
    if e.is_null() || unsafe { CGEventGetIntegerValueField(e, USER_DATA) } == MAGIC {
        return e;
    }
    let t = crate::engine::now();
    if t >= ACTING_UNTIL.load(SeqCst) {
        LAST_INPUT.store(t, SeqCst);
        let at = unsafe { CGEventGetLocation(e) };
        crate::learn::touch(kind, (at.x, at.y), unsafe { CGEventGetIntegerValueField(e, 9) }, unsafe { CGEventGetFlags(e) });
    }
    // Escape twice within a second stops what Dive is doing.
    if kind == 10 && unsafe { CGEventGetIntegerValueField(e, 9) } == 53 && unsafe { CGEventGetIntegerValueField(e, 8) } == 0 && t.saturating_sub(ESC_AT.swap(t, SeqCst)) < 1000 {
        ESC_AT.store(0, SeqCst);
        if let Some(f) = ON_ESC.get() {
            std::thread::spawn(f);
        }
    }
    e
}

// Watches the user's mouse and keyboard without changing anything, once Dive is allowed to: it never asks on its own.
pub fn watch(on_esc: Box<dyn Fn() + Send + Sync>, say: impl Fn(&str)) {
    let _ = ON_ESC.set(on_esc);
    let mut failed = false;
    let mask = [1u64, 2, 3, 4, 5, 6, 7, 10, 12, 22, 25, 26, 27].iter().fold(0u64, |m, t| m | 1 << t);
    loop {
        if AXIsProcessTrusted() || CGPreflightListenEventAccess() {
            unsafe {
                let tap = CGEventTapCreate(1, 0, 1, mask, heard, std::ptr::null_mut());
                if !tap.is_null() {
                    TAP.store(tap, SeqCst);
                    let src = CFMachPortCreateRunLoopSource(std::ptr::null_mut(), tap, 0);
                    CFRunLoopAddSource(CFRunLoopGetCurrent(), src, kCFRunLoopCommonModes);
                    CGEventTapEnable(tap, true);
                    say("Watching for your hands on the mouse and keyboard, and for Esc Esc");
                    CFRunLoopRun();
                } else if !std::mem::replace(&mut failed, true) {
                    say("macOS won't let Dive see when you use the mouse and keyboard yet");
                }
            }
        }
        sleep(Duration::from_secs(5));
    }
}

// Games that keep the pointer in the middle only look at how far it went, not at where it is.
fn went(kind: u32, at: Point, (x, y): (f64, f64), button: u32, flags: u64) {
    unsafe {
        let e = CGEventCreateMouseEvent(std::ptr::null_mut(), kind, at, button);
        if !e.is_null() {
            CGEventSetIntegerValueField(e, 4, x.round() as i64);
            CGEventSetIntegerValueField(e, 5, y.round() as i64);
        }
        post(e, flags);
    }
}

fn glide(from: Point, to: Point, kind: u32, button: u32, flags: u64) {
    let steps = ((to.x - from.x).hypot(to.y - from.y) / 40.0).ceil().clamp(1.0, 25.0) as u32;
    for i in 1..=steps {
        let (t, by) = (i as f64 / steps as f64, ((to.x - from.x) / steps as f64, (to.y - from.y) / steps as f64));
        went(kind, Point { x: from.x + (to.x - from.x) * t, y: from.y + (to.y - from.y) * t }, by, button, flags);
        // Only what is being dragged along has to keep up.
        sleep(Duration::from_millis(if button == 0 && kind != MOVED { 5 } else { 2 }));
    }
}

// False if "stop" came before that long was over.
fn held(secs: f64) -> bool {
    let end = std::time::Instant::now() + Duration::from_secs_f64(secs.clamp(0.0, 30.0));
    while std::time::Instant::now() < end {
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

// The same at a point of the screen instead of a pixel of the picture.
pub fn click_at((x, y): (f64, f64), button: &str, clicks: i64, keys: &str, hold: f64) -> Result<&'static str, String> {
    let (down, up, b) = match button {
        "right" => (3, 4, 1),
        "middle" => (25, 26, 2),
        _ => (1, 2, 0),
    };
    let flags = mod_flags(keys)?;
    can_control()?;
    let (at, back) = (Point { x, y }, mouse_now());
    mouse(MOVED, at, 0, 0, 0);
    // One picture of a screen that shows 60 a second.
    sleep(Duration::from_millis(17));
    // What the click before this one opened may come at any moment.
    if crate::ax::covered((x, y)) {
        give_back(back);
        return Err(COVERED.into());
    }
    let n = clicks.clamp(1, 3);
    for i in 1..=n {
        // "Stop" may have come while the pointer was on its way.
        if crate::mcp::taken_back() {
            give_back(back);
            return Err("Stopped: the user stopped Dive".into());
        }
        mouse(down, at, b, i, flags);
        sleep(Duration::from_millis(8));
        held(hold);
        mouse(up, at, b, i, flags);
        sleep(Duration::from_millis(10));
    }
    give_back(back);
    Ok(match (button, n) {
        ("right", _) => "Right-clicked",
        (_, 2) => "Double-clicked",
        (_, 3) => "Triple-clicked",
        _ => "Clicked",
    })
}

pub fn move_mouse(x: f64, y: f64) -> Result<String, String> {
    can_control()?;
    glide(mouse_now(), to_screen(x, y), MOVED, 0, 0);
    Ok(format!("Moved the mouse to {x:.0},{y:.0}"))
}

pub fn look_around(x: f64, y: f64) -> Result<String, String> {
    can_control()?;
    let (at, steps) = (mouse_now(), (x.hypot(y) / 20.0).ceil().clamp(1.0, 200.0));
    for _ in 0..steps as u32 {
        if crate::mcp::taken_back() {
            break;
        }
        went(MOVED, at, (x / steps, y / steps), 0, 0);
        sleep(Duration::from_millis(4));
    }
    Ok(format!("Moved the mouse by {x:.0},{y:.0}"))
}

// Along these points of the picture, with the button down all the way.
pub fn drag(line: &[(f64, f64)], button: &str, keys: &str) -> Result<String, String> {
    let (down, up, along, b) = match button {
        "right" => (3, 4, 7, 1),
        "middle" => (25, 26, 27, 2),
        _ => (1, 2, 6, 0),
    };
    let flags = mod_flags(keys)?;
    let (first, last) = line.first().zip(line.last()).ok_or("Drag from where to where?")?;
    can_control()?;
    let (mut at, back) = (to_screen(first.0, first.1), mouse_now());
    mouse(MOVED, at, 0, 0, 0);
    sleep(Duration::from_millis(17));
    if crate::ax::covered((at.x, at.y)) {
        give_back(back);
        return Err(COVERED.replace("clicked", "dragged"));
    }
    mouse(down, at, b, 1, flags);
    // Picking something up takes a moment. A pen does not, and turning a view only a picture or two.
    let rest = Duration::from_millis(if line.len() > 2 { 8 } else if b == 0 { 50 } else { 17 });
    sleep(rest);
    let mut whole = true;
    for (x, y) in &line[1..] {
        whole = !crate::mcp::taken_back();
        if !whole {
            break;
        }
        let to = to_screen(*x, *y);
        glide(at, to, along, b, flags);
        at = to;
    }
    sleep(rest);
    mouse(up, at, b, 1, flags);
    sleep(Duration::from_millis(10));
    give_back(back);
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
        mouse(MOVED, to_screen(x, y), 0, 0, 0);
        sleep(Duration::from_millis(17));
    }
    // One step is about a mouse-wheel notch; sent as several small moves so pages scroll smoothly instead of jumping.
    let steps = down.abs().max(right.abs()).clamp(1, 40);
    for _ in 0..steps {
        if crate::mcp::taken_back() {
            break;
        }
        let (dy, dx) = (-(down.signum() * 40) as i32, -(right.signum() * 40) as i32);
        unsafe { post(CGEventCreateScrollWheelEvent2(std::ptr::null_mut(), 0, 2, if down != 0 { dy } else { 0 }, if right != 0 { dx } else { 0 }, 0), 0) };
        sleep(Duration::from_millis((100 / steps as u64).clamp(2, 8)));
    }
    if let Some(b) = back {
        sleep(Duration::from_millis(17));
        give_back(b);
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
            "cmd" | "command" | "⌘" => 0x10_0000,
            "shift" | "⇧" => 0x2_0000,
            "opt" | "option" | "alt" | "⌥" => 0x8_0000,
            "ctrl" | "control" | "⌃" => 0x4_0000,
            "fn" => 0x80_0000,
            other => return Err(format!("Unknown key {other}")),
        };
    }
    Ok(f)
}

const LETTERS: &str = "asdfhgzxcv bqweryt123465=97-80]ou[ip lj'k;\\,/nm.";

pub fn key_name(code: u16) -> Option<String> {
    const NAMED: [&str; 28] = ["return", "tab", "space", "delete", "escape", "left", "right", "down", "up", "forwarddelete", "home", "end", "pageup", "pagedown", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "`", "enter"];
    NAMED.iter().find(|n| key_code(n) == Some(code)).map(|n| n.to_string()).or_else(|| LETTERS.chars().nth(code as usize).filter(|c| *c != ' ').map(String::from))
}

pub fn key_code(k: &str) -> Option<u16> {
    let mut one = k.chars();
    if let (Some(c), None) = (one.next(), one.next()) {
        return LETTERS.chars().position(|x| x == c && c != ' ').map(|i| i as u16).or(if c == '`' { Some(50) } else { None });
    }
    Some(match k {
        "return" | "enter" => 36,
        "tab" => 48,
        "space" => 49,
        "delete" | "backspace" => 51,
        "escape" | "esc" => 53,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        "forwarddelete" => 117,
        "home" => 115,
        "end" => 119,
        "pageup" => 116,
        "pagedown" => 121,
        "f1" => 122,
        "f2" => 120,
        "f3" => 99,
        "f4" => 118,
        "f5" => 96,
        "f6" => 97,
        "f7" => 98,
        "f8" => 100,
        "f9" => 101,
        "f10" => 109,
        "f11" => 103,
        "f12" => 111,
        _ => return None,
    })
}

// The codes of keys that go down together, and the bits of those that change others.
fn together(keys: &str) -> Result<(Vec<u16>, u64), String> {
    let (mut codes, mut flags) = (Vec::new(), 0);
    for k in keys.split('+').map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()) {
        let held = mod_flags(&k).unwrap_or(0);
        flags |= held;
        codes.push(match held {
            0x10_0000 => 55,
            0x2_0000 => 56,
            0x8_0000 => 58,
            0x4_0000 => 59,
            _ => key_code(&k).ok_or(format!("Unknown key {k}"))?,
        });
    }
    if codes.is_empty() { Err("Say which keys, like w or shift+w".into()) } else { Ok((codes, flags)) }
}

fn send(code: u16, down: bool, again: i64, flags: u64) {
    unsafe {
        let e = CGEventCreateKeyboardEvent(std::ptr::null_mut(), code, down);
        if !e.is_null() {
            CGEventSetIntegerValueField(e, 8, again);
        }
        post(e, flags);
    }
}

// Presses keys and leaves them down for the steps after this one, like W while looking around, or shift while clicking.
pub fn keep_down(keys: &str) -> Result<String, String> {
    let (codes, flags) = together(keys)?;
    can_control()?;
    let_go();
    give_way();
    static ROUND: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let round = ROUND.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let last = codes[codes.len() - 1];
    *crate::engine::lock(&DOWN) = (round, codes.clone(), flags);
    codes.iter().for_each(|c| send(*c, true, 0, flags));
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        sleep(Duration::from_millis(400));
        while crate::engine::lock(&DOWN).0 == round {
            if start.elapsed() > DOWN_MOST || crate::mcp::taken_back() {
                let_go();
                return;
            }
            if !(55..=59).contains(&last) {
                send(last, true, 1, 0);
            }
            sleep(Duration::from_millis(40));
        }
    });
    Ok(format!("{keys} stays down until it is let go"))
}

// True if any was down.
pub fn let_go() -> bool {
    let (_, codes, _) = std::mem::take(&mut *crate::engine::lock(&DOWN));
    codes.iter().rev().for_each(|c| send(*c, false, 0, 0));
    !codes.is_empty()
}

// Holds keys down together, like "w" or "shift+w", as in a game.
pub fn hold_keys(keys: &str, secs: f64) -> Result<String, String> {
    let (codes, flags) = together(keys)?;
    let last = codes[codes.len() - 1];
    can_control()?;
    give_way();
    codes.iter().for_each(|c| send(*c, true, 0, flags));
    // A key that is held also repeats, which is what moves a text cursor or deletes on.
    let (secs, mut gone) = (secs.clamp(0.05, 30.0), 0.0);
    while gone < secs {
        let part = if gone == 0.0 { 0.4f64 } else { 0.04 }.min(secs - gone);
        if !held(part) {
            break;
        }
        gone += part;
        if gone < secs && !(55..=59).contains(&last) {
            send(last, true, 1, flags);
        }
    }
    codes.iter().rev().for_each(|c| send(*c, false, 0, 0));
    if gone < secs {
        return Err("Stopped: the user stopped Dive".into());
    }
    Ok(format!("Held {keys} for {secs} s"))
}

// "cmd+shift+t" becomes the key's code and the held modifiers.
pub fn key_combo(keys: &str) -> Result<(u16, u64), String> {
    let parts: Vec<String> = keys.split('+').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect();
    let (key, mods) = parts.split_last().ok_or("Say which keys, like cmd+t")?;
    let Some(code) = key_code(key) else {
        // "Mission control": whatever the user has it on.
        return crate::desk::hotkey(keys).unwrap_or_else(|| Err(format!("Unknown key {key}")));
    };
    Ok((code, mod_flags(&mods.join("+"))?))
}

fn tap(code: u16, flags: u64) {
    for down in [true, false] {
        unsafe { post(CGEventCreateKeyboardEvent(std::ptr::null_mut(), code, down), flags) };
        // A key by itself may be for a game, which only looks now and then.
        sleep(Duration::from_millis(if down && flags == 0 { 6 } else { 3 }));
    }
    // macOS takes the Command of a shortcut for still held until something says it was let go.
    if flags != 0 {
        const COMMAND: u16 = 55;
        unsafe { post(CGEventCreateKeyboardEvent(std::ptr::null_mut(), COMMAND, false), 0) };
    }
}

pub fn type_text(text: &str) -> Result<String, String> {
    can_control()?;
    let front = || windows().first().map(|w| w.pid);
    let (at, mut typed) = (front(), 0);
    give_way();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            tap(36, 0);
        }
        // One character per key press: some apps read only the first character of a longer one.
        for (n, ch) in line.chars().enumerate() {
            let mut buf = [0u16; 2];
            let units = ch.encode_utf16(&mut buf);
            for down in [true, false] {
                unsafe {
                    let e = CGEventCreateKeyboardEvent(std::ptr::null_mut(), 0, down);
                    if !e.is_null() {
                        CGEventKeyboardSetUnicodeString(e, units.len(), units.as_ptr());
                    }
                    post(e, 0);
                }
            }
            typed += 1;
            if n % 12 == 11 {
                give_way();
                if crate::mcp::taken_back() {
                    return Err("Stopped typing".into());
                }
                if typed % 48 == 0 && front() != at {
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

const TEXT: &std::ffi::CStr = c"public.utf8-plain-text";

unsafe fn board<T>(f: impl FnOnce(Cf, &dyn Fn(&std::ffi::CStr) -> Cf, &dyn Fn(&std::ffi::CStr) -> Cf) -> T) -> T {
    unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let get: unsafe extern "C" fn(Cf, Cf) -> Cf = std::mem::transmute(raw);
        let with: unsafe extern "C" fn(Cf, Cf, *const std::ffi::c_char) -> Cf = std::mem::transmute(raw);
        let pool = objc_autoreleasePoolPush();
        let sel = |n: &std::ffi::CStr| sel_registerName(n.as_ptr());
        let string = |t: &std::ffi::CStr| with(objc_getClass(c"NSString".as_ptr()), sel(c"stringWithUTF8String:"), t.as_ptr());
        let r = f(get(objc_getClass(c"NSPasteboard".as_ptr()), sel(c"generalPasteboard")), &sel, &string);
        objc_autoreleasePoolPop(pool);
        r
    }
}

// How often something was copied on this Mac; asking that reads nothing.
pub fn copies() -> isize {
    unsafe {
        let whole: unsafe extern "C" fn(Cf, Cf) -> isize = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        board(|b, sel, _| whole(b, sel(c"changeCount")))
    }
}

// The text that was copied last, unless the app it came from marked it as secret or as not to be kept.
pub fn copied() -> Option<String> {
    if crate::mcp::dry() {
        return None;
    }
    const SECRET: [&std::ffi::CStr; 3] = [c"org.nspasteboard.ConcealedType", c"org.nspasteboard.TransientType", c"com.agilebits.onepassword"];
    unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let get: unsafe extern "C" fn(Cf, Cf) -> Cf = std::mem::transmute(raw);
        let with: unsafe extern "C" fn(Cf, Cf, Cf) -> Cf = std::mem::transmute(raw);
        let has: unsafe extern "C" fn(Cf, Cf, Cf) -> bool = std::mem::transmute(raw);
        let utf8: unsafe extern "C" fn(Cf, Cf) -> *const std::ffi::c_char = std::mem::transmute(raw);
        board(|b, sel, string| {
            let kinds = get(b, sel(c"types"));
            if SECRET.iter().any(|s| has(kinds, sel(c"containsObject:"), string(s))) {
                return None;
            }
            let t = utf8(with(b, sel(c"stringForType:"), string(TEXT)), sel(c"UTF8String"));
            (!t.is_null()).then(|| std::ffi::CStr::from_ptr(t).to_string_lossy().into_owned())
        })
    }
}

pub fn copy(text: &str) -> Result<(), String> {
    if crate::mcp::dry() {
        return Ok(());
    }
    let text = std::ffi::CString::new(text.replace('\0', "")).map_err(|e| e.to_string())?;
    let done = unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let get: unsafe extern "C" fn(Cf, Cf) -> isize = std::mem::transmute(raw);
        let two: unsafe extern "C" fn(Cf, Cf, Cf, Cf) -> bool = std::mem::transmute(raw);
        board(|b, sel, string| {
            get(b, sel(c"clearContents"));
            two(b, sel(c"setString:forType:"), string(&text), string(TEXT))
        })
    };
    done.then_some(()).ok_or("macOS would not take the text".into())
}

// Copies the file itself, to be pasted into a chat, a mail or a folder.
pub fn copy_file(path: &std::path::Path) -> Result<(), String> {
    if crate::mcp::dry() {
        return Ok(());
    }
    let path = std::ffi::CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    let done = unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let clear: unsafe extern "C" fn(Cf, Cf) -> isize = std::mem::transmute(raw);
        let with: unsafe extern "C" fn(Cf, Cf, Cf) -> Cf = std::mem::transmute(raw);
        let takes: unsafe extern "C" fn(Cf, Cf, Cf) -> bool = std::mem::transmute(raw);
        board(|b, sel, string| {
            clear(b, sel(c"clearContents"));
            let url = with(objc_getClass(c"NSURL".as_ptr()), sel(c"fileURLWithPath:"), string(&path));
            takes(b, sel(c"writeObjects:"), with(objc_getClass(c"NSArray".as_ptr()), sel(c"arrayWithObject:"), url))
        })
    };
    done.then_some(()).ok_or("macOS would not take the file".into())
}

pub fn screenshots() -> PathBuf {
    let mut c = crate::engine::cmd("defaults");
    c.args(["read", "com.apple.screencapture", "location"]);
    let at = crate::engine::run(c, None, Duration::from_secs(2)).ok().map(|p| p.trim().replacen('~', &home().to_string_lossy(), 1)).filter(|p| !p.is_empty());
    at.map_or_else(|| home().join("Desktop"), PathBuf::from)
}

pub fn may_see() -> Result<(), String> {
    if CGPreflightScreenCaptureAccess() {
        return Ok(());
    }
    CGRequestScreenCaptureAccess();
    let _ = open_args(&[SCREEN]);
    Err(NEED_SCREEN.into())
}

// The main display as it is, without what Dive itself draws on it.
fn shoot(file: &Path, pointer: bool) -> Result<(), String> {
    may_see()?;
    let mut c = cmd("screencapture");
    c.args(["-x", "-D", "1", "-t", "png"]).args(pointer.then_some("-C")).arg(file);
    run(c, None, Duration::from_secs(10)).map_err(|e| format!("Could not see the screen: {e}"))?;
    crate::private::cover_file(file)
}

pub fn grab() -> Result<PathBuf, String> {
    let file = std::env::temp_dir().join(format!("dive-look-{}.png", std::process::id()));
    shoot(&file, false).map(|()| file)
}

// A part of the screen, in points.
pub fn grab_area(a: [f64; 4]) -> Result<PathBuf, String> {
    if !CGPreflightScreenCaptureAccess() {
        return Err(NEED_SCREEN.into());
    }
    if crate::private::areas().iter().any(|(p, _)| a[0] < p[0] + p[2] && p[0] < a[0] + a[2] && a[1] < p[1] + p[3] && p[1] < a[1] + a[3]) {
        return Err("The user keeps that private".into());
    }
    static TAKEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let file = std::env::temp_dir().join(format!("dive-spot-{}-{}.png", std::process::id(), TAKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let mut c = cmd("screencapture");
    c.args(["-x", "-t", "png", "-R"]).arg(a.map(|v| v.round().to_string()).join(",")).arg(&file);
    run(c, None, Duration::from_secs(5)).map(|_| file)
}

// An ordinary window: its number, its app and its place on the screen, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Win {
    pub id: u32,
    pub pid: i32,
    pub at: [f64; 4],
}

// The ordinary windows on the screen, front to back; menus, the Dock and Dive's own layers are not among them.
pub fn windows() -> Vec<Win> {
    listed(false)
}

// Also panels that float above the ordinary windows, and pop-ups.
pub fn all_windows() -> Vec<Win> {
    listed(true)
}

fn listed(floating: bool) -> Vec<Win> {
    let me = std::process::id() as i32;
    let mut all = Vec::new();
    unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let count: unsafe extern "C" fn(Cf, Cf) -> usize = std::mem::transmute(raw);
        let nth: unsafe extern "C" fn(Cf, Cf, usize) -> Cf = std::mem::transmute(raw);
        let with: unsafe extern "C" fn(Cf, Cf, Cf) -> Cf = std::mem::transmute(raw);
        let number: unsafe extern "C" fn(Cf, Cf) -> f64 = std::mem::transmute(raw);
        let pool = objc_autoreleasePoolPush();
        let sel = |n: &std::ffi::CStr| sel_registerName(n.as_ptr());
        let (get, double, text) = (sel(c"objectForKey:"), sel(c"doubleValue"), sel(c"stringWithUTF8String:"));
        let key = |k: &std::ffi::CStr| with(objc_getClass(c"NSString".as_ptr()), text, k.as_ptr() as Cf);
        let keys = [key(c"kCGWindowLayer"), key(c"kCGWindowAlpha"), key(c"kCGWindowNumber"), key(c"kCGWindowBounds"), key(c"kCGWindowOwnerPID")];
        let sides = [key(c"X"), key(c"Y"), key(c"Width"), key(c"Height")];
        let list = CGWindowListCopyWindowInfo(1 | 16, 0);
        for i in 0..if list.is_null() { 0 } else { count(list, sel(c"count")) } {
            let w = nth(list, sel(c"objectAtIndex:"), i);
            let value = |k: Cf| number(with(w, get, k), double);
            let place = with(w, get, keys[3]);
            let at = sides.map(|k| number(with(place, get, k), double));
            let pid = value(keys[4]) as i32;
            if (value(keys[0]) == 0.0 || (floating && value(keys[0]) > 0.0 && pid != me)) && value(keys[1]) > 0.05 && at[2] > 30.0 && at[3] > 30.0 {
                all.push(Win { id: value(keys[2]) as u32, pid, at });
            }
        }
        if !list.is_null() {
            CFRelease(list);
        }
        objc_autoreleasePoolPop(pool);
    }
    all
}

pub struct Named {
    pub pid: i32,
    pub app: String,
    pub title: String,
    pub at: [f64; 4],
}

// Everything that shows a window, menus and system questions too, with the names of its app and of the window itself.
pub fn named_windows() -> Vec<Named> {
    let mut all = Vec::new();
    unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let count: unsafe extern "C" fn(Cf, Cf) -> usize = std::mem::transmute(raw);
        let nth: unsafe extern "C" fn(Cf, Cf, usize) -> Cf = std::mem::transmute(raw);
        let with: unsafe extern "C" fn(Cf, Cf, Cf) -> Cf = std::mem::transmute(raw);
        let number: unsafe extern "C" fn(Cf, Cf) -> f64 = std::mem::transmute(raw);
        let utf8: unsafe extern "C" fn(Cf, Cf) -> *const std::ffi::c_char = std::mem::transmute(raw);
        let pool = objc_autoreleasePoolPush();
        let sel = |n: &std::ffi::CStr| sel_registerName(n.as_ptr());
        let (get, double) = (sel(c"objectForKey:"), sel(c"doubleValue"));
        let key = |k: &std::ffi::CStr| with(objc_getClass(c"NSString".as_ptr()), sel(c"stringWithUTF8String:"), k.as_ptr() as Cf);
        let (owner, name, place, pid, alpha) = (key(c"kCGWindowOwnerName"), key(c"kCGWindowName"), key(c"kCGWindowBounds"), key(c"kCGWindowOwnerPID"), key(c"kCGWindowAlpha"));
        let sides = [key(c"X"), key(c"Y"), key(c"Width"), key(c"Height")];
        let text = |v: Cf| if v.is_null() { String::new() } else { std::ffi::CStr::from_ptr(utf8(v, sel(c"UTF8String"))).to_string_lossy().into_owned() };
        let list = CGWindowListCopyWindowInfo(1 | 16, 0);
        for i in 0..if list.is_null() { 0 } else { count(list, sel(c"count")) } {
            let w = nth(list, sel(c"objectAtIndex:"), i);
            if number(with(w, get, alpha), double) <= 0.05 {
                continue;
            }
            let at = with(w, get, place);
            all.push(Named { pid: number(with(w, get, pid), double) as i32, app: text(with(w, get, owner)), title: text(with(w, get, name)), at: sides.map(|k| number(with(at, get, k), double)) });
        }
        if !list.is_null() {
            CFRelease(list);
        }
        objc_autoreleasePoolPop(pool);
    }
    all
}

// A question macOS itself puts on the screen, about permissions, passwords or safety, by the part of it that asks.
pub fn question() -> Option<Named> {
    const ASKERS: [&str; 8] = ["UserNotificationCenter", "universalAccessAuthWarn", "SecurityAgent", "CoreServicesUIAgent", "LocalAuthenticationRemoteService", "coreautha", "authorizationhost", "TCCAlert"];
    named_windows().into_iter().find(|w| ASKERS.contains(&w.app.as_str()) && w.at[2] > 120.0 && w.at[3] > 80.0)
}

// The apps that have windows, also hidden and minimized ones, the ones in front first.
pub fn owners() -> Vec<(i32, String)> {
    let mut all: Vec<(i32, String)> = Vec::new();
    unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let count: unsafe extern "C" fn(Cf, Cf) -> usize = std::mem::transmute(raw);
        let nth: unsafe extern "C" fn(Cf, Cf, usize) -> Cf = std::mem::transmute(raw);
        let with: unsafe extern "C" fn(Cf, Cf, Cf) -> Cf = std::mem::transmute(raw);
        let get: unsafe extern "C" fn(Cf, Cf) -> Cf = std::mem::transmute(raw);
        let whole: unsafe extern "C" fn(Cf, Cf) -> isize = std::mem::transmute(raw);
        let utf8: unsafe extern "C" fn(Cf, Cf) -> *const std::ffi::c_char = std::mem::transmute(raw);
        let pool = objc_autoreleasePoolPush();
        let sel = |n: &std::ffi::CStr| sel_registerName(n.as_ptr());
        let space = get(objc_getClass(c"NSWorkspace".as_ptr()), sel(c"sharedWorkspace"));
        // Only apps the user sees in the Dock; the system's own helpers have windows too.
        let apps = get(space, sel(c"runningApplications"));
        let mut shown = std::collections::HashMap::new();
        for i in 0..count(apps, sel(c"count")) {
            let a = nth(apps, sel(c"objectAtIndex:"), i);
            let title = get(a, sel(c"localizedName"));
            if whole(a, sel(c"activationPolicy")) == 0 && !title.is_null() {
                shown.insert(whole(a, sel(c"processIdentifier")) as i32, std::ffi::CStr::from_ptr(utf8(title, sel(c"UTF8String"))).to_string_lossy().to_string());
            }
        }
        let key = |k: &std::ffi::CStr| with(objc_getClass(c"NSString".as_ptr()), sel(c"stringWithUTF8String:"), k.as_ptr() as Cf);
        let (pid, layer) = (key(c"kCGWindowOwnerPID"), key(c"kCGWindowLayer"));
        for option in [1 | 16, 16] {
            let list = CGWindowListCopyWindowInfo(option, 0);
            for i in 0..if list.is_null() { 0 } else { count(list, sel(c"count")) } {
                let w = nth(list, sel(c"objectAtIndex:"), i);
                let n = |k: Cf| whole(with(w, sel(c"objectForKey:"), k), sel(c"integerValue"));
                let p = n(pid) as i32;
                if n(layer) == 0
                    && p != std::process::id() as i32
                    && let Some(name) = shown.remove(&p)
                {
                    all.push((p, name));
                }
            }
            if !list.is_null() {
                CFRelease(list);
            }
        }
        objc_autoreleasePoolPop(pool);
    }
    all
}

// The app that gets the keys.
pub fn front_app() -> Option<i32> {
    unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let get: unsafe extern "C" fn(Cf, Cf) -> Cf = std::mem::transmute(raw);
        let pid: unsafe extern "C" fn(Cf, Cf) -> i32 = std::mem::transmute(raw);
        let pool = objc_autoreleasePoolPush();
        let sel = |n: &std::ffi::CStr| sel_registerName(n.as_ptr());
        let app = get(get(objc_getClass(c"NSWorkspace".as_ptr()), sel(c"sharedWorkspace")), sel(c"frontmostApplication"));
        let found = (!app.is_null()).then(|| pid(app, sel(c"processIdentifier")));
        objc_autoreleasePoolPop(pool);
        found.filter(|p| *p > 0)
    }
}

// Whether this app is in front; the same one can be known by more than one path.
pub fn is_front(app: &Path) -> bool {
    let path = unsafe {
        let get: unsafe extern "C" fn(Cf, Cf) -> Cf = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let utf8: unsafe extern "C" fn(Cf, Cf) -> *const std::ffi::c_char = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let pool = objc_autoreleasePoolPush();
        let sel = |n: &std::ffi::CStr| sel_registerName(n.as_ptr());
        // Asking nothing something gives nothing.
        let front = get(get(objc_getClass(c"NSWorkspace".as_ptr()), sel(c"sharedWorkspace")), sel(c"frontmostApplication"));
        let text = utf8(get(get(front, sel(c"bundleURL")), sel(c"path")), sel(c"UTF8String"));
        let path = (!text.is_null()).then(|| PathBuf::from(std::ffi::CStr::from_ptr(text).to_string_lossy().into_owned()));
        objc_autoreleasePoolPop(pool);
        path
    };
    path.is_some_and(|p| p.file_name() == app.file_name())
}

// The main screen without the menu bar and the Dock, in points from the top left.
pub fn visible() -> (f64, f64, f64, f64) {
    let (x, y, w, h) = screen();
    unsafe {
        let raw = objc_msgSend as unsafe extern "C" fn();
        let get: unsafe extern "C" fn(Cf, Cf) -> Cf = std::mem::transmute(raw);
        let nth: unsafe extern "C" fn(Cf, Cf, usize) -> Cf = std::mem::transmute(raw);
        let count: unsafe extern "C" fn(Cf, Cf) -> usize = std::mem::transmute(raw);
        let frame: unsafe extern "C" fn(Cf, Cf) -> Rect = std::mem::transmute(raw);
        let pool = objc_autoreleasePoolPush();
        let sel = |n: &std::ffi::CStr| sel_registerName(n.as_ptr());
        let screens = get(objc_getClass(c"NSScreen".as_ptr()), sel(c"screens"));
        // AppKit counts up from the bottom.
        let free = (!screens.is_null() && count(screens, sel(c"count")) > 0).then(|| frame(nth(screens, sel(c"objectAtIndex:"), 0), sel(c"visibleFrame")));
        objc_autoreleasePoolPop(pool);
        free.filter(|f| f.size.x > 100.0).map_or((x, y, w, h), |f| (f.origin.x, h - f.origin.y - f.size.y, f.size.x, f.size.y))
    }
}

// Also when it is hidden, minimized or in another space.
pub fn window_exists(id: u32) -> bool {
    unsafe {
        let list = CGWindowListCopyWindowInfo(8, id);
        if list.is_null() {
            return false;
        }
        let count: unsafe extern "C" fn(Cf, Cf) -> usize = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let n = count(list, sel_registerName(c"count".as_ptr()));
        CFRelease(list);
        n > 0
    }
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

// The slow way, for when there is no feed: a picture of the main screen as JPEG, with a line saying its size and where the mouse is.
pub fn screenshot(faces: bool) -> Result<(Vec<u8>, String, Vec<CloseUp>), String> {
    let (w, _) = shot();
    let dir = std::env::temp_dir();
    let (raw, small) = (dir.join(format!("dive-shot-{}.png", std::process::id())), dir.join(format!("dive-shot-{}.jpg", std::process::id())));
    shoot(&raw, true)?;
    let mut s = cmd("sips");
    s.args(["--resampleWidth", &w.to_string(), "-s", "format", "jpeg", "-s", "formatOptions", "72"]).arg(&raw).arg("--out").arg(&small);
    let resized = run(s, None, Duration::from_secs(10));
    let data = std::fs::read(&small);
    let found = if faces { close_ups(&raw, &dir) } else { Vec::new() };
    let _ = std::fs::remove_file(&raw);
    let _ = std::fs::remove_file(&small);
    resized.map_err(|e| format!("Could not see the screen: {e}"))?;
    Ok((data.map_err(|e| e.to_string())?, about_screen(), found))
}

// The few commands that would wipe the Mac or need a password are refused outright; everything else is up to the AI and the user.
pub fn dangerous(command: &str) -> Option<String> {
    let l = command.to_lowercase();
    let me = home().display().to_string().to_lowercase();
    let precious = |t: &str| {
        let t = t.trim_matches(['"', '\'']);
        let t = if t.len() > 1 { t.trim_end_matches('/') } else { t };
        let t = t.trim_end_matches("/*");
        let roots = ["", "/", "*", ".", "..", "~", "$home", "${home}", "/users", "/system", "/applications", "/library", "/usr", "/bin", "/sbin", "/etc", "/var", "/private", "/opt", "/volumes", "/cores"];
        let mine = ["library", "documents", "desktop", "downloads", "pictures", "music", "movies", "applications"];
        roots.contains(&t) || t == me || mine.iter().any(|d| t == format!("~/{d}") || t == format!("$home/{d}") || t == format!("{me}/{d}"))
    };
    for part in l.split([';', '|', '&', '\n', '(', ')', '`']) {
        let toks: Vec<&str> = part.split_whitespace().collect();
        if toks.iter().any(|t| matches!(*t, "sudo" | "su" | "doas")) {
            return Some("That needs an administrator password, which Dive does not have".into());
        }
        let cmd_at = |name: &str| toks.iter().position(|t| *t == name || t.ends_with(&format!("/{name}")));
        if let Some(i) = cmd_at("rm").or_else(|| cmd_at("chmod")).or_else(|| cmd_at("chown")) {
            let rest = &toks[i + 1..];
            let deep = rest.iter().any(|t| t.starts_with('-') && !t.starts_with("--") && t.contains(['r', 'R'])) || rest.contains(&"--recursive");
            if deep && rest.iter().filter(|t| !t.starts_with('-')).any(|t| precious(t)) {
                return Some("Dive will not run that: it would wipe a whole folder like your home folder or the system".into());
            }
        }
        if cmd_at("diskutil").is_some() && toks.iter().any(|t| t.starts_with("erase") || t.starts_with("partition") || *t == "reformat" || t.starts_with("zero") || t.starts_with("secureerase")) {
            return Some("Dive will not erase or partition disks".into());
        }
        if toks.iter().any(|t| matches!(*t, "mkfs" | "newfs_apfs" | "newfs_hfs" | "csrutil" | "nvram")) || (cmd_at("dd").is_some() && part.contains("of=/dev/")) {
            return Some("Dive will not run that: it changes disks or the system's protection".into());
        }
    }
    l.contains(":(){").then(|| "Dive will not run that".into())
}

pub fn shell(command: &str, secs: u64) -> Result<String, String> {
    if let Some(why) = dangerous(command) {
        return Err(why);
    }
    let mut c = cmd("/bin/zsh");
    c.arg("-c").arg(command).current_dir(home());
    let (ok, out, err) = run_all(c, None, Duration::from_secs(secs.clamp(1, 300))).map_err(|e| format!("The command {e}"))?;
    let mut text = out.trim_end().to_string();
    if !err.trim().is_empty() {
        text = format!("{text}\n{}", err.trim_end()).trim().to_string();
    }
    let text = shorten(&text, 8000);
    if ok { Ok(if text.is_empty() { "Done, no output".into() } else { text }) } else { Err(if text.is_empty() { "The command failed".into() } else { text }) }
}

pub fn applescript(script: &str) -> Result<String, String> {
    let mut c = cmd("osascript");
    c.arg("-e").arg(script);
    match run(c, None, Duration::from_secs(30)) {
        Ok(o) => Ok(if o.trim().is_empty() { "Done".into() } else { shorten(o.trim(), 8000) }),
        Err(e) => Err(accessibility_error(e)),
    }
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
    let verb = match action.trim().to_lowercase().as_str() {
        "play" => "play",
        "pause" => "pause",
        "playpause" | "toggle" => "playpause",
        "next" | "skip" => "next track",
        "previous" | "back" => "previous track",
        other => return Err(format!("Unknown media action {other}")),
    };
    for app in ["Spotify", "Music"] {
        let mut c = cmd("pgrep");
        c.args(["-x", app]);
        if run(c, None, Duration::from_secs(5)).is_ok() {
            return osa(&format!("tell application {} to {verb}", quote(app))).map(|_| format!("{app}: {verb}"));
        }
    }
    Err("Neither Spotify nor Music is open".into())
}

pub fn shortcut(name: &str) -> Result<String, String> {
    let mut c = cmd("shortcuts");
    c.args(["run", name.trim()]);
    run(c, None, Duration::from_secs(60)).map(|_| format!("Ran the shortcut {}", name.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<(String, PathBuf)> {
        ["Discord", "Google Chrome", "Google Chrome Canary", "Visual Studio Code", "Xcode", "Safari", "System Settings"].iter().map(|n| (n.to_string(), PathBuf::from(format!("/Applications/{n}.app")))).collect()
    }

    #[test]
    fn finds_apps_by_whole_words() {
        let l = list();
        assert_eq!(find_app_in(&l, "discord").unwrap().0, "Discord");
        assert_eq!(find_app_in(&l, "Chrome").unwrap().0, "Google Chrome");
        assert_eq!(find_app_in(&l, "code").unwrap().0, "Visual Studio Code");
        assert_eq!(find_app_in(&l, "xcode").unwrap().0, "Xcode");
        assert!(find_app_in(&l, "the door").is_none());
        let mut l2 = l.clone();
        l2.push(("com.avast.av.uninstaller".into(), PathBuf::from("/Library/x/com.avast.av.uninstaller.app")));
        assert!(find_app_in(&l2, "com").is_none());
        assert_eq!(find_app_in(&l2, "com.avast.av.uninstaller").unwrap().0, "com.avast.av.uninstaller");
    }

    #[test]
    fn keys_become_codes() {
        assert_eq!(key_combo("cmd+shift+t").unwrap(), (17, 0x10_0000 | 0x2_0000));
        assert_eq!(key_combo("return").unwrap(), (36, 0));
        assert_eq!(key_combo("cmd+a").unwrap(), (0, 0x10_0000));
        assert_eq!(key_combo("cmd+[").unwrap().0, 33);
        assert_eq!(key_combo("cmd+]").unwrap().0, 30);
        assert_eq!(key_combo("cmd+,").unwrap().0, 43);
        assert_eq!(key_combo("ctrl+tab").unwrap(), (48, 0x4_0000));
        assert_eq!(key_combo("cmd+l").unwrap().0, 37);
        assert_eq!(key_combo("cmd+w").unwrap().0, 13);
        assert_eq!(key_combo("cmd+v").unwrap().0, 9);
        assert_eq!(key_combo("cmd+n").unwrap().0, 45);
        assert_eq!(key_combo("cmd+m").unwrap().0, 46);
        assert_eq!(key_combo("cmd+0").unwrap().0, 29);
        assert_eq!(key_combo("cmd+9").unwrap().0, 25);
        assert_eq!(key_combo("cmd+/").unwrap().0, 44);
        assert_eq!(key_combo("cmd+.").unwrap().0, 47);
        assert_eq!(key_combo("cmd+;").unwrap().0, 41);
        assert_eq!(key_combo("cmd+'").unwrap().0, 39);
        assert_eq!(key_combo("cmd+\\").unwrap().0, 42);
        assert_eq!(key_combo("cmd+k").unwrap().0, 40);
        assert_eq!(key_combo("cmd+j").unwrap().0, 38);
        assert_eq!(key_combo("cmd+=").unwrap().0, 24);
        assert_eq!(key_combo("cmd+-").unwrap().0, 27);
        assert!(key_combo("cmd+banana").is_err());
        assert!(key_combo("hyper+t").is_err());
    }

    #[test]
    fn a_drawing_becomes_lines_for_the_mouse() {
        let all = strokes("M10,10 L40 10 H60V-20 M100 100C100 60 160 60 160 100 Q160 130,130 130 Z").unwrap();
        assert_eq!((all.len(), all[0][0], *all[0].last().unwrap(), all[1][0], *all[1].last().unwrap()), (2, (10.0, 10.0), (60.0, -20.0), (100.0, 100.0), (100.0, 100.0)));
        // Close enough together to look like a curve, and through its top.
        assert!(all.iter().flat_map(|l| l.windows(2)).all(|p| (p[0].0 - p[1].0).hypot(p[0].1 - p[1].1) < 16.0));
        assert!(all[1].iter().any(|p| (p.0 - 130.0).abs() < 8.0 && (p.1 - 70.0).abs() < 2.0));
        for wrong in ["", "L10 10", "M10 10", "M10 10 l5 5", "M10 10 L5", "M1 1 A5 5 0 0 1 9 9", "M1 1 L nan 2"] {
            assert!(strokes(wrong).is_err(), "{wrong}");
        }
    }

    // Writes back the volume it finds, so nothing is heard: cargo test --release the_volume -- --ignored --nocapture
    #[test]
    #[ignore]
    fn the_volume_as_it_is() {
        let was = osa("output volume of (get volume settings)").unwrap();
        let t = std::time::Instant::now();
        assert_eq!(volume(None, Some(0), None).unwrap(), format!("Volume set to {was}"));
        println!("{was} in {:?}, page opener {:?}", t.elapsed(), browser());
        assert_eq!(osa("output volume of (get volume settings)").unwrap(), was);
    }

    // Reads this Mac's real display, so it only runs when asked: cargo test -- --ignored
    #[test]
    #[ignore]
    fn reads_the_real_display() {
        let (_, (w, h, k)) = display();
        assert!(w >= 800 && h >= 450 && k >= 1.0, "{w}x{h} {k}");
        let (x, y) = to_picture(pointer());
        assert!((0..=w as i64).contains(&x) && (0..=h as i64).contains(&y), "{x},{y}");
        let back = to_screen(x as f64, y as f64);
        let now = mouse_now();
        assert!((back.x - now.x).abs() < 2.0 && (back.y - now.y).abs() < 2.0);
        println!("screen {w}x{h} pixels, {k} points each, mouse at {x},{y}, may control: {}", AXIsProcessTrusted());
    }

    #[test]
    fn screenshots_map_back_to_the_screen() {
        assert_eq!(shot_size(1512.0, 982.0), (1280, 831, 1512.0 / 1280.0));
        assert_eq!(shot_size(1024.0, 768.0), (1024, 768, 1.0));
        assert_eq!(shot_size(3008.0, 1692.0), (1280, 720, 3008.0 / 1280.0));
    }

    #[test]
    fn only_wiping_commands_are_refused() {
        let me = home().display().to_string();
        for bad in ["sudo rm -f x", "rm -rf ~", "rm -rf ~/", "rm -fr /", "cd /tmp && rm -Rf ~/Documents", "rm -rf $HOME", &format!("rm -rf {me}"), "diskutil eraseDisk APFS X disk4", "dd if=/dev/zero of=/dev/disk2", "echo hi; sudo shutdown -h now", "rm -r -f /Users", "chmod -R 000 ~", ":(){ :|:& };:", "/bin/rm -rf ~/Desktop/"] {
            assert!(dangerous(bad).is_some(), "{bad}");
        }
        for ok in ["ls ~/Downloads", "rm ~/Desktop/old.txt", "rm -rf ~/Downloads/build-cache", "rm -rf ./node_modules", "mv ~/Desktop/a.png ~/.Trash/", "du -sh ~/Library/Caches", "echo 'rm -rf is dangerous' > /dev/null", "diskutil list", "shutdown -h now"] {
            assert!(dangerous(ok).is_none(), "{ok}");
        }
    }

    #[test]
    fn long_output_keeps_both_ends() {
        let t = "a".repeat(5000) + &"b".repeat(5000);
        let s = shorten(&t, 3000);
        assert!(s.starts_with("aaa") && s.ends_with("bbb") && s.len() < 3200);
        assert_eq!(shorten("short", 3000), "short");
    }

    #[test]
    fn quote_escapes() {
        assert_eq!(quote("say \"hi\" \\"), "\"say \\\"hi\\\" \\\\\"");
    }

}
