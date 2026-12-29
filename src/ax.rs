// What other apps say about their buttons, fields and windows, through macOS's Accessibility, and the look of the whole screen.
use crate::engine::lock;
use crate::gate::Focus;
use crate::mac;
use crate::quick::{Thing, What};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::{CString, c_char, c_void};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

pub mod edit;

type Cf = *mut c_void;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> Cf;
    fn AXUIElementCopyElementAtPosition(app: Cf, x: f32, y: f32, out: *mut Cf) -> i32;
    fn AXUIElementGetPid(e: Cf, pid: *mut i32) -> i32;
    fn AXUIElementCopyAttributeValue(el: Cf, name: Cf, out: *mut Cf) -> i32;
    fn AXUIElementSetAttributeValue(el: Cf, name: Cf, value: Cf) -> i32;
    fn AXUIElementCopyActionNames(el: Cf, out: *mut Cf) -> i32;
    fn AXUIElementPerformAction(el: Cf, name: Cf) -> i32;
    fn AXUIElementSetMessagingTimeout(el: Cf, secs: f32) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> Cf;
    fn AXValueGetValue(v: Cf, kind: u32, out: *mut c_void) -> bool;
    safe fn AXValueGetTypeID() -> usize;
    safe fn AXUIElementGetTypeID() -> usize;
    fn AXUIElementCopyMultipleAttributeValues(el: Cf, names: Cf, options: u32, out: *mut Cf) -> i32;
    safe fn AXUIElementCreateSystemWide() -> Cf;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(r: Cf);
    fn CFRetain(r: Cf) -> Cf;
    fn CFGetTypeID(r: Cf) -> usize;
    fn CFEqual(a: Cf, b: Cf) -> bool;
    safe fn CFStringGetTypeID() -> usize;
    safe fn CFArrayGetTypeID() -> usize;
    safe fn CFBooleanGetTypeID() -> usize;
    fn CFArrayGetCount(a: Cf) -> isize;
    fn CFArrayGetValueAtIndex(a: Cf, i: isize) -> Cf;
    fn CFArrayCreate(alloc: Cf, values: *const Cf, n: isize, calls: *const c_void) -> Cf;
    fn CFBooleanGetValue(b: Cf) -> bool;
    safe fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(n: Cf, kind: isize, out: *mut c_void) -> bool;
    fn CFStringCreateWithCString(alloc: Cf, text: *const c_char, encoding: u32) -> Cf;
    fn CFURLGetTypeID() -> usize;
    fn CFURLGetString(u: Cf) -> Cf;
    fn CFStringGetCString(s: Cf, out: *mut c_char, size: isize, encoding: u32) -> bool;
    static kCFTypeArrayCallBacks: c_void;
    static kCFBooleanTrue: Cf;
    static kCFBooleanFalse: Cf;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    safe fn CGMainDisplayID() -> u32;
    safe fn CGSetDisplayTransferByFormula(display: u32, r0: f32, r1: f32, rg: f32, g0: f32, g1: f32, gg: f32, b0: f32, b1: f32, bg: f32) -> i32;
    safe fn CGDisplayRestoreColorSyncSettings();
}

const UTF8: u32 = 0x0800_0100;
// What macOS says when an app does not answer in time.
const NO_ANSWER: i32 = -25204;
// What it says when an action was certainly not done: wrong question, no longer there, no such thing, no such action, not built in, not allowed.
const UNABLE: [i32; 6] = [-25201, -25202, -25205, -25206, -25208, -25211];

thread_local! {
    // One question an app leaves unanswered is enough: the next ones would each take as long.
    static HANGS: Cell<bool> = const { Cell::new(false) };
}

#[derive(Debug)]
pub struct El(Cf);

// macOS lets any thread ask them and let go of them.
unsafe impl Send for El {}
unsafe impl Sync for El {}

impl Drop for El {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

fn name(s: &str) -> Option<El> {
    let c = CString::new(s).ok()?;
    let r = unsafe { CFStringCreateWithCString(std::ptr::null_mut(), c.as_ptr(), UTF8) };
    (!r.is_null()).then(|| El(r))
}

impl El {
    fn app(pid: i32) -> Option<El> {
        let e = unsafe { AXUIElementCreateApplication(pid) };
        if e.is_null() {
            return None;
        }
        // An app that hangs must not hang Dive. What is inside an app has its own limit, which only the system-wide one sets.
        static ALL: std::sync::Once = std::sync::Once::new();
        ALL.call_once(|| {
            let all = El(AXUIElementCreateSystemWide());
            unsafe { AXUIElementSetMessagingTimeout(all.0, 0.4) };
        });
        unsafe { AXUIElementSetMessagingTimeout(e, 0.4) };
        Some(El(e))
    }

    fn get(&self, what: &str) -> Option<El> {
        if HANGS.get() {
            return None;
        }
        let (key, mut out) = (name(what)?, std::ptr::null_mut());
        let err = unsafe { AXUIElementCopyAttributeValue(self.0, key.0, &mut out) };
        HANGS.set(err == NO_ANSWER);
        // Not then_some: that would make an empty El first, and macOS ends a program that releases nothing.
        (err == 0 && !out.is_null()).then(|| El(out))
    }

    fn text(&self, what: &str) -> String {
        self.get(what).map_or(String::new(), |v| written(v.0))
    }

    // Several answers for the price of one question.
    fn many(&self, asked: &El) -> Vec<Option<El>> {
        if HANGS.get() {
            return Vec::new();
        }
        let mut out = std::ptr::null_mut();
        let err = unsafe { AXUIElementCopyMultipleAttributeValues(self.0, asked.0, 0, &mut out) };
        HANGS.set(err == NO_ANSWER);
        if err != 0 || out.is_null() {
            return Vec::new();
        }
        let all = El(out);
        (0..unsafe { CFArrayGetCount(all.0) }).map(|i| unsafe { CFArrayGetValueAtIndex(all.0, i) }).map(|e| (!e.is_null()).then(|| El(unsafe { CFRetain(e) }))).collect()
    }

    // The same for a few at once: an app that is busy, like a game, takes a whole picture's time for each question.
    fn ask<const N: usize>(&self, what: [&str; N]) -> [Option<El>; N] {
        let mut v = questions(&what).map_or(Vec::new(), |q| self.many(&q)).into_iter();
        std::array::from_fn(|_| v.next().flatten())
    }

    // Asked once more by itself when it did not come along: nothing that sends or deletes may be missed.
    fn sure(&self, v: Option<El>, what: &str) -> Option<El> {
        v.filter(|v| unsafe { CFGetTypeID(v.0) } == AXUIElementGetTypeID()).or_else(|| self.get(what))
    }

    fn all(&self, what: &str) -> Vec<El> {
        let Some(v) = self.get(what) else { return Vec::new() };
        if unsafe { CFGetTypeID(v.0) } != CFArrayGetTypeID() {
            return Vec::new();
        }
        (0..unsafe { CFArrayGetCount(v.0) }).map(|i| unsafe { CFArrayGetValueAtIndex(v.0, i) }).filter(|e| !e.is_null()).map(|e| El(unsafe { CFRetain(e) })).collect()
    }

    fn is(&self, what: &str) -> bool {
        self.get(what).is_some_and(|v| unsafe { CFGetTypeID(v.0) == CFBooleanGetTypeID() && CFBooleanGetValue(v.0) })
    }

    fn number(&self, what: &str) -> Option<i64> {
        const WHOLE: isize = 4;
        let (v, mut n) = (self.get(what).filter(|v| unsafe { CFGetTypeID(v.0) } == CFNumberGetTypeID())?, 0i64);
        unsafe { CFNumberGetValue(v.0, WHOLE, (&raw mut n).cast()) }.then_some(n)
    }

    fn set(&self, what: &str, value: Cf) -> bool {
        name(what).is_some_and(|k| unsafe { AXUIElementSetAttributeValue(self.0, k.0, value) } == 0)
    }

    fn flag(&self, what: &str, on: bool) -> bool {
        self.set(what, unsafe { if on { kCFBooleanTrue } else { kCFBooleanFalse } })
    }

    fn pair(&self, what: &str, kind: u32, x: f64, y: f64) -> bool {
        let v = [x, y];
        let made = unsafe { AXValueCreate(kind, v.as_ptr().cast()) };
        !made.is_null() && self.set(what, El(made).0)
    }

    fn act(&self, what: &str) -> bool {
        self.perform(what) == 0
    }

    // Doing what is not there can fail without a clear no.
    fn can(&self, what: &str) -> bool {
        let mut out = std::ptr::null_mut();
        if unsafe { AXUIElementCopyActionNames(self.0, &mut out) } != 0 || out.is_null() {
            return false;
        }
        let all = El(out);
        (0..unsafe { CFArrayGetCount(all.0) }).any(|i| written(unsafe { CFArrayGetValueAtIndex(all.0, i) }) == what)
    }

    fn perform(&self, what: &str) -> i32 {
        name(what).map_or(UNABLE[0], |k| unsafe { AXUIElementPerformAction(self.0, k.0) })
    }

    // A button that macOS draws stays lit for a tenth of a second. The app has done what it does by then and goes on answering, only its reply waits for the light.
    fn push(&self, pid: i32) -> i32 {
        static LIT: Mutex<Vec<i32>> = Mutex::new(Vec::new());
        let lit = || LIT.lock().unwrap_or_else(|e| e.into_inner());
        let known = lit().contains(&pid);
        if known {
            unsafe { AXUIElementSetMessagingTimeout(self.0, 0.015) };
        }
        let start = Instant::now();
        let r = self.perform("AXPress");
        if known {
            unsafe { AXUIElementSetMessagingTimeout(self.0, 0.0) };
        } else if r == 0 && (85..130).contains(&start.elapsed().as_millis()) {
            lit().push(pid);
        }
        r
    }

    fn can_open(&self) -> bool {
        self.get("AXDefaultButton").is_none_or(|b| b.get("AXEnabled").is_none() || b.is("AXEnabled"))
    }

    // Its names, what it is, and what it is part of.
    fn who(&self) -> (Vec<String>, String, Option<El>) {
        let [title, about, help, hint, role, up] = self.ask(["AXTitle", "AXDescription", "AXHelp", "AXPlaceholderValue", "AXRole", "AXParent"]);
        let said = |v: Option<El>| v.map_or(String::new(), |v| written(v.0));
        let (mut all, role) = (vec![said(title), said(about), said(help)], said(role));
        match role.as_str() {
            "AXStaticText" => all.push(self.text("AXValue")),
            "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField" => all.push(said(hint)),
            _ => {}
        }
        all.retain(|t| !t.is_empty());
        let up = self.sure(up, "AXParent");
        (all, role, up)
    }

    fn names(&self) -> Vec<String> {
        self.who().0
    }
}

fn written(v: Cf) -> String {
    if unsafe { CFGetTypeID(v) } != CFStringGetTypeID() {
        return String::new();
    }
    let mut buf = vec![0u8; 2048];
    if !unsafe { CFStringGetCString(v, buf.as_mut_ptr().cast(), buf.len() as isize, UTF8) } {
        return String::new();
    }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(0);
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}

fn two(v: &Option<El>, kind: u32) -> Option<[f64; 2]> {
    let v = v.as_ref().filter(|v| unsafe { CFGetTypeID(v.0) } == AXValueGetTypeID())?;
    let mut out = [0f64; 2];
    unsafe { AXValueGetValue(v.0, kind, out.as_mut_ptr().cast()) }.then_some(out)
}

fn questions(all: &[&str]) -> Option<El> {
    let names: Vec<El> = all.iter().filter_map(|n| name(n)).collect();
    let raw: Vec<Cf> = names.iter().map(|n| n.0).collect();
    let a = unsafe { CFArrayCreate(std::ptr::null_mut(), raw.as_ptr(), raw.len() as isize, &raw const kCFTypeArrayCallBacks) };
    (!a.is_null()).then(|| El(a))
}

fn shared(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let (l, t) = (a[0].max(b[0]), a[1].max(b[1]));
    let (r, u) = ((a[0] + a[2]).min(b[0] + b[2]), (a[1] + a[3]).min(b[1] + b[3]));
    (r - l > 2.0 && u - t > 2.0).then_some([l, t, r - l, u - t])
}

// What a field holds, or whether something is on. Of a password only its place is known.
fn value(role: &str, sub: &str, e: &El) -> String {
    match role {
        _ if sub == "AXSecureTextField" => "private, only the user fills it in".into(),
        "AXCheckBox" => e.number("AXValue").map_or(String::new(), |n| if n == 0 { "off" } else { "on" }.into()),
        "AXTextField" | "AXComboBox" => e.text("AXValue"),
        // A long document takes a while to come over.
        "AXTextArea" if e.number("AXNumberOfCharacters").is_some_and(|n| n < 500) => e.text("AXValue"),
        _ => String::new(),
    }
}

const WHAT: [&str; 8] = ["AXRole", "AXSubrole", "AXTitle", "AXDescription", "AXPlaceholderValue", "AXHelp", "AXPosition", "AXSize"];

fn kind(role: &str, sub: &str) -> Option<What> {
    Some(match role {
        "AXMenuBarItem" => What::Menu,
        "AXButton" | "AXMenuButton" | "AXPopUpButton" | "AXMenuItem" | "AXDisclosureTriangle" => What::Button,
        "AXRadioButton" if sub == "AXTabButton" => What::Tab,
        "AXRadioButton" | "AXCheckBox" => What::Check,
        "AXLink" => What::Link,
        "AXTextField" | "AXTextArea" | "AXComboBox" => What::Field,
        "AXStaticText" | "AXImage" => What::Text,
        "AXCell" | "AXRow" => What::Row,
        _ => return None,
    })
}

fn told(v: &[Option<El>], i: usize) -> String {
    v[i].as_ref().map_or(String::new(), |t| written(t.0))
}

fn placed_of(e: &El) -> Option<[f64; 4]> {
    let v = e.many(&questions(&WHAT)?);
    if v.len() == WHAT.len() { placed(&v) } else { None }
}

fn placed(v: &[Option<El>]) -> Option<[f64; 4]> {
    two(&v[6], 1).zip(two(&v[7], 2)).map(|(p, z)| [p[0], p[1], z[0], z[1]])
}

fn called(e: &El, v: &[Option<El>], role: &str, sub: &str) -> Vec<String> {
    let mut names = vec![told(v, 2), told(v, 3)];
    match role {
        "AXStaticText" => names.push(e.text("AXValue")),
        "AXTextField" | "AXTextArea" | "AXComboBox" => names.extend([told(v, 4), if sub == "AXSearchField" { "Search".into() } else { String::new() }]),
        _ => {}
    }
    names.retain(|t| !t.is_empty());
    if names.is_empty() && kind(role, sub).is_some_and(|k| k != What::Row) {
        names.extend(Some(told(v, 5)).filter(|t| !t.is_empty()));
    }
    names
}

// Where something from an earlier reading is now. None unless the app still has that very thing, under the same name, in the window in front.
pub fn again(t: &Thing) -> Option<[f64; 4]> {
    HANGS.set(false);
    let (e, mut pid) = (t.el.as_ref()?, 0);
    if unsafe { AXUIElementGetPid(e.0, &mut pid) } != 0 || front() != Some(pid) {
        return None;
    }
    let (win, own) = El::app(pid)?.get("AXFocusedWindow").zip(e.get("AXWindow"))?;
    if unsafe { CFEqual(win.0, own.0) } { placed_now(t) } else { None }
}

fn placed_now(t: &Thing) -> Option<[f64; 4]> {
    let e = t.el.as_ref()?;
    let v = e.many(&questions(&WHAT)?);
    if v.len() != WHAT.len() {
        return None;
    }
    let (role, sub) = (told(&v, 0), told(&v, 1));
    placed(&v).filter(|_| kind(&role, &sub) == Some(t.what)).filter(|_| {
        // The words in a row are among its names, after its own.
        let own = called(e, &v, &role, &sub);
        if t.what == What::Row { !own.is_empty() && t.names.starts_with(&own) } else { own == t.names }
    })
}

// The same, also while another app is in front.
pub fn place(t: &Thing) -> Option<[f64; 4]> {
    HANGS.set(false);
    placed_now(t)
}

// The pages in the front window of a browser, by the address and the title the browser has for them, and where that window is. Not the address bar, where anything can be typed. There can be more than one: panels, and two tabs side by side.
pub type Pages = (Vec<(String, String)>, [f64; 4]);

pub fn pages(pid: i32) -> Option<Pages> {
    HANGS.set(false);
    let start = Instant::now();
    let app = El::app(pid)?;
    let win = app.get("AXFocusedWindow").or_else(|| app.get("AXMainWindow"))?;
    let (at, mut found) = (placed_of(&win)?, Vec::new());
    let mut todo = VecDeque::from([win]);
    while let Some(e) = todo.pop_front() {
        let role = e.text("AXRole");
        if start.elapsed() > Duration::from_millis(400) || HANGS.get() {
            return None;
        }
        if role == "AXWebArea" {
            let url = e.get("AXURL").filter(|u| unsafe { CFGetTypeID(u.0) == CFURLGetTypeID() }).map_or(String::new(), |u| written(unsafe { CFURLGetString(u.0) }));
            found.push((url, e.text("AXTitle")));
        } else if role != "AXToolbar" && kind(&role, "").is_none_or(|k| k == What::Row) {
            todo.extend(e.all("AXChildren"));
        }
    }
    if found.is_empty() {
        describe(&app, pid);
    }
    Some((found, at))
}

// Everything with a name that shows in the window in front and its menu bar, and whether that is really all of it.
pub fn things(pid: i32, most: Duration) -> (Vec<Thing>, bool) {
    let (start, mut found) = (Instant::now(), Vec::new());
    HANGS.set(false);
    let Some((app, asked)) = El::app(pid).zip(questions(&WHAT)) else { return (found, false) };
    // While the screen is locked, an app gives itself as its window.
    let win = app.get("AXFocusedWindow").or_else(|| app.get("AXMainWindow")).or_else(|| app.all("AXWindows").into_iter().next()).filter(|w| w.text("AXRole") != "AXApplication");
    let everywhere = [f64::MIN / 4.0, f64::MIN / 4.0, f64::MAX / 2.0, f64::MAX / 2.0];
    let mut todo: VecDeque<(El, [f64; 4])> = win.into_iter().chain(bar(&app)).map(|e| (e, everywhere)).collect();
    while let Some((e, clip)) = todo.pop_front() {
        if start.elapsed() > most || HANGS.get() {
            return (found, false);
        }
        let v = e.many(&asked);
        if v.len() != WHAT.len() {
            continue;
        }
        let (role, sub) = (told(&v, 0), told(&v, 1));
        let at = placed(&v).filter(|a| a[2] > 0.0 && a[3] > 0.0);
        let seen = match at {
            Some(a) => match shared(a, clip) {
                Some(seen) => Some(seen),
                None => continue,
            },
            None => None,
        };
        let (what, mut names, e) = (kind(&role, &sub), called(&e, &v, &role, &sub), Arc::new(e));
        // In lists a name is often a field that can be renamed.
        if role == "AXTextField" && names.is_empty() && sub != "AXSecureTextField" {
            names.push(e.text("AXValue"));
            names.retain(|t| !t.is_empty());
            found.extend(seen.filter(|_| !names.is_empty()).map(|at| Thing { names, what: What::Text, at, path: Vec::new(), value: String::new(), el: None }));
            continue;
        }
        let named = !names.is_empty();
        if let (Some(what), Some(at), true) = (what, seen, named) {
            found.push(Thing { names, what, at, path: Vec::new(), value: value(&role, &sub, &e), el: Some(e.clone()) });
        }
        // What is in a closed menu, or only repeats the name of its button, does not matter.
        if matches!(what, Some(What::Menu | What::Text | What::Field)) || what.is_some_and(|k| k != What::Row) && named {
            continue;
        }
        let inner = if ["AXScrollArea", "AXWebArea", "AXWindow", "AXSheet", "AXOutline", "AXTable", "AXList"].contains(&role.as_str()) { seen.unwrap_or(clip) } else { clip };
        let some = match role.as_str() {
            "AXOutline" | "AXTable" => e.all("AXVisibleRows"),
            "AXList" => e.all("AXVisibleChildren"),
            _ => Vec::new(),
        };
        let inside = if some.is_empty() { e.all("AXChildren") } else { some };
        todo.extend(inside.into_iter().map(|c| (c, inner)));
    }
    if found.iter().filter(|t| t.what != What::Menu).count() < 5 {
        describe(&app, pid);
    }
    (found, !HANGS.get())
}

// The menus of an app. macOS gives each of them twice.
fn bar(app: &El) -> Vec<El> {
    let mut seen = Vec::new();
    let mut all = app.get("AXMenuBar").map_or(Vec::new(), |b| b.all("AXChildren"));
    all.retain(|m| {
        let title = m.text("AXTitle");
        let new = !seen.contains(&title);
        seen.push(title);
        new
    });
    all
}

// What is in the menus of the app in front, all closed; each is where its menu begins.
pub fn menus(pid: i32, most: Duration) -> (Vec<Thing>, bool) {
    let (start, mut found) = (Instant::now(), Vec::new());
    HANGS.set(false);
    let Some((app, asked)) = El::app(pid).zip(questions(&WHAT)) else { return (found, false) };
    let mut todo: VecDeque<(El, Option<[f64; 4]>, Vec<String>)> = bar(&app).into_iter().map(|e| (e, None, Vec::new())).collect();
    while let Some((e, at, mut path)) = todo.pop_front() {
        if start.elapsed() > most || HANGS.get() {
            return (found, false);
        }
        let v = e.many(&asked);
        if v.len() != WHAT.len() {
            continue;
        }
        let (role, title) = (told(&v, 0), told(&v, 2));
        let at = at.or_else(|| placed(&v));
        if role != "AXMenu" {
            if title.is_empty() {
                continue;
            }
            let inside = !path.is_empty();
            path.push(title.clone());
            if let Some(at) = at.filter(|_| inside) {
                found.push(Thing { names: vec![title], what: What::Button, at, path: path.clone(), value: String::new(), el: None });
            }
        }
        // Deeper than a menu in a menu are lists like fonts and recent files.
        if path.len() < 3 {
            todo.extend(e.all("AXChildren").into_iter().map(|c| (c, at, path.clone())));
        }
    }
    (found, true)
}

// Browsers and apps built on Electron only name what is in their window once an assistant asks for it. It takes them a moment, so it helps from the next look on.
fn describe(app: &El, pid: i32) {
    // Chromium starts on the page when it is asked for its role, and may stop again later.
    app.text("AXRole");
    static ASKED: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if !asked.contains(&pid) {
        asked.push(pid);
        app.flag("AXManualAccessibility", true);
    }
}

// The words on what is at a point of the screen: its own, and those of the button it is part of. Also whether that is all of it: an app that hangs tells only a part or nothing.
pub fn at(x: f64, y: f64) -> (Vec<String>, bool) {
    let mut whole = true;
    let on = |w: &&mac::Win| x >= w.at[0] && y >= w.at[1] && x < w.at[0] + w.at[2] && y < w.at[1] + w.at[3];
    // What floats on top may be a see-through layer of some other program, so the ordinary window under it is asked too.
    let mut pids: Vec<i32> = [mac::all_windows(), mac::windows()].iter().filter_map(|all| all.iter().find(on).map(|w| w.pid)).collect();
    pids.dedup();
    // Menus and pop-ups are not among the windows; they belong to the app in front.
    pids.extend(front().filter(|p| !pids.contains(p)));
    let mut found = Vec::new();
    for pid in pids {
        let Some(app) = El::app(pid) else { continue };
        let (mut hit, before) = (std::ptr::null_mut(), found.len());
        HANGS.set(false);
        let err = unsafe { AXUIElementCopyElementAtPosition(app.0, x as f32, y as f32, &mut hit) };
        if err != 0 || hit.is_null() {
            whole &= err != NO_ANSWER;
            describe(&app, pid);
            continue;
        }
        let mut e = El(hit);
        let (names, mut role, mut above) = e.who();
        found.extend(names);
        whole &= !role.is_empty();
        const PRESSED: [&str; 5] = ["AXButton", "AXMenuItem", "AXMenuButton", "AXLink", "AXPopUpButton"];
        let mut names = Vec::new();
        for _ in 0..4 {
            if PRESSED.contains(&role.as_str()) {
                found.append(&mut names);
                found.extend(e.all("AXChildren").iter().take(6).flat_map(El::names));
                break;
            }
            let Some(p) = above else { break };
            e = p;
            (names, role, above) = e.who();
        }
        whole &= !HANGS.get();
        if found.len() == before {
            describe(&app, pid);
        }
    }
    found.dedup();
    (found, whole)
}

// Presses what is at a point without the mouse. False if that did not happen and the mouse has to do it.
pub fn press((x, y): (f64, f64)) -> bool {
    let on = |w: &&mac::Win| x >= w.at[0] && y >= w.at[1] && x < w.at[0] + w.at[2] && y < w.at[1] + w.at[3];
    let (all, over) = (mac::windows(), mac::all_windows());
    // A click also brings a window to the front, and what floats above one may be there to catch it. The Dock always has a see-through window over the whole screen, so only macOS knows.
    let bare = |w: &&mac::Win| over.iter().take_while(|o| o != w).filter(on).all(|o| o.pid != w.pid) && reached(x, y) == Some(w.pid);
    all.first().filter(on).filter(|w| front() == Some(w.pid)).filter(bare).is_some_and(|w| press_in(w.pid, x, y))
}

fn hit((x, y): (f64, f64)) -> Option<El> {
    HANGS.set(false);
    let (all, mut hit) = (El(AXUIElementCreateSystemWide()), std::ptr::null_mut());
    let err = unsafe { AXUIElementCopyElementAtPosition(all.0, x as f32, y as f32, &mut hit) };
    (err == 0 && !hit.is_null()).then(|| El(hit))
}

// The app a click at a point would go to.
fn reached(x: f64, y: f64) -> Option<i32> {
    let (e, mut pid) = (hit((x, y))?, 0);
    (unsafe { AXUIElementGetPid(e.0, &mut pid) } == 0).then_some(pid)
}

// What was at the spot when a click was checked, and the name it was looked up by.
type Aim = ((f64, f64), String, El);
static AIM: Mutex<Option<Aim>> = Mutex::new(None);

pub fn aim(at: (f64, f64), name: &str) {
    let e = hit(at);
    *lock(&AIM) = e.map(|e| (at, name.into(), e));
}

// Whether a window or a menu came there since. Without a clear answer it did not.
fn astray((x, y): (f64, f64), now: &El) -> bool {
    let aim = lock(&AIM);
    let Some((_, name, was)) = aim.as_ref().filter(|a| (a.0.0 - x).hypot(a.0.1 - y) < 1.0) else { return false };
    let is = |e: &El| unsafe { CFEqual(e.0, now.0) };
    let mut up = was.get("AXParent");
    let inside = is(was) || (0..5).any(|_| {
        let Some(e) = up.take() else { return false };
        up = e.get("AXParent");
        is(&e)
    });
    // Some apps make a new element for every question.
    let alike = || was.text("AXRole") == now.text("AXRole") && placed_of(was).is_some_and(|p| Some(p) == placed_of(now));
    !inside && !alike() && !HANGS.get() && (name.is_empty() || !at(x, y).0.contains(name))
}

pub fn covered(at: (f64, f64)) -> bool {
    hit(at).is_some_and(|now| astray(at, &now))
}

fn press_in(pid: i32, x: f64, y: f64) -> bool {
    // Not what opens a menu: the app answers only once that is closed again.
    const CAN: [&str; 5] = ["AXButton", "AXLink", "AXCheckBox", "AXRadioButton", "AXDisclosureTriangle"];
    HANGS.set(false);
    let Some(app) = El::app(pid) else { return false };
    let mut hit = std::ptr::null_mut();
    if unsafe { AXUIElementCopyElementAtPosition(app.0, x as f32, y as f32, &mut hit) } != 0 || hit.is_null() {
        return false;
    }
    let mut e = El(hit);
    if astray((x, y), &e) {
        return false;
    }
    for _ in 0..4 {
        let [role, up, at, size] = e.ask(["AXRole", "AXParent", "AXPosition", "AXSize"]);
        if role.is_some_and(|r| CAN.contains(&written(r.0).as_str())) {
            crate::view::pressing(two(&at, 1).zip(two(&size, 2)).map(|(p, z)| [p[0], p[1], z[0], z[1]]));
            return e.can("AXPress") && pressed(e.push(pid));
        }
        let Some(p) = e.sure(up, "AXParent") else { return false };
        e = p;
    }
    false
}

// Whether a click at a point would go to that very thing, and nothing lies over it.
pub fn reaches(t: &Thing, (x, y): (f64, f64)) -> bool {
    HANGS.set(false);
    let (Some(want), all, mut hit) = (t.el.as_ref(), El(AXUIElementCreateSystemWide()), std::ptr::null_mut()) else { return false };
    if unsafe { AXUIElementCopyElementAtPosition(all.0, x as f32, y as f32, &mut hit) } != 0 || hit.is_null() {
        return false;
    }
    let mut e = Some(El(hit));
    (0..6).any(|_| {
        let Some(at) = e.take() else { return false };
        // Some apps make a new element for every question.
        let same = unsafe { CFEqual(at.0, want.0) } || t.what == What::Row && {
            let (names, role, _) = at.who();
            kind(&role, "") == Some(What::Row) && names.first() == t.names.first()
        };
        e = at.get("AXParent");
        same
    })
}

// An app that shows a question because of the press does not answer until that is gone, so without a clear no it counts as pressed: never twice.
fn pressed(err: i32) -> bool {
    !UNABLE.contains(&err)
}

// Whether what is at a point can be scrolled. A tab or a toolbar cannot, and swallows it; an app that does not say gets the benefit of the doubt.
pub fn scrolls((x, y): (f64, f64)) -> bool {
    HANGS.set(false);
    let (Some(app), mut hit) = (front().and_then(El::app), std::ptr::null_mut()) else { return true };
    if unsafe { AXUIElementCopyElementAtPosition(app.0, x as f32, y as f32, &mut hit) } != 0 || hit.is_null() {
        return true;
    }
    let mut e = El(hit);
    for _ in 0..80 {
        match e.text("AXRole").as_str() {
            "AXScrollArea" | "AXWebArea" => return true,
            "AXWindow" => return false,
            _ => {}
        }
        let Some(p) = e.get("AXParent") else { break };
        e = p;
    }
    true
}

pub fn front() -> Option<i32> {
    mac::front_app().or_else(|| mac::windows().first().map(|w| w.pid))
}

// The window where the user picks files, if the app in front has one open: whether its Open button can be pressed, as far as that is told.
pub fn picker() -> Option<bool> {
    HANGS.set(false);
    let app = front().and_then(El::app)?;
    let is = |w: &El| w.text("AXIdentifier") == "open-panel";
    let focused = app.get("AXFocusedWindow");
    let above = focused.as_ref().and_then(|w| w.get("AXParent"));
    let near: Vec<El> = focused.into_iter().chain(above).chain(app.all("AXWindows")).collect();
    let found = near.iter().position(is).map(|i| near[i].can_open());
    // Browsers hang it on their own window.
    found.or_else(|| near.iter().flat_map(|w| w.all("AXSheets").into_iter().chain(w.all("AXChildren"))).find(is).map(|w| w.can_open()))
}

// Whether the text cursor is in a field, and whether that one is for searching.
pub fn field() -> Option<bool> {
    HANGS.set(false);
    let at = front().and_then(El::app).and_then(|app| app.get("AXFocusedUIElement"))?;
    ["AXTextField", "AXComboBox", "AXTextArea"].contains(&at.text("AXRole").as_str()).then(|| at.text("AXSubrole") == "AXSearchField")
}

// Whether the text cursor is in a field at that place.
pub fn typing_at((x, y): (f64, f64)) -> bool {
    HANGS.set(false);
    let at = front().and_then(El::app).and_then(|app| app.get("AXFocusedUIElement")).filter(|e| ["AXTextField", "AXComboBox", "AXTextArea"].contains(&e.text("AXRole").as_str()));
    !crate::mcp::dry() && at.and_then(|e| placed_of(&e)).is_some_and(|a| x >= a[0] && y >= a[1] && x <= a[0] + a[2] && y <= a[1] + a[3])
}

pub fn typing() -> bool {
    field() == Some(false)
}

// Whether the text cursor is in a field that says it has nothing in it.
pub fn empty() -> bool {
    typing() && front().and_then(El::app).and_then(|app| app.get("AXFocusedUIElement")).and_then(|e| e.number("AXNumberOfCharacters")) == Some(0)
}

fn end(t: &str, n: usize) -> String {
    t.chars().skip(t.chars().count().saturating_sub(n)).collect()
}

// Whether a field has in it what was typed, or what is there instead. None when that says nothing: an app that sends at Return empties its field, or leaves only an invisible character.
fn took(typed: &str, there: &str) -> Option<Result<(), String>> {
    let bare = |t: &str| t.chars().filter(|c| c.is_alphanumeric() || "@._-".contains(*c)).collect::<String>().to_lowercase();
    if bare(there).contains(&end(&bare(typed), 60)) {
        return Some(Ok(()));
    }
    (!typed.ends_with('\n') && !bare(there).is_empty()).then(|| Err(end(there, 120)))
}

// The same for the field with the text cursor. None also when the app does not tell, and for passwords.
pub fn holds(typed: &str) -> Option<Result<(), String>> {
    if !typed.chars().any(char::is_alphanumeric) {
        return None;
    }
    HANGS.set(false);
    let field = front().and_then(El::app)?.get("AXFocusedUIElement")?;
    if !["AXTextField", "AXComboBox", "AXTextArea"].contains(&field.text("AXRole").as_str()) || field.text("AXSubrole") == "AXSecureTextField" {
        return None;
    }
    let start = Instant::now();
    loop {
        let r = took(typed, &field.text("AXValue"));
        if r == Some(Ok(())) || r.is_none() && typed.ends_with('\n') || start.elapsed() > Duration::from_millis(300) || HANGS.get() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

// What the user selected in the window in front, unless it is a password.
pub fn selected() -> Option<String> {
    const MOST: usize = 12_000;
    let t = if crate::mcp::dry() {
        std::env::var("DIVE_SELECTED").ok()?
    } else {
        HANGS.set(false);
        let e = front().and_then(El::app)?.get("AXFocusedUIElement")?;
        (e.text("AXSubrole") != "AXSecureTextField" && crate::list::front_area().is_ok()).then(|| e.text("AXSelectedText"))?
    };
    Some(t).filter(|t| !t.trim().is_empty() && t.len() <= MOST)
}

// Where the next key press goes.
pub fn focus() -> Focus {
    if crate::mcp::dry() && std::env::var_os("DIVE_FRONT").is_some() {
        return Focus { app: crate::mcp::front(), ..Default::default() };
    }
    HANGS.set(false);
    let Some(app) = front().and_then(El::app) else { return Focus::default() };
    let [title, win, at] = app.ask(["AXTitle", "AXFocusedWindow", "AXFocusedUIElement"]);
    let mut f = Focus { app: title.map_or(String::new(), |t| written(t.0)), ..Default::default() };
    if let Some(w) = app.sure(win, "AXFocusedWindow") {
        let [title, button] = w.ask(["AXTitle", "AXDefaultButton"]);
        f.window = title.map_or(String::new(), |t| written(t.0));
        f.default = w.sure(button, "AXDefaultButton").and_then(|b| b.names().into_iter().next()).unwrap_or_default();
    }
    match app.sure(at, "AXFocusedUIElement") {
        Some(e) => {
            let (names, role, _) = e.who();
            f.role = if e.text("AXSubrole") == "AXSearchField" { "AXSearchField".into() } else { role };
            f.field = names;
        }
        // Apps built on Electron describe themselves only once asked to.
        None => drop(app.flag("AXManualAccessibility", true)),
    }
    // It takes many questions, and only matters where Return would send.
    f.picks = crate::gate::sends_on_return(&f) && picker().is_some();
    f
}

// The window of an app, by its name and maybe part of its title, or the one in front.
fn pick(app: &str, title: &str) -> Result<(El, Option<El>, String), String> {
    let pid = if app.is_empty() {
        front().ok_or("There is no window in front")?
    } else {
        let want = app.to_lowercase();
        let all = mac::owners();
        let found = all.iter().find(|(_, n)| n.to_lowercase() == want).or_else(|| all.iter().find(|(_, n)| n.to_lowercase().contains(&want)));
        found.ok_or(format!("{app} has no window. Open right now: {}", all.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ")))?.0
    };
    let el = El::app(pid).ok_or("That app does not answer")?;
    let who = el.text("AXTitle");
    let win = if title.is_empty() {
        el.get("AXFocusedWindow").or_else(|| el.get("AXMainWindow")).or_else(|| el.all("AXWindows").into_iter().next())
    } else {
        el.all("AXWindows").into_iter().find(|w| w.text("AXTitle").to_lowercase().contains(&title.to_lowercase()))
    };
    Ok((el, win, if who.is_empty() { app.to_string() } else { who }))
}

// A window goes to a place, in points.
fn put(w: &El, x: f64, y: f64, wide: f64, high: f64) -> bool {
    w.flag("AXFullScreen", false);
    w.flag("AXMinimized", false);
    // Size, place, size: an app may refuse a size that would stick out where the window is now.
    let sized = w.pair("AXSize", 2, wide, high);
    let placed = w.pair("AXPosition", 1, x, y);
    w.pair("AXSize", 2, wide, high);
    sized || placed
}

fn beside(one: &str, other: &str) -> Result<String, String> {
    let (left, first, a) = pick(one, "")?;
    let (right, second, b) = pick(other, "")?;
    let same = a == b;
    let mut all = if same { left.all("AXWindows").into_iter().filter(|w| w.text("AXSubrole") == "AXStandardWindow").collect::<Vec<_>>() } else { Vec::new() }.into_iter();
    let (Some(first), Some(second)) = (if same { all.next() } else { first }, if same { all.next() } else { second }) else {
        return Err(if same { format!("{a} has only one window") } else { format!("{a} and {b} do not both have a window") });
    };
    let (x, y, wide, high) = mac::visible();
    let half = wide / 2.0;
    let ok = put(&first, x, y, half, high) & put(&second, x + half, y, wide - half, high);
    right.flag("AXFrontmost", true);
    second.act("AXRaise");
    left.flag("AXFrontmost", true);
    first.act("AXRaise");
    if ok { Ok(format!("{a} is left of {b}")) } else { Err(format!("One of them would not let its window do that: {a}, {b}")) }
}

pub fn window(a: &Value) -> Result<String, String> {
    let s = |k: &str| a[k].as_str().unwrap_or("").trim();
    let to = s("do");
    if to == "beside" {
        HANGS.set(false);
        return if s("with").is_empty() { Err("Beside which app? Give with".into()) } else { beside(s("app"), s("with")) };
    }
    HANGS.set(false);
    if to == "list" {
        let all: Vec<String> = mac::owners()
            .into_iter()
            .filter_map(|(pid, n)| {
                HANGS.set(false);
                let titles: Vec<String> = El::app(pid)?.all("AXWindows").iter().map(|w| format!("\"{}\"{}", w.text("AXTitle"), if w.is("AXMinimized") { " (minimized)" } else { "" })).collect();
                (!titles.is_empty()).then(|| format!("{n}: {}", titles.join(", ")))
            })
            .collect();
        return Ok(if all.is_empty() { "No windows are open".into() } else { all.join("; ") });
    }
    if s("app") == "*" {
        if !["hide", "show", "minimize"].contains(&to) {
            return Err("For all apps at once only hide, show and minimize work".into());
        }
        for (pid, _) in mac::owners() {
            if let Some(e) = El::app(pid) {
                if to != "minimize" {
                    e.flag("AXHidden", to == "hide");
                } else {
                    for w in e.all("AXWindows") {
                        w.flag("AXMinimized", true);
                    }
                }
            }
        }
        return Ok(if to == "show" { "Hidden windows are back" } else { "All windows are out of sight" }.into());
    }
    HANGS.set(false);
    let (app, win, who) = pick(s("app"), s("title"))?;
    if ["hide", "show"].contains(&to) {
        let ok = app.flag("AXHidden", to == "hide") && (to == "hide" || app.flag("AXFrontmost", true));
        return if ok { Ok(format!("{who}: {to}")) } else { Err(format!("{who} would not {to}")) };
    }
    let w = win.ok_or(format!("{who} has no such window"))?;
    let raise = || app.flag("AXFrontmost", true) && w.act("AXRaise");
    let (sx, sy, sw, shh) = mac::visible();
    let half = (sw / 2.0, shh / 2.0);
    let place = |x: f64, y: f64, wide: f64, high: f64| put(&w, x, y, wide, high);
    let ok = match to {
        "front" => raise(),
        "minimize" => w.flag("AXMinimized", true),
        "restore" => w.flag("AXFullScreen", false) && w.flag("AXMinimized", false) | raise(),
        "close" => w.get("AXCloseButton").is_some_and(|b| b.act("AXPress")),
        "fullscreen" => w.flag("AXFullScreen", true),
        "fill" => place(sx, sy, sw, shh),
        "left" => place(sx, sy, half.0, shh),
        "right" => place(sx + half.0, sy, half.0, shh),
        "top" => place(sx, sy, sw, half.1),
        "bottom" => place(sx, sy + half.1, sw, half.1),
        "top_left" => place(sx, sy, half.0, half.1),
        "top_right" => place(sx + half.0, sy, half.0, half.1),
        "bottom_left" => place(sx, sy + half.1, half.0, half.1),
        "bottom_right" => place(sx + half.0, sy + half.1, half.0, half.1),
        "center" => place(sx + sw * 0.15, sy + shh * 0.1, sw * 0.7, shh * 0.8),
        "place" => {
            let n = |k: &str| a[k].as_f64();
            let k = mac::scale();
            let spot = n("x").zip(n("y")).map(|(x, y)| (x * k, y * k));
            let size = n("w").zip(n("h")).filter(|(w, h)| *w > 40.0 && *h > 40.0).map(|(w, h)| (w * k, h * k));
            let sized = size.is_some_and(|(wide, high)| w.pair("AXSize", 2, wide, high));
            spot.is_some_and(|(x, y)| w.pair("AXPosition", 1, x, y)) | sized
        }
        other => return Err(format!("Unknown: {other}")),
    };
    if ok { Ok(format!("{who}: {to}")) } else { Err(format!("{who} would not let its window do that")) }
}

// Where every window is, to put it back there later.
pub fn layout() -> Vec<Value> {
    let mut all = Vec::new();
    for (pid, name) in mac::owners() {
        HANGS.set(false);
        let Some(app) = El::app(pid).filter(|a| !a.is("AXHidden")) else { continue };
        for w in app.all("AXWindows").iter().filter(|w| !w.is("AXMinimized")) {
            let (Some([x, y]), Some([wide, high])) = (two(&w.get("AXPosition"), 1), two(&w.get("AXSize"), 2)) else { continue };
            let title = w.text("AXTitle");
            // What a private window is called stays out of the file.
            let title = if crate::private::is(&name, &title) { String::new() } else { title };
            all.push(json!({ "app": name, "title": title, "at": [x, y, wide, high], "full": w.is("AXFullScreen") }));
        }
    }
    all
}

// Puts the windows back, opening the apps that are gone. Gives how many are in place, and which apps have no window for it.
pub fn arrange(saved: &[Value], stop: &dyn Fn() -> bool) -> (usize, Vec<String>) {
    let mut names: Vec<&str> = saved.iter().filter_map(|w| w["app"].as_str()).collect();
    names.dedup();
    let pid = |name: &str| mac::owners().into_iter().find(|(_, n)| n == name).map(|o| o.0);
    let opened: Vec<&str> = names.iter().copied().filter(|n| pid(n).is_none() && mac::open_app(n).is_ok()).collect();
    let until = Instant::now() + Duration::from_secs(if opened.is_empty() { 0 } else { 10 });
    while Instant::now() < until && !stop() && opened.iter().any(|n| pid(n).is_none()) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let (mut placed, mut missing) = (0, Vec::new());
    for name in names {
        if stop() {
            break;
        }
        HANGS.set(false);
        let app = pid(name).and_then(El::app);
        let mut free = app.as_ref().map_or(Vec::new(), |a| {
            a.flag("AXHidden", false);
            a.all("AXWindows")
        });
        let mut mine: Vec<&Value> = saved.iter().filter(|w| w["app"] == name).collect();
        // Those that are still called the same first; the others take what is left.
        let known = |w: &El, s: &Value| s["title"].as_str().is_some_and(|t| !t.is_empty() && w.text("AXTitle") == t);
        mine.sort_by_key(|s| !free.iter().any(|w| known(w, s)));
        let before = placed;
        for s in mine {
            if free.is_empty() {
                break;
            }
            let w = free.remove(free.iter().position(|w| known(w, s)).unwrap_or(0));
            w.flag("AXMinimized", false);
            if s["full"] == true {
                placed += usize::from(w.is("AXFullScreen") || w.flag("AXFullScreen", true));
                continue;
            }
            w.flag("AXFullScreen", false);
            let n = |i: usize| s["at"][i].as_f64().unwrap_or(0.0);
            let sized = w.pair("AXSize", 2, n(2), n(3));
            let moved = w.pair("AXPosition", 1, n(0), n(1));
            w.pair("AXSize", 2, n(2), n(3));
            placed += usize::from(sized || moved);
        }
        if placed == before {
            missing.push(name.to_string());
        }
    }
    (placed, missing)
}

static TINTED: AtomicBool = AtomicBool::new(false);

// The colors of the whole screen, live, whatever is on it. macOS drops this by itself when Dive quits.
pub fn filter(a: &Value) -> Result<String, String> {
    let kind = a["kind"].as_str().unwrap_or("");
    let much = a["amount"].as_f64().unwrap_or(match kind {
        "dim" => 50.0,
        _ => 60.0,
    });
    let much = (much.clamp(0.0, 95.0) / 100.0) as f32;
    let d = CGMainDisplayID();
    let set = |lo: [f32; 3], hi: [f32; 3], g: f32| CGSetDisplayTransferByFormula(d, lo[0], hi[0], g, lo[1], hi[1], g, lo[2], hi[2], g) == 0;
    let ok = match kind {
        "off" => {
            plain();
            return Ok("The screen has its own colors again".into());
        }
        "invert" => set([1.0; 3], [0.0; 3], 1.0),
        "dim" => set([0.0; 3], [1.0 - much; 3], 1.0),
        "contrast" => set([0.0; 3], [1.0; 3], 1.0 + much),
        "brighten" => set([0.0; 3], [1.0; 3], 1.0 - much * 0.8),
        "tint" => {
            let c = match crate::ink::color(a["color"].as_str().unwrap_or("")) {
                Some(crate::ink::Paint::One(c)) => c,
                _ => return Err("Give one color, like orange or #ff8800".into()),
            };
            let most = c.iter().fold(1.0f64, |m, v| m.max(*v));
            set([0.0; 3], c.map(|v| 1.0 - much * (1.0 - (v / most) as f32)), 1.0)
        }
        _ => return Err("Give invert, dim, brighten, tint, contrast or off".into()),
    };
    TINTED.store(ok, SeqCst);
    if ok { Ok(format!("The whole screen: {kind}. {}", crate::paint::UNSEEN)) } else { Err("macOS would not change the screen's colors".into()) }
}

pub fn plain() -> bool {
    let was = TINTED.swap(false, SeqCst);
    if was {
        CGDisplayRestoreColorSyncSettings();
    }
    was
}

// The words right at a point and those close by, read from a picture of the screen, for apps that do not describe themselves.
pub fn read_at(x: f64, y: f64) -> (Vec<String>, Vec<String>) {
    let (area, at) = around((x, y), mac::screen());
    let Some(p) = crate::view::part(area) else { return Default::default() };
    let k = p.w as f64 / area[2];
    let words = crate::ink::words(&p, false);
    let close = |w: &crate::ink::Word| w.at.x < (at.0 + 60.0) * k && w.at.x + w.at.w > (at.0 - 60.0) * k;
    let beside = runs(&words).into_iter().filter(|r| r.clone().any(|i| close(&words[i]))).map(|r| said(&words, r)).collect();
    (near(&words, (at.0 * k, at.1 * k)), beside)
}

// A small area around a point, cut off at the edge of the screen, and where in it the point is.
fn around((x, y): (f64, f64), (sx, sy, sw, sh): (f64, f64, f64, f64)) -> ([f64; 4], (f64, f64)) {
    let (l, t) = ((x - 130.0).max(sx).floor(), (y - 26.0).max(sy).floor());
    let (r, b) = ((x + 130.0).min(sx + sw).ceil(), (y + 26.0).min(sy + sh).ceil());
    ([l, t, (r - l).max(1.0), (b - t).max(1.0)], (x - l, y - t))
}

// Words that belong together: side by side on one line.
fn runs(words: &[crate::ink::Word]) -> Vec<std::ops::Range<usize>> {
    let mut all: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let before = i.checked_sub(1).map(|b| &words[b]);
        match all.last_mut() {
            Some(r) if before.is_some_and(|b| b.line == w.line && w.at.x - b.at.x - b.at.w < b.at.h.max(w.at.h) * 0.8) => r.end = i + 1,
            _ => all.push(i..i + 1),
        }
    }
    all
}

fn said(words: &[crate::ink::Word], r: std::ops::Range<usize>) -> String {
    words[r].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
}

// The word at a point of a picture, together with its neighbours.
pub fn near(words: &[crate::ink::Word], (x, y): (f64, f64)) -> Vec<String> {
    let on = |w: &crate::ink::Word| {
        let slack = w.at.h * 0.9;
        x >= w.at.x - slack && x <= w.at.x + w.at.w + slack && y >= w.at.y - slack && y <= w.at.y + w.at.h + slack
    };
    runs(words).into_iter().find(|r| words[r.clone()].iter().any(on)).map(|r| said(words, r)).into_iter().collect()
}

pub const SLOW: Duration = Duration::from_millis(400);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_pressed_twice() {
        assert!(pressed(0) && pressed(NO_ANSWER) && pressed(-25200));
        assert!(UNABLE.iter().all(|e| !pressed(*e)));
        assert!(!press_in(-1, 10.0, 10.0));
    }

    // Presses a button in a window of another program, outside the screen: PRESS_IN is its number and the point, like 123,-3000,400.
    #[test]
    #[ignore]
    fn presses_without_the_mouse() {
        let v: Vec<f64> = std::env::var("PRESS_IN").unwrap_or_default().split(',').filter_map(|n| n.parse().ok()).collect();
        let [pid, x, y] = v[..] else { panic!("PRESS_IN") };
        let before = mac::pointer();
        for _ in 0..5 {
            let t = Instant::now();
            println!("pressed: {} in {:?}", press_in(pid as i32, x, y), t.elapsed());
        }
        assert_eq!(mac::pointer(), before);
    }

    #[test]
    fn a_sent_message_is_no_failure() {
        assert_eq!((took("Hello Tom", "Hello Tom"), took("one\ntwo", "one\ntwo\n"), took("yes\n", "said yes")), (Some(Ok(())), Some(Ok(())), Some(Ok(()))));
        assert_eq!((took("five more minutes\n", "\u{feff}"), took("five more minutes\n", ""), took("Hello", "\u{feff}"), took("yes\n", "Message Tom")), (None, None, None, None));
        assert_eq!(took("Hello", "Search"), Some(Err("Search".into())));
    }

    #[test]
    fn a_password_is_never_read() {
        let me = El::app(std::process::id() as i32).unwrap();
        for role in ["AXTextField", "AXTextArea", "AXComboBox"] {
            assert!(value(role, "AXSecureTextField", &me).starts_with("private"));
        }
        assert!(value("AXButton", "", &me).is_empty() && value("AXTextArea", "", &me).is_empty());
    }

    #[test]
    fn what_is_missing_is_simply_not_there() {
        let me = El::app(std::process::id() as i32).unwrap();
        assert!(me.get("AXNothingLikeThis").is_none() && me.text("AXFocusedWindow").is_empty() && me.all("AXWindows").is_empty() && !me.is("AXHidden"));
        assert!(El::app(-1).is_none_or(|e| e.get("AXTitle").is_none()));
        // These ask whatever is on the screen now; any answer will do.
        focus();
        for (x, y) in [(0.0, 0.0), (300.0, 300.0), (-50.0, 99999.0)] {
            at(x, y);
        }
        assert!(window(&serde_json::json!({ "do": "front", "app": "No Such App 123" })).is_err() && window(&serde_json::json!({ "do": "nonsense" })).is_err());
    }

    // What is read in the middle of small pictures, as around a click: INK_IN, separated by commas.
    #[test]
    #[ignore]
    fn in_the_middle_of_pictures() {
        for f in std::env::var("INK_IN").unwrap_or_default().split(',') {
            let p = crate::ink::Picture::open(std::path::Path::new(f)).expect("a picture");
            let mid = (p.w as f64 / 2.0, p.h as f64 / 2.0);
            for careful in [false, true] {
                let t = std::time::Instant::now();
                let all = crate::ink::words(&p, careful);
                println!("{f} careful {careful}: {:?} of {:?} in {:?}", near(&all, mid), all.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), t.elapsed());
            }
        }
    }

    #[test]
    fn a_click_at_the_edge_is_still_in_the_picture() {
        let screen = (0.0, 0.0, 1512.0, 982.0);
        assert_eq!(around((600.0, 400.0), screen), ([470.0, 374.0, 260.0, 52.0], (130.0, 26.0)));
        assert_eq!(around((70.0, 10.0), screen), ([0.0, 0.0, 200.0, 36.0], (70.0, 10.0)));
        assert_eq!(around((1500.0, 980.0), screen), ([1370.0, 954.0, 142.0, 28.0], (130.0, 26.0)));
    }

    #[test]
    fn a_word_is_read_with_its_neighbours() {
        let w = |text: &str, line, x: f64| crate::ink::Word { text: text.into(), line, at: crate::face::Rect { x, y: line as f64 * 40.0, w: 50.0, h: 16.0 } };
        let all = [w("Place", 1, 100.0), w("your", 1, 156.0), w("order", 1, 212.0), w("Back", 1, 400.0), w("Total", 2, 100.0)];
        assert_eq!(near(&all, (180.0, 48.0)), ["Place your order"]);
        assert_eq!(near(&all, (420.0, 48.0)), ["Back"]);
        assert!(near(&all, (600.0, 48.0)).is_empty());
    }
}
