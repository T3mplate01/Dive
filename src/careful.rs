// How much Dive's hands may do: everything, nothing while it only shows where to click, or each step after a yes.
use crate::engine::{self, Shared, lock, one_line};
use crate::{gate, hand, paint, words};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hands {
    Free,
    // "Just show me, I'll click."
    Shows,
    // "Ask me before each click."
    Asks,
}

static HANDS: Mutex<Hands> = Mutex::new(Hands::Free);
// What is asked now, and what they answered.
static ASKED: Mutex<Option<Option<bool>>> = Mutex::new(None);

const ACTS: [&str; 7] = ["click", "drag", "type_text", "press_keys", "shell", "applescript", "import_files"];
const ONLY: &str = "Not done: the user does this themself and only wants to be shown. Mark the place with show and say in a few words what to do there. For more than one step use watch with lesson true, so the next step comes once they did this one";

fn wish(said: &str) -> Option<Hands> {
    let s = words::plain(said);
    let has = |all: &[&str]| all.iter().any(|p| s == *p || s.starts_with(&format!("{p} ")) || s.ends_with(&format!(" {p}")));
    if s.split(' ').count() > 16 {
        return None;
    }
    if has(&["you can click again", "you can click for me again", "you can use the mouse again", "you can take over again", "do it yourself again", "you may click again", "you do the clicking again", "stop asking before each click", "stop asking me before each click", "don't ask before each click", "don't ask me before each click", "no need to ask before each click", "hands on"]) {
        return Some(Hands::Free);
    }
    if has(&["ask me before each click", "ask me before every click", "ask before each click", "ask before every click", "ask me before each step", "ask me before every step", "ask before each step", "ask before every step", "confirm each click with me", "confirm every click with me", "confirm each step with me", "confirm every step with me", "show me each click first", "show me every click first", "show me each click before you do it", "show me every click before you do it"]) {
        return Some(Hands::Asks);
    }
    const OWN: [&str; 14] = ["i'll click", "i will click", "i'll do the clicking", "i do the clicking", "i'll do it myself", "i'll do it", "i want to do it myself", "i want to click myself", "i'll click myself", "don't click", "don't click anything", "don't touch anything", "don't do it for me", "without clicking"];
    let shows = ["just show me", "only show me", "just point", "only point", "just guide me", "just tell me where", "show me where", "show me how"].iter().any(|p| s.contains(p));
    if has(&["hands off", "keep your hands off", "hands off the mouse", "hands off my mouse"]) || shows && OWN.iter().any(|p| s.contains(p)) || has(&["you point i click", "you show i click", "i'll do the clicking", "just show me where to click from now on"]) {
        return Some(Hands::Shows);
    }
    None
}

// What they say about it. The rest of the sentence, like "how to export this", is still to be done, so only a sentence that is nothing else ends here.
pub fn meant(sh: &Shared, text: &str) -> bool {
    if let Some(asked) = lock(&ASKED).as_mut() {
        let s = words::plain(text);
        let no = ["no", "nope", "skip", "skip it", "don't", "not that", "not that one", "wrong", "no not that one"].contains(&s.as_str());
        if no || gate::agrees(text) || ["yes", "go", "next", "click", "click it", "yes click it", "okay", "ok"].contains(&s.as_str()) {
            *asked = Some(!no);
            return true;
        }
    }
    let Some(h) = wish(text) else { return false };
    *lock(&HANDS) = h;
    let (said, note) = match h {
        Hands::Free => ("I'll click again.", "[From now on you may click and type for the user again] "),
        Hands::Shows => ("You click, I'll show.", "[From now on the user clicks and types themself: only show them where, with show, or with watch and lesson for more steps] "),
        Hands::Asks => ("I'll ask first.", "[From now on every click and every key you press is shown to the user first; that happens by itself, so do not ask them yourself] "),
    };
    sh.log(format!("Hands: {h:?}"));
    lock(&sh.notes).push(note.into());
    let only = words::sentences(text).len() == 1 && !text.contains(" how to ") && !text.contains(" how do ") && !text.contains(" where to ") && !text.contains(" where the ");
    if only || h != Hands::Shows {
        engine::did(sh, text, said, "voice");
        sh.send(json!({ "t": "said", "text": said, "at": engine::now(), "cut": false }));
        return true;
    }
    false
}

fn what(tool: &str, a: &Value) -> String {
    let s = |k: &str| one_line(a[k].as_str().unwrap_or(""), 50);
    match tool {
        "click" if !s("on").is_empty() => format!("click {}", s("on")),
        "click" => "click here".into(),
        "drag" => "drag this".into(),
        "type_text" => format!("type \"{}\"", s("text")),
        "press_keys" => format!("press {}", s("keys")),
        "import_files" => "put in the files".into(),
        _ => format!("run {}", s(if tool == "shell" { "command" } else { "script" })),
    }
}

pub fn weighs(tool: &str) -> bool {
    ACTS.contains(&tool) && *lock(&HANDS) != Hands::Free
}

// Right before anything is clicked, typed or run.
pub fn may(sh: &Shared, tool: &str, a: &Value, at: Option<(f64, f64)>) -> Result<(), String> {
    const PATIENT: Duration = Duration::from_secs(60);
    if !ACTS.contains(&tool) || a["next"] == true {
        return Ok(());
    }
    let h = *lock(&HANDS);
    let mark = |text: &str| {
        if let Some((x, y)) = at {
            hand::show(sh, &json!({ "kind": "circle", "x": x - 28.0, "y": y - 20.0, "w": 56.0, "h": 40.0, "text": text }));
        }
    };
    match h {
        Hands::Free => return Ok(()),
        Hands::Shows => {
            mark(if tool == "click" { "Click here" } else { "" });
            sh.log(format!("Left to you: {}", what(tool, a)));
            return Err(ONLY.into());
        }
        Hands::Asks => {}
    }
    let q = words::sentence_case(&what(tool, a));
    *lock(&ASKED) = Some(None);
    if at.is_some() {
        mark(&format!("{q}?"));
    }
    paint::note(sh, "each step", &format!("{q}?"), &["Say yes or no.".into()], None);
    let (t, halts) = (Instant::now(), sh.halts.load(SeqCst));
    let answer = loop {
        if let Some(Some(a)) = *lock(&ASKED) {
            break Some(a);
        }
        if sh.halts.load(SeqCst) != halts || t.elapsed() > PATIENT {
            break None;
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    lock(&ASKED).take();
    let _ = paint::erase(sh, "each step");
    hand::clear(sh);
    match answer {
        Some(true) => Ok(()),
        Some(false) => Err(format!("Not done: the user said no to \"{}\". Do something else for it, or stop and say in a few words what is left", what(tool, a))),
        None => Err("Not done: the user gave no answer to this step. Stop here and say in a few words what is left".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_who_does_the_clicking() {
        for (said, want) in [
            ("Just show me, I'll click", Some(Hands::Shows)),
            ("Show me how to export this, but don't click anything", Some(Hands::Shows)),
            ("Hands off", Some(Hands::Shows)),
            ("Ask me before each click", Some(Hands::Asks)),
            ("Hey Dive, show me every click before you do it", Some(Hands::Asks)),
            ("You can click again", Some(Hands::Free)),
            ("Stop asking me before each click", Some(Hands::Free)),
            ("Show me how to export this", None),
            ("Don't click send", None),
            ("Click the export button", None),
            ("Ask me before you send it", None),
        ] {
            assert_eq!(wish(said), want, "{said}");
        }
        assert_eq!((what("click", &json!({ "on": "Export" })), what("press_keys", &json!({ "keys": "cmd+s" }))), ("click Export".into(), "press cmd+s".into()));
    }

    #[test]
    fn hands_stay_off_or_ask() {
        let (sh, _rx) = engine::tests::shared();
        let click = json!({ "on": "Export", "x": 1, "y": 1 });
        assert!(may(&sh, "click", &click, None).is_ok());
        assert!(meant(&sh, "Hands off") && may(&sh, "click", &click, None).is_err() && may(&sh, "open", &json!({}), None).is_ok());
        assert!(meant(&sh, "Ask me before each click"));
        for (say, yes) in [("Yes", true), ("No, not that one", false)] {
            let r = std::thread::scope(|s| {
                let asked = s.spawn(|| may(&sh, "click", &click, None));
                while lock(&ASKED).is_none() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(meant(&sh, say));
                asked.join().unwrap()
            });
            assert_eq!(r.is_ok(), yes);
        }
        assert!(meant(&sh, "You can click again") && may(&sh, "click", &click, None).is_ok() && !meant(&sh, "Yes"));
    }
}
