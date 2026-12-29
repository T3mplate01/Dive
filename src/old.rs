// Conversations are kept as long as the user wants; what is older goes to the Trash.
use crate::engine::{LOG, Shared, lock, now};
use crate::here::{BIN, discard};
use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

const DAY: u64 = 86_400_000;

fn at(line: &str, log: bool) -> Option<u64> {
    if log { line.split(' ').next()?.parse().ok() } else { serde_json::from_str::<serde_json::Value>(line).ok()?["at"].as_u64() }
}

// The lines before that moment, and the rest. What has no time of its own stays with the line before it.
fn split(text: &str, log: bool, before: u64) -> (String, String) {
    let mut from = 0;
    for l in text.split_inclusive('\n') {
        if at(l.trim_end(), log).is_some_and(|t| t >= before) {
            break;
        }
        from += l.len();
    }
    (text[..from].into(), text[from..].into())
}

fn clean(sh: &Shared, discard: impl Fn(&Path, &str) -> Result<(), String>, before: u64) -> Result<usize, String> {
    let _one = lock(&LOG);
    let mut gone = 0;
    for (name, log, called) in [("history.jsonl", false, "Dive conversations"), ("activity.log", true, "Dive activity")] {
        let file = sh.dir.join(name);
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let (old, rest) = split(&text, log, before);
        if old.is_empty() {
            continue;
        }
        let (keep, put) = (sh.dir.join(format!("{name}.new")), sh.dir.join(format!("{name}.old")));
        let wrong = |e: String| format!("Could not move old conversations to the {BIN}: {e}");
        std::fs::write(&put, &old).map_err(|e| e.to_string()).and_then(|_| discard(&put, &format!("{called} until {} {}.{}", crate::later::day(before as i64 / 1000), now(), if log { "log" } else { "jsonl" }))).map_err(wrong)?;
        std::fs::write(&keep, rest).and_then(|_| std::fs::rename(&keep, &file)).map_err(|e| wrong(e.to_string()))?;
        gone += old.lines().count();
    }
    Ok(gone)
}

pub fn serve(sh: &Shared) {
    let (mut was, mut since, mut last) = (0, now(), 0);
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let days: u64 = lock(&sh.cfg).more.get("keep").parse().unwrap_or(0);
        let still = !sh.busy.load(SeqCst) && !sh.hearing.load(SeqCst) && !sh.parsing.load(SeqCst);
        if days != was {
            (was, since, last) = (days, now(), 0);
        }
        // A choice can be a slip, so it counts once it has stood for a minute.
        if days == 0 || !still || crate::mcp::dry() || now() - since < 60_000 || now() - last < DAY / 24 {
            continue;
        }
        last = now();
        match clean(sh, discard, now() - days * DAY) {
            Ok(0) => {}
            Ok(n) => sh.log(format!("Moved {n} lines older than {days} days to the {BIN}")),
            Err(e) => sh.log(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_too_old_goes() {
        let (sh, _rx) = crate::engine::tests::shared();
        let trash = sh.dir.join("trash");
        std::fs::create_dir_all(&trash).unwrap();
        let discard = |f: &Path, called: &str| std::fs::rename(f, trash.join(called)).map_err(|e| e.to_string());
        let line = |at: u64| format!("{{\"at\":{at},\"who\":\"you\",\"text\":\"hi\",\"via\":\"voice\"}}\n");
        std::fs::write(sh.dir.join("history.jsonl"), line(100) + &line(200) + &line(300)).unwrap();
        std::fs::write(sh.dir.join("activity.log"), "100 log one\nmore of it\n250 log two\n").unwrap();
        assert_eq!(clean(&sh, discard, 250), Ok(4));
        assert_eq!(std::fs::read_to_string(sh.dir.join("history.jsonl")).unwrap(), line(300));
        assert_eq!(std::fs::read_to_string(sh.dir.join("activity.log")).unwrap(), "250 log two\n");
        assert_eq!(std::fs::read_dir(&trash).unwrap().count(), 2);
        assert_eq!((clean(&sh, discard, 250), std::fs::read_dir(&trash).unwrap().count()), (Ok(0), 2));
        assert_eq!(split("", true, 5), (String::new(), String::new()));
    }
}
