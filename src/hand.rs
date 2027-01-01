// Dive's own cursor and the things it draws on the screen. The app runs the screen layer; the tools process asks it,
// before each mouse or keyboard action, to wait for the user's hands to be still and to glide Dive's cursor there.
use crate::engine::{Shared, lock, now};
use crate::{ax, gate, later, mac, memory, paint, scribe};
use serde_json::{Value, json};
use std::cell::Cell;
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(windows)]
use crate::pipe::{UnixListener, UnixStream};
#[cfg(target_os = "macos")]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::{Condvar, Mutex};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

// How long the user's hands must be off the mouse and keyboard before Dive takes a turn.
fn still_ms(sh: &Shared) -> u64 {
    match lock(&sh.cfg).more.get("still") {
        "short" => 300,
        "long" => 1500,
        _ => 700,
    }
}
// Where the cursor rests: under the logo at the top middle.
const HOME_Y: f64 = crate::panel::TOP + 26.0;
// How far the middle of the logo is from the side of the screen, in a corner.
const CORNER: f64 = 38.0;

// A drawing's whole area, where its close button shows, and the button itself. Only the button takes the mouse,
// so the user can still click whatever Dive circled.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Zone {
    area: [f64; 4],
    close: [f64; 4],
}
static ZONES: Mutex<Vec<Zone>> = Mutex::new(Vec::new());
// Which request the drawings on screen belong to; 0 for none.
static MARKED: AtomicU64 = AtomicU64::new(0);
// Where Dive's cursor is, or None while it rests under the logo.
static AT: Mutex<Option<(f64, f64)>> = Mutex::new(None);

thread_local! {
    // What this thread does is a step of a plan: whether the plan is still being written, and whether steps came before it.
    static STEP: Cell<(bool, bool)> = const { Cell::new((false, false)) };
}
pub const LATER: &str = "Not done yet: it waits until the whole plan is known";

pub fn in_plan<T>(soon: bool, after: bool, f: impl FnOnce() -> T) -> T {
    STEP.set((soon, after));
    let r = f();
    STEP.set((false, false));
    r
}

pub fn path() -> PathBuf {
    crate::engine::own_dir().join("hand.sock")
}

pub fn serve(sh: std::sync::Arc<Shared>) {
    let p = path();
    let _ = std::fs::remove_file(&p);
    let l = match UnixListener::bind(&p) {
        Ok(l) => l,
        Err(e) => return sh.log(format!("Dive's own cursor is off: {e}")),
    };
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    for s in l.incoming().flatten() {
        let sh = sh.clone();
        std::thread::spawn(move || {
            let mut line = String::new();
            if BufReader::new(&s).read_line(&mut line).is_ok()
                && let Ok(m) = serde_json::from_str::<Value>(&line)
            {
                if m.get("stops").is_some() {
                    return tell_stops(&sh, &s);
                }
                let _ = writeln!(&s, "{}", act(&sh, &m));
            }
        });
    }
}

// Wakes whoever passes a stop on to the tools.
static HALTED: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

pub fn halted() {
    let _held = lock(&HALTED.0);
    HALTED.1.notify_all();
}

// The tools hear of a stop from here, at once, instead of from the AI a while later.
fn tell_stops(sh: &Shared, s: &UnixStream) {
    let _ = s.set_nonblocking(true);
    let mut told = sh.halts.load(SeqCst);
    loop {
        let halts = {
            let held = lock(&HALTED.0);
            if sh.halts.load(SeqCst) == told {
                drop(HALTED.1.wait_timeout(held, Duration::from_secs(5)));
            }
            sh.halts.load(SeqCst)
        };
        let gone = matches!((&mut &*s).read(&mut [0]), Ok(0));
        if gone || halts != told && writeln!(&*s, "stop").is_err() {
            return;
        }
        told = halts;
    }
}

// Runs in the tools process: calls `stop` whenever the app says so, for as long as there is an app.
pub fn on_stop(stop: impl Fn()) {
    loop {
        if let Ok(mut s) = UnixStream::connect(path())
            && writeln!(s, "{}", json!({ "stops": true })).is_ok()
        {
            BufReader::new(s).lines().map_while(Result::ok).for_each(|_| stop());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn pair(v: &Value) -> Option<(f64, f64)> {
    Some((v.get(0)?.as_f64()?, v.get(1)?.as_f64()?))
}

// The card's colors from before it started to go through all of them.
static BEFORE: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

fn card(sh: &Shared, bg: &str, fg: &str) {
    {
        let mut c = lock(&sh.cfg);
        c.set("card_bg", bg);
        c.set("card_fg", fg);
    }
    crate::save(sh, None);
    crate::send_config(sh);
}

// What Dive repeats by itself until told to stop.
static REPEATS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static REPEATED: AtomicU64 = AtomicU64::new(0);

#[cfg(target_os = "macos")]
pub const CAN: [&str; 13] = ["click", "move_mouse", "drag", "scroll", "type_text", "press_keys", "open", "browser", "media", "volume", "shell", "applescript", "run_shortcut"];
#[cfg(windows)]
pub const CAN: [&str; 12] = ["click", "move_mouse", "drag", "scroll", "type_text", "press_keys", "open", "browser", "media", "volume", "shell", "run_shortcut"];

fn repeat(sh: &std::sync::Arc<Shared>, m: &Value) -> Result<String, String> {
    let steps: Vec<(String, Value)> = m["steps"].as_array().into_iter().flatten().map(|s| (s["tool"].as_str().unwrap_or("").to_string(), s["args"].clone())).collect();
    if steps.is_empty() || steps.iter().any(|(t, _)| !CAN.contains(&t.as_str())) {
        return Err(format!("Give steps, each with a tool ({}) and its args", CAN.join(", ")));
    }
    let every = Duration::from_secs_f64(m["every"].as_f64().unwrap_or(1.0).clamp(0.05, 86400.0));
    let times = m["times"].as_u64().filter(|n| *n > 0);
    let until = m["seconds"].as_f64().filter(|s| *s > 0.0).map(|s| Instant::now() + Duration::from_secs_f64(s.min(86400.0)));
    let id = REPEATED.fetch_add(1, SeqCst) + 1;
    lock(&REPEATS).push(id);
    let sh = sh.clone();
    std::thread::spawn(move || {
        let on = || lock(&REPEATS).contains(&id);
        let mut round = 0;
        'rounds: while on() && times.is_none_or(|n| round < n) && until.is_none_or(|u| Instant::now() < u) {
            for (tool, args) in &steps {
                let at = args["x"].as_f64().zip(args["y"].as_f64()).map(|(x, y)| mac::to_points(x, y));
                let hands = matches!(tool.as_str(), "click" | "move_mouse" | "drag" | "scroll" | "type_text" | "press_keys");
                while hands && on() && !wait(&sh) {}
                if !on() {
                    break 'rounds;
                }
                if let Some(at) = at.filter(|_| hands) {
                    travel(&sh, at);
                }
                if let Err(no) = allowed(&sh, tool, args, at, None, None) {
                    sh.problem(no);
                    break 'rounds;
                }
                mac::acting(hands);
                let r = crate::mcp::act(tool, args);
                mac::acting(false);
                if let Err(e) = r {
                    sh.problem(e);
                    break 'rounds;
                }
            }
            round += 1;
            if crate::tasks::last_round() {
                break;
            }
            let next = Instant::now() + every;
            while on() && Instant::now() < next {
                std::thread::sleep(Duration::from_millis(30).min(every));
            }
        }
        lock(&REPEATS).retain(|r| *r != id);
        rest(&sh);
        sh.log(format!("Repeated it {round} times"));
    });
    Ok(match times {
        Some(n) => format!("Doing it {n} times by itself. Nothing more to do"),
        None if until.is_some() => "Doing it over and over by itself until that time is up. Nothing more to do".into(),
        None => "Doing it over and over by itself until the user says stop. Nothing more to do".into(),
    })
}

// Ends what Dive repeats. True if it was repeating anything.
pub fn still() -> bool {
    mac::let_go();
    !std::mem::take(&mut *lock(&REPEATS)).is_empty()
}

pub fn repeating() -> bool {
    !lock(&REPEATS).is_empty()
}

// "Stop" ends whatever keeps changing, moving or repeating. True if anything did.
pub fn calm(sh: &Shared) -> bool {
    let repeating = still();
    let cycling = {
        let c = lock(&sh.cfg);
        c.card_bg == "cycle" || c.card_fg == "cycle"
    };
    if cycling {
        let (bg, fg) = std::mem::take(&mut *lock(&BEFORE));
        card(sh, &bg, &fg);
    }
    paint::calm(sh) || cycling || repeating
}

type Reading = std::thread::JoinHandle<(Vec<String>, Vec<String>)>;

// Reads the words at a spot while the cursor is still on its way there, as reading takes longer than the way.
fn reading(tool: &str, at: Option<(f64, f64)>) -> Option<Reading> {
    let (x, y) = at.filter(|_| matches!(tool, "click" | "drag") && !crate::mcp::dry())?;
    Some(std::thread::spawn(move || ax::read_at(x, y)))
}

// Whether the user ordered what an action would do. Looks at what is really there, right before it happens.
// The last order in which a click or a key put the text cursor somewhere, and the last one that was told there is none.
static AIMED: AtomicU64 = AtomicU64::new(0);
static TOLD: AtomicU64 = AtomicU64::new(0);
const NOWHERE: &str = "Not typed: no field has the text cursor. Use \"fill FIELD = TEXT\", with the field's name or number. Only when the user put the cursor in it themself, type it again";

// "Type only the result in the message" was once typed without a click in the message. Told only once: some apps never say where their text cursor is.
fn nowhere(turn: u64, field: bool) -> bool {
    let aimed = AIMED.load(SeqCst);
    !field && aimed != turn && !(crate::mcp::dry() && aimed > 0) && TOLD.swap(turn, SeqCst) != turn
}

fn allowed(sh: &Shared, tool: &str, args: &Value, at: Option<(f64, f64)>, reading: Option<Reading>, pretend: Option<Vec<String>>) -> Result<String, String> {
    let t0 = Instant::now();
    if tool == "type_text" && nowhere(sh.turn.load(SeqCst), !crate::mcp::dry() && ax::field().is_some()) {
        sh.log("Held back typing: no field has the text cursor");
        return Err(NOWHERE.into());
    }
    if STEP.get().0 && crate::careful::weighs(tool) {
        return Err(LATER.into());
    }
    crate::careful::may(sh, tool, args, at)?;
    crate::private::guards(tool, args["script"].as_str().or(args["command"].as_str()).or(args["keys"].as_str()).unwrap_or(""))?;
    if !crate::mcp::dry() {
        let on = |w: &[f64; 4]| at.is_none_or(|(x, y)| x >= w[0] && y >= w[1] && x < w[0] + w[2] && y < w[1] + w[3]);
        if matches!(tool, "click" | "press_keys" | "type_text")
            && let Some(q) = mac::question().filter(|q| on(&q.at))
        {
            if STEP.get().0 {
                return Err(LATER.into());
            }
            let texts: Vec<String> = ax::things(q.pid, ax::SLOW).0.into_iter().flat_map(|t| t.names).collect();
            let button = at.and_then(|(x, y)| ax::at(x, y).0.into_iter().next()).unwrap_or_else(|| args["keys"].as_str().unwrap_or("a key").into());
            if lock(&sh.orders).declined(&button) {
                return Ok(button);
            }
            return ordered(sh, Ok(gate::answers(&button, &texts)), false).map(|()| button);
        }
    }
    let under = match at.filter(|_| matches!(tool, "click" | "drag")) {
        Some((x, y)) => {
            let (mut found, whole) = ax::at(x, y);
            let named = t0.elapsed();
            if (found.is_empty() || !whole) && !crate::mcp::dry() {
                let (there, beside) = reading.and_then(|r| r.join().ok()).unwrap_or_else(|| ax::read_at(x, y));
                if t0.elapsed() > ax::SLOW {
                    sh.log(format!("Reading the spot took {} ms after {} ms of asking the app", (t0.elapsed() - named).as_millis(), named.as_millis()));
                }
                found.extend(there);
                if found.is_empty()
                    && let Some(no) = lock(&sh.orders).too_close(&beside)
                {
                    sh.log("Held back a click: too close to something you said not to do");
                    return Err(no);
                }
            }
            found
        }
        None => pretend.filter(|_| crate::mcp::dry()).unwrap_or_default(),
    };
    let types = gate::types(tool, args);
    let mut focus = if types { ax::focus() } else { gate::Focus::default() };
    let there = under.first().cloned().unwrap_or_default();
    if t0.elapsed() > Duration::from_millis(50) {
        sh.log(format!("Looking at what is there took {} ms", t0.elapsed().as_millis()));
    }
    let found = gate::action(tool, args, &under, &focus);
    if !types && matches!(found, Ok(Some((gate::Kind::Send, _)))) {
        focus = ax::focus();
    }
    ordered(sh, found, gate::mails(tool, args, &focus))?;
    if let Some(n) = crate::extra::heap(tool, args) {
        lock(&sh.orders).may_all(Some(n))?;
    }
    if matches!(tool, "click" | "press_keys") {
        AIMED.store(sh.turn.load(SeqCst), SeqCst);
    }
    crate::local::status(sh, &format!("Action · {tool}"));
    Ok(there)
}

// Lets through what the gate found harmless or the user ordered.
pub fn ordered(sh: &Shared, found: Result<Option<(gate::Kind, String)>, String>, mail: bool) -> Result<(), String> {
    let Some((kind, what)) = found.inspect_err(|e| sh.log(crate::engine::one_line(e, 120)))? else { return Ok(()) };
    if STEP.get().0 {
        return Err(LATER.into());
    }
    // They may be saying more about it this very moment. Speech is worked out every 30 seconds at the latest, so by then all that came before is known.
    let t = Instant::now();
    while (sh.hearing.load(SeqCst) || sh.parsing.load(SeqCst)) && t.elapsed() < Duration::from_secs(35) && !sh.called_off() {
        std::thread::sleep(Duration::from_millis(15));
    }
    if sh.called_off() {
        return Err("Stopped: the user stopped Dive".into());
    }
    let r = lock(&sh.orders).confirmed_action(kind, mail);
    sh.log(match &r {
        Ok(()) => format!("You ordered it, so it uses {what}"),
        Err(_) => format!("Held back {what}: you did not order that"),
    });
    r
}

// What the user said just now comes before the next step.
pub fn heard_first(sh: &Shared) -> Option<Value> {
    let o = lock(&sh.objection).take()?;
    Some(json!({ "no": format!("Not done yet: the user just said \"{o}\". Follow that first.") }))
}

pub fn act(sh: &std::sync::Arc<Shared>, m: &Value) -> Value {
    if m["ai"] == true && !crate::ahead::certain() {
        return json!({ "stop": true, "error": "Stopped: the user said something else" });
    }
    if m["ai"] == true
        && m.get("did").is_none()
        && let Some(no) = crate::plan::before(sh)
    {
        return json!({ "no": no, "error": no });
    }
    if m["mind"] != true && m.get("did").is_none() && sh.called_off() {
        return json!({ "stop": true, "error": "Stopped: the user stopped Dive" });
    }
    STEP.set((m["soon"] == true, m["after"] == true));
    if let Some(d) = m.get("do") {
        return crate::plan::run(sh, d, m["id"].as_str().unwrap_or(""));
    }
    if let Some(t) = m.get("try").filter(|_| crate::mcp::dry()) {
        return crate::plan::rehearse(sh, t);
    }
    if let Some(a) = m.get("see") {
        return crate::view::screenshot(sh, a);
    }
    if let Some(most) = m.get("wait") {
        let secs = most.as_f64().unwrap_or(10.0).clamp(1.0, 30.0);
        return match crate::view::change(sh, Duration::from_secs_f64(secs)) {
            Some(true) => json!({ "ok": true, "said": "Something on the screen changed" }),
            Some(false) => json!({ "ok": true, "said": format!("Nothing on the screen changed in {secs} seconds") }),
            None => json!({ "stop": true }),
        };
    }
    if m.get("go").is_some() || m.get("may").is_some() || m.get("did").is_some() || m.get("web").is_some() {
        crate::view::acted(m.get("did").is_none());
    }
    if let Some(go) = m.get("go") {
        retire(sh);
        let asked = Instant::now();
        if !wait(sh) {
            return json!({ "stop": true });
        }
        if let Some(no) = heard_first(sh) {
            return no;
        }
        // The user's hands may have moved what was found just before.
        if m["args"]["found"] == true && asked.elapsed() > Duration::from_millis(45) {
            return json!({ "ok": true, "moved": true });
        }
        let tool = m["tool"].as_str().unwrap_or("");
        if let Some(at) = pair(go).filter(|_| matches!(tool, "click" | "drag") && m["args"]["found"] != true && m["args"]["next"] != true && !crate::mcp::dry())
            && let Err(no) = crate::view::still_there(at, STEP.get().1)
        {
            sh.log("Held back a click: something else came to that spot");
            return json!({ "no": no });
        }
        if let Some(at) = pair(go).filter(|_| matches!(tool, "click" | "drag") && m["args"]["next"] != true && !crate::mcp::dry()) {
            ax::aim(at, m["args"]["on"].as_str().filter(|_| m["args"]["found"] == true).unwrap_or(""));
        }
        let reading = reading(tool, pair(go));
        if let Some(at) = pair(go) {
            travel(sh, at);
        }
        return match allowed(sh, tool, &m["args"], pair(go), reading, None) {
            Ok(there) => {
                crate::trip::hands();
                crate::view::acted(true);
                mac::acting(true);
                let pressed = pair(go).is_some_and(|at| tool == "click" && plain(&m["args"]) && mac::can_control().is_ok() && ax::press(at));
                let there = if there.is_empty() || !pair(go).is_some_and(crate::game::covers) { there } else { String::new() };
                json!({ "ok": true, "there": there, "pressed": pressed })
            }
            Err(no) => json!({ "no": no }),
        };
    }
    // The same for what needs no mouse or keyboard.
    if let Some(tool) = m["may"].as_str() {
        let halts = sh.halts.load(SeqCst);
        while sh.paused.load(SeqCst) {
            if sh.halts.load(SeqCst) != halts {
                return json!({ "stop": true });
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        let spot = m["args"]["x"].as_f64().zip(m["args"]["y"].as_f64()).filter(|_| tool == "click" && STEP.get().1 && m["args"]["found"] != true);
        if let Some(Err(no)) = spot.map(|(x, y)| crate::view::pretend_there(mac::to_points(x, y))) {
            return json!({ "no": no });
        }
        return heard_first(sh).unwrap_or_else(|| match allowed(sh, tool, &m["args"], None, None, m["under"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect())) {
            Ok(_) => {
                crate::trip::hands();
                json!({ "ok": true })
            }
            Err(no) => json!({ "no": no }),
        });
    }
    if let Some(did) = m.get("did") {
        mac::acting(false);
        if let Some((x, y)) = pair(did).filter(|_| m["tap"] == true) {
            sh.send(json!({ "t": "tap", "x": x, "y": y }));
        }
        return match m["typed"].as_str().and_then(ax::holds) {
            Some(Ok(())) => json!({ "ok": true, "holds": true }),
            Some(Err(there)) => json!({ "ok": true, "holds": false, "there": there }),
            None => json!({ "ok": true }),
        };
    }
    if ["show", "clear", "window", "filter", "pick", "repeat", "draw", "recolor", "style", "web", "later", "command", "layout", "clipboard", "dictate", "remember", "cover", "notes", "photo", "aside", "captions", "setting", "more"].iter().any(|k| m.get(*k).is_some()) {
        crate::trip::hands();
    }
    let told = |r: Result<String, String>| match r {
        Ok(said) => json!({ "ok": true, "said": said }),
        Err(e) => json!({ "error": e }),
    };
    if let Some(s) = m.get("show") {
        return told(mark(sh, s));
    }
    if let Some(c) = m.get("cover") {
        return told(paint::cover(sh, c));
    }
    if let Some(n) = m.get("notes") {
        return told(crate::notes::order(sh, n));
    }
    if let Some(c) = m.get("captions") {
        return told(crate::captions::order(sh, c));
    }
    if let Some(p) = m.get("photo") {
        return told(crate::skim::photo(sh, p));
    }
    if let Some(a) = m.get("aside") {
        return told(crate::aside::order(sh, a));
    }
    if let Some(f) = m.get("find") {
        return match crate::list::find(f["n"].as_u64().map(|n| n as usize), f["on"].as_str().unwrap_or("")) {
            Ok((at, on)) => {
                let (x, y) = mac::to_picture(at);
                json!({ "ok": true, "x": x, "y": y, "on": on })
            }
            Err(e) => json!({ "no": e }),
        };
    }
    if let Some(w) = m.get("web") {
        return told(crate::web::act(sh, w));
    }
    if let Some(words) = m["seen"].as_str() {
        // Whoever scrolls or clicks along the way takes over.
        if now().saturating_sub(mac::last_input()) < 300 {
            return json!({ "no": "The user took over with their own mouse or keyboard" });
        }
        crate::view::acted(false);
        if !crate::view::follow(sh, None) {
            return json!({ "stop": true });
        }
        return crate::list::seen(words).unwrap_or_else(|e| json!({ "no": e }));
    }
    if m.get("clear").is_some() {
        if m["window"] == true {
            return told(paint::erase_here(sh));
        }
        if let Some(name) = m["name"].as_str().filter(|n| !n.is_empty()) {
            return told(paint::erase(sh, name));
        }
        clear(sh);
        paint::clear(sh);
        paint::focus(sh, 0.0);
        ax::plain();
        return json!({ "ok": true });
    }
    if let Some(l) = m.get("later") {
        return told(later::order(sh, l, false));
    }
    if let Some(c) = m.get("command") {
        return told(later::command(sh, c, false));
    }
    if let Some(r) = m.get("remember") {
        return told(memory::order(sh, r));
    }
    if let Some(l) = m.get("layout") {
        return told(later::layout(sh, l));
    }
    if let Some(c) = m.get("clipboard") {
        return told(scribe::clipboard(sh, c));
    }
    if let Some(s) = m.get("setting") {
        return told(crate::prefs::order(sh, s));
    }
    if let Some(d) = m.get("dictate") {
        return told(scribe::order(sh, d));
    }
    if let Some(w) = m.get("window") {
        return told(ax::window(w));
    }
    if let Some(f) = m.get("filter") {
        if f["kind"] == "focus" {
            paint::focus(sh, f["amount"].as_f64().unwrap_or(62.0));
            return told(Ok(format!("Done. {}", paint::UNSEEN)));
        }
        if f["kind"] == "off" {
            paint::focus(sh, 0.0);
        }
        return told(ax::filter(f));
    }
    if let Some(p) = m.get("pick") {
        return told(pick(sh, p));
    }
    if let Some(tool) = m["more"].as_str() {
        return told(crate::extra::here(sh, tool, &m["args"]));
    }
    if let Some(r) = m.get("repeat") {
        return told(repeat(sh, r));
    }
    if let Some(w) = m.get("watch") {
        return crate::watch::order(sh, w);
    }
    if let Some(d) = m.get("draw") {
        return told(paint::draw(sh, d));
    }
    if let Some(r) = m.get("recolor") {
        return told(paint::recolor(sh, r));
    }
    if let Some(s) = m.get("style") {
        let (bg, fg) = (s["bg"].as_str().unwrap_or(""), s["fg"].as_str().unwrap_or(""));
        if !crate::engine::color_ok(bg) || !crate::engine::color_ok(fg) {
            return json!({ "error": "Give CSS colors like #1f8a4c, white or rgb(20,120,60)" });
        }
        let old = {
            let c = lock(&sh.cfg);
            (c.card_bg.clone(), c.card_fg.clone())
        };
        if [bg, fg].contains(&"cycle") && ![old.0.as_str(), old.1.as_str()].contains(&"cycle") {
            *lock(&BEFORE) = old;
        }
        card(sh, bg, fg);
        return json!({ "ok": true });
    }
    json!({ "error": "unknown" })
}

// Words are looked up first; each line of them gets its own mark, and the note goes with the last.
fn mark(sh: &Shared, s: &Value) -> Result<String, String> {
    let Some(words) = s["words"].as_str() else {
        show(sh, s);
        return Ok("Shown on the screen".into());
    };
    let all = paint::lines_of(words, s["nth"].as_u64().map(|n| n as usize))?;
    for (i, [x, y, w, h]) in all.iter().enumerate() {
        let to = |x: f64, y: f64| json!({ "kind": s["kind"], "x": x, "y": y, "w": w, "h": h, "text": if i + 1 == all.len() { s["text"].as_str().unwrap_or("") } else { "" } });
        show(sh, &if matches!(s["kind"].as_str(), Some("point" | "arrow")) { to(x + w / 2.0, y + h / 2.0) } else { to(*x, *y) });
    }
    Ok("Shown on the screen".into())
}

pub fn show(sh: &Shared, s: &Value) {
    retire(sh);
    MARKED.store(sh.turn.load(SeqCst), SeqCst);
    let mut v = s.clone();
    v["t"] = json!("show");
    if v["kind"] == "point" {
        *lock(&AT) = pair(&json!([v["x"], v["y"]]));
    } else if let Some((x, y)) = pair(&json!([v["x"], v["y"]])).filter(|_| !crate::mcp::dry()) {
        let half = |k: &str| v[k].as_f64().unwrap_or(0.0) / 2.0;
        v["win"] = json!(paint::bind((x + half("w"), y + half("h"))));
    }
    sh.send(v);
}

// Clicks something Dive found by its name, under the same rules as every click of the AI.
pub fn press(sh: &Shared, at: (f64, f64), name: &str, right: bool, clicks: i64) -> Result<String, String> {
    retire(sh);
    if !wait(sh) {
        return Err("Stopped: the user stopped Dive".into());
    }
    ax::aim(at, name);
    travel(sh, at);
    let button = if right { "right" } else { "left" };
    allowed(sh, "click", &json!({ "on": name, "button": button }), Some(at), None, None)?;
    crate::trip::hands();
    mac::acting(true);
    let r = if !right && clicks == 1 && mac::can_control().is_ok() && ax::press(at) { Ok("Clicked") } else { mac::click_at(at, button, clicks, "", 0.0) };
    mac::acting(false);
    if r.is_ok() {
        sh.send(json!({ "t": "tap", "x": at.0, "y": at.1 }));
    }
    r.map(|what| format!("{what} \"{name}\""))
}

// Before Dive does something of several clicks and keys by itself.
pub fn begin(sh: &Shared) -> Result<(), String> {
    retire(sh);
    if !wait(sh) {
        return Err("Stopped: the user stopped Dive".into());
    }
    heard_first(sh).map_or(Ok(()), |no| Err(no["no"].as_str().unwrap_or("").into()))
}

// Keys and text in the middle of that, under the same rules as those of the AI.
pub fn tap(sh: &Shared, keys: &str) -> Result<(), String> {
    allowed(sh, "press_keys", &json!({ "keys": keys }), None, None, None)?;
    mac::press_keys(keys, 1).map(drop)
}

pub fn write(sh: &Shared, text: &str) -> Result<(), String> {
    allowed(sh, "type_text", &json!({ "text": text }), None, None, None)?;
    mac::type_text(text).map(drop)
}

// Puts files into the app whose file window is open.
fn pick(sh: &Shared, a: &Value) -> Result<String, String> {
    let all = crate::pick::files(a)?;
    if crate::mcp::dry() {
        return Ok(format!("Put in {} files", all.len()));
    }
    let stop = || sh.called_off();
    begin(sh)?;
    crate::pick::opened(&stop)?;
    mac::acting(true);
    let r = crate::pick::choose(&all, &stop);
    mac::acting(false);
    crate::view::acted(false);
    r
}

// Waits until the user has left the mouse and keyboard alone for a moment, showing that Dive is waiting. False if Dive was stopped meanwhile.
fn wait(sh: &Shared) -> bool {
    let (halts, start, still) = (sh.halts.load(SeqCst), Instant::now(), still_ms(sh));
    let mut before: Option<String> = None;
    let go = loop {
        if sh.halts.load(SeqCst) != halts {
            break false;
        }
        // A key that seems held for longer than any shortcut takes is stuck, and does not matter: Dive's own keys ignore it.
        let held = mac::keys_held() && start.elapsed() < Duration::from_secs(10);
        if now().saturating_sub(mac::last_input()) >= still && !mac::button_held() && !held && !sh.paused.load(SeqCst) {
            break true;
        }
        if before.is_none() {
            before = Some(std::mem::replace(&mut *lock(&sh.task), "waiting".into()));
            sh.settle();
            sh.send(json!({ "t": "hand", "v": "wait" }));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    if let Some(b) = before {
        *lock(&sh.task) = b;
        sh.settle();
        sh.send(json!({ "t": "hand", "v": "go" }));
    }
    go
}

// An ordinary click, with nothing held down.
fn plain(a: &Value) -> bool {
    a["button"].as_str().is_none_or(|b| b == "left") && a["clicks"].as_i64().unwrap_or(1) == 1 && a["keys"].as_str().is_none_or(|k| k.trim().is_empty()) && !a["hold"].is_number()
}

// Dive's cursor goes to where something is done. In fast mode nothing waits for it to get there.
fn travel(sh: &Shared, (x, y): (f64, f64)) {
    let ms = glide(sh, x, y);
    if lock(&sh.cfg).speed != "fast" {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

// Sends Dive's cursor to a point on the screen, in points; returns how long the glide takes.
fn glide(sh: &Shared, x: f64, y: f64) -> u64 {
    let (_, _, w, _) = mac::screen();
    let home = match lock(&sh.cfg).more.get("place") {
        "left" => CORNER,
        "right" => w - CORNER,
        _ => w / 2.0,
    };
    let from = lock(&AT).replace((x, y)).unwrap_or((home, HOME_Y));
    let d = (x - from.0).hypot(y - from.1);
    let ms = match lock(&sh.cfg).speed.as_str() {
        "fast" => (90.0 + d * 0.08).min(220.0),
        "deliberate" => (380.0 + d * 0.35).min(900.0),
        _ => (180.0 + d * 0.18).min(480.0),
    };
    sh.send(json!({ "t": "go", "x": x, "y": y, "ms": ms.round() }));
    ms as u64
}

// After a request, the cursor goes back under the logo.
pub fn rest(sh: &Shared) {
    mac::let_go();
    mac::acting(false);
    if lock(&AT).take().is_some() {
        sh.send(json!({ "t": "rest" }));
    }
}

pub fn clear(sh: &Shared) {
    MARKED.store(0, SeqCst);
    lock(&ZONES).clear();
    sh.send(json!({ "t": "clear" }));
}

// Drawings stay up for the request that made them; whatever Dive shows or does for the next one replaces them.
pub fn retire(sh: &Shared) {
    let m = MARKED.load(SeqCst);
    if m != 0 && m != sh.turn.load(SeqCst) {
        clear(sh);
    }
}

pub fn zones(v: &Value) {
    *lock(&ZONES) = v.as_array().into_iter().flatten().filter_map(|z| Some(Zone { area: quad(z.get(0)?)?, close: quad(z.get(1)?)? })).collect();
}

// Where the logo's window has something to click, on the screen; its page counts from `from`.
static REACH: Mutex<Vec<[f64; 4]>> = Mutex::new(Vec::new());

pub fn reach(v: &Value, from: (f64, f64)) {
    *lock(&REACH) = v.as_array().into_iter().flatten().filter_map(quad).map(|[x, y, w, h]| [x + from.0, y + from.1, w, h]).collect();
}

fn quad(v: &Value) -> Option<[f64; 4]> {
    Some([v.get(0)?.as_f64()?, v.get(1)?.as_f64()?, v.get(2)?.as_f64()?, v.get(3)?.as_f64()?])
}

fn inside(z: &[f64; 4], (x, y): (f64, f64)) -> bool {
    x >= z[0] && y >= z[1] && x <= z[0] + z[2] && y <= z[1] + z[3]
}

// The layer lets every click through, except while the pointer is on a drawing's close button, and the logo's window except on a card or the pill.
// The page is told where the pointer is, since a window in the background may not see it hover.
pub fn hover(sh: &Shared, pass: impl Fn(bool, bool)) {
    let (mut over, mut held, mut last) = (false, false, (f64::NAN, f64::NAN));
    let mut on_card = false;
    loop {
        std::thread::sleep(Duration::from_millis(80));
        let z = lock(&ZONES).clone();
        let p = mac::pointer();
        let now_card = lock(&REACH).iter().any(|z| inside(z, p));
        // Text on a card can be selected with the pointer going off it.
        if now_card != on_card && (now_card || !mac::button_held()) {
            on_card = now_card;
            pass(false, !on_card);
            if !on_card {
                sh.send(json!({ "t": "left" }));
            }
        }
        let now_over = z.iter().any(|z| inside(&z.area, p));
        let now_held = z.iter().any(|z| inside(&z.close, p));
        if now_over && p != last {
            sh.send(json!({ "t": "over", "x": p.0, "y": p.1 }));
        }
        last = p;
        if now_held != held {
            held = now_held;
            pass(true, !held);
        }
        if over && !now_over {
            sh.send(json!({ "t": "over" }));
        }
        over = now_over;
    }
}

// The tools process's side: asks the app, and carries on alone if the app is not there.
pub fn ask(mut m: Value) -> Option<Value> {
    if crate::mcp::for_mind() {
        m["mind"] = json!(true);
    } else if crate::mcp::FOR_AI.load(SeqCst) {
        m["ai"] = json!(true);
    }
    let (soon, after) = STEP.get();
    if soon || after {
        (m["soon"], m["after"]) = (json!(soon), json!(after));
    }
    let mut s = UnixStream::connect(path()).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(900))).ok()?;
    writeln!(s, "{m}").ok()?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_nothing_where_no_cursor_is() {
        AIMED.store(0, SeqCst);
        assert!(!nowhere(7, true) && nowhere(7, false) && !nowhere(7, false), "told once for each order");
        AIMED.store(8, SeqCst);
        assert!(!nowhere(8, false));
        assert!(crate::mcp::dry() || nowhere(9, false));
        AIMED.store(0, SeqCst);
    }

    #[test]
    fn repeating_ends_at_stop() {
        lock(&REPEATS).push(u64::MAX);
        assert!(still() && !still());
    }

    #[test]
    fn zones_take_only_whole_boxes() {
        zones(&json!([[[10, 20, 100, 50], [10, 20, 18, 18]], [[1, 2, 3, 4]], [[1, 2], [3, 4]], "x"]));
        let z = lock(&ZONES).clone();
        assert_eq!(z, vec![Zone { area: [10.0, 20.0, 100.0, 50.0], close: [10.0, 20.0, 18.0, 18.0] }]);
        let a = z[0].area;
        assert!(inside(&a, (10.0, 20.0)) && inside(&a, (110.0, 70.0)) && !inside(&a, (111.0, 40.0)) && !inside(&a, (50.0, 10.0)));
        assert!(inside(&z[0].close, (12.0, 22.0)) && !inside(&z[0].close, (60.0, 45.0)));
        lock(&ZONES).clear();
        reach(&json!([[200, 58, 100, 37], [1, 2]]), (436.0, 38.0));
        assert_eq!(*lock(&REACH), [[636.0, 96.0, 100.0, 37.0]]);
        reach(&json!([]), (0.0, 0.0));
        assert_eq!(pair(&json!([3.5, 4])), Some((3.5, 4.0)));
        assert_eq!(pair(&Value::Null), None);
    }
}
