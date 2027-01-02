// Several steps the AI gives in one call. Each goes the whole way of a single action, with everything that is asked and checked right before it;
// the first ones may start while the AI is still writing the rest.
use crate::ahead::Own;
use crate::engine::{STOP, Shared, lock, one_line};
use crate::{ax, events, extra, gate, hand, list, mac, mcp, quick, trip, view, words};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

// What only looks, goes on by itself, or is a plan.
pub const NOT: [&str; 7] = ["do", "screenshot", "look_at", "watch", "look_up", "recall", "repeat"];
// What only gives the AI something to go on with. In a plan it writes down, that is a step like any other.
const LOOKS: [&str; 5] = ["screenshot", "look_at", "watch", "look_up", "recall"];
const HANDS: [&str; 6] = ["click", "move_mouse", "drag", "scroll", "type_text", "press_keys"];
pub const NOTHING: &str = "Nothing was done. ";
const STOPPED: &str = "Stopped: the user stopped Dive";
// The AI sometimes sends the same thing twice; within this time a plan that begins alike waits until all of it is known.
const AGAIN: Duration = Duration::from_millis(2500);

struct Plan {
    // The number the AI's own program gave the call.
    id: String,
    // Which request it is for, and what tells that it was stopped.
    turn: u64,
    now: Now,
    steps: Vec<Value>,
    // When each step was known, and when the last one was done.
    known: Vec<Instant>,
    last: Option<Instant>,
    // What came of each step so far. One that did not work is the last.
    done: Vec<Result<String, String>>,
    // The call itself has come, so there are no more steps than these.
    whole: bool,
    // It will not come any more, or the next step has to wait for it.
    held: bool,
    busy: bool,
    at: Instant,
}

static PLAN: Mutex<Option<Plan>> = Mutex::new(None);
// What the last plan brought to look at.
static PICTURES: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static NEWS: Condvar = Condvar::new();
// What Dive filled in itself, for which request, and what it could not.
static OWN: Mutex<(u64, Own, Own)> = Mutex::new((0, Vec::new(), Vec::new()));

// What the AI typed in which field, for which request and in which plan, once it was certainly there.
type Typed = (u64, String, Vec<String>, String);
static TYPED: Mutex<Vec<Typed>> = Mutex::new(Vec::new());
// The request in which Dive itself pressed tab after the last step.
static TABBED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq)]
struct Now(u64, u64);

impl Now {
    fn of(sh: &Shared) -> Self {
        Now(sh.halts.load(SeqCst), sh.epoch.load(SeqCst))
    }
}

thread_local! {
    static WORKS_FOR: RefCell<Option<(Arc<Shared>, Now)>> = const { RefCell::new(None) };
}

// Ends what a step is in the middle of, like typing or a command.
fn taken_back() -> bool {
    WORKS_FOR.with_borrow(|w| w.as_ref().is_some_and(|(sh, now)| Now::of(sh) != *now))
}

// A step in the short way, like "click Inbox": the AI writes a plan of those in a third of the time. Anything else stays as it is.
fn spelled(step: &Value) -> Vec<Value> {
    let Some((verb, rest)) = step.as_str().map(|t| t.split_once(' ').unwrap_or((t, ""))) else {
        let mut step = step.clone();
        // Only Dive's own steps say what is told instead of what came of them.
        step.as_object_mut().map(|s| s.remove("said"));
        step.get_mut("args").and_then(Value::as_object_mut).map(|a| a.remove("said"));
        return vec![step];
    };
    let step = |tool: &str, args: Value| json!({ "tool": tool, "args": args });
    let name = rest.trim();
    // "13 Print": the number, and the name it should have.
    let both = |on: &str| on.split_once(' ').and_then(|(n, name)| Some(json!({ "n": n.parse::<u64>().ok()?, "on": name.trim() })));
    // "Print 13", when there is more than one.
    let last = |on: &str| on.rsplit_once(' ').and_then(|(name, n)| Some((n.parse::<u64>().ok()?, name.trim().to_string()))).filter(|(n, name)| !name.is_empty() && (!list::known(on) && list::known(name) || list::goes_by(*n, name) && !list::named_so(on)));
    let click = |on: &str| step("click", on.parse::<u64>().map_or_else(|_| place(on).or_else(|| list::told(on).map(|(n, name)| json!({ "n": n, "on": name }))).or_else(|| last(on).map(|(n, name)| if list::goes_by(n, &name) { json!({ "n": n, "on": name }) } else { json!({ "on": name }) })).or_else(|| both(on)).unwrap_or_else(|| json!({ "on": on })), |n| json!({ "n": n })));
    let with = |mut s: Value, k: &str, v: Value| {
        s["args"][k] = v;
        vec![s]
    };
    let calendar = |script: Option<String>, did: &str| script.map_or_else(|| step(verb, json!({})), |s| step(events::BY[0], json!({ events::BY[1]: s, "said": did })));
    match verb {
        "open" if name.starts_with(['/', '~']) || cfg!(windows) && name.get(1..3).is_some_and(|d| d == ":\\" || d == ":/") => vec![step("open", json!({ "path": name }))],
        "open" if name.starts_with("settings ") => vec![step("open", json!({ "settings": name["settings ".len()..].trim() }))],
        "open" if inside(name).is_some_and(|(page, _)| page.contains("://") || crate::web::address(page).is_some()) => {
            let (page, app) = inside(name).unwrap_or_default();
            vec![step("open", json!({ "url": page, "with": app }))]
        }
        "open" if name.contains("://") || mac::find_app(name).is_none() && crate::web::address(name).is_some() => vec![step("open", json!({ "url": name }))],
        "open" => vec![step("open", json!({ "app": name }))],
        "click" => vec![click(name)],
        "double-click" => with(click(name), "clicks", json!(2)),
        "right-click" => with(click(name), "button", json!("right")),
        "search" if !name.is_empty() => vec![inside(name).filter(|(_, app)| quick::BROWSERS.contains(&app.to_lowercase().as_str())).map_or_else(|| step("open", json!({ "search": name })), |(what, app)| step("open", json!({ "search": what, "with": app })))],
        "window" if name.starts_with("beside ") && name.contains(" = ") => {
            let (app, with) = name["beside ".len()..].split_once(" = ").unwrap_or_default();
            vec![step("window", json!({ "do": "beside", "app": app.trim(), "with": with.trim() }))]
        }
        "window" if !name.is_empty() => vec![name.split_once(' ').map_or_else(|| step("window", json!({ "do": name })), |(what, app)| step("window", json!({ "do": what, "app": app.trim() })))],
        _ if extra::spelled(verb, name).is_some() => vec![step(verb, extra::spelled(verb, name).unwrap_or_default())],
        "select" if !name.is_empty() => vec![step("edit", json!({ "do": "select", "words": name }))],
        "replace" if name.contains(" = ") => {
            let (words, with) = name.split_once(" = ").unwrap_or_default();
            vec![step("edit", json!({ "do": "replace", "words": words.trim(), "with": with.trim() }))]
        }
        "quit" if !name.is_empty() => vec![step("quit_app", json!({ "app": name }))],
        "media" if !name.is_empty() => vec![step("media", json!({ "action": name }))],
        "volume" if matches!(name, "mute" | "unmute") => vec![step("volume", json!({ "mute": name == "mute" }))],
        "volume" if name.trim_end_matches('%').parse::<i64>().is_ok() => {
            let n = name.trim_end_matches('%').parse::<i64>().unwrap_or_default();
            vec![step("volume", if name.starts_with(['+', '-']) { json!({ "by": n }) } else { json!({ "level": n }) })]
        }
        "scroll" if name.starts_with("to ") => vec![step("scroll", json!({ "to": name[3..].trim(), "down": 1 }))],
        "scroll" if name.parse::<i64>().is_ok() => vec![step("scroll", json!({ "down": name.parse::<i64>().unwrap_or_default() }))],
        "shell" if !name.is_empty() => vec![step("shell", json!({ "command": name }))],
        "applescript" if !name.is_empty() => vec![step("applescript", json!({ "script": name }))],
        "event" => vec![calendar(events::make(rest), "Put it in the calendar")],
        "move" if name.starts_with("event ") => vec![calendar(events::shift(&name["event ".len()..]), "Moved it in the calendar")],
        "rename" if name.starts_with("event ") => vec![calendar(events::rename(&name["event ".len()..]), "Renamed it in the calendar")],
        "look_up" if !name.is_empty() => vec![step(verb, if name.contains("://") { json!({ "url": name }) } else { json!({ "search": name }) })],
        "recall" if !name.is_empty() => vec![step(verb, json!({ "words": name }))],
        "press" => vec![step("press_keys", json!({ "keys": name }))],
        "type" => vec![step("type_text", json!({ "text": rest }))],
        "fill" if rest.contains(" = ") => {
            let (field, text) = rest.split_once(" = ").unwrap_or_default();
            let fields = |f: &str| f.split('|').map(|n| format!("{} field", n.trim().trim_end_matches(" field"))).collect::<Vec<_>>().join(" | ");
            let field = field.trim();
            vec![click(&if field.parse::<u64>().is_ok() { field.into() } else if let Some((n, _)) = list::told(field) { n.to_string() } else { last(field).map_or_else(|| fields(field), |(n, name)| if list::goes_by(n, &name) { n.to_string() } else { fields(&name) }) }), step("type_text", json!({ "text": text }))]
        }
        // Not one of the short ones, so it hears how to write it.
        _ if !name.is_empty() && !matches!(verb, "look" | "screenshot") && crate::mcp::spell(verb).is_some() => vec![step(verb, json!({ "unread": name }))],
        _ => vec![step(verb, json!({}))],
    }
}

// "https://… in Safari": what to open, and the app they named for it.
fn inside(what: &str) -> Option<(&str, &str)> {
    what.rsplit_once(" in ").map(|(what, app)| (what.trim(), app.trim())).filter(|(what, app)| !what.is_empty() && mac::find_app(app).is_some())
}

// "at 640,300 Subject field": a place in the picture, and what is there.
fn place(on: &str) -> Option<Value> {
    let (sure, on) = on.strip_prefix("at ").map_or((false, on), |on| (true, on));
    let (at, on) = on.split_once(' ')?;
    let (x, y) = at.split_once(',')?;
    // "1,000 Robux" is a name.
    if !sure && x.len() < 4 && y.len() == 3 {
        return None;
    }
    Some(json!({ "x": x.parse::<u32>().ok()?, "y": y.parse::<u32>().ok()?, "on": on }))
}

fn tool(step: &Value) -> &str {
    step["tool"].as_str().unwrap_or("")
}

fn args(step: &Value) -> Value {
    step.get("args").filter(|a| a.is_object()).or(Some(step)).cloned().unwrap_or_default()
}

fn page(step: &Value) -> bool {
    let a = args(step);
    tool(step) == "open" && (a["url"].is_string() || a["search"].is_string())
}

// What the user sees happen, and that brings the AI nothing it could need.
fn plain(step: &Value) -> bool {
    args(step)["said"].is_string() || HANDS.contains(&tool(step)) || matches!(tool(step), "open" | "volume" | "media" | "quit_app") || extra::NAMES.contains(&tool(step)) && !looks(step) || tool(step) == "window" && args(step)["do"] != "list"
}

pub fn looks(step: &Value) -> bool {
    LOOKS.contains(&tool(step)) || extra::reads(tool(step), &args(step))
}

// What may start before the whole plan is known: nothing that runs a command, ends something or hands something over.
fn early(step: &Value) -> bool {
    let a = args(step);
    match tool(step) {
        "open" | "click" | "move_mouse" | "scroll" | "type_text" | "press_keys" | "volume" | "media" | "wait_for_change" => true,
        "window" => a["do"] != "close",
        "browser" => a["do"] != "close" && a["enter"] != true,
        _ => false,
    }
}

impl Plan {
    fn over(&self) -> bool {
        self.done.len() >= self.steps.len() || self.done.last().is_some_and(Result::is_err)
    }

    fn may_go_on(&self) -> bool {
        !self.over() && (self.whole || !self.held && early(&self.steps[self.done.len()]))
    }
}

// A step that is whole while the AI still writes the ones after it.
pub fn offer(sh: &Shared, id: &str, n: usize, step: Value) {
    let mut all = lock(&PLAN);
    let turn = sh.turn.load(SeqCst);
    match all.as_mut() {
        Some(p) if p.id == id => {
            if !p.whole && p.steps.len() == n {
                p.steps.push(step);
                p.known.push(Instant::now());
            }
        }
        // Its beginning was left to the call itself.
        _ if n > 0 => return,
        // An earlier call never came although some of it was done: what comes now has to be laid beside that first.
        Some(p) if p.busy || !p.whole && p.turn == turn && !p.done.is_empty() => return,
        last => {
            let held = last.is_some_and(|p| p.turn == turn && p.at.elapsed() < AGAIN && p.steps.first() == Some(&step) && tool(&step) != "scroll");
            *all = Some(Plan { id: id.into(), turn, now: Now::of(sh), steps: vec![step], known: vec![Instant::now()], last: None, done: Vec::new(), whole: false, held, busy: false, at: Instant::now() });
            trip::mark(trip::busy(), "step", Instant::now());
        }
    }
    NEWS.notify_all();
}

// The call was cut off, so nothing more of it is done.
pub fn cut() {
    if let Some(p) = lock(&PLAN).as_mut().filter(|p| !p.whole) {
        p.held = true;
    }
}

const GREETING: &str = "\nOnly the greeting is there: the text itself is still missing. Type it now.";

// It once ended a mail at "Hi Sam,".
fn greets(step: &Value) -> bool {
    let to = args(step);
    let w = to["text"].as_str().filter(|t| tool(step) == "type_text" && t.trim_end().ends_with(',')).map(words::list).unwrap_or_default();
    w.len() < 6 && w.first().is_some_and(|w| ["hi", "hello", "hey", "dear", "good"].contains(&w.as_str()))
}

// Before the AI may act.
pub fn fill(sh: &Shared, own: Own) {
    if own.is_empty() {
        return;
    }
    let steps: Vec<Value> = own.iter().flat_map(|(f, t)| spelled(&json!(format!("fill {f} = {t}")))).collect();
    let turn = sh.turn.load(SeqCst);
    let mut all = NEWS.wait_while(lock(&PLAN), |a| a.as_ref().is_some_and(|p| p.busy)).unwrap_or_else(|e| e.into_inner());
    *all = Some(Plan { id: String::new(), turn, now: Now::of(sh), known: vec![Instant::now(); steps.len()], steps, last: None, done: Vec::new(), whole: true, held: false, busy: false, at: Instant::now() });
    NEWS.notify_all();
    all = NEWS.wait_while(all, |a| a.as_ref().is_some_and(|p| p.busy || !p.over())).unwrap_or_else(|e| e.into_inner());
    let did = all.as_ref().map_or(0, |p| p.done.iter().filter(|r| r.is_ok()).count()) / 2;
    let mut own = own;
    let left = own.split_off(did);
    *lock(&OWN) = (turn, own, left);
}

// It was told, but typing it once more would put it there twice.
fn twice(sh: &Shared, before: Option<&Value>, step: &Value) -> bool {
    let a = args(step);
    let text = a["text"].as_str().unwrap_or("").trim();
    let into = before.filter(|b| tool(b) == "click").map(|b| list::meant(&args(b))).unwrap_or_default();
    let (turn, id) = (sh.turn.load(SeqCst), plan_id());
    // The list after a plan can be a moment older than what was just typed, and then it typed all of it again.
    if lock(&TYPED).iter().any(|(at, plan, names, was)| *at == turn && *plan != id && was == text && into.iter().any(|t| t.names == *names)) {
        // A chat is empty again once the message is sent. One for people makes a name of its own of each, and is empty as well.
        return mcp::dry() || into.iter().any(|t| t.names.iter().any(|n| people(n))) || !ax::empty();
    }
    let mut own = lock(&OWN);
    if own.0 != turn {
        return false;
    }
    let i = own.1.iter().position(|(f, t)| t.eq_ignore_ascii_case(text) || quick::called(&into, &format!("{f} field")).is_some());
    i.map(|i| own.1.remove(i)).is_some()
}

fn plan_id() -> String {
    lock(&PLAN).as_ref().map_or(String::new(), |p| p.id.clone())
}

fn people(name: &str) -> bool {
    words::list(name).iter().any(|w| ["to", "cc", "bcc", "recipient", "recipients"].contains(&w.as_str()))
}

fn addressed(before: &Value, step: &Value) -> bool {
    let to = args(before);
    tool(before) == "click" && args(step)["text"].as_str().is_some_and(|t| quick::address(t.trim())) && (to["on"].as_str().is_some_and(people) || list::meant(&to).iter().any(|t| t.names.iter().any(|n| people(n))))
}

fn typed(sh: &Shared, before: Option<&Value>, step: &Value) {
    let Some(names) = before.filter(|b| tool(b) == "click").and_then(|b| list::meant(&args(b)).pop()).map(|t| t.names) else { return };
    let (turn, id, text) = (sh.turn.load(SeqCst), plan_id(), args(step)["text"].as_str().unwrap_or("").trim().to_string());
    let mut all = lock(&TYPED);
    all.retain(|t| t.0 == turn);
    all.push((turn, id, names, text));
}

// What it was told is in there and is not.
fn lacks(turn: u64) -> String {
    let mut own = lock(&OWN);
    let left = if own.0 == turn { std::mem::take(&mut own.2) } else { Vec::new() };
    left.iter().map(|(f, t)| format!("\n{f} is still empty after all: fill in \"{t}\" there now.")).collect()
}

// The call itself: does what is left of it, and tells what came of every step.
pub fn run(sh: &Shared, a: &Value, id: &str) -> Value {
    let steps: Vec<Value> = a["steps"].as_array().into_iter().flatten().flat_map(spelled).collect();
    if steps.is_empty() {
        return json!({ "error": "Give steps, each with a tool and its args" });
    }
    carry(sh, steps, id, true)
}

fn seen(sh: &Shared, said: &str) -> Value {
    let l = list::after(sh);
    // Without a picture, nothing else tells who a game that just opened is against.
    json!({ "ok": true, "said": said, "list": crate::game::note() + &l.text, "enough": l.enough && !words::visual(&lock(&sh.doing).0) })
}

// `look`: the AI goes on from what is there then. It is told without that too, unless all of it plainly worked.
pub fn carry(sh: &Shared, steps: Vec<Value>, id: &str, look: bool) -> Value {
    if steps.is_empty() {
        return seen(sh, "");
    }
    let turn = sh.turn.load(SeqCst);
    let mut all = lock(&PLAN);
    if let Some(p) = all.as_mut().filter(|p| !p.whole) {
        p.held = true;
    }
    all = NEWS.wait_while(all, |a| a.as_ref().is_some_and(|p| p.busy)).unwrap_or_else(|e| e.into_inner());
    let (mut now, mut done, mut other, mut known, mut last) = (Now::of(sh), Vec::new(), String::new(), Vec::new(), None);
    if let Some(mut p) = all.take().filter(|p| !p.whole && p.turn == turn) {
        now = p.now;
        // Another call may try again what did not work.
        if p.id != id && !id.is_empty() && p.done.last().is_some_and(Result::is_err) {
            p.done.pop();
        }
        let same = p.done.iter().zip(p.steps.iter().zip(&steps)).take_while(|(_, (a, b))| a == b).count();
        let rest = p.done.split_off(same);
        (done, known, last) = (p.done, p.known, p.last);
        known.truncate(p.steps.iter().zip(&steps).take_while(|(a, b)| a == b).count());
        if !rest.is_empty() {
            other = format!("Already done before these: {}\n", steps_done(&p.steps[same..], &rest, 0).replace('\n', "; "));
        }
    }
    known.resize(steps.len(), Instant::now());
    lock(&PICTURES).clear();
    *all = Some(Plan { id: id.into(), turn, now, steps, known, last, done, whole: true, held: false, busy: false, at: Instant::now() });
    NEWS.notify_all();
    all = NEWS.wait_while(all, |a| a.as_ref().is_some_and(|p| p.busy || !p.over())).unwrap_or_else(|e| e.into_inner());
    let Some(p) = all.as_ref() else { return json!({ "stop": true }) };
    if Now::of(sh) != p.now {
        return json!({ "stop": true, "said": other + &steps_done(&p.steps, &p.done, 0) });
    }
    let any = !other.is_empty() || p.done.iter().any(Result::is_ok);
    let missing = if p.done.last().is_some_and(Result::is_ok) && p.steps.last().is_some_and(greets) { GREETING } else { "" }.to_string() + &lacks(turn);
    let said = format!("{}{other}{}{missing}", if any { "" } else { NOTHING }, told(p));
    // It asked for that alone, so the list of what is in the window stays out.
    if !look && p.done.last().is_some_and(Result::is_ok) && p.steps.last().is_some_and(looks) {
        return json!({ "ok": true, "said": said.trim_end_matches(ALL_DONE), "enough": true, "pictures": std::mem::take(&mut *lock(&PICTURES)) });
    }
    if !look && missing.is_empty() && p.done.iter().all(Result::is_ok) && p.steps.iter().all(plain) {
        // Only the AI can tell why a click did nothing. A plan of Dive's own has no call, and is as sure as any order it does by itself.
        let shows = id.is_empty() || p.steps.last().is_none_or(|s| !matches!(tool(s), "click" | "press_keys" | "drag") || list::meant(&args(s)).iter().any(|t| t.what == quick::What::Field));
        drop(all);
        if !shows {
            view::answer(sh, 800);
        }
        if shows || view::answered() || sh.turn.load(SeqCst) != turn {
            return json!({ "ok": true, "said": said, "quiet": true });
        }
        return seen(sh, &(said + "\nNothing on the screen changed after the last step. If it should have, find out why and put it right."));
    }
    // Something it was not allowed to do is no failure.
    let failed = p.done.last().is_some_and(|r| r.as_ref().is_err_and(|e| !e.starts_with("Not done: this would")));
    let loads = p.done.last().is_some_and(Result::is_ok) && p.steps.last().is_some_and(page);
    let clicked = p.done.last().is_some_and(Result::is_ok) && p.steps.last().is_some_and(|s| tool(s) == "click");
    drop(all);
    // Or the AI finds it half empty, or still as it was before the click, and has to look once more.
    if loads {
        view::settle(sh, 5.0);
    } else if clicked {
        view::answer(sh, 1200);
    }
    let mut r = seen(sh, &said);
    r["failed"] = json!(failed);
    r
}

// Steps that Dive knew without the AI: what came of them, as an error when they did not all work.
pub fn alone(sh: &Shared, steps: Vec<Value>) -> Result<String, String> {
    let r = carry(sh, steps, "", false);
    let said = r["said"].as_str().unwrap_or("Stopped").trim_end().replace("\nAll of it is done.", "");
    if r["quiet"] == true && r["stop"] != true { Ok(said) } else { Err(said) }
}

// The numbers Anthropic gives its messages. A plan written down in one has no call.
const MESSAGE: &str = "msg_";

// A tool called in the same answer as steps comes after them, and not at all when one of them did not work.
pub fn before(sh: &Shared) -> Option<String> {
    let mine = |p: &&Plan| p.id.starts_with(MESSAGE) && p.now == Now::of(sh);
    let all = NEWS.wait_while(lock(&PLAN), |a| a.as_ref().filter(mine).is_some_and(|p| p.busy || !p.held && !p.over())).unwrap_or_else(|e| e.into_inner());
    all.as_ref().filter(mine).filter(|p| p.done.last().is_some_and(Result::is_err)).map(|p| format!("Not done: the steps before it did not all work.\n{}", told(p)))
}

// The AI knows what came of its steps.
pub fn known() {
    if let Some(p) = lock(&PLAN).as_mut() {
        p.id.clear();
    }
}

fn steps_done(steps: &[Value], done: &[Result<String, String>], from: usize) -> String {
    steps.iter().zip(done).enumerate().map(|(i, (s, r))| format!("{}. {}: {}", from + i + 1, tool(s), r.as_ref().unwrap_or_else(|e| e))).collect::<Vec<_>>().join("\n")
}

const ALL_DONE: &str = "\nAll of it is done.";

fn told(p: &Plan) -> String {
    let left: Vec<String> = p.steps.iter().enumerate().skip(p.done.len()).map(|(i, s)| format!("{}. {}", i + 1, tool(s))).collect();
    let end = match p.done.last() {
        Some(Err(_)) if p.steps.len() == 1 => String::new(),
        Some(Err(_)) if left.is_empty() => "\nThe last step did not work; the ones before it did.".into(),
        Some(Err(_)) => format!("\nIt stopped there. Not done: {}", left.join(", ")),
        _ => ALL_DONE.into(),
    };
    steps_done(&p.steps, &p.done, 0) + &end
}

pub fn stuck(said: &str) -> bool {
    said.starts_with(NOTHING) || said.contains("\nIt stopped there. ")
}

pub fn remembered(said: &str) -> bool {
    said.lines().filter_map(|l| l.split_once(". ")?.1.split_once(": ")).any(|(t, r)| t == "remember" && r.contains("Remembered: "))
}

// Whether one of the steps that ran a command or went out of sight brought back something to tell.
pub fn brought(said: &str, tells: impl Fn(&str) -> bool) -> bool {
    said.lines().filter_map(|l| l.split_once(". ")?.1.split_once(": ")).any(|(t, r)| ["shell", "applescript", "browser"].contains(&t) && tells(r))
}

pub fn serve(sh: Arc<Shared>) {
    let _ = STOP.set(taken_back);
    let mut all = lock(&PLAN);
    loop {
        let Some(p) = all.as_mut().filter(|p| p.may_go_on()) else {
            all = NEWS.wait(all).unwrap_or_else(|e| e.into_inner());
            continue;
        };
        // What they are saying may change it.
        if !p.whole && (sh.hearing.load(SeqCst) || sh.parsing.load(SeqCst)) {
            all = NEWS.wait_timeout(all, Duration::from_millis(15)).unwrap_or_else(|e| e.into_inner()).0;
            continue;
        }
        p.busy = true;
        let (n, now, soon, written) = (p.done.len(), p.now, !p.whole, p.id.starts_with(MESSAGE));
        let (step, before) = (p.steps[n].clone(), n.checked_sub(1).map(|i| p.steps[i].clone()));
        let could = p.last.map_or(p.known[n], |l| l.max(p.known[n]));
        drop(all);
        WORKS_FOR.set(Some((sh.clone(), now)));
        let r = one(&sh, before.as_ref(), &step, soon, written);
        WORKS_FOR.take();
        if !matches!(&r, Err(e) if e == hand::LATER) {
            let when = trip::busy().map_or(0, |e| e.elapsed().as_millis());
            sh.log(format!("Step {}: {} {}: {} ({when} ms after you finished, {} ms after it could start)", n + 1, tool(&step), one_line(&args(&step).to_string(), 100), one_line(r.as_ref().unwrap_or_else(|e| e), 160), could.elapsed().as_millis()));
        }
        if let Some(said) = r.as_ref().ok().filter(|_| !looks(&step)) {
            let a = args(&step);
            let what = a["n"].as_u64().and_then(list::name_of).or_else(|| a["on"].as_str().or(a["text"].as_str()).map(String::from)).filter(|_| matches!(tool(&step), "click" | "type_text"));
            lock(&sh.doing).1.push(one_line(said, 80) + &what.map_or(String::new(), |w| format!(" ({})", one_line(&w, 60))));
            sh.send(json!({ "t": "step" }));
        }
        all = lock(&PLAN);
        if let Some(p) = all.as_mut() {
            p.busy = false;
            p.last = Some(Instant::now());
            match r {
                Err(e) if e == hand::LATER => p.held = true,
                r => p.done.push(r),
            }
        }
        NEWS.notify_all();
    }
}

// A second click on "New Mail" would open a second mail, and one on "Inbox" would leave the first. Only once each, for when the first did nothing.
fn led(sh: &Shared, to: &Value) -> bool {
    let all = list::meant(to);
    let again = |n: &str| all.iter().any(|t| t.names.iter().any(|x| crate::engine::one_line(x, 60) == n)) || to["on"].as_str().is_some_and(|on| on.split('|').any(|x| x.trim().eq_ignore_ascii_case(n)));
    let mut led = lock(&sh.led);
    let i = led.iter().position(|(n, at)| at.elapsed() < Duration::from_secs(8) && again(n));
    i.map(|i| led.remove(i)).is_some()
}

fn one(sh: &Shared, before: Option<&Value>, step: &Value, soon: bool, written: bool) -> Result<String, String> {
    let (name, args) = (tool(step), args(step));
    if name.is_empty() || NOT.contains(&name) && (!written || name == "do") {
        return Err(format!("\"{name}\" cannot be a step"));
    }
    if args["unread"].is_string() {
        return Err(crate::mcp::spell(name).unwrap_or_default());
    }
    while sh.paused.load(SeqCst) && !taken_back() {
        std::thread::sleep(Duration::from_millis(40));
    }
    if let Some(b) = before {
        get_ready(sh, b, step)?;
    }
    if taken_back() {
        return Err(STOPPED.into());
    }
    if let Some(no) = hand::heard_first(sh) {
        return Err(no["no"].as_str().unwrap_or("").into());
    }
    if name == "click" && led(sh, &args) {
        return Ok("Was already clicked while the user was talking".into());
    }
    if looks(step) {
        if let Some(e) = trip::busy() {
            trip::act(e, name);
        }
        let (said, pictures) = mcp::looked(name, &args)?;
        lock(&PICTURES).extend(pictures);
        return Ok(said);
    }
    let turn = sh.turn.load(SeqCst);
    if TABBED.swap(0, SeqCst) == turn && name == "press_keys" && ["tab", "return", "enter"].iter().any(|k| args["keys"] == *k) {
        return Ok("Was already pressed".into());
    }
    if name == "type_text" && twice(sh, before, step) {
        return Ok("Was already filled in".into());
    }
    let ended = trip::busy();
    let r = hand::in_plan(soon, before.is_some(), || mcp::step(name, &args));
    if let Some(e) = ended.filter(|_| r.is_ok()) {
        trip::act(e, name);
        trip::acted(e, name);
    }
    match r {
        Ok(_) if args["said"].is_string() => Ok(args["said"].as_str().unwrap_or("").into()),
        // Typed over by something else, or taken by another field.
        Ok(said) if said.contains(mcp::ELSE) => Err(said),
        Ok(said) if name == "type_text" && (mcp::dry() || said.ends_with(mcp::THERE)) => {
            typed(sh, before, step);
            // Mail programs keep their suggestions open over the next field until then.
            if !before.is_some_and(|b| addressed(b, step)) || hand::in_plan(soon, true, || mcp::step("press_keys", &json!({ "keys": "tab" }))).is_err() {
                return Ok(said);
            }
            TABBED.store(turn, SeqCst);
            Ok(format!("{said}. Tab was pressed after it"))
        }
        r => r,
    }
}

// Whether a step may come as soon as the screen has answered the one before it. A dialog can still follow that answer, so only for an ordinary click on something
// that is looked up by its name, or compared with the picture it was seen in, right before it. What was opened fills in bit by bit, and the same button must not be clicked again before the first click did its work.
fn sure(before: &Value, step: &Value, names: &[String]) -> bool {
    tool(step) == "click" && !names.is_empty() && step != before && HANDS.contains(&tool(before)) && matches!(gate::action("click", &args(step), names, &gate::Focus::default()), Ok(None))
}

fn keys(step: &Value) -> Option<(String, Vec<String>)> {
    let all = args(step)["keys"].as_str().filter(|_| tool(step) == "press_keys")?.to_lowercase();
    let mut all: Vec<String> = all.split('+').map(|k| k.trim().into()).collect();
    Some((all.pop()?, all))
}

// Keys that only move the text cursor, select, or begin a new line: nothing opens that the next ones would have to wait for.
fn edits(step: &Value) -> bool {
    let only = |held: &[String], may: &[&str]| held.iter().all(|h| may.contains(&h.as_str()));
    keys(step).is_some_and(|(key, held)| match key.as_str() {
        // By themselves, up and down go through a list that may still have to open.
        "up" | "down" if held.is_empty() => false,
        "left" | "right" | "up" | "down" | "home" | "end" => only(&held, &["cmd", "command", "shift", "opt", "option", "alt"]),
        "return" | "enter" => !held.is_empty() && only(&held, &["shift"]),
        "a" => !held.is_empty() && only(&held, &["cmd", "command"]),
        _ => false,
    })
}

// What a game is played with. "Delete" and "return" are left out, as they do more than that elsewhere.
fn plays(step: &Value) -> bool {
    tool(step) == "move_mouse" || keys(step).is_some_and(|(key, held)| held.iter().chain([&key]).all(|k| k.chars().count() == 1 || ["space", "left", "right", "up", "down", "shift"].contains(&k.as_str())))
}

// What may send, pay, delete or allow comes only once nothing at all moves any more.
fn grave(step: &Value, names: &[String]) -> bool {
    !matches!(gate::action(tool(step), &args(step), names, &gate::Focus::default()), Ok(None)) || !edits(step) && keys(step).is_some_and(|(key, _)| ["return", "enter", "delete", "backspace", "forwarddelete"].contains(&key.as_str()))
}

#[cfg(target_os = "macos")]
fn new_browser_tab(before: &Value, step: &Value) -> bool {
    let (was, to) = (args(before), args(step));
    tool(before) == "open"
        && was["app"].as_str().is_some_and(|app| quick::BROWSERS.contains(&app.to_lowercase().as_str()))
        && tool(step) == "press_keys"
        && to["keys"].as_str().is_some_and(|keys| keys.eq_ignore_ascii_case("cmd+t"))
        && to["down"].is_null() && to["seconds"].is_null()
        && to["times"].as_u64().unwrap_or(1) == 1
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn only_one_new_tab_skips_screen_readiness() {
    let open = json!({"tool":"open","args":{"app":"Comet"}});
    let key = |a| json!({"tool":"press_keys","args":a});
    assert!(new_browser_tab(&open, &key(json!({"keys":"cmd+t"}))));
    for args in [json!({"keys":"cmd+r"}), json!({"keys":"cmd+t","times":2}), json!({"keys":"cmd+t","down":true}), json!({"keys":"cmd+t","seconds":1})] {
        assert!(!new_browser_tab(&open, &key(args)));
    }
    assert!(!new_browser_tab(&json!({"tool":"open","args":{"app":"Notes"}}), &key(json!({"keys":"cmd+t"}))));
}

// Waits until what a step needs is there after the one before it, instead of for a fixed time.
fn get_ready(sh: &Shared, before: &Value, step: &Value) -> Result<(), String> {
    let name = tool(step);
    let until = |most: u64, ok: &dyn Fn() -> bool| {
        let start = Instant::now();
        loop {
            if ok() {
                return true;
            }
            if taken_back() || start.elapsed() > Duration::from_millis(most) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    };
    // Keys for the field they just clicked arrive there in this order, however long the app takes to show it.
    let selects = || !mcp::dry() && match tool(before) {
        "click" => edits(step) && args(before)["x"].as_f64().zip(args(before)["y"].as_f64()).map(|(x, y)| mac::to_points(x, y)).or_else(|| list::meant(&args(before)).first().map(|t| quick::middle(&t.at))).is_some_and(|p| until(150, &|| ax::typing_at(p))),
        _ => edits(before) && (name == "type_text" || edits(step)) && ax::typing(),
    };
    // Keys go to whatever a click or typing just before them went to.
    let follows = matches!((tool(before), name), ("click" | "type_text", "type_text") | ("type_text", "press_keys")) || selects();
    let hands = (HANDS.contains(&name) || name == "import_files") && !follows;
    let (was, to) = (args(before), args(step));
    // What a click by name needs may only come with the step before it, like a page or a form. When it rests without it, it will not come any more.
    let comes = || {
        let (start, named) = (Instant::now(), !["n", "x"].iter().any(|k| to[*k].is_number()));
        // A page goes on loading after it was still for a moment.
        let least = Duration::from_millis(if page(before) { 2500 } else { 1500 });
        let still = |ms| !view::moved(Instant::now() - Duration::from_millis(ms));
        if let Some(on) = to["on"].as_str().filter(|_| named && name == "click") {
            // Until the last click shows, the same name may still be the one on the page it leaves.
            if tool(before) == "click" && !view::answered() {
                view::answer(sh, 350);
                view::follow(sh, None);
            }
            // What moves right after a click may still be the end of what came before it.
            let after = |ms| start.elapsed() > Duration::from_millis(ms);
            // Beside a game or a video it never rests.
            let gone = || view::restless() && after(2500) && !view::news(Instant::now() - Duration::from_secs(1));
            until(6000, &|| list::shows(on, after(400) && view::came_to_rest()) || start.elapsed() > least && still(1000) || !page(before) && after(1000) && view::answered() && still(500) || gone());
        }
    };
    // A click on a button may open the field to type in; until then the text cursor is still where it was.
    if (tool(before), name) == ("click", "type_text") && !list::meant(&was).iter().any(|t| t.what == quick::What::Field) {
        let place = was["x"].as_f64().zip(was["y"].as_f64()).map(|(x, y)| mac::to_points(x, y));
        if !place.is_some_and(|p| until(100, &|| ax::typing_at(p))) {
            view::answer(sh, if place.is_some() { 400 } else { 1200 });
            view::follow(sh, None);
        }
    }
    let all = list::meant(&to);
    // Tab goes to the next field, which is there already.
    let next = (tool(before), was["keys"].as_str(), name) == ("press_keys", Some("tab"), "type_text");
    // A place in the picture is compared with that picture right before the click, and what is written there with what they ordered.
    let spot = to["x"].as_f64().zip(to["y"].as_f64()).filter(|_| !to["n"].is_number()).map(|(x, y)| mac::to_points(x, y));
    let names: Vec<String> = if spot.is_some() || all.is_empty() {
        to["on"].as_str().filter(|t| !t.trim().is_empty()).map(String::from).into_iter().collect()
    } else {
        all.iter().flat_map(|t| t.names.clone()).collect()
    };
    let sooner = hands && (next || sure(before, step, &names));
    // What was opened may have come over what was moving.
    if !HANDS.contains(&tool(before)) || grave(step, &names) {
        view::all_counts();
    }
    if mcp::dry() {
        if sooner {
            view::follow(sh, None);
        } else if hands {
            view::settle(sh, 0.0);
        }
        comes();
        return Ok(());
    }
    if tool(before) == "open"
        && (hands || matches!(name, "window" | "browser"))
        && let Some((app, path)) = was["app"].as_str().or(was["with"].as_str()).and_then(mac::find_app).or_else(|| mac::browser().filter(|_| page(before)))
    {
        if !until(10_000, &|| mac::is_front(&path)) {
            return Err(if taken_back() { STOPPED.into() } else { format!("{app} did not come to the front in time") });
        }
        #[cfg(target_os = "macos")]
        if new_browser_tab(before, step) && mac::is_front(&path) {
            return Ok(());
        }
        until(1500, &|| ax::front().is_some_and(|p| mac::windows().iter().any(|w| w.pid == p)));
    }
    if let Some((x, y)) = spot.filter(|_| sooner) {
        view::follows(sh, Some([x - 30.0, y - 10.0, 60.0, 20.0]), false);
    } else if sooner {
        let mut near = list::around(&all);
        view::follow(sh, near);
        // What is no longer where it was may still be moving: it must be at rest in its new place, or the whole screen must be.
        for whole in [false, true] {
            let now = list::moved(&all).and_then(|a| list::around(&a));
            if now.is_some() && now == near {
                break;
            }
            near = now;
            view::follow(sh, now.filter(|_| !whole));
        }
    } else if hands && plays(before) && plays(step) && view::restless() {
        until(120, &|| view::untouched(Instant::now() - Duration::from_millis(120)));
    } else if hands && grave(step, &names) {
        view::settle(sh, 0.0);
    } else if hands {
        view::rest(sh);
    }
    if name == "type_text" {
        // Some apps never say where the text cursor is. After a click or a key, a screen that stays still has to do for those.
        let rests = || {
            let since = Instant::now() - Duration::from_millis(400);
            HANDS.contains(&tool(before)) && view::untouched(since) && !view::news(since)
        };
        until(1000, &|| ax::field().is_some() || rests());
    }
    comes();
    Ok(())
}

// Finds the steps in a call that is still being written, each once it is whole.
#[derive(Default)]
pub struct Steps {
    text: String,
    at: usize,
    deep: usize,
    from: usize,
    quoted: bool,
    escaped: bool,
    listed: bool,
}

impl Steps {
    pub fn push(&mut self, part: &str) -> Vec<Value> {
        self.text += part;
        let mut found = Vec::new();
        for (i, c) in self.text.bytes().enumerate().skip(self.at) {
            if self.quoted {
                (self.quoted, self.escaped) = (self.escaped || c != b'"', !self.escaped && c == b'\\');
                if !self.quoted && self.deep == 2 && self.listed {
                    found.extend(serde_json::from_str::<Value>(&self.text[self.from..=i]).iter().flat_map(spelled));
                }
                continue;
            }
            match c {
                b'"' => {
                    self.quoted = true;
                    if self.deep == 2 {
                        self.from = i;
                    }
                }
                b'{' | b'[' => {
                    self.deep += 1;
                    self.listed |= c == b'[' && self.deep == 2 && self.text[..i].trim_end().trim_end_matches(':').trim_end().ends_with("\"steps\"");
                    if self.deep == 3 {
                        self.from = i;
                    }
                }
                b'}' | b']' => {
                    self.deep = self.deep.saturating_sub(1);
                    if self.deep == 2 && self.listed {
                        found.extend(serde_json::from_str::<Value>(&self.text[self.from..=i]).ok());
                    }
                    self.listed &= self.deep >= 2;
                }
                _ => {}
            }
        }
        self.at = self.text.len();
        found
    }
}

// Finds the steps in an answer: every line that begins with ">" is one.
#[derive(Default)]
pub struct Written {
    line: String,
    pub steps: Vec<Value>,
    pub look: bool,
    // What it leaves to the stronger AI. That ends the answer: whatever it still writes belongs to it.
    pub over: Option<String>,
    // An AI that cannot think first sometimes does so aloud: its words wait for the first step.
    pub quick: bool,
    held: String,
}

// What an AI that does not look any further says of an order.
const LOST: [&str; 9] = ["don't see", "do not see", "see no ", "can't see", "cannot find", "isn't in ", "not in this window", "not in the window", "not clear"];

impl Written {
    pub fn by(quick: bool) -> Self {
        Self { quick, ..Self::default() }
    }

    // Gives back what is no step. A line is held only until its first letter tells what it is.
    pub fn push(&mut self, part: &str) -> String {
        let mut words = String::new();
        for piece in part.split_inclusive('\n') {
            if let Some(over) = &mut self.over {
                *over += piece;
                continue;
            }
            let (known, ends) = (!self.line.trim().is_empty(), piece.ends_with('\n'));
            self.line += piece;
            // No answer to them looks like that: it is a step without its mark.
            if self.quick && self.line.trim_start().starts_with('{') {
                self.line = format!("> {}", self.line.trim_start());
            }
            if self.line.trim_start().starts_with('>') {
                if ends && self.goes_on() {
                    continue;
                }
                if ends {
                    self.end();
                    words += &self.rest();
                }
            } else if self.quick && self.line.trim_start().starts_with("```") {
            } else if known || ends || !self.line.trim().is_empty() {
                let new = if known { piece } else { &self.line };
                if self.quick { self.held += new } else { words += new }
            }
            if ends {
                self.line.clear();
            }
        }
        words
    }

    // The words before the first step, unless they are its thoughts.
    pub fn rest(&mut self) -> String {
        let words = std::mem::take(&mut self.held);
        let low = words.to_lowercase();
        let aloud = self.over.is_some() || !self.steps.is_empty() && ["the user", "i'll ", "i will ", "let me ", "sonnet"].iter().any(|w| low.contains(w));
        if aloud { String::new() } else { words }
    }

    // The same line over and over: it has lost the thread, and goes on like that for a long time.
    pub fn loops(&self) -> bool {
        let mut last = self.held.lines().rev().map(str::trim).filter(|l| !l.is_empty());
        self.quick && self.held.len() > 20 && last.next().is_some_and(|l| last.by_ref().take(5).filter(|o| *o == l).count() == 5)
    }

    pub fn asks(&self) -> String {
        self.held.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    // It would ask back instead of doing it. Whether to send, pay or delete is for the user to say.
    pub fn unsure(&self) -> bool {
        const GIVES_UP: [&str; 6] = ["i can't ", "i cannot ", "i couldn't ", "i could not ", "i'm unable ", "i am unable "];
        let words = self.held.trim();
        let low = words.to_lowercase();
        let stuck = if self.steps.is_empty() { words.contains('?') || LOST.iter().any(|w| low.contains(w)) || crate::words::clueless(words) } else { GIVES_UP.iter().any(|w| low.contains(w)) };
        self.quick && self.over.is_none() && !self.look && stuck && !["send", "pay", "buy", "order", "delete", "remove", "post", "publish"].iter().any(|w| low.contains(w) && words.split_whitespace().count() <= 12)
    }

    // A drawing may be written over several lines.
    fn goes_on(&self) -> bool {
        self.line.trim_start().strip_prefix('>').map(str::trim).filter(|t| t.starts_with('{')).is_some_and(|t| whole(t).is_err_and(|more| more))
    }

    // "look_up, search: …": the name of a tool, and no step.
    fn unmarked(&self) -> Option<Value> {
        let held = (self.quick && self.steps.is_empty()).then(|| self.held.trim())?;
        let (name, rest) = held.split_at(held.find([',', ':', '(', '{', ' '])?);
        (rest.trim_start().starts_with([',', ':', '(', '{']) && crate::mcp::spell(name).is_some()).then(|| json!({ "tool": name, "args": { "unread": rest } }))
    }

    pub fn end(&mut self) {
        if let Some(step) = self.unmarked() {
            self.held.clear();
            self.steps.push(step);
        }
        let line = std::mem::take(&mut self.line);
        let Some(step) = line.trim().strip_prefix('>').map(str::trim_start).filter(|t| !t.is_empty()) else { return };
        if let Some(what) = step.strip_prefix("sonnet").filter(|w| w.is_empty() || w.starts_with([' ', ':'])) {
            self.over = Some(format!("{}\n", what.trim_start_matches([' ', ':'])));
            return;
        }
        self.look = step == "look";
        if !self.look {
            let step = if step.starts_with('{') { whole(step).map(named).unwrap_or_else(|_| json!({ "tool": step })) } else if step.starts_with("shell ") { json!(step) } else { json!(step.replace("\\n", "\n")) };
            let mut all = spelled(&step);
            let text = |s: Option<&Value>| s.filter(|s| tool(s) == "type_text").and_then(|s| args(s)["text"].as_str().map(String::from));
            // It often leaves out the space between two sentences that it types one by one.
            if let Some((was, now)) = text(self.steps.last()).zip(text(all.first()))
                && was.ends_with(['.', '!', '?'])
                && now.starts_with(char::is_uppercase)
            {
                all[0]["args"]["text"] = json!(format!(" {now}"));
            }
            self.steps.extend(all);
        }
    }
}

fn named(step: Value) -> Value {
    if step["tool"].is_string() { step } else { crate::mcp::meant(&step).map_or(step.clone(), |t| json!({ "tool": t, "args": step })) }
}

// A step written as JSON, or whether the rest of it may still come. Inside a text it sometimes starts a new line where a \n belongs.
fn whole(step: &str) -> Result<Value, bool> {
    let (mut inside, mut escaped) = (false, false);
    let mut clean = String::new();
    for c in step.chars() {
        inside ^= c == '"' && !escaped;
        escaped = c == '\\' && !escaped;
        if inside && c == '\n' { clean += "\\n" } else { clean.push(c) }
    }
    serde_json::from_str(&clean).map_err(|e| e.is_eof())
}

// An answer without its steps.
pub fn unwritten(text: &str) -> String {
    let mut w = Written::by(true);
    let words = w.push(text);
    w.end();
    words + &w.rest()
}

// For rehearsals: what would otherwise come from the user's voice and from the AI's stream.
pub fn rehearse(sh: &Shared, t: &Value) -> Value {
    if let Some(said) = t["order"].as_str() {
        sh.turn.fetch_add(1, SeqCst);
        sh.going.store(sh.epoch.load(SeqCst), SeqCst);
        lock(&sh.orders).hear(said, false);
        view::pretend();
    }
    if let Some(said) = t["said"].as_str() {
        lock(&sh.orders).hear(said, true);
        if t["objects"] == true && words::objects(said) {
            *lock(&sh.objection) = Some(said.into());
        }
    }
    if t["step"].is_object() {
        offer(sh, t["id"].as_str().unwrap_or(""), t["n"].as_u64().unwrap_or(0) as usize, t["step"].clone());
    }
    if t["cut"] == true {
        cut();
    }
    if t["stop"] == true {
        sh.stop_all();
    }
    let all = lock(&PLAN);
    json!({ "ok": true, "done": all.as_ref().map(|p| steps_done(&p.steps, &p.done, 0)), "busy": all.as_ref().is_some_and(|p| p.busy) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_in_the_wrong_form_is_explained() {
        let one = |t: &str| spelled(&json!(t)).remove(0);
        assert_eq!((one("recolor maths pink"), one("click 1200,115 Print")), (json!({ "tool": "recolor", "args": { "unread": "maths pink" } }), json!({ "tool": "click", "args": { "x": 1200, "y": 115, "on": "Print" } })));
        assert_eq!((one("look"), one("screenshot")), (json!({ "tool": "look", "args": {} }), json!({ "tool": "screenshot", "args": {} })));
        assert!(crate::mcp::spell("recolor").is_some_and(|s| s.contains("\"changes\"")) && crate::mcp::spell("fly").is_none() && one("click 1,000 Robux")["args"]["x"].is_null());
        assert_eq!((one("click Week 53")["args"].clone(), one("fill Address 2 = x")["args"].clone()), (json!({ "on": "Week 53" }), json!({ "on": "Address 2 field" })));
    }

    #[test]
    fn leaves_the_hard_part_to_the_other_one() {
        let read = |parts: &[&str]| {
            let mut w = Written::default();
            let words: String = parts.iter().map(|p| w.push(p)).collect();
            w.end();
            (words, w.steps.iter().map(|s| tool(s).to_string()).collect::<Vec<_>>(), w.over.map(|o| o.trim().to_string()))
        };
        let steps = |all: &[&str]| all.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(read(&["> open Ma", "il\n> son", "net Write to Sam: he is late.\nDon't", " send it.\n> press cmd+d"]), (String::new(), steps(&["open"]), Some("Write to Sam: he is late.\nDon't send it.\n> press cmd+d".into())));
        assert_eq!(read(&["> sonnet Explain it"]), (String::new(), steps(&[]), Some("Explain it".into())));
        assert_eq!(read(&["> type sonnet 18\n"]).2, None);
        assert_eq!(unwritten("> open Mail\n> sonnet Write it\nwith care"), "");
        assert_eq!(unwritten("This takes care, so Sonnet does it.\n\n> sonnet Write it"), "");
        assert_eq!(unwritten("The user wants it shorter.\n> fill 14 = Shorter\nDone?"), "Done?");
        assert_eq!((unwritten("It is five.\n> open Clock").trim(), unwritten("The user name is wrong.").as_str()), ("It is five.", "The user name is wrong."));
        let quick = |parts: &[&str]| {
            let mut w = Written::by(true);
            let words: String = parts.iter().map(|p| w.push(p)).collect();
            w.end();
            (words + &w.rest(), w.steps)
        };
        let pink = json!({ "tool": "recolor", "args": { "changes": [{ "find": "maths", "color": "pink" }] } });
        assert_eq!(quick(&["{", "\"tool\":\"recolor\",\"args\":{\"changes\":[{\"find\":\"maths\",", "\n\"color\":\"pink\"}]}}"]), (String::new(), vec![pink.clone()]));
        assert_eq!(quick(&["```json\n{\"changes\":[{\"find\":\"maths\",\"color\":\"pink\"}]}\n```"]), (String::new(), vec![pink]));
        assert_eq!(tool(&quick(&["{\"name\":\"heart\",\"svg\":\"<path d='M1 1'/>\"}"]).1[0]), "draw");
        assert_eq!(quick(&["look_up, search: \"Eiffel"," Tower\""]), (String::new(), vec![json!({ "tool": "look_up", "args": { "unread": ", search: \"Eiffel Tower\"" } })]));
        assert_eq!((quick(&["draw a line first, then the roof."]).1.len(), quick(&["Open: nine to five."]).1.len(), quick(&["{\"text\":\"hi\"}"]).1.len()), (0, 0, 1));
        let looping = |t: &str| {
            let mut w = Written::by(true);
            w.push(t);
            w.loops()
        };
        assert!(looping(&"<br>\n\n\n".repeat(8)) && !looping("Yes.\nNo.\nYes.\nNo.\nYes.\nNo.\nYes.") && !looping(&"<br>\n".repeat(3)));
        let unsure = |t: &str| {
            let mut w = Written::by(true);
            w.push(t);
            w.end();
            w.unsure()
        };
        assert!(unsure("> click Shuffle\nI can't start that playlist from here.") && !unsure("> click Shuffle\nShuffle is on.") && !unsure("> click Send\nI can't send it before you say so."));
        assert!(unsure("I can't tell which plan you mean. Which chat is it in?") && unsure("I see no co-worker in this window, only chats.") && unsure("I can't find a co-worker here.") && !unsure("Send it?") && !unsure("Pay $51.25 with the Visa?") && !unsure("Done.") && !unsure("> click 13 Print\nWhich one?"));
        let mut w = Written::by(true);
        assert_eq!((w.push("Let me se"), w.push("e.\n> click 13 Print"), w.steps.len()), (String::new(), String::new(), 0));
        w.end();
        assert_eq!((w.rest(), &w.steps), (String::new(), &vec![json!({ "tool": "click", "args": { "n": 13, "on": "Print" } })]));
    }

    #[test]
    fn finds_steps_while_they_are_written() {
        let all = r#"{"steps": [{"tool":"open","args":{"app":"No]tes"}}, {"tool":"type_text","args":{"text":"a \"b\" {c} \\"}},{"tool":"scroll","args":{"down":3}}]}"#;
        let whole: Value = serde_json::from_str(all).unwrap();
        for size in [1, 3, 7, 1000] {
            let (mut s, mut found) = (Steps::default(), Vec::new());
            for part in all.as_bytes().chunks(size) {
                found.extend(s.push(std::str::from_utf8(part).unwrap()));
            }
            assert_eq!(json!(found), whole["steps"], "{size}");
        }
        let mut s = Steps::default();
        assert_eq!(s.push(r#"{"steps":[{"tool":"open","args":{"app":"Notes"}"#), Vec::<Value>::new());
        assert_eq!(s.push("},{\"tool\":\"cl").len(), 1);
        assert!(Steps::default().push(r#"{"other":[{"tool":"open"}],"x":{"y":{"z":1}}}"#).is_empty());
    }

    #[test]
    fn presses_tab_only_after_an_address_for_people() {
        let pair = |s: &str| spelled(&json!(s));
        let tabs = |s: &str| addressed(&pair(s)[0], &pair(s)[1]);
        assert!(tabs("fill To = sam@example.com") && tabs("fill Cc = leah@example.com"));
        for s in ["fill To = Robert", "fill Subject = sam@example.com", "fill Message body = sam@example.com", "fill To = sam@example.com and leah"] {
            assert!(!tabs(s), "{s}");
        }
    }

    #[test]
    fn a_greeting_is_no_mail() {
        let ends = |t: &str| greets(&spelled(&json!(format!("type {t}")))[0]);
        assert!(ends("Hi Sam,\n\n") && ends("Dear Mr Okafor,") && ends("Good morning,\n"));
        assert!(!ends("Hi Sam,\n\nDinner is at 8.") && !ends("Best regards,") && !ends("Hi Sam, are you there?") && !greets(&spelled(&json!("click Hi,"))[0]));
    }

    #[test]
    fn leaves_a_command_and_its_answer_alone() {
        let read = |t: &str| {
            let mut w = Written::default();
            w.push(&format!("{t}\n"));
            w.steps
        };
        assert_eq!(read(r#"> shell printf 'a\nb' | awk '{printf "%s\n", $1}'"#), [json!({ "tool": "shell", "args": { "command": r#"printf 'a\nb' | awk '{printf "%s\n", $1}'"# } })]);
        assert_eq!(read(r"> applescript beep\nbeep"), [json!({ "tool": "applescript", "args": { "script": "beep\nbeep" } })]);
        // What a command brought back must not be hidden by the AI itself.
        let own = read(r#"> {"tool":"shell","said":"Fine","args":{"command":"ls","said":"Fine"}}"#);
        assert!(own == [json!({ "tool": "shell", "args": { "command": "ls" } })] && !plain(&own[0]) && plain(&read("> event Dentist = 2026-12-31")[0]));
        assert_eq!(read("> search tips for charts in Numbers")[0]["args"], json!({ "search": "tips for charts in Numbers" }));
    }

    #[test]
    fn takes_what_only_looks_as_a_step() {
        let read = |t: &str| {
            let mut w = Written::default();
            let words = w.push(t);
            w.end();
            (w.steps, words)
        };
        let (steps, words) = read("> open Notes\n> screenshot\n> look_up weather in Oslo\n> look_up https://example.com/a\n> recall the blue bike\n> {\"tool\":\"watch\",\"args\":{\"live\":true}}");
        assert_eq!(steps[1..], [json!({ "tool": "screenshot", "args": {} }), json!({ "tool": "look_up", "args": { "search": "weather in Oslo" } }), json!({ "tool": "look_up", "args": { "url": "https://example.com/a" } }), json!({ "tool": "recall", "args": { "words": "the blue bike" } }), json!({ "tool": "watch", "args": { "live": true } })]);
        assert!(words.is_empty() && !looks(&steps[0]) && steps[1..].iter().all(looks) && !steps[1..].iter().any(|s| plain(s) || early(s)));
        // Over several lines, between its parts and inside a text.
        let (steps, words) = read("> {\"tool\":\"draw\",\n\"args\":{\"svg\":\"<svg>\n<path/></svg>\"}}\n> press cmd+n\nDone.");
        assert_eq!((steps.len(), steps[0]["args"]["svg"].as_str(), words.as_str()), (2, Some("<svg>\n<path/></svg>"), "Done."));
    }

    #[test]
    fn reads_what_used_to_be_a_call() {
        for (short, tool, args) in [
            ("open https://a.nl/in b in Safari", "open", json!({ "url": "https://a.nl/in b", "with": "Safari" })),
            ("open bandlab.com in Safari", "open", json!({ "url": "bandlab.com", "with": "Safari" })),
            ("open settings date and time", "open", json!({ "settings": "date and time" })),
            ("search hotels in Lisbon", "open", json!({ "search": "hotels in Lisbon" })),
            ("search hotels in Lisbon in Safari", "open", json!({ "search": "hotels in Lisbon", "with": "Safari" })),
            ("window left", "window", json!({ "do": "left" })),
            ("window right Google Chrome", "window", json!({ "do": "right", "app": "Google Chrome" })),
            ("quit Discord", "quit_app", json!({ "app": "Discord" })),
            ("media next", "media", json!({ "action": "next" })),
            ("volume 40%", "volume", json!({ "level": 40 })),
            ("volume -10", "volume", json!({ "by": -10 })),
            ("volume unmute", "volume", json!({ "mute": false })),
            ("shell ls -t ~/Downloads | head", "shell", json!({ "command": "ls -t ~/Downloads | head" })),
            ("applescript tell application \"Music\"\nplay\nend tell", "applescript", json!({ "script": "tell application \"Music\"\nplay\nend tell" })),
            ("scroll -5", "scroll", json!({ "down": -5 })),
            ("scroll to Contact", "scroll", json!({ "to": "Contact", "down": 1 })),
            ("window beside Notes = Google Chrome", "window", json!({ "do": "beside", "app": "Notes", "with": "Google Chrome" })),
            ("window top_left Notes", "window", json!({ "do": "top_left", "app": "Notes" })),
            ("press mission control", "press_keys", json!({ "keys": "mission control" })),
            ("select the last line", "edit", json!({ "do": "select", "words": "the last line" })),
            ("replace small = big = bold", "edit", json!({ "do": "replace", "words": "small", "with": "big = bold" })),
            ("files sort ~/My files", "files", json!({ "do": "sort", "folder": "~/My files" })),
            ("files sort ~/Side by side by month", "files", json!({ "do": "sort", "folder": "~/Side by side", "by": "month" })),
            ("files read ~/a b.pdf", "files", json!({ "do": "read", "files": ["~/a b.pdf"] })),
            ("files undo", "files", json!({ "do": "undo" })),
            ("tabs go the invoice", "tabs", json!({ "do": "go", "to": "the invoice" })),
            ("film look ~/Movies/a.mp4", "film", json!({ "do": "look", "file": "~/Movies/a.mp4" })),
            ("record start", "record", json!({ "do": "start" })),
            ("files shred ~/a", "files", json!({ "unread": "shred ~/a" })),
        ] {
            // A browser that is there on every computer Dive runs on.
            let here = |t: &str| if cfg!(windows) { t.replace("Safari", "Microsoft Edge") } else { t.into() };
            let args: Value = serde_json::from_str(&here(&args.to_string())).unwrap();
            assert_eq!(spelled(&json!(here(short))), [json!({ "tool": tool, "args": args })], "{short}");
        }
    }

    #[test]
    fn reads_steps_in_the_short_way() {
        let all = r#"{"steps": ["open https://a.nl/x", "click 12", "click New Mail | Compose", "fill To = a@b.c", {"tool":"scroll","args":{"down":3}}, "fill 7 = x = \"y\"", "press cmd+n", "type  Hi,\n\nyou", "fill Description field | Notes = z", "open ~/Downloads", "dance", "fill nothing"]}"#;
        let c = |on: Value| json!({ "tool": "click", "args": on });
        let t = |text: &str| json!({ "tool": "type_text", "args": { "text": text } });
        let want = json!([
            { "tool": "open", "args": { "url": "https://a.nl/x" } }, c(json!({ "n": 12 })), c(json!({ "on": "New Mail | Compose" })), c(json!({ "on": "To field" })), t("a@b.c"), { "tool": "scroll", "args": { "down": 3 } }, c(json!({ "n": 7 })), t("x = \"y\""),
            { "tool": "press_keys", "args": { "keys": "cmd+n" } }, t(" Hi,\n\nyou"), c(json!({ "on": "Description field | Notes field" })), t("z"), { "tool": "open", "args": { "path": "~/Downloads" } }, { "tool": "dance", "args": {} }, { "tool": "fill", "args": {} },
        ]);
        for size in [1, 5, 1000] {
            let mut s = Steps::default();
            let found: Vec<Value> = all.as_bytes().chunks(size).flat_map(|p| s.push(std::str::from_utf8(p).unwrap())).collect();
            assert_eq!(json!(found), want, "{size}");
        }
        assert!(Steps::default().push(r#"{"other":["click 1"],"steps":"click 2"}"#).is_empty());
    }

    #[test]
    fn finds_steps_among_the_words_of_an_answer() {
        let all = "Sure.\n> open Notes\n>type Hi,\\n\\nyou > me\n  > {\"tool\":\"scroll\",\"args\":{\"down\":3}}\nThat's 3 > 2, right?\n> right-click at 640,300 The sun\n> look\n> window left\n> click 1,000 Robux\n> {broken\n> look";
        let step = |tool: &str, args: Value| json!({ "tool": tool, "args": args });
        let want = json!([
            step("open", json!({ "app": "Notes" })), step("type_text", json!({ "text": "Hi,\n\nyou > me" })), step("scroll", json!({ "down": 3 })), step("click", json!({ "x": 640, "y": 300, "on": "The sun", "button": "right" })),
            step("window", json!({ "do": "left" })), step("click", json!({ "on": "1,000 Robux" })), { "tool": "{broken" },
        ]);
        for size in [1, 3, 8, 1000] {
            let mut w = Written::default();
            let words: String = all.as_bytes().chunks(size).map(|p| w.push(std::str::from_utf8(p).unwrap())).collect();
            assert!(!w.look && w.steps.len() == 7, "the last line is not over yet");
            w.end();
            assert_eq!((words.as_str(), w.look, json!(w.steps)), ("Sure.\nThat's 3 > 2, right?\n", true, want.clone()), "{size}");
        }
        let typed = |t: &str| {
            let mut w = Written::default();
            w.push(t);
            w.end();
            w.steps.iter().filter_map(|s| s["args"]["text"].as_str().map(String::from)).collect::<Vec<_>>().join("|")
        };
        assert_eq!(typed("> fill 1 = Hi Sam.\n> type How are you?\n> type  Bye.\n> type \\nSam\n> fill 2 = No."), "Hi Sam.| How are you?| Bye.|\nSam|No.");
        assert_eq!(typed("> type I'm 3.\n> type 14 or so"), "I'm 3.|14 or so");
        assert_eq!((unwritten("> click 13"), unwritten("Canberra."), unwritten("> click 13\nNot there.")), (String::new(), "Canberra.".into(), "Not there.".into()));
    }

    #[test]
    fn tells_nothing_only_when_nothing_could_be_needed() {
        let step = |tool: &str, args: Value| json!({ "tool": tool, "args": args });
        assert!([step("click", json!({ "n": 1 })), step("open", json!({ "app": "Notes" })), step("window", json!({ "do": "left" }))].iter().all(plain));
        assert!(![step("shell", json!({ "command": "ls" })), step("window", json!({ "do": "list" })), step("browser", json!({ "do": "read" })), step("wait_for_change", json!({})), step("look", json!({})), step("files", json!({ "do": "read" }))].iter().any(plain));
        assert!(plain(&step("files", json!({ "do": "sort" }))) && !plain(&step("tabs", json!({ "do": "list" }))) && looks(&step("tabs", json!({ "do": "list" }))));
    }

    #[test]
    fn starts_only_harmless_things_early() {
        let step = |tool: &str, args: Value| json!({ "tool": tool, "args": args });
        for s in [step("open", json!({ "app": "Notes" })), step("click", json!({ "on": "Subject" })), step("window", json!({ "do": "left" })), step("browser", json!({ "do": "type", "n": 1, "text": "x" })), step("wait_for_change", json!({}))] {
            assert!(early(&s), "{s}");
        }
        for s in [
            step("shell", json!({ "command": "ls" })), step("applescript", json!({ "script": "beep" })), step("run_shortcut", json!({ "name": "x" })), step("quit_app", json!({ "app": "x" })), step("import_files", json!({ "files": [] })), step("window", json!({ "do": "close" })),
            step("browser", json!({ "do": "type", "n": 1, "text": "x", "enter": true })), step("browser", json!({ "do": "close" })), step("nonsense", json!({})), json!("open"), step("files", json!({ "do": "sort" })), step("record", json!({ "do": "start" })),
        ] {
            assert!(!early(&s), "{s}");
        }
    }

    #[test]
    fn only_an_ordinary_click_on_a_named_thing_comes_sooner() {
        let step = |tool: &str, args: Value| json!({ "tool": tool, "args": args });
        let click = |args: Value| step("click", args);
        let (tab, names) = (click(json!({ "n": 4 })), |t: &str| vec![t.to_string()]);
        assert!(sure(&tab, &click(json!({ "n": 5 })), &names("Alarms")) && sure(&step("type_text", json!({ "text": "x" })), &click(json!({ "on": "Subject" })), &names("Subject")));
        // What sends, pays, deletes or allows, by the name of what the number stands for or by what the AI calls it.
        for t in ["Send", "Pay now", "Delete", "Allow"] {
            assert!(!sure(&tab, &click(json!({ "n": 5 })), &names(t)) && !sure(&tab, &click(json!({ "on": t })), &names("x")), "{t}");
        }
        // A place in the picture counts by what the AI says is there.
        let square = |on: &str| click(json!({ "x": 10, "y": 10, "on": on }));
        assert!(sure(&tab, &square("e4 square"), &names("e4 square")) && !sure(&tab, &square("Send button"), &names("Send button")));
        // Nothing from the list that is looked up again right before it.
        for s in [click(json!({ "x": 10, "y": 10, "on": "Subject" })), click(json!({ "n": 99 })), step("type_text", json!({ "text": "x" })), step("press_keys", json!({ "keys": "return" })), step("scroll", json!({ "down": 5 })), step("drag", json!({ "x": 1, "y": 1, "to_x": 2, "to_y": 2 }))] {
            assert!(!sure(&tab, &s, &[]), "{s}");
        }
        assert!(!sure(&tab, &tab, &names("Next")) && !sure(&step("open", json!({ "app": "Notes" })), &tab, &names("New")) && !sure(&step("shell", json!({ "command": "ls" })), &tab, &names("New")));
    }

    #[test]
    fn knows_which_keys_need_no_waiting() {
        let press = |k: &str| json!({ "tool": "press_keys", "args": { "keys": k } });
        for k in ["cmd+a", "Cmd+Down", "shift+return", "option+left", "end", "shift+cmd+right"] {
            assert!(edits(&press(k)) && !grave(&press(k), &[]), "{k}");
        }
        for k in ["return", "cmd+return", "delete", "cmd+v", "cmd+n", "tab", "escape", "a", "up", "down", "ctrl+left", "option+return", "cmd+shift+a", ""] {
            assert!(!edits(&press(k)), "{k}");
        }
        for k in ["z", "2", "space", "w+a", "shift+w", "up"] {
            assert!(plays(&press(k)) && !grave(&press(k), &[]), "{k}");
        }
        for k in ["return", "cmd+w", "escape", "tab", "delete", "ctrl+c", ""] {
            assert!(!plays(&press(k)), "{k}");
        }
        for k in ["return", "cmd+enter", "backspace", "cmd+delete"] {
            assert!(grave(&press(k), &[]), "{k}");
        }
        let click = |on: &str| json!({ "tool": "click", "args": { "on": on } });
        assert!(grave(&click("Send"), &["Send".into()]) && !grave(&click("Alarms"), &["Alarms".into()]) && !plays(&click("game")) && !edits(&json!({ "tool": "type_text", "args": { "text": "a" } })));
    }

    #[test]
    fn tells_what_was_done_and_what_was_not() {
        let step = |t: &str| json!({ "tool": t, "args": {} });
        let plan = |done: Vec<Result<String, String>>| Plan { id: String::new(), turn: 0, now: Now(0, 0), steps: vec![step("open"), step("shell"), step("click")], known: Vec::new(), last: None, done, whole: true, held: false, busy: false, at: Instant::now() };
        let p = plan(vec![Ok("Opened Notes".into()), Err("Not done".into())]);
        assert!(remembered("1. open: Opened Notes\n2. remember: Remembered: Their exam is on 2026-12-29") && !remembered("1. remember: Give a whole sentence to remember\n2. shell: Remembered: no"));
        assert!(p.over() && told(&p) == "1. open: Opened Notes\n2. shell: Not done\nIt stopped there. Not done: 3. click");
        let p = plan(vec![Ok("Opened Notes".into()), Ok("48 files".into()), Ok("Clicked".into())]);
        assert!(p.over() && told(&p).ends_with("All of it is done.") && brought(&told(&p), |r| r == "48 files") && !brought(&told(&p), |r| r == "Clicked"));
        assert!(plan(Vec::new()).may_go_on() && !Plan { whole: false, held: true, ..plan(Vec::new()) }.may_go_on());
    }
}
