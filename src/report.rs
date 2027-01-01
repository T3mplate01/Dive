// A report of something that went wrong: what the user writes and what Dive did, as a file on this Mac. Nothing is sent.
use crate::engine::{Shared, cmd, lock, now, run};
use crate::later;
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;

// So long after an order, what happened is hardly about it any more.
const AFTER: u64 = 10 * 60_000;

// What was logged from this order until the next.
fn around(sh: &Shared, at: u64) -> String {
    let read = |f: &str| std::fs::read_to_string(sh.dir.join(f)).unwrap_or_default();
    let all: Vec<Value> = read("history.jsonl").lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let next = all.iter().filter(|v| v["who"] == "you").filter_map(|v| v["at"].as_u64()).find(|t| *t > at).unwrap_or(u64::MAX);
    let to = next.min(at + AFTER);
    // The words come in the log a moment before they are known.
    let from = at.saturating_sub(3000);
    let said = all.iter().filter(|v| v["at"].as_u64().is_some_and(|t| t >= at && t < to)).map(|v| format!("{}: {}", if v["who"] == "you" { "You" } else { "Dive" }, v["text"].as_str().unwrap_or("")));
    let did = read("activity.log").lines().filter_map(|l| { let (t, what) = l.split_once(' ')?; let t: u64 = t.parse().ok()?; (t >= from && t < to).then(|| format!("{:+.1} s {what}", (t as f64 - at as f64) / 1000.0)) }).collect::<Vec<_>>();
    format!("## What was said\n\n{}\n\n## What Dive did\n\n{}\n", said.collect::<Vec<_>>().join("\n"), did.join("\n"))
}

fn text(sh: &Shared, note: &str, at: u64) -> String {
    let mut c = cmd("sw_vers");
    c.arg("-productVersion");
    let mac = run(c, None, Duration::from_secs(3)).unwrap_or_default();
    let mut set = lock(&sh.cfg).json();
    // Their own words and places are nobody else's business.
    ["instructions", "private_apps", "folder", "routine"].iter().for_each(|k| drop(set.as_object_mut().map(|s| s.remove(*k))));
    let part = if at > 0 { around(sh, at) } else { String::new() };
    format!("# Problem with Dive\n\n{note}\n\nDive {} on macOS {}, {}\n\nSettings: {set}\n\n{part}\nNo sound or pictures are in this report. Read it before you give it to anybody: it holds what was said.\n", env!("CARGO_PKG_VERSION"), mac.trim(), lock(&sh.provider))
}

pub fn write(sh: &Shared, note: &str, at: u64) -> Result<PathBuf, String> {
    if note.trim().is_empty() {
        return Err("Say what went wrong first".into());
    }
    let dir = sh.dir.join("reports");
    let file = dir.join(format!("{} {}.md", later::day(later::now()), now()));
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, text(sh, note.trim(), at))).map_err(|e| format!("Could not save the report: {e}"))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn holds_the_chosen_order_and_nothing_private() {
        let (sh, _rx) = crate::engine::tests::shared();
        assert!(write(&sh, "  ", 0).is_err());
        let line = |at: u64, who: &str, t: &str| format!("{}\n", json!({ "at": at, "who": who, "text": t, "via": "voice" }));
        std::fs::write(sh.dir.join("history.jsonl"), line(10_000, "you", "Open Notes") + &line(11_000, "did", "Opened Notes") + &line(50_000, "you", "Open Mail")).unwrap();
        std::fs::write(sh.dir.join("activity.log"), "2000 log long before\n9500 log Understood you\n11000 log Opened Notes\n50000 log later\n").unwrap();
        lock(&sh.cfg).set("instructions", "Call me Sam");
        let r = std::fs::read_to_string(write(&sh, "It opened the wrong one", 10_000).unwrap()).unwrap();
        assert!(r.contains("It opened the wrong one") && r.contains("You: Open Notes\nDive: Opened Notes") && r.contains("-0.5 s log Understood you") && r.contains("+1.0 s log Opened Notes"), "{r}");
        assert!(!r.contains("Sam") && !r.contains("Open Mail") && !r.contains("long before") && !r.contains("later\n"), "{r}");
        assert!(!text(&sh, "x", 0).contains("What was said"));
    }
}
