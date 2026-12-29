// What Dive was told to do: under way, waiting its turn, paused or done. Kept on the disk, so a quit or a crash loses none of it.
use crate::engine::{self, Shared, lock, one_line, own_dir};
use crate::{paint, words};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MOST: usize = 40;
const DAY: u64 = 86_400_000;

static ALL: Mutex<Option<Vec<Value>>> = Mutex::new(None);
// The one under way.
static NOW: AtomicU64 = AtomicU64::new(0);
// "Finish this one, then stop."
static LAST: AtomicBool = AtomicBool::new(false);
// The card with the list stays until this moment, or as long as something waits.
static SHOWN: Mutex<(u64, Vec<String>)> = Mutex::new((0, Vec::new()));

fn file() -> PathBuf {
    if cfg!(test) { std::env::temp_dir().join(format!("dive-tasks-{}.json", std::process::id())) } else { own_dir().join("tasks.json") }
}

fn with<T>(f: impl FnOnce(&mut Vec<Value>) -> T) -> T {
    let mut kept = lock(&ALL);
    let all = kept.get_or_insert_with(|| std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default());
    let before = json!(all).to_string();
    let r = f(all);
    // What is over goes first when there are too many.
    let old = |t: &Value| ["done", "stopped"].contains(&t["is"].as_str().unwrap_or("")) && t["at"].as_u64().unwrap_or(0) + DAY < engine::now();
    all.retain(|t| !old(t));
    while all.len() > MOST {
        let i = all.iter().position(|t| t["is"] == "done").unwrap_or(0);
        all.remove(i);
    }
    let after = json!(all).to_string();
    if after != before {
        let (path, new) = (file(), file().with_extension("new"));
        let _ = std::fs::write(&new, after).and_then(|()| std::fs::rename(&new, path));
    }
    r
}

fn is(t: &Value, what: &str) -> bool {
    t["is"] == json!(what)
}

fn add(all: &mut Vec<Value>, text: &str, state: &str, at: usize) -> u64 {
    let id = all.iter().filter_map(|t| t["id"].as_u64()).max().unwrap_or(0).max(engine::now()) + 1;
    all.insert(at.min(all.len()), json!({ "id": id, "text": text, "is": state, "at": engine::now(), "before": [], "did": [] }));
    id
}

// An order the AI starts on. What waited in the list is that same one.
pub fn began(text: &str) {
    let id = with(|all| {
        if let Some(t) = all.iter_mut().find(|t| is(t, "doing") && t["text"] == json!(text)) {
            return t["id"].as_u64().unwrap_or(0);
        }
        let end = all.len();
        add(all, text, "doing", end)
    });
    NOW.store(id, SeqCst);
}

pub enum End {
    Done,
    Stopped,
    // They went on talking, and it starts again with all of it.
    Again,
}

pub fn ended(sh: &Shared, how: &End) {
    let id = NOW.swap(0, SeqCst);
    let steps = lock(&sh.doing).1.clone();
    with(|all| match how {
        End::Again => all.retain(|t| t["id"] != json!(id)),
        _ => {
            for t in all.iter_mut().filter(|t| t["id"] == json!(id)) {
                t["is"] = json!(if matches!(how, End::Done) { "done" } else { "stopped" });
                t["at"] = json!(engine::now());
                t["did"] = json!(steps);
            }
        }
    });
}

// It needed no AI after all.
pub fn at_once(text: &str) {
    with(|all| all.iter_mut().filter(|t| is(t, "doing") && t["text"] == json!(text)).for_each(|t| t["is"] = json!("done")));
}

// "Stop" ends what waits as well, but it can be taken up again.
pub fn stopped() {
    let id = json!(NOW.load(SeqCst));
    with(|all| all.iter_mut().filter(|t| is(t, "waiting") || is(t, "doing") && t["id"] != id).for_each(|t| t["is"] = json!("paused")));
}

pub fn clear() {
    with(Vec::clear);
}

pub fn last_round() -> bool {
    LAST.load(SeqCst)
}

#[derive(Debug, PartialEq)]
enum Wish {
    Show,
    Add(String),
    First(String),
    Drop(String),
    Empty,
    Resume(String),
}

// "Finish this one, then stop."
fn ends_after(t: &str) -> bool {
    let s = words::plain(t);
    let s = s.trim_start_matches("okay ").trim_start_matches("ok ").trim_start_matches("just ").trim_end_matches(" please");
    ["finish this one then stop", "finish this one and then stop", "finish this then stop", "finish this and then stop", "finish this first then stop", "finish this one first then stop", "finish what you're doing then stop", "finish what you're doing and then stop", "finish the current one then stop", "finish the current one and then stop", "finish this one and stop", "stop after this one", "stop after this", "stop after this round", "stop when you're done with this", "stop when you're done with this one", "do this one and then stop", "last one then stop", "make this the last one", "this is the last one", "after this one stop", "after this one you can stop"].contains(&s)
}

fn wish(said: &str, busy: bool) -> Option<Wish> {
    let polite = crate::quick::polite(said.trim().trim_end_matches(['.', '!', '?']));
    let toks: Vec<&str> = polite.split_whitespace().collect();
    let low: Vec<String> = toks.iter().map(|w| words::plain(w)).collect();
    let low: Vec<&str> = low.iter().map(String::as_str).collect();
    let rest = |from: usize, to: usize| words::sentence_case(toks[from..to].join(" ").trim_matches([',', ' ', ':']));
    let n = low.len();
    let ends = |all: &[&[&str]]| all.iter().find(|e| low.ends_with(e)).map(|e| n - e.len());
    const LIST: [&[&str]; 9] = [&["my", "tasks"], &["your", "tasks"], &["the", "tasks"], &["task", "list"], &["the", "queue"], &["your", "queue"], &["my", "queue"], &["your", "list", "of", "tasks"], &["tasks"]];
    let on_list = |w: &[&str]| LIST.contains(&w) || w.len() == 3 && LIST[3] == &w[1..] || w.len() == 4 && LIST[3] == &w[2..];
    match low.as_slice() {
        ["what", "are", "you", "working", "on"] | ["what's" | "what", "left", "to", "do"] | ["what's", "on", "your", "list"] | ["what's", "in", "the" | "your", "queue"] | ["what", "tasks", ..] => return Some(Wish::Show),
        ["show" | "open" | "list", "me", w @ ..] | ["show" | "open" | "list", w @ ..] if on_list(w) => return Some(Wish::Show),
        ["clear" | "empty" | "drop" | "cancel" | "delete", w @ ..] if on_list(w.strip_prefix(&["all"]).unwrap_or(w)) => return Some(Wish::Empty),
        ["resume" | "continue", w @ ..] if on_list(w) => return Some(Wish::Resume(String::new())),
        ["resume"] | ["resume", "it" | "that"] | ["pick", "up", "where", "you", "left", "off"] | ["pick", "it", "back", "up"] => return Some(Wish::Resume(String::new())),
        ["go" | "carry" | "continue" | "get", .., "what", "you", "were", "doing"] if n <= 9 => return Some(Wish::Resume(String::new())),
        ["resume" | "finish", "the", w @ ..] if w.len() <= 8 && (low[0] == "resume" || low.ends_with(&["from", "before"])) => {
            return Some(Wish::Resume(w.join(" ").trim_end_matches(" from before").trim_end_matches(" task").to_string()));
        }
        ["queue", "up", _, ..] => return Some(Wish::Add(rest(2, n))),
        ["queue", w, ..] if words::order(&rest(1, n)) && *w != "it" => return Some(Wish::Add(rest(1, n))),
        ["add" | "put", _, ..] => {
            let to = ends(&[&["to", "the", "queue"], &["to", "your", "queue"], &["in", "the", "queue"], &["to", "your", "tasks"], &["to", "the", "task", "list"], &["to", "your", "task", "list"], &["on", "your", "task", "list"]])?;
            return (to > 1).then(|| Wish::Add(rest(1, to)));
        }
        ["do", _, .., "first"] | ["do", _, .., "next"] => return Some(Wish::First(rest(1, n - 1))),
        ["prioritize", _, ..] => return Some(Wish::First(rest(1, n))),
        ["skip" | "drop" | "remove" | "cancel" | "forget", _, ..] => {
            let to = ends(&[&["from", "the", "queue"], &["from", "your", "queue"], &["from", "your", "tasks"], &["from", "the", "task", "list"], &["from", "your", "task", "list"]]).unwrap_or(n);
            return Some(Wish::Drop(rest(1, to)));
        }
        _ => {}
    }
    const AFTER: [&[&str]; 9] = [&["after", "this"], &["after", "that"], &["when", "you're", "done"], &["when", "you're", "finished"], &["once", "you're", "done"], &["once", "you're", "finished"], &["when", "this", "is", "done"], &["when", "that's", "done"], &["after", "you're", "done"]];
    let lead = AFTER.iter().find(|a| low.starts_with(a)).map(|a| a.len()).filter(|_| busy)?;
    let lead = lead + [&["with", "this", "one"][..], &["with", "that"], &["with", "this"], &["with", "it"], &["one"]].iter().find(|w| low[lead..].starts_with(w)).map_or(0, |w| w.len());
    let what = rest(lead, n);
    words::order(&what).then_some(Wish::Add(what))
}

// Which one they mean, by the words they share.
fn which(all: &[Value], said: &str, states: &[&str]) -> Option<usize> {
    const SMALL: [&str; 20] = ["the", "a", "an", "my", "to", "in", "on", "of", "it", "one", "task", "that", "this", "with", "and", "for", "do", "please", "first", "thing"];
    let want: Vec<String> = words::list(said).into_iter().filter(|w| !SMALL.contains(&w.as_str())).collect();
    let open = |t: &Value| states.contains(&t["is"].as_str().unwrap_or(""));
    if want.is_empty() {
        return all.iter().rposition(open);
    }
    let shared = |t: &Value| {
        let has = words::list(t["text"].as_str().unwrap_or(""));
        want.iter().filter(|w| has.contains(w)).count()
    };
    (0..all.len()).filter(|i| open(&all[*i]) && shared(&all[*i]) * 2 > want.len()).max_by_key(|i| shared(&all[*i]))
}

const STARTABLE: [&str; 2] = ["paused", "stopped"];

// What they say about the list itself. True when that was all of it.
pub fn meant(sh: &Shared, text: &str) -> bool {
    let busy = sh.at_work();
    let Some(w) = wish(text, busy) else { return false };
    let said = match w {
        Wish::Show => {
            lock(&SHOWN).0 = engine::now() + 20_000;
            show(sh);
            return true;
        }
        Wish::Add(what) => {
            with(|all| {
                let end = all.len();
                add(all, &what, "waiting", end)
            });
            sh.log(format!("Waits its turn: {what}"));
            "Added.".to_string()
        }
        Wish::First(what) => {
            let done = with(|all| {
                let i = which(all, &what, &["waiting", "paused"]).filter(|_| all.iter().any(|t| is(t, "waiting")))?;
                let mut t = all.remove(i);
                t["is"] = json!("waiting");
                let at = all.iter().position(|t| is(t, "waiting")).unwrap_or(all.len());
                all.insert(at, t);
                Some(())
            });
            if done.is_none() {
                return false;
            }
            "First.".into()
        }
        Wish::Drop(what) => {
            let gone = with(|all| which(all, &what, &["waiting", "paused"]).filter(|_| !words::list(&what).is_empty() && words::plain(&what) != "it" && words::plain(&what) != "that").map(|i| all.remove(i)));
            let Some(gone) = gone else { return false };
            format!("Dropped: {}.", one_line(gone["text"].as_str().unwrap_or(""), 60).trim_end_matches('.'))
        }
        Wish::Empty => {
            with(|all| all.retain(|t| is(t, "doing")));
            "Cleared.".into()
        }
        Wish::Resume(what) => {
            // Everything that was put aside, or the one they name.
            let n = with(|all| {
                let some = if what.is_empty() { all.iter().rposition(|t| is(t, "paused")).map(|_| (0..all.len()).filter(|i| is(&all[*i], "paused")).collect::<Vec<_>>()).or_else(|| all.iter().rposition(|t| is(t, "stopped")).map(|i| vec![i])) } else { which(all, &what, &STARTABLE).map(|i| vec![i]) };
                let some = some.unwrap_or_default();
                some.iter().for_each(|i| all[*i]["is"] = json!("waiting"));
                some.len()
            });
            if n == 0 {
                return false;
            }
            "Going on.".into()
        }
    };
    engine::did(sh, text, &said, "voice");
    sh.send(json!({ "t": "said", "text": said, "at": engine::now(), "cut": false }));
    show(sh);
    true
}

// "Finish this one, then stop": what waits is put aside, and what repeats ends with this round.
pub fn finishes(sh: &Shared, text: &str) -> bool {
    if !sh.at_work() || !ends_after(text) {
        return false;
    }
    LAST.store(true, SeqCst);
    stopped();
    if let Some(waiting) = lock(&sh.inbox).as_mut() {
        waiting.clear();
    }
    sh.log("Stops after this one, as you asked");
    sh.send(json!({ "t": "said", "text": "Last one.", "at": engine::now(), "cut": false }));
    true
}

fn lines(all: &[Value]) -> Vec<String> {
    let sign = |t: &Value| match t["is"].as_str().unwrap_or("") {
        "doing" => "▶",
        "waiting" => "…",
        "paused" => "⏸",
        "stopped" => "◼",
        _ => "✓",
    };
    let over = all.iter().filter(|t| is(t, "done") || is(t, "stopped")).count();
    let mut skip = over.saturating_sub(4);
    all.iter().filter(|t| !((is(t, "done") || is(t, "stopped")) && skip > 0 && { skip -= 1; true })).map(|t| format!("{} {}", sign(t), one_line(t["text"].as_str().unwrap_or(""), 70))).collect()
}

fn show(sh: &Shared) {
    let (all, waits) = with(|all| (lines(all), all.iter().any(|t| is(t, "waiting"))));
    let mut shown = lock(&SHOWN);
    let on = waits || engine::now() < shown.0;
    if on && shown.1 != all {
        paint::note(sh, "tasks", "Tasks", &all, None);
        shown.1 = all;
    } else if !on && !shown.1.is_empty() {
        let _ = paint::erase(sh, "tasks");
        shown.1.clear();
    }
}

// What was under way when Dive last ended waits until they want it.
fn left_over() -> Vec<String> {
    with(|all| {
        let open: Vec<&mut Value> = all.iter_mut().filter(|t| is(t, "doing") || is(t, "waiting")).collect();
        open.into_iter().map(|t| {
            t["is"] = json!("paused");
            t["text"].as_str().unwrap_or("").to_string()
        }).collect()
    })
}

fn note(t: &Value) -> String {
    let did: Vec<&str> = t["before"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if did.is_empty() {
        return "[The user put this in the list of tasks earlier; its turn has come] ".into();
    }
    format!("[You were at this before and were interrupted. Done already: {}. See where it stands, do only what is left and nothing twice] ", one_line(&did.join("; "), 1500))
}

pub fn serve(sh: Arc<Shared>) {
    let left = left_over();
    if !left.is_empty() {
        sh.log(format!("Paused since Dive ended: {}", left.join("; ")));
        let mut all: Vec<String> = left.iter().map(|t| one_line(t, 70)).collect();
        all.push("Say \"resume\" to go on.".into());
        paint::note(&sh, "paused tasks", "Paused when Dive closed", &all, Some(25.0));
    }
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let id = NOW.load(SeqCst);
        if id > 0 {
            // For when Dive ends in the middle of it.
            let steps = lock(&sh.doing).1.clone();
            with(|all| all.iter_mut().filter(|t| t["id"] == json!(id)).for_each(|t| t["did"] = json!(steps)));
        }
        if !sh.at_work() {
            LAST.store(false, SeqCst);
            let free = !sh.user_speaks() && !sh.asleep.load(SeqCst) && !lock(&sh.orders).waits_for_answer();
            let next = free.then(|| with(|all| {
                // One that was handed over and not begun was dropped on the way, as when they went on talking.
                let late = |t: &Value| t["at"].as_u64().unwrap_or(0) + 5000 < engine::now();
                all.iter_mut().filter(|t| is(t, "doing") && late(t)).for_each(|t| t["is"] = json!("waiting"));
                if all.iter().any(|t| is(t, "doing")) {
                    return None;
                }
                let t = all.iter_mut().find(|t| is(t, "waiting"))?;
                let did = [&t["before"], &t["did"]].map(|d| d.as_array().cloned().unwrap_or_default()).concat();
                (t["is"], t["at"], t["before"], t["did"]) = (json!("doing"), json!(engine::now()), json!(did), json!([]));
                Some(t.clone())
            })).flatten();
            if let Some(t) = next {
                let text = t["text"].as_str().unwrap_or("").to_string();
                sh.log(format!("Next in the list: {text}"));
                engine::start(&sh, text, note(&t), t["before"].as_array().is_none_or(Vec::is_empty));
            }
        }
        show(&sh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_is_about_the_list() {
        let add = |t: &str| Some(Wish::Add(t.into()));
        for (said, want) in [
            ("What are you working on?", Some(Wish::Show)),
            ("Show me your tasks", Some(Wish::Show)),
            ("After this, open Discord", add("Open Discord")),
            ("When you're done with that, turn on dark mode.", add("Turn on dark mode")),
            ("Add clean up my Downloads to the queue", add("Clean up my Downloads")),
            ("Queue up rename the files", add("Rename the files")),
            ("Do the Downloads one first", Some(Wish::First("The Downloads one".into()))),
            ("Drop the Downloads one from the queue", Some(Wish::Drop("The Downloads one".into()))),
            ("Clear the queue", Some(Wish::Empty)),
            ("Resume", Some(Wish::Resume(String::new()))),
            ("Pick up where you left off", Some(Wish::Resume(String::new()))),
            ("Go back to what you were doing", Some(Wish::Resume(String::new()))),
            ("Resume the presentation task", Some(Wish::Resume("presentation".into()))),
            ("Continue", None),
            ("Open Discord", None),
            ("Add milk to my shopping list", None),
            ("After this I need a break", None),
            ("Put the window on the left", None),
            ("Go back to my calendar", None),
        ] {
            assert_eq!(wish(said, true), want, "{said}");
        }
        assert_eq!(wish("After this, open Discord", false), None);
        assert!(ends_after("Finish this one, then stop.") && ends_after("Stop after this one") && !ends_after("Stop the music after this one") && !ends_after("Stop"));
    }

    #[test]
    fn keeps_the_order_of_what_waits_and_what_was_left() {
        let mut all = Vec::new();
        for t in ["Clean up my Downloads", "Make the presentation about bees"] {
            let end = all.len();
            add(&mut all, t, "waiting", end);
        }
        assert_eq!((which(&all, "the presentation", &["waiting"]), which(&all, "the Downloads one", &["waiting"]), which(&all, "the invoice", &["waiting"])), (Some(1), Some(0), None));
        all[0]["is"] = json!("done");
        assert_eq!(lines(&all), ["✓ Clean up my Downloads", "… Make the presentation about bees"]);
        assert!(note(&json!({ "before": ["Opened Pages"] })).contains("Opened Pages") && !note(&json!({ "before": [] })).contains("already"));
        with(|kept| *kept = vec![json!({ "id": 1, "text": "A", "is": "doing", "at": engine::now(), "did": ["x"] }), json!({ "id": 2, "text": "B", "is": "done", "at": engine::now() })]);
        assert_eq!(left_over(), ["A"]);
        assert!(std::fs::read_to_string(file()).unwrap().contains("paused"));
        let _ = std::fs::remove_file(file());
    }
}
