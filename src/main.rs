mod ahead;
mod aside;
mod ax;
mod brain;
mod captions;
mod careful;
mod desk;
mod dock;
mod ears;
mod echo;
mod drawl;
mod engine;
mod events;
mod extra;
mod field;
mod face;
mod files;
mod film;
mod follow;
mod game;
mod gate;
mod hand;
mod ink;
mod keys;
mod later;
mod learn;
mod list;
mod local;
mod login;
mod mac;
mod mcp;
mod memory;
mod mind;
mod net;
mod noise;
mod notes;
mod old;
mod paint;
mod pick;
mod plan;
mod prefs;
mod private;
mod quick;
mod record;
mod report;
mod scribe;
mod second;
mod sight;
mod skim;
mod sounds;
mod start;
mod tabs;
mod tasks;
mod trip;
mod updates;
mod usage;
mod view;
mod watch;
mod web;
mod words;

use engine::{Config, Heard, Job, Shared, lock, recent};
use muda::accelerator::{Accelerator, CMD_OR_CTRL, Code as Key, Modifiers};
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::macos::{WindowBuilderExtMacOS, WindowExtMacOS};
use tao::window::{Window, WindowBuilder};
use wry::{BackgroundThrottlingPolicy, WebViewBuilder, WebViewExtMacOS};
use wry::http::Request;

enum Ev {
    Js(String),
    // The part of the page the window uncovers: where it begins, and its size.
    Fit(f64, f64, f64),
    Pressed(&'static str),
    Shortcut(String, String),
    Menu(String),
    Folder,
    SortFolder,
    // Dive's hands get the keyboard from the open field, or give it back.
    Lend(bool),
    // Typing at the logo: opens the field or closes it.
    Write(bool),
    Web(web::Do),
    // Whether clicks go through the screen layer, or the logo's window, to the apps under it.
    Pass(bool),
    Through(bool),
}

const MARK: (f64, f64) = (52.0, 52.0);
const TOP: f64 = 38.0;

pub fn save(sh: &Shared, look: Option<&str>) {
    let path = sh.dir.join("settings.json");
    let mut v: Value = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
    v["provider"] = json!(*lock(&sh.provider));
    v["muted"] = json!(sh.muted.load(SeqCst));
    for (k, x) in lock(&sh.cfg).json().as_object().into_iter().flatten() {
        v[k] = x.clone();
    }
    if let Some(l) = look {
        v["look"] = json!(l);
    }
    let _ = std::fs::write(path, v.to_string());
}

fn handle(sh: &Arc<Shared>, proxy: &EventLoopProxy<Ev>, m: &Value) {
    let v = m["v"].as_str().unwrap_or("").to_string();
    let action = m["a"].as_str().unwrap_or("");
    match action {
        "checkRelease" => updates::check(sh.clone()),
        "releases" => updates::open(),
        "send" | "speak" | "undo" if sh.local => local::submit(sh, action, v),
        "sort" if sh.local => drop(proxy.send_event(Ev::SortFolder)),
        "login" | "logout" | "browser" | "mute" | "go_on" if sh.local => {},
        "config" if sh.local && matches!(m["k"].as_str(), Some("voice" | "hearing")) => {},
        "ready" => {
            let look = std::fs::read_to_string(sh.dir.join("settings.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v["look"].as_str().map(String::from));
            sh.send(json!({ "t": "init", "provider": *lock(&sh.provider), "muted": sh.muted.load(SeqCst), "history": if sh.local { Vec::new() } else { recent(&sh.dir, 160).into_iter().filter(|h| h["who"] != "did").collect::<Vec<_>>() }, "look": look.unwrap_or_else(|| "new".into()) }));
            send_config(sh);
            send_access(sh);
            *lock(&sh.state) = String::new();
            sh.set_state(sh.idle());
            if prefs::is(sh, "updates", "on") { updates::check(sh.clone()); }
            if sh.local {
                sh.send(json!({"t":"undoable","text":files::last_move()}));
                return;
            }
            let sh = sh.clone();
            std::thread::spawn(move || {
                login::push(&sh);
                // Claude Code names its models a moment after it starts.
                for _ in 0..40 {
                    if brain::reported() {
                        return send_config(&sh);
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            });
        }
        "wrote" => drop(proxy.send_event(Ev::Write(false))),
        "send" if !v.trim().is_empty() => engine::route(sh, v.trim().to_string(), "typed", Instant::now(), String::new()),
        "mute" if m["on"] == true => engine::mute(sh),
        "mute" => engine::unmute(sh),
        "provider" if v == "claude" || v == "codex" => {
            *lock(&sh.provider) = v;
            save(sh, None);
            engine::refresh(sh);
        }
        "config" if keys::OWN.contains(&m["k"].as_str().unwrap_or("")) => drop(proxy.send_event(Ev::Shortcut(m["k"].as_str().unwrap_or("").into(), v))),
        "config" if prefs::names().any(|n| m["k"] == n) => {
            if !prefs::change(sh, m["k"].as_str().unwrap_or(""), &v) {
                send_config(sh);
            }
        }
        "folder" => drop(proxy.send_event(Ev::Folder)),
        "go_on" => usage::go_on(sh),
        "report" => match report::write(sh, &v, m["at"].as_u64().unwrap_or(0)) {
            Ok(file) => {
                sh.send(json!({ "t": "reported" }));
                let mut c = engine::cmd("open");
                c.arg("-R").arg(file);
                std::thread::spawn(move || c.status());
            }
            Err(e) => sh.problem(e),
        },
        "config" => {
            let key = m["k"].as_str().unwrap_or("");
            if lock(&sh.cfg).set(key, &v) {
                save(sh, None);
                match key {
                    "hearing" => {
                        let sh = sh.clone();
                        std::thread::spawn(move || start_ears(&sh));
                    }
                    "listen" | "speed" | "memory" | "fast_mode" => {}
                    "private_apps" => private::set(&v),
                    _ => engine::refresh(sh),
                }
            }
            send_config(sh);
        }
        "unrule" => {
            lock(&sh.orders).drop_rule(&v);
            engine::keep_rules(sh);
        }
        "unfact" => {
            memory::drop_one(sh, &v);
            engine::refresh(sh);
        }
        "forget" => {
            if let Err(e) = engine::forget(sh) {
                sh.problem(e);
            }
        }
        "look" if v == "new" || v == "classic" => save(sh, Some(&v)),
        "login" => login::start(sh.clone(), v),
        "logout" => login::logout(sh.clone(), v),
        "stop" => {
            watch::stop(sh, None);
            hand::still();
            sh.stop();
        }
        "end" => engine::hang_up(sh),
        "allow" => {
            mac::allow(&v);
            // Permission is given in System Settings; check back while the user is there.
            let sh = sh.clone();
            std::thread::spawn(move || {
                for _ in 0..60 {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    send_access(&sh);
                }
            });
        }
        "fit" => {
            let n = |k: &str, least: f64| m[k].as_f64().unwrap_or(least).clamp(least, 10_000.0);
            drop(proxy.send_event(Ev::Fit(n("x", 0.0), n("w", MARK.0), n("h", MARK.1))));
        }
        "browser" => drop(proxy.send_event(Ev::Web(web::Do::Show))),
        "zones" => hand::zones(&m["z"]),
        "reach" => {
            let (x, y, ..) = mac::screen();
            hand::reach(&m["z"], (x, y + TOP));
        }
        "gone" => {
            let name = m["name"].as_str().unwrap_or("");
            paint::gone(name);
            notes::closed(name);
        }
        "ready_overlay" => {
            send_config(sh);
            notes::back(sh);
        }
        _ => {}
    }
}

fn send_access(sh: &Shared) {
    let (screen, control) = mac::access();
    sh.send(json!({ "t": "access", "screen": screen, "control": control, "mic": start::hears() }));
}

pub fn send_config(sh: &Shared) {
    let shortcuts: std::collections::BTreeMap<_, _> = keys::OWN.iter().map(|k| (k, keys::said(lock(&sh.cfg).more.get(k)))).collect();
    let list = |all: Vec<(String, String)>| all.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<Value>>();
    sh.send(json!({ "t": "config", "local": sh.local, "v": lock(&sh.cfg).json(), "shortcuts": shortcuts, "rules": lock(&sh.orders).kept(), "facts": memory::facts(), "claude": list(brain::claude_models()), "codex": list(brain::codex_models()), "codex_default": brain::codex_default(), "codex_fast": brain::codex_fast(), "cohere": ears::has_cohere() }));
}

// Starts what does not run yet. One at a time: a choice changed twice in a row would leave a server behind.
fn start_ears(sh: &Shared) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    let up = |e: &ears::Ears| e.ready() && !e.died();
    if !up(&sh.ears) {
        sh.ears.stop();
        if let Err(e) = sh.ears.start() {
            sh.log(format!("Using the slower speech recogniser: {e}"));
        }
    }
    let wanted = lock(&sh.cfg).hearing == "cohere";
    if wanted && up(&sh.cohere) {
        return;
    }
    sh.cohere.stop();
    let which = match wanted.then(|| sh.cohere.start_cohere()) {
        None => "the fast speech model".into(),
        Some(Ok(())) => "Cohere Transcribe 2".into(),
        Some(Err(e)) => format!("the fast speech model, without Cohere Transcribe 2: {e}"),
    };
    sh.log(format!("Hearing with {which}"));
}

#[repr(C)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

// The island is pinned at the top of its screen. Its page always reaches over the whole screen below the menu bar, and the window shows only this part of it.
// Were the page to change size with the window, macOS would show its old picture in the wrong place until it had drawn itself again.
fn resize(w: &Window, page: &wry::WebView, (left, width, height): (f64, f64, f64)) {
    let below = w.primary_monitor().map_or(900.0, |m| m.size().to_logical::<f64>(m.scale_factor()).height);
    let (x, y, all) = w.current_monitor().or_else(|| w.primary_monitor()).map_or((0.0, 0.0, (1440.0, 900.0)), |m| {
        let (sf, p) = (m.scale_factor(), m.position());
        (p.x as f64 / sf, p.y as f64 / sf, m.size().to_logical::<f64>(sf).into())
    });
    let all: (f64, f64) = (all.0, all.1 - TOP);
    let size = (width.min(all.0), height.min(all.1));
    let page = &*page.webview() as *const _ as Obj;
    unsafe {
        let sel = |name: &std::ffi::CStr| sel_registerName(name.as_ptr());
        let send = objc_msgSend as unsafe extern "C" fn();
        let mask: unsafe extern "C" fn(Obj, Obj, usize) = std::mem::transmute(send);
        let place: unsafe extern "C" fn(Obj, Obj, Rect) = std::mem::transmute(send);
        let show: unsafe extern "C" fn(Obj, Obj, Rect, bool) = std::mem::transmute(send);
        // Both change before macOS draws again. It counts up from the bottom, in a window and on the main screen.
        mask(page, sel(c"setAutoresizingMask:"), 0);
        place(page, sel(c"setFrame:"), Rect { x: -left, y: size.1 - all.1, w: all.0, h: all.1 });
        show(w.ns_window(), sel(c"setFrame:display:"), Rect { x: x + left, y: below - y - TOP - size.1, w: size.0, h: size.1 }, true);
    }
}

// Pages are built in one file each, with the shared card animation put in where they ask for it.
fn page(html: &str) -> String {
    html.replace("<!--CARD-->", &format!("<script>{}</script>", include_str!("../ui/card.js")))
}

type Obj = *mut std::ffi::c_void;

#[link(name = "objc")]
unsafe extern "C" {
    fn sel_registerName(name: *const std::ffi::c_char) -> Obj;
    fn objc_getClass(name: *const std::ffi::c_char) -> Obj;
    fn object_setClass(obj: Obj, class: Obj) -> Obj;
    fn objc_allocateClassPair(from: Obj, name: *const std::ffi::c_char, extra: usize) -> Obj;
    fn objc_registerClassPair(class: Obj);
    fn class_addMethod(class: Obj, sel: Obj, does: *const std::ffi::c_void, types: *const std::ffi::c_char) -> bool;
    fn objc_msgSend();
}

extern "C" fn may_type(_: Obj, _: Obj) -> bool {
    field::types()
}

fn panel() -> Obj {
    unsafe {
        let name = c"DivePanel".as_ptr();
        let new = objc_allocateClassPair(objc_getClass(c"NSPanel".as_ptr()), name, 0);
        if !new.is_null() {
            class_addMethod(new, sel_registerName(c"canBecomeKeyWindow".as_ptr()), may_type as *const std::ffi::c_void, c"B@:".as_ptr());
            objc_registerClassPair(new);
        }
        objc_getClass(name)
    }
}

// Gives the keyboard to the field at the logo, or back to the app the user is in, which stays in front all along.
fn keyboard(w: &Window, page: &wry::WebView, on: bool) {
    let send: unsafe extern "C" fn(Obj, Obj, isize) = unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    let tell = |what: &std::ffi::CStr| unsafe { send(w.ns_window(), sel_registerName(what.as_ptr()), 0) };
    if on {
        tell(c"makeKeyWindow");
        let _ = page.focus();
    } else {
        tell(c"orderOut:");
        tell(c"orderFrontRegardless");
    }
}

fn write_at_logo(w: &Window, page: &wry::WebView, on: bool) {
    if field::set_open(on) {
        keyboard(w, page, on);
        let _ = page.evaluate_script(&format!("dive({{t:'write',on:{on}}})"));
    }
}

// macOS shows only panels over another app's full-screen space, and only a panel that never activates its app
// can be clicked without pulling the user out of theirs. Must run before the page goes in, which starts observing the window's class,
// and on a window never shown before: one shown as a plain window stays on the desktop if Dive starts behind a full-screen app.
fn float_over_everything(w: &Window, level: Option<isize>) {
    let send: unsafe extern "C" fn(Obj, Obj, isize) -> isize = unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    let ns = w.ns_window();
    unsafe {
        let sel = |name: &std::ffi::CStr| sel_registerName(name.as_ptr());
        object_setClass(ns, panel());
        send(ns, sel(c"setStyleMask:"), send(ns, sel(c"styleMask"), 0) | 1 << 7);
        send(ns, sel(c"setHidesOnDeactivate:"), 0);
        // The style alone is ignored on a window that already exists.
        let quiet = sel(c"_setPreventsActivation:");
        if send(ns, sel(c"respondsToSelector:"), quiet as isize) & 0xff != 0 {
            send(ns, quiet, 1);
        }
        if let Some(l) = level {
            send(ns, sel(c"setLevel:"), l);
        }
        send(ns, sel(c"setCollectionBehavior:"), 1 | 1 << 4 | 1 << 6 | 1 << 8);
        send(ns, sel(c"orderFrontRegardless"), 0);
    }
}

// macOS takes a see-through window that is always on top for a covered one. WebKit then stops its frames and fades,
// which leaves the progress bar, the pill with its stop button and the drawings invisible.
fn never_hidden(page: &wry::WebView) {
    let send: unsafe extern "C" fn(Obj, Obj, isize) -> isize = unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    let page = &*page.webview() as *const _ as Obj;
    unsafe {
        let notice = sel_registerName(c"_setWindowOcclusionDetectionEnabled:".as_ptr());
        if send(page, sel_registerName(c"respondsToSelector:".as_ptr()), notice as isize) & 0xff != 0 {
            send(page, notice, 0);
        }
    }
}

fn shared(emit: engine::Emit, dir: std::path::PathBuf, jobs: mpsc::Sender<Job>, thoughts: mpsc::Sender<mind::Thought>) -> Arc<Shared> {
    let saved: Value = std::fs::read_to_string(dir.join("settings.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
    let kept = std::fs::read_to_string(dir.join("rules.json")).ok().and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok()).unwrap_or_default();
    let past = engine::past(&dir);
    // Who used Dive before this knew of a guide needs none.
    let known = saved["provider"].is_string() || dir.join("history.jsonl").exists();
    let local = local::on_first_launch(&saved, known) && engine::rehearsal().is_none();
    Arc::new(Shared {
        local,
        emit,
        dir,
        muted: AtomicBool::new(saved["muted"].as_bool().unwrap_or(!known && local)),
        busy: AtomicBool::new(false),
        hearing: AtomicBool::new(false),
        cut: AtomicBool::new(false),
        epoch: std::sync::atomic::AtomicU64::new(0),
        halts: std::sync::atomic::AtomicU64::new(0),
        turn: std::sync::atomic::AtomicU64::new(0),
        task: Mutex::new("thinking".into()),
        drop_before: Mutex::new(Instant::now()),
        called_at: Mutex::new(None),
        talk_until: Mutex::new(None),
        inbox: Mutex::new(None),
        early: Mutex::new(Vec::new()),
        led: Mutex::new(Vec::new()),
        leading: Mutex::new(None),
        lately: Mutex::new((None, Vec::new())),
        notes: Mutex::new(Vec::new()),
        cfg: Mutex::new({
            let mut c = Config::from(&saved);
            if local {
                c.set("mode", "local");
            }
            if !known && local {
                c.set("voice", "off");
                c.set("listen", "name");
            }
            if known && saved["guided"].is_null() {
                c.set("guided", "yes");
            }
            private::set(&c.private_apps);
            c
        }),
        provider: Mutex::new(saved["provider"].as_str().unwrap_or("claude").to_string()),
        state: Mutex::new(String::new()),
        history: Mutex::new(Vec::new()),
        past: Mutex::new(past),
        jobs: Mutex::new(jobs),
        ears: ears::Ears::default(),
        guard: ears::Ears::default(),
        english: Mutex::new(None),
        cohere: ears::Ears::default(),
        stops: ears::Ears::default(),
        second: second::Second::default(),
        orders: Mutex::new(gate::Orders::with(kept)),
        thoughts: Mutex::new(thoughts),
        holding: AtomicBool::new(false),
        back: std::sync::atomic::AtomicU64::new(0),
        parsing: AtomicBool::new(false),
        last_voice: Mutex::new(Instant::now()),
        voice_began: Mutex::new(Instant::now()),
        words: AtomicBool::new(false),
        asleep: AtomicBool::new(false),
        eager: AtomicBool::new(false),
        shown: AtomicBool::new(false),
        patient: AtomicBool::new(false),
        mouth: Mutex::new(Vec::new()),
        unasked: Mutex::new(Vec::new()),
        reading: Mutex::new(Instant::now()),
        paused: AtomicBool::new(false),
        letting: AtomicBool::new(false),
        objection: Mutex::new(None),
        doing: Mutex::new((String::new(), Vec::new())),
        stopped: Mutex::new(None),
        going: std::sync::atomic::AtomicU64::new(0),
    })
}

// Everything that listens, thinks and acts.
fn begin(sh: &Arc<Shared>, rx: mpsc::Receiver<Job>, asked: mpsc::Receiver<mind::Thought>) {
    engine::tidy(&sh.dir.join("work"));
    let (a, b, e) = (sh.clone(), sh.clone(), sh.clone());
    let (heard_tx, heard_rx) = mpsc::channel::<Heard>();
    std::thread::spawn(move || engine::worker(a, rx));
    let (lately_tx, lately_rx) = mpsc::channel();
    let s = sh.clone();
    engine::listens(s, move |s| engine::stopper(s, &lately_rx));
    engine::listens(b, move |b| engine::mic(b, &heard_tx, &lately_tx));
    engine::listens(e, move |e| engine::hearer(e, &heard_rx));
    let w = sh.clone();
    std::thread::spawn(move || engine::mouth(w));
    let m = sh.clone();
    std::thread::spawn(move || mind::serve(m, asked));
    let l = sh.clone();
    std::thread::spawn(move || watch::serve(l));
    let v = sh.clone();
    std::thread::spawn(move || view::serve(v));
    let own = sh.clone();
    std::thread::spawn(move || echo::serve(|t| own.log(t)));
    let s = sh.clone();
    std::thread::spawn(move || start_ears(&s));
    let h = sh.clone();
    std::thread::spawn(move || hand::serve(h));
    let p = sh.clone();
    std::thread::spawn(move || plan::serve(p));
    let o = sh.clone();
    std::thread::spawn(move || later::serve(o));
    let _ = aside::APP.set(sh.clone());
    let t = sh.clone();
    std::thread::spawn(move || tasks::serve(t));
    let d = sh.clone();
    std::thread::spawn(move || paint::serve(&d));
    std::thread::spawn(scribe::serve);
    let f = sh.clone();
    std::thread::spawn(move || field::serve(&f));
    let u = sh.clone();
    std::thread::spawn(move || usage::serve(&u));
    let k = sh.clone();
    std::thread::spawn(move || old::serve(&k));
    let r = sh.clone();
    std::thread::spawn(move || game::serve(&r));
    let m = sh.clone();
    std::thread::spawn(move || memory::serve(m));
    let g = sh.clone();
    std::thread::spawn(move || {
        let guard = || {
            if let Err(e) = g.guard.start_guard() {
                g.log(format!("Can't tell other languages from English: {e}"));
            }
        };
        let stops = || {
            if let Err(e) = g.stops.start_stops() {
                g.log(format!("\"Stop\" takes a little longer to hear: {e}"));
            }
        };
        let second = || {
            if let Err(e) = g.second.start() {
                g.log(format!("Hearing without macOS's own recognizer: {e}"));
            }
        };
        guard();
        stops();
        second();
        let mut again = 0;
        // A speech server that stops by itself is started again; without it hearing is slow, or any language passes as English.
        loop {
            std::thread::sleep(Duration::from_secs(5));
            web::tidy();
            if g.guard.died() {
                g.log("The language check stopped, so it is starting again");
                g.guard.stop();
                guard();
            }
            // Where it cannot run at all, trying forever would help nobody.
            if g.second.died() && again < 5 {
                again += 1;
                second();
            }
            if g.stops.died() {
                g.stops.stop();
                stops();
            }
            if g.ears.died() || g.cohere.died() {
                g.log("The speech server stopped, so it is starting again");
                start_ears(&g);
            }
        }
    });
}

// The whole of Dive without its windows, on a spoken file and a pretend screen, printing what the user would see.
fn rehearse(dir: std::path::PathBuf) {
    let t0 = Instant::now();
    let emit: engine::Emit = Arc::new(move |v| {
        if !["level", "state"].contains(&v["t"].as_str().unwrap_or("")) {
            println!("{:6.2} {}", t0.elapsed().as_secs_f64(), v.to_string().chars().take(300).collect::<String>());
        }
    });
    let _ = std::fs::create_dir_all(dir.join("work"));
    let ((tx, rx), (thoughts, asked)) = (mpsc::channel(), mpsc::channel());
    let sh = shared(emit, dir, tx, thoughts);
    begin(&sh, rx, asked);
    // Each line is something typed to Dive. Ends with the one who started it.
    for line in std::io::stdin().lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()) {
        engine::route(&sh, line.trim().to_string(), "typed", Instant::now(), String::new());
    }
    sh.deafen();
    let _ = record::stop();
    engine::end_started();
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("mcp") => return mcp::serve(std::env::args().nth(2).as_deref() == Some("mind")),
        Some("ready") => return ink::get_ready(),
        Some("look") => return web::look(&std::env::args().nth(2).unwrap_or_default()),
        // What the AI is told, for checking it without starting the app.
        Some("prompt") => {
            let which = std::env::args().nth(2).unwrap_or_default();
            return println!("{}{}", engine::system(engine::MOST, "", match which.as_str() { "mind" => engine::Who::Mind, "gpt" => engine::Who::Gpt, "quick" => engine::Who::Quick, "quickmind" => engine::Who::QuickMind, "deep" => engine::Who::Deep, _ => engine::Who::Claude }), if which == "gpt" { format!("\n\n{}", engine::GPT) } else { String::new() });
        }
        Some("names") => return quick::list(std::env::args().nth(2).and_then(|p| p.parse().ok()).unwrap_or(0)),
        _ => {}
    }
    if let Some(dir) = engine::rehearsal() {
        return rehearse(dir);
    }
    let dir = engine::own_dir();
    let _ = std::fs::create_dir_all(dir.join("work"));

    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = Mutex::new(event_loop.create_proxy());
    let emit: engine::Emit = Arc::new(move |v| drop(lock(&proxy).send_event(Ev::Js(format!("dive({v})")))));
    let ((tx, rx), (thoughts, asked)) = (mpsc::channel(), mpsc::channel());
    let sh = shared(emit, dir, tx, thoughts);

    let edit = Submenu::with_items("Edit", true, &[
        &PredefinedMenuItem::undo(None), &PredefinedMenuItem::redo(None), &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::cut(None), &PredefinedMenuItem::copy(None), &PredefinedMenuItem::paste(None), &PredefinedMenuItem::select_all(None),
    ]).expect("menu");
    let app = Submenu::with_items("Dive", true, &[
        &PredefinedMenuItem::about(None, None), &PredefinedMenuItem::separator(),
        &MenuItem::with_id("do-settings", "Settings…", true, Some(Accelerator::new(CMD_OR_CTRL, Key::Comma))), &MenuItem::with_id("do-stop", "Stop", true, Some(Accelerator::new(CMD_OR_CTRL | Modifiers::SHIFT, Key::Period))),
        &MenuItem::with_id("do-report", "Report a Problem…", true, None), &PredefinedMenuItem::separator(), &PredefinedMenuItem::hide(None),
        &PredefinedMenuItem::hide_others(None), &PredefinedMenuItem::separator(), &PredefinedMenuItem::quit(None),
    ]).expect("menu");
    let win = Submenu::with_items("Window", true, &[&PredefinedMenuItem::minimize(None), &PredefinedMenuItem::close_window(None)]).expect("menu");
    let key = |id: &str, name: &str, k: Key| MenuItem::with_id(id, name, true, Some(Accelerator::new(CMD_OR_CTRL, k)));
    let browse = Submenu::with_items("Browser", true, &[
        &key("web-address", "Search or Open Address…", Key::KeyL), &key("web-reload", "Reload Page", Key::KeyR), &key("web-back", "Back", Key::BracketLeft), &key("web-forward", "Forward", Key::BracketRight),
    ]).expect("menu");
    Menu::with_items(&[&app, &edit, &browse, &win]).expect("menu").init_for_nsapp();
    let p = Mutex::new(event_loop.create_proxy());
    web::connect(Box::new(move |d| drop(lock(&p).send_event(Ev::Web(d)))));
    let p = Mutex::new(event_loop.create_proxy());
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let d = match e.id.0.as_str() {
            "web-address" => web::Do::Address,
            "web-reload" => web::Do::Reload,
            "web-back" => web::Do::Back,
            "web-forward" => web::Do::Forward,
            other => return drop(lock(&p).send_event(Ev::Menu(other.into()))),
        };
        let _ = lock(&p).send_event(Ev::Web(d));
    })));

    let window = WindowBuilder::new()
        .with_title("Dive")
        .with_inner_size(LogicalSize::new(1100.0, 760.0))
        .with_min_inner_size(LogicalSize::new(760.0, 560.0))
        .with_background_color((10, 10, 15, 255))
        .build(&event_loop)
        .expect("window");

    let screen_w = event_loop.primary_monitor().map_or(1440.0, |m| m.size().to_logical::<f64>(m.scale_factor()).width);
    let island = WindowBuilder::new()
        .with_title("Dive island")
        .with_visible(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_resizable(false)
        .with_visible_on_all_workspaces(true)
        // The page draws its own shadows; the system's trails behind what moves.
        .with_has_shadow(false)
        .with_inner_size(LogicalSize::new(MARK.0, MARK.1))
        .with_position(LogicalPosition::new((screen_w - MARK.0) / 2.0, TOP))
        .build(&event_loop)
        .expect("island");
    float_over_everything(&island, None);
    let _ = island.set_ignore_cursor_events(true);

    let (sh1, p1) = (sh.clone(), event_loop.create_proxy());
    let webview = WebViewBuilder::new()
        .with_html(include_str!("../ui/index.html"))
        .with_ipc_handler(move |r: Request<String>| {
            if let Ok(m) = serde_json::from_str::<Value>(r.body()) {
                handle(&sh1, &p1, &m);
            }
        })
        .build(&window)
        .expect("webview");
    let (sh2, p2) = (sh.clone(), event_loop.create_proxy());
    let isle = WebViewBuilder::new()
        .with_transparent(true)
        .with_accept_first_mouse(true)
        .with_html(page(include_str!("../ui/island.html")))
        // WebKit pauses a page it thinks is hidden, and it can think so of this always-on-top window while it is on screen.
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        .with_ipc_handler(move |r: Request<String>| {
            if let Ok(m) = serde_json::from_str::<Value>(r.body()) {
                handle(&sh2, &p2, &m);
            }
        })
        .build(&island)
        .expect("island view");
    never_hidden(&isle);
    resize(&island, &isle, ((screen_w - MARK.0) / 2.0, MARK.0, MARK.1));

    let (sx, sy, sw, shh) = mac::screen();
    let layer = WindowBuilder::new()
        .with_title("Dive screen layer")
        .with_visible(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_resizable(false)
        .with_focusable(false)
        .with_focused(false)
        // Left out of screenshots, so the AI sees the screen itself; showing it is for checking the layer.
        .with_content_protection(std::env::var_os("DIVE_SEE_LAYER").is_none())
        // macOS would draw a shadow around every letter on it.
        .with_has_shadow(false)
        .with_visible_on_all_workspaces(true)
        .with_inner_size(LogicalSize::new(sw, shh))
        .with_position(LogicalPosition::new(sx, sy))
        .build(&event_loop)
        .expect("screen layer");
    let _ = layer.set_ignore_cursor_events(true);
    float_over_everything(&layer, Some(1000));
    let (sh3, p3) = (sh.clone(), event_loop.create_proxy());
    let overlay = WebViewBuilder::new()
        .with_transparent(true)
        .with_accept_first_mouse(true)
        .with_html(page(include_str!("../ui/overlay.html")))
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        .with_ipc_handler(move |r: Request<String>| {
            // It also shows live things the AI wrote, which must not be able to speak for the user.
            if let Ok(m) = serde_json::from_str::<Value>(r.body())
                && ["zones", "gone", "ready_overlay"].contains(&m["a"].as_str().unwrap_or(""))
            {
                handle(&sh3, &p3, &m);
            }
        })
        .build(&layer)
        .expect("screen layer view");
    never_hidden(&overlay);

    let p = Mutex::new(event_loop.create_proxy());
    let mut shortcuts = keys::Keys::new(move |name| drop(lock(&p).send_event(Ev::Pressed(name))));
    for name in keys::OWN {
        let v = lock(&sh.cfg).more.get(name).to_string();
        if let Err(e) = shortcuts.set(name, &v) {
            sh.log(format!("{e}, so that shortcut is off"));
        }
    }
    let p = Mutex::new(event_loop.create_proxy());
    field::connect(Box::new(move |on| drop(lock(&p).send_event(Ev::Lend(on)))));
    dock::connect(sh.clone());

    {
        if sh.local {
            let s = sh.clone();
            std::thread::spawn(move || engine::mouth(s));
            let f = sh.clone();
            std::thread::spawn(move || field::serve(&f));
        } else {
            begin(&sh, rx, asked);
        }
        let r = sh.clone();
        if !sh.local { std::thread::spawn(move || paint::get_ready(&r)); }
        let p = Mutex::new(event_loop.create_proxy());
        let o = sh.clone();
        std::thread::spawn(move || hand::hover(&o, move |layer, pass| drop(lock(&p).send_event(if layer { Ev::Pass(pass) } else { Ev::Through(pass) }))));
        let x = sh.clone();
        let l = sh.clone();
        if !sh.local { std::thread::spawn(move || mac::watch(Box::new(move || engine::esc_stop(&x)), |t| l.log(t))); }
        let on = |ok| if ok { "on" } else { "off" };
        let (screen, control) = mac::access();
        sh.log(format!("Permissions: Accessibility {}, Screen Recording {}", on(control), on(screen)));
    }

    let mut browser: Option<web::Browser> = None;
    let mut unseen = false;
    let own = event_loop.create_proxy();
    event_loop.run(move |event, target, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Ev::Js(js)) => {
                let _ = webview.evaluate_script(&js);
                let _ = isle.evaluate_script(&js);
                let _ = overlay.evaluate_script(&js);
            }
            Event::UserEvent(Ev::Pass(pass)) => drop(layer.set_ignore_cursor_events(pass)),
            Event::UserEvent(Ev::Through(pass)) => drop(island.set_ignore_cursor_events(pass)),
            Event::UserEvent(Ev::Fit(x, w, h)) => {
                resize(&island, &isle, (x, w, h));
                // In the middle of the screen it would cover what the AI has to see.
                let center = prefs::is(&sh, "replies", "center");
                if std::mem::replace(&mut unseen, center) != center {
                    island.set_content_protection(center);
                }
            }
            Event::UserEvent(Ev::Pressed(name)) => {
                if prefs::is(&sh, "logo", "hidden") {
                    prefs::change(&sh, "logo", "shown");
                }
                if sh.local || name == "key_write" || prefs::is(&sh, "voice", "off") {
                    write_at_logo(&island, &isle, !field::open());
                } else {
                    engine::toggle_talk(&sh);
                }
            }
            Event::UserEvent(Ev::Shortcut(name, v)) => {
                let r = if keys::fits(&v) { shortcuts.set(&name, &v) } else { Err("Use Control, Option or Command with one more key".into()) };
                let text = match r {
                    Ok(()) => {
                        prefs::change(&sh, &name, &v);
                        if keys::systems(&v) { format!("macOS uses {} too. If it does nothing here, choose another.", keys::said(&v)) } else { String::new() }
                    }
                    Err(e) => e + ".",
                };
                sh.send(json!({ "t": "shortcut", "k": name, "text": text }));
            }
            Event::UserEvent(Ev::SortFolder) => {
                let sh = sh.clone();
                start::pick_folder(move |v| local::submit(&sh, "sort", v));
            }
            Event::UserEvent(Ev::Folder) => {
                let sh = sh.clone();
                start::pick_folder(move |v| {
                    prefs::change(&sh, "folder", &v);
                });
            }
            Event::UserEvent(Ev::Menu(id)) => match id.as_str() {
                "do-stop" => handle(&sh, &own, &json!({ "a": "stop" })),
                "do-type" => write_at_logo(&island, &isle, true),
                "do-mute" if sh.local => {},
                "do-mute" if sh.muted.load(SeqCst) => engine::unmute(&sh),
                "do-mute" => engine::mute(&sh),
                "do-logo" => {
                    prefs::change(&sh, "logo", if prefs::is(&sh, "logo", "hidden") { "shown" } else { "hidden" });
                }
                "do-settings" | "do-report" => {
                    window.set_visible(true);
                    window.set_focus();
                    let _ = webview.evaluate_script(&format!("dive({{t:'show',v:'{}'}})", &id[3..]));
                }
                _ => {}
            },
            Event::UserEvent(Ev::Lend(on)) => {
                if on {
                    let _ = isle.evaluate_script("dive({t:'lent',on:true})");
                }
                keyboard(&island, &isle, !on);
                field::handed(on);
                if !on {
                    let _ = isle.evaluate_script("dive({t:'lent',on:false})");
                }
            }
            Event::UserEvent(Ev::Write(on)) => write_at_logo(&island, &isle, on),
            Event::UserEvent(Ev::Web(web::Do::Close)) => browser = None,
            Event::UserEvent(Ev::Web(d)) => {
                if browser.is_none() && matches!(d, web::Do::Open(_) | web::Do::Show | web::Do::Address) {
                    browser = web::Browser::new(target).map_err(|e| sh.problem(format!("The browser did not open: {e}"))).ok();
                }
                if let Some(b) = &browser {
                    b.obey(d);
                }
            }
            Event::WindowEvent { window_id, event, .. } if browser.as_ref().is_some_and(|b| b.id() == window_id) => match event {
                // Gone for real, so nothing keeps playing out of sight.
                WindowEvent::CloseRequested => browser = None,
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => browser.iter().for_each(web::Browser::lay_out),
                _ => {}
            },
            Event::Reopen { .. } => {
                window.set_visible(true);
                window.set_focus();
                island.set_visible(true);
            }
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } if window_id == window.id() => window.set_visible(false),
            Event::LoopDestroyed => {
                sh.deafen();
                let _ = record::stop();
                engine::end_started();
            }
            _ => {}
        }
    });
}
