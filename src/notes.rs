// A note card that stays on top of everything, also after a restart. Lines can be added, ticked and taken off.
use crate::engine::{Shared, one_line};
use crate::later::{keep, listed};
use crate::{paint, words};
use serde_json::{Value, json};

const CARD: &str = "notes";
const MOST: usize = 60;

fn on_card(low: &[&str]) -> bool {
    let w = low.strip_prefix(&["my"]).or_else(|| low.strip_prefix(&["the"])).or_else(|| low.strip_prefix(&["your"])).unwrap_or(low);
    matches!(w, ["sticky"] | ["sticky", "note" | "notes"] | ["note", "card"] | ["checklist"] | ["check", "list"])
}

fn wish(said: &str) -> Option<Value> {
    let polite = crate::quick::polite(said.trim().trim_end_matches(['.', '!', '?']));
    let toks: Vec<&str> = polite.split_whitespace().collect();
    let low: Vec<String> = toks.iter().map(|w| words::plain(w)).collect();
    let low: Vec<&str> = low.iter().map(String::as_str).collect();
    let n = low.len();
    let text = |from: usize, to: usize| words::sentence_case(toks[from..to].join(" ").trim_matches([',', ' ', ':', '"', '“', '”']));
    // "… to my checklist": where that begins.
    let tail = |all: &[&str]| (1..n).rev().take(5).find(|i| all.contains(&low[*i]) && on_card(&low[i + 1..]));
    match low.as_slice() {
        ["sticky", "note", _, ..] => Some(json!({ "do": "add", "text": text(2, n) })),
        ["show" | "open", "me", w @ ..] | ["show" | "open", w @ ..] if on_card(w) => Some(json!({ "do": "show" })),
        ["hide" | "close", w @ ..] if on_card(w) => Some(json!({ "do": "hide" })),
        ["clear" | "empty", w @ ..] if on_card(w) => Some(json!({ "do": "clear" })),
        ["add" | "put" | "write", _, ..] => tail(&["to", "on", "in"]).filter(|i| *i > 1).map(|i| json!({ "do": "add", "text": text(1, i) })),
        ["remove" | "delete" | "take", _, ..] => tail(&["from", "off"]).filter(|i| *i > 1).map(|i| json!({ "do": "remove", "text": text(1, i) })),
        ["check" | "tick" | "cross", "off", _, ..] => Some(json!({ "do": "check", "text": text(2, tail(&["on", "from"]).unwrap_or(n)) })),
        ["check" | "tick" | "cross", _, .., "off"] => Some(json!({ "do": "check", "text": text(1, n - 1) })),
        _ => None,
    }
}

// Which line they mean: the one that shares most of their words.
fn which(all: &[Value], said: &str) -> Option<usize> {
    let want: Vec<String> = words::list(said).into_iter().filter(|w| !["the", "a", "an", "my", "to", "that", "and"].contains(&w.as_str())).collect();
    let shared = |v: &Value| {
        let has = words::list(v["text"].as_str().unwrap_or(""));
        want.iter().filter(|w| has.contains(w)).count()
    };
    (0..all.len()).filter(|i| shared(&all[*i]) * 2 > want.len()).max_by_key(|i| (shared(&all[*i]), all[*i]["done"] != true))
}

fn show(sh: &Shared) {
    let (all, on) = keep(|v| (listed(v, "notes").clone(), v["notes_on"] == true));
    if !on || all.is_empty() {
        let _ = paint::erase(sh, CARD);
        return;
    }
    let text = |v: &Value| v["text"].as_str().unwrap_or("").to_string();
    let rows = all.iter().map(|v| text(v).chars().count().div_ceil(34).max(1)).sum();
    let html: String = all.iter().map(|v| {
        let done = v["done"] == true;
        format!("<div style=\"padding-left:20px;text-indent:-20px;{}\">{} {}</div>", if done { "opacity:.5;text-decoration:line-through" } else { "" }, if done { "☑" } else { "☐" }, paint::escaped(&text(v)))
    }).collect();
    paint::panel(sh, CARD, "Notes", &html, rows, None);
}

pub fn order(sh: &Shared, a: &Value) -> Result<String, String> {
    let text = one_line(a["text"].as_str().unwrap_or("").trim(), 300);
    let mut lines: Vec<String> = a["items"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|t| one_line(t.trim(), 300)).chain([text.clone()]).filter(|t| !t.is_empty()).collect();
    let said = keep(|v| {
        let all = listed(v, "notes");
        let at = || which(all, &text).ok_or(format!("There is no such note: {text}"));
        let said = match a["do"].as_str().unwrap_or("add") {
            "add" if lines.is_empty() => return Err("Give text, or items".into()),
            "add" => {
                let n = lines.len();
                all.extend(lines.drain(..).map(|t| json!({ "text": t, "done": false })));
                let over = all.len().saturating_sub(MOST);
                all.drain(..over);
                if n == 1 { "Noted".into() } else { format!("Noted {n} things") }
            }
            "check" | "uncheck" => {
                let i = at()?;
                all[i]["done"] = json!(a["do"] == "check");
                "Ticked".into()
            }
            "remove" => {
                let i = at()?;
                format!("Taken off: {}", all.remove(i)["text"].as_str().unwrap_or(""))
            }
            "clear" => {
                all.clear();
                "Cleared".to_string()
            }
            "show" | "hide" => String::new(),
            "list" => return Ok(if all.is_empty() { "The note card is empty".into() } else { all.iter().map(|v| format!("{} {}", if v["done"] == true { "[x]" } else { "[ ]" }, v["text"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n") }),
            other => return Err(format!("Unknown: {other}. Use add, check, uncheck, remove, clear, show, hide or list")),
        };
        let empty = all.is_empty();
        if a["do"] == "show" && empty {
            return Err("The note card is empty".into());
        }
        v["notes_on"] = json!(a["do"] != "hide" && !empty);
        Ok(said)
    })?;
    show(sh);
    Ok(if said.is_empty() { "Done".into() } else { said })
}

pub fn meant(sh: &Shared, text: &str) -> Option<Result<String, String>> {
    let a = wish(text)?;
    let (empty, none) = keep(|v| {
        let all = listed(v, "notes");
        (all.is_empty(), which(all, a["text"].as_str().unwrap_or("")).is_none())
    });
    // "Check off the milk" and "the checklist" may be about something else on the screen.
    let theirs = words::list(text).iter().any(|w| ["my", "sticky", "card"].contains(&w.as_str()));
    if a["do"] == "check" && none || empty && (a["do"] != "add" || !theirs) {
        return None;
    }
    Some(order(sh, &a))
}

// They closed the card themself.
pub fn closed(name: &str) {
    if name == CARD {
        keep(|v| v["notes_on"] = json!(false));
    }
}

pub fn back(sh: &Shared) {
    if keep(|v| v["notes_on"] == true) {
        show(sh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_is_for_the_note_card() {
        for (said, want) in [
            ("Sticky note: buy milk", json!({ "do": "add", "text": "Buy milk" })),
            ("Add call the bank to my checklist", json!({ "do": "add", "text": "Call the bank" })),
            ("Put passport and tickets on the sticky note", json!({ "do": "add", "text": "Passport and tickets" })),
            ("Check off the bank", json!({ "do": "check", "text": "The bank" })),
            ("Cross passport off", json!({ "do": "check", "text": "Passport" })),
            ("Remove tickets from the note card", json!({ "do": "remove", "text": "Tickets" })),
            ("Hide my sticky notes", json!({ "do": "hide" })),
            ("Clear the checklist", json!({ "do": "clear" })),
        ] {
            assert_eq!(wish(said), Some(want), "{said}");
        }
        for said in ["Add milk to my notes", "Open Notes", "Put the window on the left", "Check the oven", "Remove the button", "Add a slide"] {
            assert_eq!(wish(said), None, "{said}");
        }
        let all = [json!({ "text": "Call the bank" }), json!({ "text": "Buy milk" })];
        assert_eq!((which(&all, "the bank"), which(&all, "the milk"), which(&all, "the dentist")), (Some(0), Some(1), None));
    }
}
