// They show once how something goes, and from then on saying its name does it. What they type is never kept, only that something was typed and where.
use crate::engine::{Shared, lock, one_line};
use crate::{ax, later, mac, paint, private, words};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

const MOST: usize = 40;
const LONG: usize = 1100;
const FORGOTTEN: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy)]
enum Touch {
    Click { x: f64, y: f64, right: bool },
    Key { code: i64, flags: u64 },
}

#[derive(Clone, Debug, PartialEq)]
struct Step {
    app: String,
    what: String,
}

struct Going {
    name: Option<String>,
    steps: Vec<Step>,
    // They are done showing it, and only its name is still to be said.
    over: bool,
    since: Instant,
}

static ON: AtomicBool = AtomicBool::new(false);
static TOUCHED: Mutex<Option<mpsc::Sender<Touch>>> = Mutex::new(None);
static GOING: Mutex<Option<Going>> = Mutex::new(None);

// From the watcher of mouse and keyboard, which must never wait.
pub fn touch(kind: u32, (x, y): (f64, f64), code: i64, flags: u64) {
    if !ON.load(SeqCst) {
        return;
    }
    let t = match kind {
        1 | 3 => Touch::Click { x, y, right: kind == 3 },
        10 => Touch::Key { code, flags },
        _ => return,
    };
    if let Some(tx) = &*lock(&TOUCHED) {
        let _ = tx.send(t);
    }
}

#[derive(Debug, PartialEq)]
enum Wish {
    Begin(Option<String>),
    End(Option<String>),
}

fn name_of(w: &[&str]) -> Option<String> {
    let w: Vec<&str> = w.iter().copied().skip_while(|x| ["it", "that", "this", "the", "as", "a", "an", "command", "workflow", "to", "how", "i", "we", "you"].contains(x)).take(6).collect();
    (!w.is_empty() && !["this", "it", "that"].contains(&w[0])).then(|| w.join(" "))
}

fn begins(said: &str) -> Option<Wish> {
    let s = words::plain(crate::quick::polite(said));
    let w: Vec<&str> = s.split(' ').collect();
    const WAYS: [&str; 18] = ["learn this workflow", "learn this from me", "learn how i do", "learn how to do this", "learn how i", "learn this", "record this workflow", "record my workflow", "record a workflow", "record what i do", "watch me do this and learn it", "watch how i do", "watch and learn how i", "watch and learn", "let me show you how to", "let me show you how i", "i'll show you how to", "i will show you how to"];
    let way = WAYS.iter().find(|p| s == **p || s.starts_with(&format!("{p} ")))?;
    let rest = &w[way.split(' ').count()..];
    // "Learn this poem" is no work on the screen.
    if *way == "learn this" && !rest.is_empty() {
        return None;
    }
    Some(Wish::Begin(name_of(rest)))
}

fn ends(said: &str) -> Option<Wish> {
    let s = words::plain(crate::quick::polite(said));
    let w: Vec<&str> = s.split(' ').collect();
    if let Some(i) = w.iter().position(|x| ["call", "name"].contains(x)).filter(|i| w.get(i + 1).is_some_and(|x| ["it", "this", "that"].contains(x)) && i + 2 < w.len()) {
        return Some(Wish::End(name_of(&w[i + 2..])));
    }
    if let Some(r) = s.strip_prefix("save it as ").or_else(|| s.strip_prefix("save this as ")).or_else(|| s.strip_prefix("save that as ")) {
        return Some(Wish::End(name_of(&r.split(' ').collect::<Vec<_>>())));
    }
    ["that's it", "that is it", "that's how", "that's how it works", "that's how you do it", "that's how i do it", "that's all", "i'm done", "done", "i am done", "finished", "stop recording", "stop learning", "stop watching", "end of the workflow", "got it"].contains(&s.as_str()).then_some(Wish::End(None))
}

// One thing they did, as an order. None for what says nothing.
fn told(t: Touch, names: &[String]) -> Option<String> {
    match t {
        Touch::Click { right, .. } => {
            let name = names.iter().map(|n| one_line(n.trim(), 48)).find(|n| n.chars().any(char::is_alphanumeric))?;
            Some(format!("{} \"{name}\"", if right { "right-click" } else { "click" }))
        }
        Touch::Key { code, flags } => {
            let held: Vec<&str> = [(0x10_0000, "cmd"), (0x4_0000, "ctrl"), (0x8_0000, "option"), (0x2_0000, "shift")].iter().filter(|(f, _)| flags & f != 0).map(|(_, n)| *n).collect();
            if held.contains(&"cmd") || held.contains(&"ctrl") {
                return Some(format!("press {}+{}", held.join("+"), mac::key_name(code as u16)?));
            }
            match code {
                36 => Some("press return".into()),
                51 | 53 | 115..=126 => None,
                48 => Some("press tab".into()),
                _ => Some(names.first().map_or("type what belongs there".into(), |n| format!("type what belongs in \"{}\"", one_line(n.trim(), 48)))),
            }
        }
    }
}

fn add(steps: &mut Vec<Step>, s: Step) {
    // Letters of one text are one step, and so is a double click.
    if steps.len() < MOST && steps.last() != Some(&s) {
        steps.push(s);
    }
}

fn written(steps: &[Step]) -> String {
    let mut out = String::new();
    let mut app = "";
    for s in steps {
        if s.app != app {
            app = &s.app;
            out.push_str(&format!("{}In {app}: ", if out.is_empty() { "" } else { ". " }));
        } else {
            out.push_str(", then ");
        }
        out.push_str(&s.what);
    }
    out
}

// What hands something over or throws it away waits for them, also when they did it themself while showing it.
fn safe(sh: &Shared, steps: Vec<Step>) -> Vec<Step> {
    steps.into_iter().map(|s| if later::leave(sh, &format!("In {}: {}", s.app, s.what)).is_ok() { s } else { Step { what: format!("stop and leave the next step, {}, to me", s.what.replacen("click ", "", 1)), ..s } }).collect()
}

fn hear(rx: &mpsc::Receiver<Touch>) {
    let mut field = String::new();
    while ON.load(SeqCst) {
        let Ok(t) = rx.recv_timeout(Duration::from_millis(500)) else {
            if lock(&GOING).as_ref().is_none_or(|g| g.since.elapsed() > FORGOTTEN) {
                ON.store(false, SeqCst);
            }
            continue;
        };
        let all = mac::named_windows();
        let front = mac::front_app();
        let (names, at) = match t {
            Touch::Click { x, y, .. } => {
                let inside = |a: &[f64; 4]| x >= a[0] && y >= a[1] && x < a[0] + a[2] && y < a[1] + a[3];
                if private::areas().iter().any(|p| inside(&p.0)) {
                    continue;
                }
                let names = ax::at(x, y).0;
                field = names.first().cloned().unwrap_or_default();
                (names, all.iter().find(|w| inside(&w.at)))
            }
            // Shortcuts and the fact that they typed; the keys themselves stay out of it.
            Touch::Key { .. } => (Some(field.clone()).filter(|f| !f.is_empty()).into_iter().collect(), None),
        };
        let app = at.or_else(|| all.iter().find(|w| Some(w.pid) == front)).map(|w| w.app.clone()).unwrap_or_default();
        if app == "Dive" || app.is_empty() {
            continue;
        }
        if let (Some(what), Some(g)) = (told(t, &names), lock(&GOING).as_mut()) {
            add(&mut g.steps, Step { app, what });
        }
    }
    *lock(&TOUCHED) = None;
}

fn begin(sh: &Shared, name: Option<String>) -> Result<String, String> {
    if !mac::access().1 && !crate::mcp::dry() {
        return Err(if cfg!(windows) { "I can't see your clicks yet" } else { "I can't see your clicks yet. Allow Dive under System Settings, Privacy & Security, Accessibility" }.into());
    }
    let (tx, rx) = mpsc::channel();
    *lock(&TOUCHED) = Some(tx);
    *lock(&GOING) = Some(Going { name, steps: Vec::new(), over: false, since: Instant::now() });
    ON.store(true, SeqCst);
    std::thread::spawn(move || hear(&rx));
    paint::note(sh, "learn", "Learning", &["Show me how it goes. What you type is not kept.".into(), "Say \"that's it\" when you are done.".into()], None);
    Ok("Show me".into())
}

fn finish(sh: &Shared, called: Option<String>) -> Option<Result<String, String>> {
    let mut going = lock(&GOING);
    let g = going.as_mut()?;
    ON.store(false, SeqCst);
    g.over = true;
    let _ = paint::erase(sh, "learn");
    if g.steps.is_empty() {
        *going = None;
        return Some(Err("I saw no steps".into()));
    }
    let Some(name) = called.or_else(|| g.name.clone()) else { return Some(Ok("What should I call it?".into())) };
    let steps = safe(sh, std::mem::take(&mut g.steps));
    *going = None;
    drop(going);
    let say = format!("Do what I showed you, and fill in what I tell you now or ask me for it. {}", written(&steps));
    let r = later::command(sh, &json!({ "do": "save", "name": name, "say": one_line(&say, LONG) }), true);
    Some(r.map(|_| {
        let lines: Vec<String> = steps.iter().enumerate().map(|(i, s)| format!("{}. {}, {}", i + 1, s.app, s.what)).collect();
        paint::note(sh, "learned", &format!("Say \"{name}\""), &lines, Some(25.0));
        format!("Learned {} steps. Say \"{name}\"", steps.len())
    }))
}

// Whether something is being shown, or its name is still to be said.
pub fn on() -> bool {
    lock(&GOING).is_some()
}

pub fn meant(sh: &Shared, text: &str) -> Option<Result<String, String>> {
    let (on, over) = lock(&GOING).as_ref().map_or((false, false), |g| (true, g.over));
    if !on {
        return match begins(text)? {
            Wish::Begin(name) => Some(begin(sh, name)),
            Wish::End(_) => None,
        };
    }
    if over {
        // Only the name was still missing.
        let w = words::plain(crate::quick::polite(text));
        let bare: Vec<&str> = w.split(' ').collect();
        if ["cancel", "forget it", "never mind", "nevermind", "nothing"].contains(&w.as_str()) {
            *lock(&GOING) = None;
            return Some(Ok("Forgotten".into()));
        }
        let name = match ends(text) {
            Some(Wish::End(Some(n))) => Some(n),
            _ => name_of(&bare).filter(|_| bare.len() <= 7),
        };
        return name.and_then(|n| finish(sh, Some(n)));
    }
    match ends(text)? {
        Wish::End(name) => finish(sh, name),
        Wish::Begin(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_when_it_is_shown_something() {
        let begin = |n: Option<&str>| Some(Wish::Begin(n.map(String::from)));
        for (said, want) in [
            ("Learn this workflow", begin(None)),
            ("Watch how I do this", begin(None)),
            ("Let me show you how to export an invoice", begin(Some("export an invoice"))),
            ("Watch and learn how I file my receipts", begin(Some("file my receipts"))),
            ("Learn this poem", None),
            ("Watch me", None),
            ("Show me how to do this", None),
        ] {
            assert_eq!(begins(said), want, "{said}");
        }
        let end = |n: Option<&str>| Some(Wish::End(n.map(String::from)));
        for (said, want) in [("That's it", end(None)), ("Done, call it weekly report.", end(Some("weekly report"))), ("Save it as morning setup", end(Some("morning setup"))), ("Open Safari", None), ("Call Tom", None)] {
            assert_eq!(ends(said), want, "{said}");
        }
    }

    #[test]
    fn keeps_what_was_done_and_not_what_was_typed() {
        let click = |n: &str| (Touch::Click { x: 0.0, y: 0.0, right: false }, vec![n.to_string()]);
        let key = |code, flags| (Touch::Key { code, flags }, vec!["Subject".to_string()]);
        let mut steps = Vec::new();
        for (app, (t, names)) in [("Mail", click("New Message")), ("Mail", click("Subject")), ("Mail", key(4, 0)), ("Mail", key(14, 0x2_0000)), ("Mail", key(1, 0x10_0000)), ("Finder", click("Desktop")), ("Finder", click("Desktop")), ("Finder", click(" "))] {
            if let Some(what) = told(t, &names) {
                add(&mut steps, Step { app: app.into(), what });
            }
        }
        assert_eq!(written(&steps), "In Mail: click \"New Message\", then click \"Subject\", then type what belongs in \"Subject\", then press cmd+s. In Finder: click \"Desktop\"");
    }
}
