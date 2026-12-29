// How much of the Claude plan is used, which Claude Code tells along with its answers. Dive tells it in small notices, like Skydive.
use crate::engine::{Shared, lock};
use crate::words::{goes_on, plain};
use crate::{later, prefs};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

const WINDOWS: [(&str, &str); 2] = [("five_hour", "5-hour limit"), ("seven_day", "weekly limit")];
// The same window can be a little off from one answer to the next.
const SAME: i64 = 600;

static HEARD: Mutex<Option<Value>> = Mutex::new(None);
static ASKING: AtomicBool = AtomicBool::new(false);

pub fn heard(info: &Value) {
    *lock(&HEARD) = Some(info.clone());
}

fn until(at: i64, now: i64) -> String {
    let s = later::stamp(at);
    let (day, time) = s.rsplit_once(", ").unwrap_or(("", &s));
    if at - now < 20 * 3600 { time.into() } else { format!("{day}, {time}") }
}

// What to tell of the news, and whether a window is past half and nobody said yet to go on. `told` is what was told before.
fn news(told: &mut Value, info: &Value, which: &str, now: i64) -> (Vec<String>, bool) {
    let (mut say, mut half) = (Vec::new(), false);
    for (key, name) in WINDOWS {
        let w = &info["unifiedWindows"][key];
        let (Some(used), Some(resets)) = (w["utilization"].as_f64(), w["resetsAt"].as_i64()) else { continue };
        if told[key]["resets"].as_i64().is_none_or(|t| (t - resets).abs() > SAME) {
            told[key] = json!({ "resets": resets, "step": 0, "agreed": false });
        }
        // 0.29 * 100 is a little less than 29.
        let used = (used * 100.0 + 1e-6) as i64;
        let step = (used / 10 * 10).clamp(0, 100);
        half |= used >= 50 && told[key]["agreed"] != true;
        if step <= told[key]["step"].as_i64().unwrap_or(0) {
            continue;
        }
        told[key]["step"] = json!(step);
        if which == "all" || which == "late" && step >= 80 {
            say.push(if step == 100 { format!("Your {name} is used up until {}.", until(resets, now)) } else { format!("{used}% of your {name} used.") });
        }
    }
    let paid = info["isUsingOverage"] == true;
    if paid && told["paid"] != true && which != "off" {
        say.push("You are on paid extra usage now.".into());
    }
    told["paid"] = json!(paid);
    (say, half)
}

fn agree(told: &mut Value) {
    for (key, _) in WINDOWS {
        if told[key]["step"].as_i64().is_some_and(|s| s >= 50) {
            told[key]["agreed"] = json!(true);
        }
    }
}

fn show(sh: &Shared, text: &str, ask: bool) {
    sh.send(json!({ "t": "usage", "text": text, "ask": ask }));
}

// The user wants Dive to go on past half of a limit.
pub fn go_on(sh: &Shared) {
    if ASKING.swap(false, SeqCst) {
        sh.paused.store(false, SeqCst);
        show(sh, "", false);
        sh.log("Going on past half of your limit, as you said");
    }
}

pub fn answers(sh: &Shared, said: &str) -> bool {
    let yes = ASKING.load(SeqCst) && (goes_on(said) || ["yes", "yeah", "yep", "sure", "okay", "ok"].contains(&plain(said).as_str()));
    if yes {
        go_on(sh);
    }
    yes
}

pub fn serve(sh: &Shared) {
    let file = sh.dir.join("usage.json");
    let mut told: Value = std::fs::read_to_string(&file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}));
    let mut half = false;
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let heard = lock(&HEARD).take();
        if let Some(info) = heard {
            let which = lock(&sh.cfg).more.get("usage").to_string();
            let say;
            (say, half) = news(&mut told, &info, &which, later::now());
            let _ = std::fs::write(&file, told.to_string());
            if !say.is_empty() {
                while sh.user_speaks() {
                    std::thread::sleep(Duration::from_millis(100));
                }
                sh.log(say.join(" "));
                show(sh, &say.join(" "), false);
            }
        }
        if half && sh.busy.load(SeqCst) && !ASKING.load(SeqCst) && prefs::is(sh, "half", "on") {
            sh.paused.store(true, SeqCst);
            ASKING.store(true, SeqCst);
            show(sh, "Half of your limit is used. Go on?", true);
            sh.log("Paused at half of your limit. Say \"go on\", or stop");
            let halts = sh.halts.load(SeqCst);
            while ASKING.load(SeqCst) && sh.paused.load(SeqCst) && sh.halts.load(SeqCst) == halts {
                std::thread::sleep(Duration::from_millis(100));
            }
            // Stopped instead: then the next task asks again.
            if ASKING.swap(false, SeqCst) {
                sh.paused.store(false, SeqCst);
                show(sh, "", false);
                while sh.busy.load(SeqCst) {
                    std::thread::sleep(Duration::from_millis(100));
                }
            } else {
                half = false;
                agree(&mut told);
                let _ = std::fs::write(&file, told.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_every_tenth_once() {
        let now = 1_798_000_000;
        let at = |five: f64, week: f64| json!({ "status": "allowed", "unifiedWindows": { "five_hour": { "utilization": five, "resetsAt": now + 3600 }, "seven_day": { "utilization": week, "resetsAt": now + 400_000 } } });
        let mut told = json!({});
        let mut say = |i: &Value, which: &str| news(&mut told, i, which, now);
        assert_eq!(say(&at(0.04, 0.09), "all"), (vec![], false));
        assert_eq!(say(&at(0.29, 0.09), "all"), (vec!["29% of your 5-hour limit used.".to_string()], false));
        assert_eq!(say(&at(0.29, 0.12), "all"), (vec!["12% of your weekly limit used.".to_string()], false));
        assert_eq!(say(&at(0.29, 0.12), "all"), (vec![], false));
        assert_eq!(say(&at(0.61, 0.12), "late"), (vec![], true));
        assert_eq!(say(&at(0.82, 0.12), "late"), (vec!["82% of your 5-hour limit used.".to_string()], true));
        assert_eq!(say(&at(0.95, 0.12), "off"), (vec![], true));
        let (last, _) = say(&at(1.02, 0.12), "all");
        assert!(last.len() == 1 && last[0].starts_with("Your 5-hour limit is used up until ") && !last[0].contains(", "), "{last:?}");
        let mut next = at(0.11, 0.12);
        next["unifiedWindows"]["five_hour"]["resetsAt"] = json!(now + 21_600);
        assert_eq!(say(&next, "all"), (vec!["11% of your 5-hour limit used.".to_string()], false));
        next["isUsingOverage"] = json!(true);
        assert_eq!((say(&next, "all").0.len(), say(&next, "all").0.len()), (1, 0));
        // A key of one's own, or an older Claude Code, tells nothing.
        assert_eq!(say(&json!({ "status": "allowed" }), "all"), (vec![], false));
    }

    #[test]
    fn asks_no_more_once_agreed() {
        let info = json!({ "unifiedWindows": { "five_hour": { "utilization": 0.55, "resetsAt": 1_798_000_000 } } });
        let mut told = json!({});
        assert!(news(&mut told, &info, "off", 0).1);
        agree(&mut told);
        assert!(!news(&mut told, &info, "off", 0).1);
    }

    #[test]
    fn yes_goes_on_only_when_it_was_asked() {
        let (sh, _rx) = crate::engine::tests::shared();
        assert!(!answers(&sh, "Yes."));
        ASKING.store(true, SeqCst);
        sh.paused.store(true, SeqCst);
        assert!(!answers(&sh, "What time is it?") && answers(&sh, "Yes.") && !sh.paused.load(SeqCst) && !answers(&sh, "Yes."));
    }
}
