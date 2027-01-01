// The local session has no provider workers, background microphone or MCP socket.
// Model output is displayed as text only and never fed back into command parsing.
use crate::engine::{self, Shared, lock, now};
use crate::{files, mac, mcp, prefs, quick};
use serde_json::{Value, json};
use std::sync::{Arc, atomic::Ordering::SeqCst};
use std::time::Duration;

pub const AVAILABLE: bool = cfg!(target_os = "macos");

pub fn on_first_launch(saved: &Value, known: bool) -> bool {
    if !AVAILABLE {
        return false;
    }
    match saved["mode"].as_str() {
        Some(mode) => mode != "assistant",
        None => !known,
    }
}

pub fn routine_ok(s: &str) -> bool {
    s.is_empty()
        || (s.split(',').count() <= 6
            && s.split(',').all(|name| {
                let n = name.trim();
                !n.is_empty()
                    && n.len() <= 70
                    && n.chars()
                        .all(|c| c.is_alphanumeric() || " .+-&()".contains(c))
            }))
}

pub fn status(sh: &Shared, text: &str) {
    sh.send(json!({"t":"activity","text":text}));
}

fn companion(sh: &Shared, op: &str, text: &str, halt: u64) -> Result<String, String> {
    if mcp::dry() {
        return Err("Voice and Apple Intelligence are disabled during rehearsals.".into());
    }
    let path = engine::beside("companion").ok_or("This build has no on-device helper.")?;
    let mut c = engine::cmd(&path);
    c.arg(op);
    let (ok, out, err) = engine::run_until(c, Some(text), Duration::from_secs(45), &|| {
        sh.halts.load(SeqCst) != halt
    })?;
    if !ok || out.trim().is_empty() {
        return Err(if err.trim().is_empty() {
            "No result. Try typing instead.".into()
        } else {
            engine::one_line(&err, 240)
        });
    }
    Ok(out.trim().into())
}

fn phrase(text: &str) -> String {
    let t = text.trim().trim_end_matches(['.', '?', '!']).to_lowercase();
    ["hey dive, ", "hey dive ", "dive, ", "dive "]
        .iter()
        .find_map(|p| t.strip_prefix(p))
        .unwrap_or(&t)
        .trim()
        .into()
}

// Only exact, installed app names. Check the entire list before opening the first.
fn launch(sh: &Shared, names: &str, halt: u64) -> Result<String, String> {
    if names.is_empty() || !routine_ok(names) {
        return Err("Choose up to six apps in Details first.".into());
    }
    let apps = mac::apps();
    let mut steps = Vec::new();
    for n in names.split(',').map(str::trim) {
        let name = match n {
            "rekenmachine" => "Calculator",
            "notities" => "Notes",
            "agenda" => "Calendar",
            _ => n,
        };
        let (found, _) = apps
            .iter()
            .find(|(a, _)| a.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("No app named {name} found."))?;
        steps.push(quick::Quick::App(found.clone()));
    }
    let mut done = Vec::new();
    for q in steps {
        if sh.halts.load(SeqCst) != halt {
            return Err("Stopped.".into());
        }
        let result = quick::run(sh, &q).ok_or("Could not open that app.")??;
        status(sh, &result);
        done.push(result);
    }
    Ok(done.join(" · "))
}

fn answer(sh: &Shared, text: &str, halt: u64) -> Result<String, String> {
    let t = phrase(text);
    if let Some(seconds) = t
        .strip_prefix("wait ")
        .or_else(|| t.strip_prefix("wacht "))
        .and_then(|s| {
            s.strip_suffix(" seconds")
                .or_else(|| s.strip_suffix(" seconden"))
        })
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| (1..=300).contains(n))
    {
        for n in (1..=seconds).rev() {
            status(sh, &format!("Waiting · {n}s"));
            for _ in 0..20 {
                if sh.halts.load(SeqCst) != halt {
                    return Err("Stopped.".into());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        return Ok("Time’s up.".into());
    }
    if matches!(
        t.as_str(),
        "start my work session" | "start mijn werksessie"
    ) {
        let names = lock(&sh.cfg).more.get("routine").to_owned();
        return launch(sh, &names, halt);
    }
    if let Some(name) = t.strip_prefix("open ").or_else(|| t.strip_prefix("start ")) {
        if name.contains(',') {
            return Err("Open one app or use your work session.".into());
        }
        return launch(sh, name, halt);
    }
    if matches!(t.as_str(), "what time is it" | "hoe laat is het") {
        return engine::run(
            {
                let mut c = engine::cmd("date");
                c.arg("+%H:%M");
                c
            },
            None,
            Duration::from_secs(2),
        )
        .map(|s| s.trim().into());
    }
    let question = t
        .strip_prefix("waar is ")
        .map_or_else(|| t.clone(), |what| format!("point to {what}"));
    if let Some(target) = quick::asked(&question) {
        status(sh, "Reading window controls");
        if !mcp::dry() {
            mac::can_control()?;
        }
        let found = quick::find(sh, &target, true)
            .ok_or("I couldn't identify a unique control. Try the exact label.")?;
        return Ok(quick::show(sh, &found));
    }
    if prefs::is(sh, "apple_ai", "on") {
        status(sh, "Apple Intelligence · On device");
        return companion(sh, "answer", text, halt);
    }
    Err("Try “Open Calculator”, “Hoe laat is het?” or “Start my work session”. Enable on-device answers in Details for other questions.".into())
}

pub fn submit(sh: &Arc<Shared>, op: &str, value: String) {
    if !sh.local {
        return;
    }
    if op == "send" && matches!(phrase(&value).as_str(), "stop" | "cancel" | "annuleer") {
        sh.stop();
        return;
    }
    if sh.busy.swap(true, SeqCst) {
        sh.problem("Stop the current task first.");
        return;
    }
    let halt = sh.halts.load(SeqCst);
    let sh = sh.clone();
    let op = op.to_owned();
    sh.set_state("thinking");
    std::thread::spawn(move || {
        let voice = op == "speak";
        let result = (|| {
            let text = match op.as_str() {
                "speak" => {
                    let lang = lock(&sh.cfg).more.get("language").to_owned();
                    status(&sh, "Microphone · One request");
                    companion(&sh, &lang, "", halt)?
                }
                "sort" => "Sort folder by kind".to_owned(),
                "undo" => "Undo last file move".to_owned(),
                _ => value.clone(),
            };
            if sh.halts.load(SeqCst) != halt {
                return Err("Stopped.".into());
            }
            sh.send(
                json!({"t":"heard","via":if voice {"voice"} else {"typed"},"text":text,"at":now()}),
            );
            status(&sh, "Working on this Mac");
            match op.as_str() {
                "sort" => files::act(&json!({"do":"sort","folder":value})),
                "undo" => files::act(&json!({"do":"undo"})),
                _ => answer(&sh, &text, halt),
            }
        })();
        let stopped = sh.halts.load(SeqCst) != halt;
        if stopped && !matches!(op.as_str(), "sort" | "undo") {
            sh.send(json!({"t":"said","text":"Stopped.","at":now()}));
        } else {
            match result {
                Ok(reply) => sh.send(json!({"t":"said","text":reply,"at":now()})),
                Err(e) => sh.send(json!({"t":"problem","text":e,"at":now()})),
            }
        }
        sh.busy.store(false, SeqCst);
        status(&sh, "");
        sh.settle();
        sh.send(json!({"t":"undoable","text":files::last_move()}));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn new_profiles_are_local_and_migrations_respect_choice() {
        assert!(on_first_launch(&json!({}), false));
        assert!(!on_first_launch(&json!({}), true));
        assert!(on_first_launch(&json!({"mode":"local"}), true));
        assert!(!on_first_launch(&json!({"mode":"assistant"}), false));
        assert!(on_first_launch(&json!({"mode":"unknown"}), true));
    }
    #[cfg(windows)]
    #[test]
    fn windows_uses_assistant_mode() {
        assert!(!on_first_launch(&json!({}), false));
        assert!(!on_first_launch(&json!({"mode":"local"}), true));
        assert!(!prefs::fits("mode", "local"));
    }
    #[test]
    fn stop_interrupts_local_wait_and_unknown_commands_stay_local() {
        let (sh, jobs) = engine::tests::shared();
        sh.stop();
        assert_eq!(answer(&sh, "Wait 20 seconds", 0).unwrap_err(), "Stopped.");
        assert!(answer(&sh, "Send an email", 1).is_err());
        assert!(jobs.try_recv().is_err());
    }
    #[test]
    fn work_session_is_an_app_list() {
        assert!(routine_ok("Notes, Calendar, Safari"));
        for bad in [
            "Notes,",
            "a,b,c,d,e,f,g",
            "~/example",
            "open -a Notes && quit;",
            "https://example.com",
        ] {
            assert!(!routine_ok(bad));
        }
        assert_eq!(
            phrase("Hey Dive, start mijn werksessie!"),
            "start mijn werksessie"
        );
        assert_eq!(phrase("Hoe laat is het?"), "hoe laat is het");
        assert_eq!(phrase("Don't open Mail"), "don't open mail");
    }
}
