// Where the time of each request goes, counted from the user's last word; below zero is before it. Only times are kept, never words.
use crate::engine::{lock, now, own_dir};
use serde_json::{Map, Value, json};
use std::io::Write;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Trip {
    ended: Instant,
    request: u64,
    queued: bool,
    attempts: Vec<Value>,
    marks: Map<String, Value>,
    acts: Vec<(String, Instant, Option<Instant>)>,
}

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Trip {
    fn new(ended: Instant, marks: Map<String, Value>) -> Self {
        Self { ended, request: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed), queued: false, attempts: Vec::new(), marks, acts: Vec::new() }
    }
}

static TRIPS: Mutex<Vec<Trip>> = Mutex::new(Vec::new());
// When the voice that is heard now began, and when its first words were known.
static VOICE: Mutex<(Option<Instant>, Option<Instant>)> = Mutex::new((None, None));
// The request the hands are busy with, which need not be what was said last.
static UNDER_WAY: Mutex<Option<Instant>> = Mutex::new(None);
const OLD: Duration = Duration::from_secs(180);
const BIG: u64 = 1 << 20;

fn since(ended: Instant, at: Instant) -> i64 {
    match at.checked_duration_since(ended) {
        Some(d) => d.as_millis() as i64,
        None => -((ended - at).as_millis() as i64),
    }
}

pub fn voice() {
    *lock(&VOICE) = (Some(Instant::now()), None);
}

pub fn words() {
    lock(&VOICE).1.get_or_insert_with(Instant::now);
}

// What was understood of one stretch of speech, and by which model.
pub fn begin(ended: Instant, noticed: Instant, by: &str) {
    let mut all = lock(&TRIPS);
    all.retain(|t| t.queued || since(t.ended, ended).abs() >= 450 && t.ended.elapsed() < OLD);
    let mut marks = Map::new();
    marks.insert("noticed".into(), json!(since(ended, noticed)));
    marks.insert("text".into(), json!(since(ended, Instant::now())));
    marks.insert("by".into(), json!(by));
    let (began, words) = *lock(&VOICE);
    for (what, at) in [("began", began), ("first", words)] {
        if let Some(at) = at {
            marks.insert(what.into(), json!(since(ended, at)));
        }
    }
    all.push(Trip::new(ended, marks));
}

// The last word of one stretch is worked out twice, a little differently.
fn place(all: &[Trip], ended: Option<Instant>) -> Option<usize> {
    match ended {
        Some(e) => all.iter().rposition(|t| t.ended == e).or_else(|| all.iter().rposition(|t| !t.queued && since(t.ended, e).abs() < 450)),
        None => all.len().checked_sub(1),
    }
}

fn with(ended: Option<Instant>, f: impl FnOnce(&mut Trip)) {
    let mut all = lock(&TRIPS);
    if let Some(t) = place(&all, ended).and_then(|i| all.get_mut(i)) {
        f(t);
    }
}

// Only the first time counts. Without `ended` it is about what was said last.
pub fn mark(ended: Option<Instant>, what: &str, at: Instant) {
    with(ended, |t| {
        let ms = since(t.ended, at);
        t.marks.entry(what).or_insert(json!(ms));
    });
}

pub fn enqueue(ended: Instant) {
    let mut all = lock(&TRIPS);
    let at = place(&all, Some(ended)).unwrap_or_else(|| {
        all.push(Trip::new(ended, Map::new()));
        all.len() - 1
    });
    let t = &mut all[at];
    t.ended = ended;
    t.queued = true;
    t.marks.entry("enqueue").or_insert(json!(since(ended, Instant::now())));
}

pub fn under_way(ended: Instant) {
    *lock(&UNDER_WAY) = Some(ended);
    // What starts while the user still talks was never understood as a whole.
    let mut all = lock(&TRIPS);
    if place(&all, Some(ended)).is_none() {
        all.push(Trip::new(ended, Map::new()));
    }
}

pub fn attempt(ended: Instant, reason: &str) {
    with(Some(ended), |t| {
        let id = t.attempts.len() + 1;
        t.attempts.push(json!({"id":id, "reason":reason, "start":since(t.ended, Instant::now()), "calls":[]}));
    });
}

pub fn started(ended: Instant) -> bool {
    let mut started = false;
    with(Some(ended), |t| started = t.attempts.last().is_some_and(|a| !a["spawned"].is_null()));
    started
}

pub fn phase(ended: Instant, key: &str, value: Option<usize>) {
    with(Some(ended), |t| {
        if let Some(a) = t.attempts.last_mut() {
            a.as_object_mut().unwrap().entry(key).or_insert_with(|| value.map_or_else(|| json!(since(t.ended, Instant::now())), |n| json!(n)));
        }
    });
}

// IDs are local ordinals. Never persist provider IDs or any event payload.
pub fn tool(ended: Instant, index: usize, start: bool, failed: bool, verified: bool) {
    with(Some(ended), |t| {
        let Some(a) = t.attempts.last_mut() else { return };
        let calls = a["calls"].as_array_mut().unwrap();
        let at = since(t.ended, Instant::now());
        if start {
            calls.push(json!({"id":index, "start":at}));
        } else if let Some(call) = calls.iter_mut().find(|c| c["id"] == index) {
            call["result"] = json!(at);
            call["failed"] = json!(failed);
            if verified {
                call["verified"] = json!(at);
                t.marks.insert("verified".into(), json!(at));
            }
        }
    });
}

pub fn busy() -> Option<Instant> {
    *lock(&UNDER_WAY)
}

// The first thing that was let through to the Mac.
pub fn hands() {
    let ended = *lock(&UNDER_WAY);
    mark(ended, "hands", Instant::now());
}

// How often the AI had to think.
pub fn round(ended: Instant) {
    with(Some(ended), |t| {
        let n = t.marks.get("rounds").and_then(Value::as_u64).unwrap_or(0);
        t.marks.insert("rounds".into(), json!(n + 1));
    });
}

// Which AI it went to.
pub fn ai(ended: Instant, name: &str) {
    with(Some(ended), |t| drop(t.marks.insert("ai".into(), json!(name))));
}

pub fn act(ended: Instant, tool: &str) {
    let name = tool.split(' ').next().unwrap_or("");
    let safe = if name.len() <= 32 && name.bytes().all(|c| c.is_ascii_lowercase() || c == b'_') { name } else { "unknown" };
    with(Some(ended), |t| t.acts.push((safe.into(), Instant::now(), None)));
}

pub fn acted(ended: Instant, tool: &str) {
    with(Some(ended), |t| {
        if let Some(a) = t.acts.iter_mut().find(|a| a.0 == tool && a.2.is_none()) {
            a.2 = Some(Instant::now());
        }
    });
}

pub fn end(ended: Option<Instant>, kind: &str) {
    let mut all = lock(&TRIPS);
    let Some(i) = place(&all, ended) else { return };
    let t = &mut all[i];
    t.marks.insert("done".into(), json!(since(t.ended, Instant::now())));
    if t.queued {
        t.marks.insert("kind".into(), json!(kind));
        return;
    }
    let t = all.remove(i);
    drop(all);
    write(t, kind);
}

pub fn release(ended: Instant) {
    let mut all = lock(&TRIPS);
    let Some(i) = all.iter().position(|t| t.ended == ended && t.queued) else { return };
    let mut t = all.remove(i);
    drop(all);
    let mut busy = lock(&UNDER_WAY);
    if *busy == Some(ended) { *busy = None; }
    drop(busy);
    t.marks.insert("available".into(), json!(since(ended, Instant::now())));
    let kind = t.marks.remove("kind").unwrap_or(json!("cancelled"));
    write(t, kind.as_str().unwrap_or("cancelled"));
}

fn write(t: Trip, kind: &str) {
    let acts: Vec<Value> = t.acts.iter().map(|(n, a, b)| json!([n, since(t.ended, *a), b.map(|b| (b - *a).as_millis() as u64)])).collect();
    let line = json!({ "at": now(), "kind": kind, "ms": t.marks, "acts": acts, "request": t.request, "attempts": t.attempts });
    let file = own_dir().join("timings.jsonl");
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > BIG) {
        let _ = std::fs::rename(&file, file.with_extension("old.jsonl"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_from_the_last_word() {
        voice();
        words();
        let e = Instant::now();
        assert_eq!(since(e, e + Duration::from_millis(250)), 250);
        assert_eq!(since(e + Duration::from_millis(400), e), -400);
        begin(e, e + Duration::from_millis(120), "small");
        mark(Some(e), "asked", e + Duration::from_millis(300));
        mark(Some(e), "asked", e + Duration::from_millis(900));
        under_way(e);
        hands();
        (0..2).for_each(|_| round(e));
        act(e, "open {\"app\":\"Notes\"}");
        acted(e, "open");
        ai(e, "sonnet");
        with(Some(e), |t| {
            assert!(t.marks["ai"] == "sonnet" && t.marks["began"].as_i64().is_some_and(|b| b <= 0) && t.marks.contains_key("first"));
            assert_eq!((t.marks["noticed"].as_i64(), t.marks["asked"].as_i64()), (Some(120), Some(300)));
            assert!(t.marks["rounds"] == 2 && t.marks.contains_key("hands"));
            assert!(t.acts[0].0 == "open" && t.acts[0].2.is_some());
        });
        let next = e + Duration::from_millis(100);
        enqueue(e);
        begin(next, next, "fixture");
        enqueue(next);
        attempt(e, "request");
        tool(e, 1, true, false, false);
        tool(e, 2, true, false, false);
        tool(e, 2, false, true, false);
        with(Some(e), |t| {
            assert!(t.attempts[0]["calls"][0]["result"].is_null());
            assert!(t.attempts[0]["calls"][1]["failed"] == true);
            assert!(t.marks.contains_key("enqueue"));
        });
        with(Some(next), |t| assert!(t.attempts.is_empty()));
        lock(&TRIPS).clear();
        *lock(&UNDER_WAY) = None;
    }
}
