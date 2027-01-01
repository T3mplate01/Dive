// The tools for files, films, browser tabs, documents and the Mac's own settings: what they are, and where each is carried out.
use crate::engine::Shared;
use crate::gate::{HEAP, Kind};
use crate::{ax, desk, files, film, hand, mac, mcp, record, tabs};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const NAMES: [&str; 6] = ["files", "film", "tabs", "edit", "desk", "record"];

// For the AI that writes its steps down: all of `tools` in far fewer words, as every word more makes it think longer.
pub const BRIEF: [(&str, &str); 12] = [
    ("files", "Many of the user's files at once, and reading documents, instead of the shell. Nothing is written over. folder (like ~/Downloads, with match: words of the name or *.pdf) or files (full paths), and do: sort into subfolders (by kind, day, month, year or letter, or groups {\"Invoices\":\"invoice, *.pdf\"}); rename (names {\"old.pdf\":\"new\"}, or find and with, or to \"Trip {n}\", also {name} and {date}); gather in into (text: words in the file itself, days: changed in so many, copy true); zip; unzip; big: what takes the most room; leftovers of an app; read PDF, Word, Excel, PowerPoint and pictures (find: only lines with that, from: go on there); pdf: one of all of them, into; copy: a dated one, before you change a file that matters; trash; undo: put back what was sorted, renamed or gathered last."),
    ("film", "Pictures, videos and sound files; the first file stays as it is. file (or files, or folder with match), into, and do: picture (w, h or percent, crop square, 16:9 or 800x600, to jpg, png, heic, tiff, gif or pdf, kb at most, description, artist, copyright); video (from and until like 1:20, or last so many seconds, mb at most, high 720, speed 2, sound false); sound as a file (to m4a, mp3 or wav); still: one picture (at); look: pictures from all over a video, to find a moment; play for the user (at, speed)."),
    ("tabs", "The user's own browser (app, if they name one). do: list; go (to: words of its title or address); read: all text of the page in front, also out of sight, so never scroll to read or collect (find, from); close_same: pages that are open twice."),
    ("edit", "The text or form in front itself. do: select, bold, italic, underline or link (words exactly as they stand there, nth, url); replace (words, with, all true); slider (name, to or percent); clean_link: the link copied last."),
    ("desk", "The Mac itself. do: dock (app, on); login: opens at login (app, on; without on it lists them); shortcut for a menu item (item exactly, keys like cmd+shift+e, app); wifi (on, minutes: back on after that; you can do nothing while it is off); busy: what uses the processor and memory; speed of the internet; apps: which can open file, or all by kind."),
    ("record", "For the user to keep; to see the screen yourself use screenshot. do: start a film of it (seconds, clicks true, sound true: the microphone, only when they ask); stop; clip: a picture, saved and copied. window true: the one in front; or x, y, w, h: a part, by its middle, in pixels of the screenshot. into."),
    ("cover", "Black out email addresses, phone, card and account numbers, and words (a list, like their name), also what comes later, for when others look along. on false ends it."),
    ("notes", "A card that stays on top, only for a sticky note, note card or checklist. do: add (text, or items for several), check, uncheck, remove, clear, show, hide, list."),
    ("look_at", "Pictures that are files: path of one, or of a folder to see two dozen at a glance (page 2 for the next)."),
    ("captions", "Live captions of what the Mac plays, for a video or call without its own: into a language, save true keeps the text, on false ends them."),
    ("photo", "With the camera, only when they ask for one. wait: so many seconds first."),
    ("aside", "Long work beside everything else, only when they say in the background, while I work, ask both, or name Claude Code or Codex for a job. do: research (a report from the web), both (asks Claude and ChatGPT), claude_code or codex (a job on the files in folder). what: complete by itself."),
];

pub fn tools() -> Vec<Value> {
    let tool = |name: &str, d: &str, props: Value| json!({ "name": name, "description": d, "inputSchema": { "type": "object", "properties": props, "required": ["do"] } });
    vec![
        tool("files", "Work on many of the user's files at once, and read documents without opening them. Nothing is ever written over, and what was moved or renamed can be put back. Use it instead of the shell for this.", files::tool()),
        tool("film", "Change pictures, videos and sound files, and look through a video. The first file always stays as it is.", film::tool()),
        tool("tabs", "The tabs of the user's own browser.", tabs::tool()),
        tool("edit", "Work in the document or form in front: its own text, not what lies over the screen.", json!({
            "do": { "type": "string", "enum": ["select", "bold", "italic", "underline", "link", "replace", "slider", "clean_link"], "description": "select: words in the text. bold, italic, underline, link: those words, or what is selected when words is left out. replace: words by with. slider: set one to an exact number. clean_link: takes what only follows them around out of the link that was copied last." },
            "words": { "type": "string", "description": "Exactly as they stand in the text." },
            "nth": { "type": "integer", "description": "Which one, counted from the top, when they are there more than once." },
            "all": { "type": "boolean", "description": "For replace: everywhere." },
            "with": { "type": "string" },
            "url": { "type": "string" },
            "name": { "type": "string", "description": "For slider: the words on or beside it." },
            "to": { "type": "number", "description": "For slider: the number it has to be at." },
            "percent": { "type": "number", "description": "Instead of to." }
        })),
        tool("desk", "Settings of the Mac itself.", desk::tool()),
        tool("record", "Record the screen, or make a picture of a part of it, for the user to keep. To see the screen yourself use screenshot.", record::tool()),
    ]
}

// Orders for these that need no AI. `app` gives the full name of an app that is there.
pub fn said(said: &str, app: impl Fn(&str) -> Option<String>) -> Option<(&'static str, Value)> {
    let both = |t: &str| {
        let (a, b) = [" and ", " next to ", " beside ", " with "].iter().find_map(|by| t.split_once(by))?;
        Some(("window", json!({ "do": "beside", "app": app(a)?, "with": app(b)? })))
    };
    if let Some(r) = said.strip_suffix(" side by side").map(|r| ["put ", "show ", "place ", "open ", "window "].iter().find_map(|p| r.strip_prefix(p)).unwrap_or(r)) {
        return both(r);
    }
    if let Some(r) = said.strip_prefix("put ").filter(|r| r.contains(" next to ") || r.contains(" beside ")) {
        return both(r);
    }
    let press = |name: &str| Some(("press_keys", json!({ "keys": name })));
    if let Some(name) = said.strip_prefix("open ").or(said.strip_prefix("show ")).or(Some(said)).filter(|n| ["mission control", "app expose", "notification center", "quick note"].contains(n)) {
        return press(name);
    }
    let space = said.strip_prefix("go to ").or(said.strip_prefix("switch to ")).unwrap_or(said);
    if ["next space", "previous space", "next desktop", "previous desktop", "desktop 1", "desktop 2", "desktop 3", "desktop 4"].contains(&space) {
        return press(space);
    }
    Some(match said {
        "record screen" | "start recording screen" | "start screen recording" | "make screen recording" | "start recording of screen" => ("record", json!({ "do": "start" })),
        "stop recording" | "stop recording screen" | "stop screen recording" | "end recording" | "end screen recording" | "finish recording" if record::on() => ("record", json!({ "do": "stop" })),
        "clip this window" | "clip window" | "make clip of this window" | "take clip of this window" => ("record", json!({ "do": "clip", "window": true })),
        "clean link" | "clean this link" | "clean that link" | "clean up this link" | "clean up link" | "clean link i copied" | "clean copied link" => ("edit", json!({ "do": "clean_link" })),
        "put files back" | "put those files back" | "put them files back" | "put files back where they were" | "undo sorting" | "undo renaming" | "undo sorting files" => ("files", json!({ "do": "undo" })),
        "close duplicate tabs" | "close double tabs" | "close all duplicate tabs" | "close all double tabs" | "close tabs that are open twice" => ("tabs", json!({ "do": "close_same" })),
        "turn wi fi on" | "turn wifi on" | "turn on wi fi" | "turn on wifi" | "switch wifi on" | "switch on wifi" | "turn wi fi back on" | "turn wifi back on" => ("desk", json!({ "do": "wifi", "on": true })),
        "turn wi fi off" | "turn wifi off" | "turn off wi fi" | "turn off wifi" | "switch wifi off" | "switch off wifi" => ("desk", json!({ "do": "wifi", "on": false })),
        "work slower" | "go slower" | "move slower" | "do it slower" | "do things slower" | "slow down cursor" => ("setting", json!({ "speed": "slower" })),
        "work faster" | "go faster" | "move faster" | "do it faster" | "do things faster" | "speed up cursor" => ("setting", json!({ "speed": "faster" })),
        _ => {
            let r = ["sort ", "organize ", "organise "].iter().find_map(|p| said.strip_prefix(p))?;
            let r = r.strip_suffix(" by kind").or(r.strip_suffix(" by type")).unwrap_or(r);
            let dir = match r.strip_suffix(" folder").or(r.strip_suffix(" files")).unwrap_or(r) {
                "downloads" => "~/Downloads",
                "desktop" => "~/Desktop",
                "documents" => "~/Documents",
                _ => return None,
            };
            ("files", json!({ "do": "sort", "folder": dir }))
        }
    })
}

fn does(a: &Value) -> &str {
    a["do"].as_str().unwrap_or("")
}

// "files sort ~/Downloads", the short way to write one that needs no more than that.
pub fn spelled(tool: &str, rest: &str) -> Option<Value> {
    if !NAMES.contains(&tool) {
        return None;
    }
    let (what, r) = rest.split_once(' ').map_or((rest, ""), |(a, b)| (a, b.trim()));
    let all = tools();
    let own = &all.iter().find(|t| t["name"] == tool)?["inputSchema"]["properties"]["do"]["enum"];
    if !own.as_array()?.iter().any(|d| d == what) {
        return None;
    }
    let mut a = json!({ "do": what });
    let key = match (tool, what) {
        _ if r.is_empty() => return Some(a),
        ("files", "read" | "zip" | "unzip" | "copy" | "trash") => {
            a["files"] = json!([r]);
            return Some(a);
        }
        ("files", "sort") if r.rsplit_once(" by ").is_some_and(|p| ["kind", "day", "month", "year", "letter"].contains(&p.1)) => {
            let (folder, by) = r.rsplit_once(" by ")?;
            (a["folder"], a["by"]) = (json!(folder.trim()), json!(by));
            return Some(a);
        }
        ("desk", "dark" | "taskbar" | "icons") if ["on", "off"].contains(&r) => {
            a["on"] = json!(r == "on");
            return Some(a);
        }
        ("files", "leftovers") => "app",
        ("files", _) => "folder",
        ("film", _) => "file",
        ("tabs", "go") => "to",
        ("edit", "select" | "bold" | "italic" | "underline") => "words",
        _ => return None,
    };
    a[key] = json!(r);
    Some(a)
}

// What only gives the AI something to go on with.
pub fn reads(tool: &str, a: &Value) -> bool {
    match tool {
        "files" => ["read", "big", "leftovers"].contains(&does(a)),
        "film" => does(a) == "look",
        "tabs" => ["list", "read"].contains(&does(a)),
        "desk" => ["busy", "speed", "apps"].contains(&does(a)) || ["login", "wifi"].contains(&does(a)) && !a["on"].is_boolean(),
        _ => false,
    }
}

// Whether a step is carried out in the app, which has the user's hands to wait for.
pub fn in_app(tool: &str, a: &Value) -> bool {
    matches!(tool, "edit" | "record") || tool == "tabs" && does(a) == "read"
}

pub fn act(tool: &str, a: &Value) -> Option<Result<String, String>> {
    Some(match tool {
        "files" => files::act(a),
        "film" => film::act(a),
        "tabs" => tabs::act(a),
        "desk" => desk::act(a),
        _ => return None,
    })
}

pub fn pretend(tool: &str, a: &Value) -> String {
    if reads(tool, a) { format!("There is nothing to {} in this trial", does(a)) } else { format!("Did {}", does(a)) }
}

// What of it throws something away.
pub fn weighs(tool: &str, a: &Value) -> Option<(Kind, String)> {
    (tool == "files" && does(a) == "trash").then(|| (Kind::Delete, format!("the {}", crate::here::BIN)))
}

// How many files go at once, when that is so many that the user has to agree to the number.
pub fn heap(tool: &str, a: &Value) -> Option<usize> {
    weighs(tool, a)?;
    Some(files::how_many(a)).filter(|n| *n >= HEAP)
}

pub fn here(sh: &Arc<Shared>, tool: &str, a: &Value) -> Result<String, String> {
    match tool {
        "tabs" if mcp::dry() => Ok(pretend(tool, a)),
        "tabs" => tabs::read(a),
        "record" => record::act(sh, a),
        "edit" if does(a) == "clean_link" => if mcp::dry() { Ok(pretend(tool, a)) } else { tabs::clean_copied() },
        "edit" => edit(sh, a),
        other => Err(format!("Unknown tool {other}")),
    }
}

fn edit(sh: &Shared, a: &Value) -> Result<String, String> {
    let s = |k: &str| a[k].as_str().filter(|v| !v.trim().is_empty());
    let url = s("url").map(|u| if u.contains("://") || u.starts_with("mailto:") { u.trim().to_string() } else { format!("https://{}", u.trim()) });
    let missing = match does(a) {
        "select" | "replace" if s("words").is_none() => "Which words? Give words, exactly as they stand in the text",
        "replace" if !a["with"].is_string() => "Give with: what it has to say instead",
        // In a chat a new line sends.
        "replace" | "link" if [&a["with"], &a["url"]].iter().any(|t| t.as_str().is_some_and(|t| t.contains(['\n', '\r']))) => "That goes on one line. For more lines: select the words, and then type_text",
        "link" if url.is_none() => "Give url: where it has to go",
        "slider" if !a["to"].is_number() && !a["percent"].is_number() => "Give to, a number, or percent",
        "select" | "bold" | "italic" | "underline" | "link" | "replace" | "slider" => "",
        _ => return Err(format!("Unknown: {}", does(a))),
    };
    if !missing.is_empty() {
        return Err(missing.into());
    }
    if mcp::dry() {
        return Ok(pretend("edit", a));
    }
    hand::begin(sh)?;
    crate::list::front_area()?;
    mac::can_control()?;
    mac::acting(true);
    let r = change(sh, a, url.as_deref());
    mac::acting(false);
    crate::view::acted(false);
    r
}

fn change(sh: &Shared, a: &Value, url: Option<&str>) -> Result<String, String> {
    let words = a["words"].as_str().map(str::trim).filter(|w| !w.is_empty());
    let nth = a["nth"].as_u64().unwrap_or(1) as usize;
    let chosen = |nth: usize| match words {
        Some(w) => ax::edit::select(w, nth),
        None => ax::selected().map(|t| format!("Selected \"{}\"", crate::engine::one_line(&t, 60))).ok_or("Nothing is selected. Give words".into()),
    };
    match does(a) {
        "select" => chosen(nth),
        "slider" => ax::edit::slide(a["name"].as_str().unwrap_or(""), a["to"].as_f64(), a["percent"].as_f64()),
        "replace" => {
            let (w, with) = (words.unwrap_or(""), a["with"].as_str().unwrap_or(""));
            let n = ax::edit::count(w)?;
            // From the end, so the ones before it stay where they are.
            let which: Vec<usize> = if a["all"] == true { (1..=n).rev().collect() } else { vec![nth] };
            for (i, nth) in which.iter().enumerate() {
                if sh.called_off() {
                    return Err(format!("Stopped after {i} of {}", which.len()));
                }
                chosen(*nth)?;
                if with.is_empty() { hand::tap(sh, "delete")? } else { hand::write(sh, with)? }
            }
            Ok(format!("Replaced \"{w}\" {}", if which.len() == 1 { "once".into() } else { format!("{} times", which.len()) }))
        }
        "link" => {
            let said = chosen(nth)?;
            hand::tap(sh, "cmd+k")?;
            let end = Instant::now() + Duration::from_millis(2500);
            while !ax::edit::asks() {
                if sh.called_off() || Instant::now() > end {
                    return Err(format!("This app shows no field for a link after {}+k. The words are selected: use its own menu", if cfg!(windows) { "ctrl" } else { "cmd" }));
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            hand::write(sh, url.unwrap_or(""))?;
            hand::tap(sh, "return")?;
            Ok(format!("{said} and made it a link"))
        }
        how => {
            let said = chosen(nth)?;
            hand::tap(sh, match how { "bold" => "cmd+b", "italic" => "cmd+i", _ => "cmd+u" })?;
            Ok(format!("{said} and made it {how}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_short_words_leave_nothing_out() {
        assert!(NAMES.iter().all(|n| BRIEF.iter().any(|b| b.0 == *n)));
        let all = mcp::tools(false);
        for t in all.as_array().unwrap().iter().filter(|t| BRIEF.iter().any(|b| t["name"] == b.0)) {
            let name = t["name"].as_str().unwrap();
            let brief = BRIEF.iter().find(|b| b.0 == name).unwrap().1.to_string();
            #[cfg(windows)]
            let brief = crate::say::fit(&brief);
            let has: Vec<&str> = brief.split(|c: char| !c.is_alphanumeric() && c != '_').collect();
            for (k, v) in t["inputSchema"]["properties"].as_object().unwrap() {
                assert!(has.contains(&k.as_str()), "{name}: {k}");
                for e in v["enum"].as_array().into_iter().flatten() {
                    assert!(has.contains(&e.as_str().unwrap()), "{name}: {k} {e}");
                }
            }
        }
    }

    #[test]
    fn knows_what_only_reads_and_what_throws_away() {
        assert!(reads("files", &json!({ "do": "read" })) && !reads("files", &json!({ "do": "sort" })) && reads("desk", &json!({ "do": "login" })) && !reads("desk", &json!({ "do": "login", "on": false, "app": "x" })));
        assert!(weighs("files", &json!({ "do": "trash", "files": ["~/a"] })).is_some() && weighs("files", &json!({ "do": "sort" })).is_none() && weighs("film", &json!({ "do": "trash" })).is_none());
        for t in tools() {
            let name = t["name"].as_str().unwrap();
            assert!(NAMES.contains(&name));
            for d in t["inputSchema"]["properties"]["do"]["enum"].as_array().unwrap() {
                let a = json!({ "do": d });
                // Never invoke operations that can touch the desktop, inspect
                // real accounts or run a network speed test without arguments.
                if in_app(name, &a) || ["undo", "busy", "speed", "apps", "login", "wifi", "big", "list", "close_same"].contains(&d.as_str().unwrap()) { continue }
                let known = act(name, &a);
                assert!(!known.unwrap().unwrap_err().starts_with("Unknown"), "{name} {d}");
            }
        }
    }
}
