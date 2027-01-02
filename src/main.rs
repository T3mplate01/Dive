mod ahead;
mod aside;
#[cfg_attr(windows, path = "win/ax.rs")]
mod ax;
mod brain;
mod captions;
mod careful;
#[cfg_attr(windows, path = "win/desk.rs")]
mod desk;
#[cfg_attr(windows, path = "win/dock.rs")]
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
mod here;
mod ink;
mod keys;
mod later;
mod learn;
mod list;
mod local;
mod login;
#[cfg_attr(windows, path = "win/mac.rs")]
mod mac;
mod mcp;
mod memory;
mod mind;
mod net;
mod noise;
mod notes;
mod old;
#[cfg(windows)]
#[path = "win/os.rs"]
mod os;
mod paint;
#[cfg_attr(windows, path = "win/panel.rs")]
mod panel;
mod pick;
#[cfg(windows)]
#[path = "win/pipe.rs"]
mod pipe;
mod plan;
mod prefs;
mod private;
mod quick;
mod record;
#[cfg(windows)]
#[path = "win/recorder.rs"]
mod recorder;
mod report;
#[cfg(windows)]
#[path = "win/say.rs"]
mod say;
mod scribe;
mod second;
#[cfg_attr(windows, path = "win/sight.rs")]
mod sight;
mod skim;
mod sounds;
mod speech_download;
#[cfg_attr(windows, path = "win/start.rs")]
mod start;
mod tabs;
mod tasks;
mod trip;
mod updates;
mod usage;
mod view;
mod watch;
#[cfg(windows)]
#[path = "win/wave.rs"]
mod wave;
mod web;
mod words;

use engine::{Config, Heard, Job, Shared, lock, recent};
use muda::MenuEvent;
use panel::TOP;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use wry::BackgroundThrottlingPolicy;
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
        "speechDownload" => speech_download::start(sh.clone(), &v, false),
        "speechCancel" if !sh.local => {
            speech_download::cancel();
            // Cancel the automatic full download permanently unless chosen again.
            if speech_download::snapshot()["profile"] == "cohere" && lock(&sh.cfg).hearing == "cohere" && !ears::has_cohere_model("cohere") {
                lock(&sh.cfg).set("hearing", "fast");
                save(sh, None); send_config(sh);
            }
        }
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
            speech_download::auto(sh.clone());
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
            if m["k"] == "voice" {
                if v == "on" { speech_download::auto(sh.clone()); } else { speech_download::cancel(); }
            }
        }
        "folder" => drop(proxy.send_event(Ev::Folder)),
        "go_on" => usage::go_on(sh),
        "report" => match report::write(sh, &v, m["at"].as_u64().unwrap_or(0)) {
            Ok(file) => {
                sh.send(json!({ "t": "reported" }));
                #[cfg(windows)]
                let _ = os::launch("explorer.exe", Some(&format!("/select,{}", os::quoted(&file.display().to_string()))));
                #[cfg(target_os = "macos")]
                {
                    let mut c = engine::cmd("open");
                    c.arg("-R").arg(file);
                    std::thread::spawn(move || c.status());
                }
            }
            Err(e) => sh.problem(e),
        },
        "config" => {
            let key = m["k"].as_str().unwrap_or("");
            if key == "hearing" && speech_download::model(&v).is_some() && !ears::has_cohere_model(&v) {
                send_config(sh);
                return;
            }
            if lock(&sh.cfg).set(key, &v) {
                save(sh, None);
                match key {
                    "hearing" => {
                        if v == "fast" { speech_download::cancel(); }
                        let sh = sh.clone();
                        std::thread::spawn(move || start_ears(&sh, true));
                    }
                    "listen" | "speed" | "memory" | "fast_mode" => {}
                    "private_apps" => private::set(&v),
                    _ => engine::refresh(sh),
                }
            } else if key == "hearing" && matches!(v.as_str(), "musci" | "ark") && !sh.cohere.using_cohere(&v) {
                // A manual selection may retry an experimental model that failed or timed out.
                let sh = sh.clone();
                std::thread::spawn(move || start_ears(&sh, true));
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
    let chosen = lock(&sh.cfg).hearing.clone();
    let speech_active = sh.cohere.using_cohere(&chosen);
    sh.send(json!({ "t": "config", "local": sh.local, "localAvailable": local::AVAILABLE, "v": lock(&sh.cfg).json(), "shortcuts": shortcuts, "rules": lock(&sh.orders).kept(), "facts": memory::facts(), "claude": list(brain::claude_models()), "codex": list(brain::codex_models()), "codex_default": brain::codex_default(), "codex_fast": brain::codex_fast(), "cohere": ears::has_cohere_model("cohere"), "nano": ears::has_cohere_model("nano"), "musci": ears::has_cohere_model("musci"), "ark": ears::has_cohere_model("ark"), "speechActive": speech_active, "cohereRuntime": ears::has_cohere_runtime(), "speechDownload": speech_download::snapshot() }));
}

// Starts what does not run yet. One at a time: a choice changed twice in a row would leave a server behind.
fn start_ears(sh: &Shared, retry_experimental: bool) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    let up = |e: &ears::Ears| e.ready() && !e.died();
    if !up(&sh.ears) {
        sh.ears.stop();
        if let Err(e) = sh.ears.start() {
            sh.log(format!("Using the slower speech recogniser: {e}"));
        }
    }
    let profile = lock(&sh.cfg).hearing.clone();
    let name = speech_download::model(&profile).map(|m| m.name);
    if name.is_some() && sh.cohere.using_cohere(&profile) {
        return;
    }
    sh.cohere.stop();
    // A slow experimental model must not enter an endless restart loop after a
    // request times out. Keep the chosen download but use the fast recognizer;
    // a deliberate selection (including clicking the same level) can retry it.
    if !retry_experimental && matches!(profile.as_str(), "musci" | "ark") {
        sh.log("The experimental speech model stopped or exceeded the response budget. Using Fast fallback; select it again to retry.");
        send_config(sh);
        return;
    }
    let which = match name {
        None => "the fast speech model".into(),
        Some(name) => match sh.cohere.start_cohere(&profile) {
            Ok(()) => name.into(),
            Err(e) => format!("the fast speech model, without {name}: {e}"),
        },
    };
    sh.log(format!("Hearing with {which}"));
    send_config(sh);
}

// Pages are built in one file each, with the shared card animation put in where they ask for it.
fn page(html: &str) -> String {
    html.replace("<!--CARD-->", &format!("<script>{}</script>", include_str!("../ui/card.js")))
}

fn write_at_logo(w: &Window, page: &wry::WebView, on: bool) {
    if field::set_open(on) {
        panel::keyboard(w, page, on);
        let _ = page.evaluate_script(&format!("dive({{t:'write',on:{on}}})"));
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
    #[cfg(windows)]
    std::thread::spawn(mac::shell_ready);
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
    std::thread::spawn(move || start_ears(&s, true));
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
                g.log(format!("Hearing without {}: {e}", if cfg!(windows) { "the second recognizer" } else { "macOS's own recognizer" }));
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
                start_ears(&g, false);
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
    #[cfg(windows)]
    panel::ready();
    match std::env::args().nth(1).as_deref() {
        Some("mcp") => return mcp::serve(std::env::args().nth(2).as_deref() == Some("mind")),
        Some("ready") => return ink::get_ready(),
        #[cfg(windows)]
        Some("wifi-back") => return desk::wifi_back(&std::env::args().nth(2).unwrap_or_default()),
        #[cfg(windows)]
        Some("film") => return recorder::run(&std::env::args().skip(2).collect::<Vec<_>>()),
        #[cfg(windows)]
        Some("print") => return panel::print(&std::env::args().nth(2).unwrap_or_default(), &std::env::args().nth(3).unwrap_or_default()),
        Some("look") => return web::look(&std::env::args().nth(2).unwrap_or_default()),
        // What the AI is told, for checking it without starting the app.
        Some("prompt") => {
            let which = std::env::args().nth(2).unwrap_or_default();
            return println!("{}{}", engine::system(engine::MOST, "", match which.as_str() { "mind" => engine::Who::Mind, "gpt" => engine::Who::Gpt, "quick" => engine::Who::Quick, "quickmind" => engine::Who::QuickMind, "deep" => engine::Who::Deep, _ => engine::Who::Claude }), if which == "gpt" { format!("\n\n{}", engine::for_gpt()) } else { String::new() });
        }
        Some("names") => return quick::list(std::env::args().nth(2).and_then(|p| p.parse().ok()).unwrap_or(0)),
        _ => {}
    }
    if let Some(dir) = engine::rehearsal() {
        return rehearse(dir);
    }
    #[cfg(windows)]
    if dock::runs() {
        return;
    }
    let dir = engine::own_dir();
    let _ = std::fs::create_dir_all(dir.join("work"));

    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = Mutex::new(event_loop.create_proxy());
    let emit: engine::Emit = Arc::new(move |v| drop(lock(&proxy).send_event(Ev::Js(format!("dive({v})")))));
    let ((tx, rx), (thoughts, asked)) = (mpsc::channel(), mpsc::channel());
    let sh = shared(emit, dir, tx, thoughts);

    panel::menus();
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
    let island = panel::bare(WindowBuilder::new())
        .with_title("Dive island")
        .with_visible(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_resizable(false)
        .with_visible_on_all_workspaces(true)
        .with_inner_size(LogicalSize::new(MARK.0, MARK.1))
        .with_position(LogicalPosition::new((screen_w - MARK.0) / 2.0, TOP))
        .build(&event_loop)
        .expect("island");
    panel::float_over_everything(&island, None);
    panel::through(&island, true);

    let (sh1, p1) = (sh.clone(), event_loop.create_proxy());
    let webview = panel::own(include_str!("../ui/index.html").into())
        .with_ipc_handler(move |r: Request<String>| {
            if let Ok(m) = serde_json::from_str::<Value>(r.body()) {
                handle(&sh1, &p1, &m);
            }
        })
        .build(&window)
        .expect("webview");
    panel::keys(&webview, false);
    let (sh2, p2) = (sh.clone(), event_loop.create_proxy());
    let isle = panel::own(page(include_str!("../ui/island.html")))
        .with_transparent(true)
        .with_accept_first_mouse(true)
        // WebKit pauses a page it thinks is hidden, and it can think so of this always-on-top window while it is on screen.
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        .with_ipc_handler(move |r: Request<String>| {
            if let Ok(m) = serde_json::from_str::<Value>(r.body()) {
                handle(&sh2, &p2, &m);
            }
        });
    let isle = panel::put(isle, &island).expect("island view");
    panel::never_hidden(&isle);
    panel::keys(&isle, false);
    panel::resize(&island, &isle, ((screen_w - MARK.0) / 2.0, MARK.0, MARK.1));

    let (sx, sy, sw, shh) = mac::screen();
    let layer = panel::bare(WindowBuilder::new())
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
        .with_visible_on_all_workspaces(true)
        .with_inner_size(LogicalSize::new(sw, shh))
        .with_position(LogicalPosition::new(sx, sy))
        .build(&event_loop)
        .expect("screen layer");
    panel::through(&layer, true);
    panel::float_over_everything(&layer, Some(1000));
    let (sh3, p3) = (sh.clone(), event_loop.create_proxy());
    let overlay = panel::own(page(include_str!("../ui/overlay.html")))
        .with_transparent(true)
        .with_accept_first_mouse(true)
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
    panel::never_hidden(&overlay);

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
    #[cfg(windows)]
    {
        let p = Mutex::new(event_loop.create_proxy());
        dock::tells(Box::new(move |what| drop(lock(&p).send_event(Ev::Menu(what.into())))));
    }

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
            Event::UserEvent(Ev::Pass(pass)) => panel::through(&layer, pass),
            Event::UserEvent(Ev::Through(pass)) => panel::through(&island, pass),
            Event::UserEvent(Ev::Fit(x, w, h)) => {
                panel::resize(&island, &isle, (x, w, h));
                // In the middle of the screen it would cover what the AI has to see.
                let center = prefs::is(&sh, "replies", "center");
                if std::mem::replace(&mut unseen, center) != center {
                    panel::unseen(&island, center);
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
                let r = if keys::fits(&v) { shortcuts.set(&name, &v) } else { Err(if cfg!(windows) { "Use Ctrl, Alt or Win with one more key" } else { "Use Control, Option or Command with one more key" }.into()) };
                let text = match r {
                    Ok(()) => {
                        prefs::change(&sh, &name, &v);
                        if keys::systems(&v) { format!("{} uses {} too. If it does nothing here, choose another.", here::OS, keys::said(&v)) } else { String::new() }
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
                #[cfg(windows)]
                "do-open" => {
                    window.set_visible(true);
                    window.set_minimized(false);
                    window.set_focus();
                }
                #[cfg(windows)]
                "do-fit" => panel::again(&island, &isle, &layer),
                #[cfg(windows)]
                "do-quit" => *flow = ControlFlow::Exit,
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
                panel::keyboard(&island, &isle, !on);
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
                panel::show(&island);
            }
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } if window_id == window.id() => window.set_visible(false),
            Event::LoopDestroyed => {
                speech_download::shutdown();
                sh.deafen();
                let _ = record::stop();
                engine::end_started();
                #[cfg(windows)]
                dock::gone();
            }
            _ => {}
        }
    });
}
