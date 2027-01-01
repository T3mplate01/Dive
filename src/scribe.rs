// Text without the AI: typing exactly what the user says, remembering what they copied, and copying what can only be seen.
use crate::engine::{Shared, lock, one_line};
use crate::{ink, later, list, mac, mcp, paint, private, quick, view, words};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, PartialEq)]
enum Part {
    Text(String),
    Lines(usize),
    Scratch,
    End,
}

// What still has to be typed; None while the user is not dictating.
static QUEUE: Mutex<Option<VecDeque<Part>>> = Mutex::new(None);
const NOTE: &str = "dictation";

pub fn on() -> bool {
    lock(&QUEUE).is_some()
}

// In the middle of dictating, "enough" or "never mind" are words like any other.
pub fn halts(said: &str) -> bool {
    ["stop", "stop it", "stop stop", "dive stop", "stop dive", "hey dive stop", "please stop", "stop please", "stop now"].contains(&words::plain(said).as_str())
}

fn parts(said: &str) -> Vec<Part> {
    let mut all = Vec::new();
    for s in words::sentences(said) {
        let part = match words::plain(&s).as_str() {
            "new line" | "next line" => Part::Lines(1),
            "new paragraph" | "next paragraph" => Part::Lines(2),
            "scratch that" | "delete that" | "erase that" => Part::Scratch,
            "stop dictating" | "stop dictation" | "stop the dictation" | "end dictation" | "finish dictation" | "stop typing" | "stop writing" | "done dictating" | "i'm done dictating" => Part::End,
            _ => Part::Text(s),
        };
        match (all.last_mut(), part) {
            (Some(Part::Text(t)), Part::Text(s)) => *t += &format!(" {s}"),
            (_, p) => all.push(p),
        }
    }
    all
}

pub fn write(said: &str) {
    if let Some(q) = lock(&QUEUE).as_mut() {
        q.extend(parts(said));
    }
}

pub fn end(sh: &Shared) -> bool {
    let was = lock(&QUEUE).take().is_some();
    if was {
        let _ = paint::erase(sh, NOTE);
        sh.log("Dictation ended");
    }
    was
}

pub fn order(sh: &Arc<Shared>, a: &Value) -> Result<String, String> {
    if a["on"] == false {
        if let Some(q) = lock(&QUEUE).as_mut() {
            q.push_back(Part::End);
        }
        return Ok("Dictation is off".into());
    }
    if lock(&QUEUE).replace(VecDeque::new()).is_some() {
        return Ok("Dictation is on already".into());
    }
    crate::engine::unmute(sh);
    paint::note(sh, NOTE, "Dictating", &["Say \"stop dictating\" when you are done".into()], None);
    let sh = sh.clone();
    std::thread::spawn(move || type_along(&sh));
    Ok("Everything the user says is typed where the text cursor is, until they say \"stop dictating\"".into())
}

fn type_along(sh: &Shared) {
    // How much each piece was, and when it was typed.
    let mut typed: Vec<(usize, u64)> = Vec::new();
    loop {
        let Some(next) = lock(&QUEUE).as_mut().map(VecDeque::pop_front) else { return };
        let Some(part) = next else {
            std::thread::sleep(Duration::from_millis(15));
            continue;
        };
        let press = |keys: &str, times: usize| mcp::step("press_keys", &json!({ "keys": keys, "times": times }));
        let (r, n) = match part {
            Part::Text(t) => (mcp::step("type_text", &json!({ "text": format!("{t} ") })), t.chars().count() + 1),
            // Return alone would send the message in a chat.
            Part::Lines(n) => (press("shift+return", n), n),
            Part::Scratch => match typed.pop() {
                Some((_, at)) if mac::last_input() > at => (Err("Not erased: you used the mouse or keyboard since then".into()), 0),
                Some((n, _)) => {
                    let r = press("delete", n);
                    // The piece before it is still the last thing Dive typed.
                    typed.iter_mut().for_each(|t| t.1 = crate::engine::now());
                    (r, 0)
                }
                None => (Ok(String::new()), 0),
            },
            Part::End => {
                end(sh);
                return;
            }
        };
        match r {
            Ok(did) => {
                sh.log(did);
                if n > 0 {
                    typed.push((n, crate::engine::now()));
                }
            }
            Err(e) => {
                typed.clear();
                sh.problem(one_line(&e, 160));
            }
        }
    }
}

// Kept in memory only, and gone when Dive quits.
static COPIED: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
const KEEPS: usize = 30;
const LONGEST: usize = 100_000;

fn wanted() -> bool {
    later::keep(|v| v["copies"] == true)
}

fn remember(t: String) {
    if t.trim().is_empty() || t.len() > LONGEST {
        return;
    }
    let mut all = lock(&COPIED);
    all.retain(|x| *x != t);
    all.push_front(t);
    all.truncate(KEEPS);
}

// macOS may ask the user before an app reads what they copied, so nothing is read until they told Dive to remember it.
pub fn serve() {
    let mut last = mac::copies();
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let n = mac::copies();
        if n == last || mcp::dry() || !wanted() {
            last = n;
            continue;
        }
        last = n;
        let front = crate::ax::front();
        if !mac::named_windows().iter().any(|w| Some(w.pid) == front && private::is(&w.app, &w.title))
            && let Some(t) = mac::copied()
        {
            remember(t);
        }
    }
}

// What they selected goes along with words that may be about it.
pub fn picked(said: &str) -> String {
    let Some(t) = words::on_selection(said).then(crate::ax::selected).flatten() else { return String::new() };
    // Typing a new line presses Return, which sends in a chat.
    let how = if t.contains('\n') { "clipboard, do paste, with it as text" } else { "type_text" };
    format!("[Text they selected, which \"this\" most likely means: \"{t}\". To change it, give only the new text to {how}: it takes the place of the old. For a question about it, just answer] ")
}

pub fn saved(name: &str) -> Option<String> {
    let name = quick::main_words(name);
    later::keep(|v| v["texts"][&name].as_str().map(String::from))
}

fn save(a: &Value) -> Result<String, String> {
    const SECRET: [&str; 9] = ["password", "passwords", "passcode", "pin", "key", "token", "secret", "login", "code"];
    let name = quick::main_words(a["name"].as_str().unwrap_or(""));
    if name.is_empty() || name.split(' ').count() > 6 {
        return Err("Give name, at most six words".into());
    }
    if name.split(' ').any(|w| SECRET.contains(&w)) {
        return Err("Dive keeps no passwords, codes or keys: a password manager is the place for those".into());
    }
    let given = a["text"].as_str().map(String::from);
    let t = given.or_else(|| if a["copied"] == true { mac::copied() } else { crate::ax::selected() }).filter(|t| !t.trim().is_empty()).ok_or("There is no text for that: select it first, or give text")?;
    later::keep(|v| {
        if !v["texts"].is_object() {
            v["texts"] = json!({});
        }
        v["texts"][&name] = json!(t);
    });
    Ok(format!("Saved \"{}\" as \"{name}\"", one_line(&t, 60)))
}

pub fn clipboard(sh: &Shared, a: &Value) -> Result<String, String> {
    let put = |t: &str| {
        mac::copy(t)?;
        mcp::step("press_keys", &json!({ "keys": "cmd+v" })).map(|_| format!("Pasted \"{}\"", one_line(t, 60)))
    };
    let nth = |n: usize| lock(&COPIED).get(n.saturating_sub(1)).cloned();
    match a["do"].as_str().unwrap_or("list") {
        "remember" => {
            let on = a["on"] != false;
            later::keep(|v| v["copies"] = json!(on));
            if !on {
                lock(&COPIED).clear();
            }
            Ok(if on { "From now on Dive remembers the last 30 things the user copies, until it quits" } else { "Dive no longer remembers what is copied, and forgot what it had" }.into())
        }
        "save" => save(a),
        "forget" => {
            let name = quick::main_words(a["name"].as_str().unwrap_or(""));
            later::keep(|v| v["texts"].as_object_mut().and_then(|t| t.remove(&name))).map(|_| format!("Forgot the text \"{name}\"")).ok_or(format!("There is no text \"{name}\""))
        }
        "saved" => {
            let all: Vec<String> = later::keep(|v| v["texts"].as_object().into_iter().flatten().map(|(k, t)| format!("{k}: {}", one_line(t.as_str().unwrap_or(""), 60))).collect());
            paint::note(sh, "texts", "Your saved texts", &all, Some(20.0));
            Ok(if all.is_empty() { "No texts are saved yet".into() } else { all.join("\n") })
        }
        "paste" if a["text"].is_string() => put(a["text"].as_str().unwrap_or("")),
        "paste" if a["name"].is_string() => put(&saved(a["name"].as_str().unwrap_or("")).ok_or("No text is saved under that name")?),
        "copy_file" => {
            let path = std::path::Path::new(a["path"].as_str().unwrap_or(""));
            if !path.is_absolute() || !path.exists() {
                return Err(if cfg!(windows) { "Give path: a file on this PC, starting with a drive" } else { "Give path: a file on this Mac, starting with /" }.into());
            }
            mac::copy_file(path)?;
            Ok(format!("Copied the file {}", path.display()))
        }
        what @ ("list" | "paste") if !wanted() => {
            later::keep(|v| v["copies"] = json!(true));
            paint::note(sh, "copied", "You copied", &["Dive did not keep that yet. From now on it does.".into()], Some(12.0));
            if what == "list" { Ok("Nothing was kept yet; from now on it is".into()) } else { Err("Dive did not remember what was copied before now; from now on it does".into()) }
        }
        "list" => {
            let all: Vec<String> = lock(&COPIED).iter().enumerate().map(|(i, t)| format!("{}. {}", i + 1, one_line(t, 70))).collect();
            paint::note(sh, "copied", "You copied", &all[..all.len().min(10)], Some(20.0));
            Ok(if all.is_empty() { "Nothing was copied yet".into() } else { all.join("\n") })
        }
        "paste" => {
            let find = a["find"].as_str().map(str::to_lowercase).filter(|f| !f.is_empty());
            let hit = match &find {
                Some(f) => lock(&COPIED).iter().find(|t| t.to_lowercase().contains(f)).cloned(),
                None => nth(a["n"].as_u64().unwrap_or(1) as usize),
            };
            put(&hit.ok_or("There is no such thing among what was copied")?)
        }
        "copy_screen" => {
            let t = seen(a)?;
            mac::copy(&t)?;
            Ok(format!("Copied {} words from the screen: \"{}\"", t.split_whitespace().count(), one_line(&t, 80)))
        }
        other => Err(format!("Unknown: {other}. Use list, paste, copy_screen, copy_file, save, saved, forget or remember")),
    }
}

fn seen(a: &Value) -> Result<String, String> {
    let n = |k: &str| a[k].as_f64();
    let area = match (n("x"), n("y"), n("w"), n("h")) {
        (Some(x), Some(y), Some(w), Some(h)) => {
            let ((x, y), k) = (mac::to_points(x - w / 2.0, y - h / 2.0), mac::scale());
            [x, y, w * k, h * k]
        }
        _ => list::front_area()?,
    };
    if private::areas().iter().any(|(p, _)| list::cuts(p, &area)) {
        return Err("The user keeps that private".into());
    }
    let p = view::part(area).ok_or("Could not see the screen")?;
    let t = lines(&ink::words(&p, true));
    if t.is_empty() { Err("There is no text there".into()) } else { Ok(t) }
}

fn lines(all: &[ink::Word]) -> String {
    let mut t = String::new();
    for (i, w) in all.iter().enumerate() {
        if i > 0 {
            t.push(if all[i - 1].line == w.line { ' ' } else { '\n' });
        }
        t += &w.text;
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_what_is_said_and_follows_a_few_words() {
        let text = |t: &str| Part::Text(t.into());
        assert_eq!(parts("Dear Leah. How are you?"), [text("Dear Leah. How are you?")]);
        assert_eq!(parts("Dear Leah. New line. I told him to stop. Send it."), [text("Dear Leah."), Part::Lines(1), text("I told him to stop. Send it.")]);
        assert_eq!(parts("That was all. Stop dictating."), [text("That was all."), Part::End]);
        assert_eq!(parts("Scratch that."), [Part::Scratch]);
        assert!(halts("Stop.") && halts("Hey Dive, stop!") && !halts("Never mind.") && !halts("Stop the car."));
    }

    #[test]
    fn remembers_each_copy_once_newest_first() {
        for t in ["a", "b", "  ", "a", "c"] {
            remember(t.into());
        }
        assert_eq!(*lock(&COPIED), ["c", "a", "b"]);
    }

    #[test]
    fn saved_texts_come_back_by_name() {
        assert!(saved("my street").is_none() && save(&json!({ "name": "My street", "text": "1 Elm Road\nSpringfield" })).is_ok());
        assert_eq!(saved("the street").as_deref(), Some("1 Elm Road\nSpringfield"));
        assert!(save(&json!({ "name": "bank password", "text": "x" })).is_err() && save(&json!({ "name": "", "text": "x" })).is_err() && save(&json!({ "name": "empty", "text": " " })).is_err());
    }

    #[test]
    fn copied_text_keeps_its_lines() {
        let w = |t: &str, line| ink::Word { text: t.into(), line, at: Default::default() };
        assert_eq!(lines(&[w("Hello", 0), w("there", 0), w("you", 1)]), "Hello there\nyou");
    }
}
