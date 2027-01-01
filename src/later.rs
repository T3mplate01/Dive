// What the user orders now for another moment: a time, something that happens on the Mac, or a word of their own for it.
#[cfg(target_os = "macos")]
use crate::engine::{cmd, run};
use crate::engine::{Shared, home, lock, one_line, own_dir};
use crate::quick::{self, Quick, World};
use crate::noise::{self, Came};
use crate::{gate, hand, ink, mac, mcp, paint, private, view, words};
use serde_json::{Value, json};
use std::collections::HashMap;
#[cfg(target_os = "macos")]
use std::ffi::c_char;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

#[repr(C)]
#[derive(Clone, Copy)]
struct Tm {
    sec: i32,
    min: i32,
    hour: i32,
    mday: i32,
    mon: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    #[cfg(target_os = "macos")]
    gmtoff: i64,
    #[cfg(target_os = "macos")]
    zone: *const c_char,
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn localtime_r(at: *const i64, out: *mut Tm) -> *mut Tm;
    fn mktime(t: *mut Tm) -> i64;
}

#[cfg(windows)]
unsafe extern "C" {
    #[link_name = "_localtime64_s"]
    fn localtime(out: *mut Tm, at: *const i64) -> i32;
    #[link_name = "_mktime64"]
    fn mktime(t: *mut Tm) -> i64;
}

#[cfg(windows)]
unsafe fn localtime_r(at: *const i64, out: *mut Tm) {
    unsafe { localtime(out, at) };
}

const DAYS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
// One bit for each day, Sunday first.
const ANY: u8 = 127;
const WORK: u8 = 0b011_1110;
const WEEKEND: u8 = 0b100_0001;
const DAY: i64 = 86_400;
// The Mac may have been asleep: a reminder still counts then, but doing something hours late would only surprise.
const LATE: i64 = 600;
const MOST: usize = 50;
const TAKES_BACK: i64 = 20;

pub fn now() -> i64 {
    (crate::engine::now() / 1000) as i64
}

fn local(at: i64) -> Tm {
    unsafe {
        let mut t = std::mem::zeroed();
        localtime_r(&at, &mut t);
        t
    }
}

fn moment_of(mut t: Tm, days: i32, minute: i32) -> (i64, i32) {
    (t.mday, t.hour, t.min, t.sec, t.isdst) = (t.mday + days, minute / 60, minute % 60, 0, -1);
    (unsafe { mktime(&mut t) }, t.wday)
}

fn next(minute: i32, days: u8, after: i64) -> i64 {
    let t = local(after);
    (0..=8).map(|d| moment_of(t, d, minute)).find(|(at, wday)| *at > after && days >> wday & 1 == 1).map_or(after + DAY, |x| x.0)
}

fn tonight(now: i64) -> i64 {
    moment_of(local(now), 1, 0).0 - 1
}

fn hhmm(at: i64) -> String {
    let t = local(at);
    format!("{:02}:{:02}", t.hour, t.min)
}

// "Thursday 24 December, 14:02"
pub fn stamp(at: i64) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let t = local(at);
    format!("{} {} {}, {}", told(DAYS[t.wday as usize % 7]), t.mday, MONTHS[t.mon as usize % 12], hhmm(at))
}

pub fn day(at: i64) -> String {
    let t = local(at);
    format!("{}-{:02}-{:02}", t.year + 1900, t.mon + 1, t.mday)
}

fn weekday(w: &str) -> Option<u8> {
    DAYS.iter().position(|d| *d == w || w.strip_suffix('s') == Some(d)).map(|i| 1 << i)
}

fn figure(w: &str) -> Option<f64> {
    let n = |w: &str| w.parse::<f64>().ok().or_else(|| words::number(w).map(|n| n as f64));
    n(w).or_else(|| w.split_once('-').and_then(|(a, b)| Some(n(a)? + n(b)?))).filter(|n| n.is_finite() && *n >= 0.0)
}

fn unit(w: &str) -> Option<f64> {
    Some(match w.strip_suffix('s').unwrap_or(w) {
        "second" | "sec" => 1.0,
        "minute" | "min" => 60.0,
        "hour" | "hr" => 3600.0,
        "day" => 86_400.0,
        "week" => 604_800.0,
        _ => return None,
    })
}

// "Half an hour", "two and a half hours", "1 hour and 30 minutes": how long, and in how many words.
fn span(w: &[&str]) -> Option<(f64, usize)> {
    let (n, i) = match w {
        ["half", "an" | "a", ..] => (0.5, 2),
        ["half", ..] => (0.5, 1),
        ["a", "couple", "of", ..] => (2.0, 3),
        ["a", "few", ..] => (3.0, 2),
        ["a" | "an", ..] => (1.0, 1),
        [n, ..] => (figure(n)?, 1),
        [] => return None,
    };
    let half = |i: usize| w.get(i..i + 3) == Some(&["and", "a", "half"]);
    let (n, i) = if half(i) { (n + 0.5, i + 3) } else { (n, i) };
    let u = unit(w.get(i)?)?;
    if half(i + 1) {
        return Some(((n + 0.5) * u, i + 4));
    }
    let on = i + 1 + usize::from(w.get(i + 1) == Some(&"and"));
    let more = span(w.get(on..)?).filter(|(m, _)| *m < u);
    Some(more.map_or((n * u, i + 1), |(m, k)| (n * u + m, on + k)))
}

// Each part of the day is the twelve hours from here: "tonight at 2" is after midnight, "this evening at 2" does not exist and is 14:00.
fn part(w: &str) -> Option<i32> {
    Some(match w {
        "morning" => 0,
        "afternoon" => 720,
        "evening" => 780,
        "night" => 1020,
        _ => return None,
    })
}

// "Tomorrow at three" is in the afternoon and "tomorrow at eight" in the morning; an alarm is more often an early one.
const DAYTIME: i32 = 420;
const WAKING: i32 = 240;

fn within(minute: i32, start: i32) -> i32 {
    (minute - start).rem_euclid(720) + start
}

// "Twenty", "twenty five", "05": minutes, and in how many words.
fn minutes(w: &[&str]) -> Option<(i32, usize)> {
    let one = |i: usize| w.get(i).and_then(|x| figure(x)).filter(|n| n.fract() == 0.0).map(|n| n as i32);
    let n = one(0)?;
    match one(1) {
        Some(m) if n >= 20 && n % 10 == 0 && (1..10).contains(&m) => Some((n + m, 2)),
        _ => Some((n, 1)),
    }
    .filter(|(n, _)| (0..60).contains(n))
}

// "Ten past", "twenty five minutes to", "a quarter before": how far from the hour, and in how many words.
fn beside(w: &[&str]) -> Option<(i32, usize)> {
    let (n, i) = match w {
        ["half", ..] => (30, 1),
        ["quarter", ..] => (15, 1),
        ["a", "quarter", ..] => (15, 2),
        _ => minutes(w)?,
    };
    let i = i + usize::from(matches!(w.get(i), Some(&"minutes" | &"minute")));
    match *w.get(i)? {
        "past" | "after" => Some((n, i + 1)),
        "to" | "before" | "till" if n < 30 => Some((-n, i + 1)),
        _ => None,
    }
}

// "8pm" is 8 and the half of the day it is in.
fn half(w: &str) -> (&str, Option<i32>) {
    let halves = [("a.m", 0), ("p.m", 720), ("am", 0), ("pm", 720)];
    halves.iter().find_map(|(m, start)| Some((w.strip_suffix(m).filter(|d| !d.is_empty())?, Some(*start)))).unwrap_or((w, None))
}

// "8", "8:30 pm", "half past eight", "six thirty", "noon": the minute of the day (over 1440 is after midnight), whether it can only be that one, and in how many words.
fn clock(w: &[&str]) -> Option<(i32, bool, usize)> {
    match *w.first()? {
        "noon" => return Some((720, true, 1)),
        "midnight" => return Some((0, true, 1)),
        _ => {}
    }
    // "At ten to call mom" is not ten minutes to anything, and "at eight after 5 minutes" is eight.
    let hour = |i: usize| w.get(i).and_then(|x| figure(half(x).0)).is_some_and(|h| h.fract() == 0.0 && h < 24.0) && w.get(i + 1).is_none_or(|u| unit(u).is_none());
    let (shift, i) = beside(w).filter(|(_, i)| hour(*i)).unwrap_or((0, 0));
    let (digits, mut from) = half(w.get(i)?);
    let (h, m) = digits.split_once([':', '.']).unwrap_or((digits, "0"));
    let (h, mut m) = (figure(h).filter(|h| h.fract() == 0.0 && *h < 24.0)? as i32, m.parse::<i32>().ok().filter(|m| (0..60).contains(m))?);
    let mut used = i + 1;
    if i == 0 && from.is_none() && !digits.contains([':', '.']) {
        // "Six thirty" and "six oh five", but not "at six 10 minutes of music".
        let (at, least) = if matches!(w.get(1), Some(&"oh" | &"o")) { (2, 1) } else { (1, 10) };
        if let Some((n, k)) = minutes(w.get(at..).unwrap_or(&[])).filter(|(n, k)| *n >= least && w.get(at + k).is_none_or(|u| unit(u).is_none())) {
            (m, used) = (n, at + k);
        }
    }
    // The minutes of "ten past…" belong to an hour that was not said yet.
    if w.get(used) == Some(&"past") {
        return None;
    }
    used += usize::from(matches!(w.get(used), Some(&"o'clock" | &"oclock")));
    if from.is_none() {
        let (start, n) = match &w[used..] {
            ["am" | "a.m", ..] => (Some(0), 1),
            ["pm" | "p.m", ..] => (Some(720), 1),
            ["in", "the", p, ..] if *p != "night" && part(p).is_some() => (part(p), 3),
            // "Friday at 2 at night" is on that date already, "Friday at 12 at night" ends it.
            ["at", "night", ..] => (Some(if (1..5).contains(&h) { 0 } else { 1020 }), 2),
            _ => (None, 0),
        };
        (from, used) = (start, used + n);
    }
    let sure = from.is_some() || h > 12 || digits.starts_with('0');
    let h = match from {
        Some(start) if h <= 12 => within(h * 60, start),
        _ => h * 60,
    };
    let at = h + m + shift;
    Some((if at < 0 { at + 1440 } else { at }, sure, used))
}

// "Ten a.m.", "Friday", "tomorrow at 14:30": the day and the time as a calendar step has them, when nothing else is said and it can only be that one.
pub fn point(said: &str, now: i64) -> Option<String> {
    let said = said.to_lowercase();
    let mut w: Vec<&str> = said.split_whitespace().map(|x| x.trim_end_matches(['.', ',', '!'])).filter(|x| !x.is_empty()).collect();
    let today = local(now).wday;
    let ahead = |x: &str| match x {
        "today" => Some(0),
        "tomorrow" => Some(1),
        // On a Friday, "to Friday" may be today or in a week.
        _ => DAYS.iter().position(|d| *d == x).map(|d| (d as i32 - today).rem_euclid(7)).filter(|n| *n > 0),
    };
    let mut date = None;
    for last in [false, true] {
        let i = if last { w.len().checked_sub(1)? } else { 0 };
        if let Some(n) = w.get(i).and_then(|x| ahead(x)).filter(|_| date.is_none()) {
            date = Some(day(moment_of(local(now), n, 720).0));
            w.remove(i);
            let on = if last { w.len().checked_sub(1) } else { Some(0) };
            if let Some(i) = on.filter(|i| matches!(w.get(*i), Some(&"on" | &"at"))) {
                w.remove(i);
            }
        }
        if w.is_empty() {
            return date;
        }
    }
    w.retain(|x| *x != "at");
    let (minute, _, _) = clock(&w).filter(|(m, sure, used)| *sure && *used == w.len() && *m < 1440)?;
    let time = format!("{:02}:{:02}", minute / 60, minute % 60);
    Some(date.map_or(time.clone(), |d| format!("{d} {time}")))
}

// The moment that is named right at the start of these words, and how many of them name it.
fn moment(w: &[&str], now: i64) -> Option<(Value, usize)> {
    moment_from(w, now, DAYTIME)
}

fn moment_from(w: &[&str], now: i64, usual: i32) -> Option<(Value, usize)> {
    // The night of a day goes on after midnight, on the next date.
    let settled = |(minute, sure): (i32, bool), start: i32, days: u8| {
        let minute = match sure {
            true if minute + 1440 < start + 720 => minute + 1440,
            true => minute,
            false => within(minute, start),
        };
        if minute >= 1440 { (minute - 1440, (days << 1 | days >> 6) & ANY) } else { (minute, days) }
    };
    match w {
        ["in" | "after", r @ ..] => {
            let (secs, n) = span(r)?;
            return Some((json!({ "due": now + secs as i64 }), n + 1));
        }
        ["every" | "each", r @ ..] => {
            let (days, start, n) = match r {
                ["day", ..] => (ANY, None, 1),
                [p, ..] if part(p).is_some() => (ANY, part(p), 1),
                ["weekday" | "workday", ..] => (WORK, None, 1),
                ["weekend", ..] => (WEEKEND, None, 1),
                [d, p, ..] if weekday(d).is_some() && part(p).is_some() => (weekday(d)?, part(p), 2),
                [d, ..] if weekday(d).is_some() => (weekday(d)?, None, 1),
                _ => {
                    let (secs, n) = span(r).or_else(|| Some((unit(r.first()?)?, 1)))?;
                    let every = (secs as i64).max(10);
                    return Some((json!({ "due": now + every, "every": every }), n + 1));
                }
            };
            let (minute, sure, k) = clock(r.get(n..)?.strip_prefix(&["at"])?)?;
            let (minute, days) = settled((minute, sure), start.unwrap_or(usual), days);
            return Some((json!({ "due": next(minute, days, now), "days": days }), n + k + 2));
        }
        _ => {}
    }
    let (mut days, mut start, mut at, mut i) = (ANY, None, None, 0);
    loop {
        let r = &w[i..];
        i += match r {
            ["tomorrow", ..] => {
                days = 1 << ((local(now).wday + 1) % 7);
                1
            }
            ["today", ..] => 1,
            ["tonight", ..] => {
                start = part("night");
                1
            }
            ["this", "morning", ..] => 2,
            ["this", p, ..] if part(p).is_some() => {
                start = part(p);
                2
            }
            [p, ..] if days != ANY && part(p).is_some() => {
                start = part(p);
                1
            }
            ["on", d, ..] if weekday(d).is_some() => {
                days = weekday(d)?;
                2
            }
            ["at" | "around", r @ ..] if at.is_none() => {
                let (minute, sure, n) = clock(r)?;
                at = Some((minute, sure));
                n + 1
            }
            _ => break,
        };
    }
    let at = at?;
    let due = match start {
        // "At 8" is the first eight o'clock to come, unless another day was named.
        None if days == ANY && !at.1 => next(at.0 % 720, ANY, now).min(next(at.0 % 720 + 720, ANY, now)),
        _ => {
            let (minute, days) = settled(at, start.unwrap_or(usual), days);
            next(minute, days, now)
        }
    };
    Some((json!({ "due": due }), i))
}

fn clean(w: &str) -> String {
    w.replace('\u{2019}', "'").trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

fn told(t: &str) -> String {
    let t = t.trim_matches(|c: char| !c.is_alphanumeric() && !"\"'“”()$€#@".contains(c));
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

// A sentence in its words: as they were said, and in small letters without what is around them.
struct Said {
    toks: Vec<String>,
    low: Vec<String>,
}

impl Said {
    fn of(t: &str) -> Self {
        let mut t = t.to_string();
        for u in ["second", "minute", "hour"] {
            t = t.replace(&format!("-{u}"), &format!(" {u}"));
        }
        let toks: Vec<String> = t.split_whitespace().filter(|w| !clean(w).is_empty()).map(String::from).collect();
        Said { low: toks.iter().map(|w| clean(w)).collect(), toks }
    }

    fn low(&self) -> Vec<&str> {
        self.low.iter().map(String::as_str).collect()
    }

    fn from(&self, i: usize) -> String {
        told(&self.toks[i..].join(" "))
    }

    fn to(&self, i: usize) -> String {
        told(&self.toks[..i].join(" "))
    }

    // "The download" is a thing, "download it" something to do.
    fn verb(&self, i: usize) -> bool {
        i == 0 || !["a", "an", "the", "my"].contains(&self.low[i - 1].as_str())
    }

    // Where the words before end and what follows is something to do. A comma or a closing quote says it best.
    fn turns(&self, from: usize, most: usize, goes: impl Fn(usize) -> bool) -> Option<usize> {
        let last = self.toks.len().min(from + most + 1);
        let marked = |i: &usize| self.toks[i - 1].ends_with([',', '"', '”', ':', ';']);
        let goes = |i: &usize| self.verb(*i) && goes(*i);
        (from + 1..last).filter(marked).find(goes).or_else(|| (from + 1..last).find(goes))
    }
}

fn tells(w: &[&str]) -> Option<usize> {
    match w {
        ["tell" | "warn" | "notify" | "alert" | "remind", "me", ..] => Some(2),
        ["let", "me", "know", ..] => Some(3),
        _ => None,
    }
}

// What a reminder says: without "to", "that" or "about" in front.
fn reminds(said: &Said, i: usize) -> Option<String> {
    let i = i + usize::from(said.low.get(i).is_some_and(|w| ["to", "that", "about", "of"].contains(&w.as_str())));
    (i < said.toks.len()).then(|| said.from(i))
}

// "Set a reminder for 8 to call Mom" is "remind me at 8 to call Mom". The Reminders app itself is the AI's.
fn remind_me(said: &Said, now: i64) -> Option<Said> {
    let low = said.low();
    let i = low.iter().take(4).position(|w| *w == "reminder")?;
    let (verb, between) = low[..i].split_first()?;
    if !["make", "set", "create", "add", "give", "put", "leave"].contains(verb) || !between.iter().all(|w| ["me", "a", "another", "new"].contains(w)) || low.contains(&"reminders") {
        return None;
    }
    let i = i + 1 + if low[i + 1..].starts_with(&["for", "me"]) { 2 } else { 0 };
    let rest = low.get(i..)?;
    let lead: &[&str] = match rest {
        ["for", r @ ..] => [&[][..], &["at"], &["on"]].into_iter().find(|l| moment(&[l, r].concat(), now).is_some())?,
        _ => &[],
    };
    let i = i + usize::from(rest.first() == Some(&"for"));
    Some(Said::of(&format!("remind me {} {}", lead.join(" "), said.toks[i..].join(" "))))
}

fn event(w: &World, said: &Said, r: &[&str], at: usize) -> Option<Value> {
    let shown = |w: &[&str]| w.join(" ");
    let quoted = |from: usize, to: usize| told(&said.toks[at + from..at + to].join(" ")).trim_matches(['"', '“', '”', '\'']).to_string();
    let n = r.len();
    let end = n - [&["on", "the", "screen"][..], &["on", "my", "screen"], &["on", "screen"]].iter().find(|e| r.ends_with(e)).map_or(0, |e| e.len());
    let r = &r[..end];
    let found = |kind: &str, from: usize, to: usize| (from < to && to - from <= 6).then(|| json!({ "event": kind, "what": quoted(from, to) }));
    if n <= 7 && r.iter().any(|x| x.starts_with("download")) && r.last().is_some_and(|l| ["done", "finished", "complete", "completed", "ready", "finishes", "completes", "in", "over"].contains(l)) {
        return Some(json!({ "event": "download" }));
    }
    // "Claude is done", "it's finished", "the export finishes": some app is still at it.
    let over = ["done", "finished", "ready", "complete", "completed", "over"];
    let whose = match r {
        [x, l] if over.contains(l) => x.strip_suffix("'s").map(|x| vec![x]),
        [x @ .., "is" | "are", l] if over.contains(l) => Some(x.to_vec()),
        [x @ .., "finishes" | "completes"] => Some(x.to_vec()),
        _ => None,
    };
    if let Some(x) = whose {
        const HERE: [&str; 22] = ["it", "this", "that", "he", "she", "everything", "page", "answer", "export", "render", "upload", "build", "test", "tests", "install", "installation", "update", "import", "conversion", "recording", "copy", "scan"];
        let x = x.strip_prefix(&["the"]).or_else(|| x.strip_prefix(&["my"])).unwrap_or(&x).join(" ");
        let app = if HERE.contains(&x.as_str()) { Some(w.front().to_string()).filter(|f| !f.is_empty()) } else { quick::app(w, &x) }?;
        return Some(json!({ "event": "done", "what": app }));
    }
    if let Some(a) = by_ear(r) {
        return Some(a);
    }
    let word = |i: usize| i + match &r[i.min(r.len())..] {
        ["the", "word" | "words", ..] => 2,
        _ => 0,
    };
    match r {
        ["it" | "that" | "this", "no", "longer", "says" | "shows", ..] => return found("gone", word(4), end),
        ["it" | "that" | "this", "stops", "saying", ..] => return found("gone", word(3), end),
        ["it" | "that" | "this", "says", ..] => return found("shows", word(2), end),
        ["the" | "my", "screen" | "page" | "window", "says" | "shows", ..] => return found("shows", word(3), end),
        ["you" | "i", "see", "the", "word" | "words", ..] => return found("shows", 4, end),
        ["the", "word" | "words", ..] => {
            let comes = |all: &[&str]| all.iter().find_map(|e| shown(&r[2..]).strip_suffix(&format!(" {e}")).map(|x| 2 + x.split(' ').count()));
            if let Some(to) = comes(&["appears", "appear", "shows up", "show up", "comes up", "come up", "pops up", "is there"]) {
                return found("shows", 2, to);
            }
            return comes(&["disappears", "disappear", "goes away", "go away", "is gone", "are gone"]).and_then(|to| found("gone", 2, to));
        }
        _ => {}
    }
    let ends = |all: &[&str]| all.iter().find_map(|e| shown(r).strip_suffix(&format!(" {e}")).map(|x| x.to_string())).and_then(|x| quick::app(w, x.strip_prefix("the ").unwrap_or(&x)));
    if let Some(app) = ends(&["closes", "quits", "is closed", "crashes", "stops running", "is not running"]) {
        return Some(json!({ "event": "closes", "what": app }));
    }
    ends(&["opens", "starts", "launches", "is open", "is running"]).map(|app| json!({ "event": "opens", "what": app }))
}

// "I snap my fingers", "I say the word next", "it's quiet". What only the camera can see is not for here.
fn by_ear(r: &[&str]) -> Option<Value> {
    match r {
        ["i" | "somebody" | "someone" | "anybody" | "anyone" | "you", "say" | "says" | "hear", rest @ ..] => {
            let rest = rest.strip_prefix(&["me", "say"]).unwrap_or(rest);
            let rest = rest.strip_prefix(&["the", "word"]).or_else(|| rest.strip_prefix(&["the", "words"])).unwrap_or(rest);
            if r[1] == "hear" && let Some(s) = noise::sound(&rest.join(" ")) {
                return Some(json!({ "event": "sound", "what": s }));
            }
            (r[0] != "you" || r[2..].starts_with(&["me", "say"]) || r[2..].starts_with(&["the", "word"])).then_some(())?;
            (1..=5).contains(&rest.len()).then(|| json!({ "event": "word", "what": rest.join(" ") }))
        }
        ["it's" | "it", "quiet" | "silent"] | ["it's" | "it", "is" | "gets" | "goes" | "becomes", "quiet" | "silent"] => Some(json!({ "event": "quiet", "what": QUIET.to_string() })),
        [who @ .., does, "my", "fingers" | "hands"] | [who @ .., does, "on", "the", "door" | "table" | "desk"] | [who @ .., does] if !who.is_empty() && who.len() <= 3 => {
            const HEARD: [&str; 24] = ["snap", "clap", "whistle", "cough", "sneeze", "knock", "knocks", "claps", "snaps", "whistles", "rings", "ring", "barks", "bark", "meows", "cries", "crying", "goes", "coughs", "sneezes", "laughs", "beeps", "knocking", "ringing"];
            (HEARD.contains(does) && !who.contains(&"camera")).then_some(())?;
            let said = if ["i", "someone", "somebody", "anyone", "it"].contains(&who[0]) { does.to_string() } else { format!("{} {does}", who.iter().skip_while(|w| ["the", "my", "a"].contains(w)).copied().collect::<Vec<_>>().join(" ")) };
            noise::sound(&said).map(|s| json!({ "event": "sound", "what": s }))
        }
        _ => None,
    }
}

// So many seconds without a sound are quiet, when they did not say how many.
const QUIET: u64 = 5;

// "…until five", "…for an hour" and "…three times" at the end: when what comes back stops, and how many words are left.
fn ending(low: &[&str], now: i64) -> Option<(Value, usize)> {
    let n = low.len();
    if let Some(i) = low.iter().rposition(|w| ["until", "till"].contains(w)).filter(|i| *i > 2) {
        let (when, k) = moment(&[&["at"], &low[i + 1..]].concat(), now)?;
        return (k == n - i).then(|| (json!({ "until": when["due"] }), i));
    }
    if let Some(i) = low.iter().rposition(|w| *w == "for").filter(|i| *i > 2)
        && let Some((secs, k)) = span(&low[i + 1..])
        && i + 1 + k == n
    {
        return Some((json!({ "until": now + secs as i64 }), i));
    }
    match low {
        [.., "twice"] => Some((json!({ "times": 2 }), n - 1)),
        [.., t, "times"] => figure(t).filter(|t| *t >= 1.0).map(|t| (json!({ "times": t as i64 }), n - 2)),
        _ => None,
    }
}

fn with(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}

type Order = (&'static str, Value);

// "What reminders do I have?" and "Cancel the timer."
fn about_them(low: &[&str]) -> Option<Order> {
    let w: Vec<&str> = low.iter().copied().filter(|x| !["the", "my", "a", "me", "of", "that", "this", "those", "all", "all's"].contains(x)).collect();
    const THINGS: [&str; 6] = ["reminder", "reminders", "timer", "timers", "alarm", "alarms"];
    match w.as_slice() {
        ["what", t, "do", "i", "have"] | ["show" | "list", t] | ["what", "are", t] | ["which", t, "do", "i", "have"] if THINGS.contains(t) => Some(("later", json!({ "do": "list" }))),
        ["what's" | "what", "is", "planned" | "scheduled"] | ["what's", "planned" | "scheduled"] | ["what", "did" | "have", "i", "schedule" | "plan" | "scheduled" | "planned"] => Some(("later", json!({ "do": "list" }))),
        ["what", "commands", "do", "i", "have"] | ["show" | "list", "commands"] | ["what", "are", "commands"] => Some(("command", json!({ "do": "list" }))),
        ["cancel" | "delete" | "remove" | "stop" | "clear" | "drop", t] | ["turn", "off", t] | ["turn", t, "off"] if THINGS.contains(t) => {
            let all = t.ends_with('s') || low.contains(&"all");
            Some(("later", json!({ "do": "cancel", "which": if all { format!("{}s", t.trim_end_matches('s')) } else { t.to_string() } })))
        }
        ["forget" | "delete" | "remove", "command", name @ ..] | ["forget" | "delete" | "remove", name @ .., "command"] if !name.is_empty() => {
            let name: Vec<&str> = name.iter().copied().skip_while(|x| ["called", "named"].contains(x)).collect();
            Some(("command", json!({ "do": "forget", "name": name.join(" ") })))
        }
        _ => None,
    }
}

fn timer(low: &[&str], now: i64) -> Option<Order> {
    let lead = match low {
        ["set" | "start" | "make" | "put" | "give", "me", ..] => 2,
        ["set" | "start" | "make" | "put" | "give", ..] => 1,
        _ => 0,
    };
    let r = low[lead..].strip_prefix(&["a"]).or_else(|| low[lead..].strip_prefix(&["an"])).unwrap_or(&low[lead..]);
    let all = |x: Option<(f64, usize)>, n: usize| x.filter(|(_, k)| *k == n).map(|x| x.0 as i64).filter(|s| *s > 0);
    let secs = match r {
        ["timer", "for" | "of", r @ ..] => all(span(r), r.len()),
        [r @ .., "timer"] => all(span(r), r.len()),
        _ => None,
    };
    if let Some(s) = secs {
        return Some(("later", json!({ "kind": "timer", "tell": true, "say": "Time's up", "due": now + s })));
    }
    let at = match r {
        ["alarm", "for", r @ ..] if r.first() != Some(&"tomorrow") => [&["at"], r].concat(),
        ["alarm", "for", r @ ..] | ["alarm", r @ ..] | ["wake", "me", "up", r @ ..] | ["wake", "me", r @ ..] => r.to_vec(),
        _ => return None,
    };
    let (when, _) = moment_from(&at, now, WAKING).filter(|(_, n)| *n == at.len())?;
    let say = if r[0] == "wake" { "Wake up" } else { "Your alarm" };
    Some(("later", with(json!({ "kind": "alarm", "tell": true, "say": say }), when)))
}

// Whether a sentence may be about another moment at all, found out quickly.
pub fn may(said: &str) -> bool {
    const ABOUT: [&str; 18] = ["count", "remind", "reminder", "reminders", "timer", "timers", "alarm", "alarms", "wake", "whenever", "command", "commands", "planned", "scheduled", "schedule", "tomorrow", "every", "each"];
    let said = Said::of(quick::polite(said));
    let low = said.low();
    let begins = match low.as_slice() {
        ["when" | "if", ..] => !words::question(&said.from(0)),
        ["once", ..] | ["as", "soon", ..] => true,
        [_, "me", "when" | "once" | "if" | "as", ..] | ["let", "me", "know", ..] => true,
        _ => false,
    };
    begins || low.iter().any(|w| ABOUT.contains(w)) || (0..low.len()).any(|i| moment(&low[i..], 0).is_some())
}

// The order in a sentence, when all of it is clear: what to do, when, and until when.
pub fn understood(w: &World, said: &str, now: i64) -> Option<Order> {
    let all = Said::of(quick::polite(said.trim().trim_end_matches(['.', '!', '?', ',', ';'])));
    // "…, and the next time close it again": the AI writes out what each turn is.
    if all.low().windows(3).skip(1).any(|w| matches!(w, ["the", "next" | "second" | "other", "time"])) {
        return None;
    }
    if let Some((end, i)) = ending(&all.low(), now)
        && let Some(("later", a)) = understood_once(w, &all.toks[..i].join(" "), now)
        && (a["every"].is_i64() || a["again"] == true)
        // "Every hour play music for ten minutes" is about the music, and "press space three times" about the pressing.
        && a["every"].as_i64().zip(end["until"].as_i64().filter(|_| all.low[i] == "for")).is_none_or(|(every, until)| until - now >= 2 * every)
        && (end["times"].is_null() || a["tell"] == true)
    {
        return Some(("later", with(a, end)));
    }
    understood_once(w, said, now)
}

// "Count how often I say like."
fn tally(low: &[&str]) -> Option<Order> {
    let what = match low {
        ["count" | "track", "how", "often" | "many", rest @ ..] => {
            let rest = rest.strip_prefix(&["times"]).unwrap_or(rest);
            match rest {
                ["i", "say", w @ ..] => by_ear(&[&["i", "say"], w].concat()),
                w => by_ear(w).filter(|a| a["event"] == "sound"),
            }
        }
        ["count", "my", w] => Some(json!({ "event": "word", "what": w.trim_end_matches("'s").trim_end_matches('s') })),
        _ => None,
    }?;
    Some(("later", with(json!({ "kind": "tally", "say": "", "again": true }), what)))
}

fn understood_once(w: &World, said: &str, now: i64) -> Option<Order> {
    let said = Said::of(quick::polite(said.trim().trim_end_matches(['.', '!', '?', ',', ';'])));
    let said = remind_me(&said, now).unwrap_or(said);
    let low = said.low();
    let n = low.len();
    if !(2..=60).contains(&n) {
        return None;
    }
    if let Some(o) = about_them(&low).or_else(|| timer(&low, now)).or_else(|| tally(&low)) {
        return Some(o);
    }
    let whole = |i: usize| i < n && (words::order(&said.from(i)) || quick::steps(w, &said.from(i)).is_some());
    let does = |i: usize| whole(i) || tells(&low[i..]).is_some();
    // "When I say game time, open Roblox."
    if let ["when" | "whenever" | "if", "i", "say", w @ ..] = low.as_slice()
        && !matches!(w, ["the", "word" | "words", ..])
    {
        let i = said.turns(3, 6, |i| whole(i) || low[i] == "remind")?;
        let name = low[3..i].join(" ");
        return Some(("command", json!({ "do": "save", "name": name, "say": said.from(i) })));
    }
    let lead = match low.as_slice() {
        ["when" | "once" | "if" | "whenever", ..] => Some(1),
        ["as", "soon", "as", ..] | ["every" | "any" | "each", "time", ..] => Some(low.iter().take_while(|x| ["as", "soon", "every", "any", "each", "time"].contains(x)).count()),
        _ => None,
    };
    if let Some(from) = lead {
        let i = said.turns(from, 9, does)?;
        let happens = event(w, &said, &low[from..i], from)?;
        let again = ["whenever", "every", "any", "each"].contains(&low[0]);
        // "When I clap" is about every clap, "once I clap" about the first.
        let again = again || ["sound", "word"].contains(&happens["event"].as_str().unwrap_or("")) && ["when", "if"].contains(&low[0]);
        let again = json!({ "again": again });
        let a = match tells(&low[i..]) {
            Some(k) => json!({ "kind": "reminder", "tell": true, "say": reminds(&said, i + k).unwrap_or_default() }),
            None => json!({ "say": said.from(i) }),
        };
        return Some(("later", with(with(a, happens), again)));
    }
    if let Some(k) = tells(&low) {
        // "Tell me when it says Done."
        if let Some(from) = match &low[k..] {
            ["when" | "once" | "if" | "whenever", ..] => Some(k + 1),
            ["as", "soon", "as", ..] => Some(k + 3),
            ["every" | "any" | "each", "time", ..] => Some(k + 2),
            _ => None,
        } {
            let happens = event(w, &said, &low[from..], from)?;
            let again = ["whenever", "every", "any", "each"].contains(&low[k]);
            return Some(("later", with(json!({ "kind": "reminder", "tell": true, "say": "", "again": again }), happens)));
        }
        if low[0] != "remind" {
            return None;
        }
        let (when, say) = match moment(&low[k..], now) {
            Some((when, m)) => (when, reminds(&said, k + m)?),
            None => {
                let (i, when) = (k + 1..n).find_map(|i| Some((i, moment(&low[i..], now).filter(|(_, m)| i + m == n)?.0)))?;
                let cut = Said { toks: said.toks[..i].to_vec(), low: said.low[..i].to_vec() };
                (when, reminds(&cut, k)?)
            }
        };
        // Days ahead belongs in the Reminders app, which is on their phone too.
        let near = when.get("every").is_some() || when.get("days").is_some() || when["due"].as_i64().is_some_and(|d| d - now <= DAY);
        return near.then(|| ("later", with(json!({ "kind": "reminder", "tell": true, "say": say }), when)));
    }
    if let Some((when, m)) = moment(&low, now) {
        if m >= n {
            return None;
        }
        return match tells(&low[m..]) {
            Some(k) => Some(("later", with(json!({ "kind": "reminder", "tell": true, "say": reminds(&said, m + k)? }), when))),
            None => words::order(&said.from(m)).then(|| ("later", with(json!({ "say": said.from(m) }), when))),
        };
    }
    // "Text Tom I'll be there in ten minutes" is one order for now: at the end a moment counts only behind something Dive does by itself.
    let (i, when) = (1..n).find_map(|i| Some((i, moment(&low[i..], now).filter(|(_, m)| i + m == n)?.0)))?;
    let now_and_here = |q: &Quick| matches!(q, Quick::Search { .. } | Quick::Press(_) | Quick::Show(_) | Quick::Plan(_) | Quick::Event { .. });
    let clear = quick::steps(w, &said.to(i)).is_some_and(|s| !s.iter().any(now_and_here));
    clear.then(|| ("later", with(json!({ "say": said.to(i) }), when)))
}

// "In ten minutes…" and "when I say game time…": what is to be done then still has to come.
pub fn open_ended(said: &str) -> bool {
    let said = Said::of(quick::polite(said));
    let low = said.low();
    let more = |from: usize| !(from..low.len()).any(|i| said.verb(i) && words::order(&said.from(i)) || tells(&low[i..]).is_some());
    match low.as_slice() {
        ["when" | "whenever", "i", "say", ..] => more(3),
        ["when", ..] => !words::question(&said.from(0)) && more(1),
        _ => moment(&low, now()).is_some_and(|(_, n)| n == low.len()),
    }
}

fn file() -> PathBuf {
    if cfg!(test) { std::env::temp_dir().join(format!("dive-later-{}.json", std::process::id())) } else { own_dir().join("later.json") }
}

static KEPT: Mutex<Option<Value>> = Mutex::new(None);

// What waits, the user's own commands and their window layouts, in one file.
pub fn keep<T>(f: impl FnOnce(&mut Value) -> T) -> T {
    let mut kept = lock(&KEPT);
    let v = kept.get_or_insert_with(|| std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).filter(Value::is_object).unwrap_or_else(|| json!({})));
    let before = v.to_string();
    let r = f(v);
    let after = v.to_string();
    if after != before {
        let (path, new) = (file(), file().with_extension("new"));
        // Never half a file, also when the Mac goes down halfway.
        let _ = std::fs::write(&new, after).and_then(|()| std::fs::rename(&new, path));
    }
    r
}

// Whether what is kept is on the disk too.
pub fn saved() -> bool {
    lock(&KEPT).as_ref().is_none_or(|v| std::fs::read_to_string(file()).is_ok_and(|s| serde_json::from_str::<Value>(&s).is_ok_and(|s| s == *v)))
}

pub fn listed<'a>(v: &'a mut Value, key: &str) -> &'a mut Vec<Value> {
    if !v[key].is_array() {
        v[key] = json!([]);
    }
    v[key].as_array_mut().unwrap()
}

// The user's window layouts. The one saved or used last is the one they mean without a name.
pub fn layout(sh: &Shared, a: &Value) -> Result<String, String> {
    let name = words::plain(a["name"].as_str().unwrap_or(""));
    let at = |all: &[Value]| if name.is_empty() { all.len().checked_sub(1) } else { all.iter().position(|l| l["name"] == json!(name)) };
    let named = |l: &Value| l["name"].as_str().filter(|n| !n.is_empty()).map_or("without a name".into(), |n| format!("\"{n}\""));
    let none = |all: &[Value]| format!("There is no such layout. Saved: {}", if all.is_empty() { "none".into() } else { all.iter().map(named).collect::<Vec<_>>().join(", ") });
    match a["do"].as_str().unwrap_or("restore") {
        "save" => {
            let windows = if mcp::dry() { vec![json!({ "app": "Notes", "at": [0, 0, 500, 500] })] } else { crate::ax::layout() };
            if windows.is_empty() {
                return Err("There are no windows to remember".into());
            }
            let n = windows.len();
            keep(|v| {
                let all = listed(v, "layouts");
                all.retain(|l| l["name"] != json!(name));
                all.push(json!({ "name": name, "windows": windows }));
            });
            Ok(format!("Windows remembered: {n}"))
        }
        "restore" => {
            let l = keep(|v| {
                let all = listed(v, "layouts");
                let i = at(all).ok_or_else(|| none(all))?;
                let l = all.remove(i);
                all.push(l.clone());
                Ok::<_, String>(l)
            })?;
            let windows = l["windows"].as_array().cloned().unwrap_or_default();
            let halts = sh.halts.load(SeqCst);
            let (n, missing) = if mcp::dry() { (windows.len(), Vec::new()) } else { crate::ax::arrange(&windows, &|| sh.halts.load(SeqCst) != halts) };
            let missing = if missing.is_empty() { String::new() } else { format!(". No window for {}", missing.join(", ")) };
            if n == 0 { Err(format!("No window could be put back{missing}")) } else { Ok(format!("Windows put back: {n}{missing}")) }
        }
        "forget" => keep(|v| {
            let all = listed(v, "layouts");
            let i = at(all).ok_or_else(|| none(all))?;
            Ok(format!("Forgot the layout {}", named(&all.remove(i))))
        }),
        "list" => Ok(keep(|v| none(listed(v, "layouts")).replace("There is no such layout. ", ""))),
        other => Err(format!("Unknown: {other}. Use save, restore, forget or list")),
    }
}

fn when(i: &Value) -> String {
    let (due, what) = (i["due"].as_i64().unwrap_or(0), i["what"].as_str().unwrap_or(""));
    if let Some(every) = i["every"].as_i64() {
        return match every {
            3600 => "Every hour".into(),
            60 => "Every minute".into(),
            s if s % 3600 == 0 => format!("Every {} hours", s / 3600),
            s if s % 60 == 0 => format!("Every {} minutes", s / 60),
            s => format!("Every {s} seconds"),
        };
    }
    if let Some(days) = i["days"].as_u64() {
        let which = match days as u8 {
            ANY => "day".into(),
            WORK => "weekday".into(),
            WEEKEND => "weekend".into(),
            d => DAYS.iter().enumerate().filter(|(n, _)| d >> n & 1 == 1).map(|(_, d)| told(d)).collect::<Vec<_>>().join(" and "),
        };
        return format!("Every {which} at {}", hhmm(due));
    }
    let once = if i["again"] == true { "Whenever" } else { "When" };
    match i["event"].as_str() {
        Some("shows") => format!("{once} it says \"{what}\""),
        Some("gone") => format!("{once} it no longer says \"{what}\""),
        Some("download") => format!("{once} a download is done"),
        Some("done") => format!("{once} {} is done", told(what)),
        Some("sound") => format!("{once} I hear {}", what.replace('_', " ")),
        Some("word") => format!("{once} you say \"{what}\""),
        Some("quiet") => format!("{once} it is quiet for {what} seconds"),
        Some(does) => format!("{once} {} {does}", told(what)),
        None if due > tonight(now()) => format!("{} at {}", told(DAYS[local(due).wday as usize % 7]), hhmm(due)),
        None => format!("At {}", hhmm(due)),
    }
}

fn line(i: &Value) -> String {
    let say = i["say"].as_str().unwrap_or("");
    let say = if i["kind"] == "tally" { "count it" } else if i["tell"] == true && say.is_empty() { "tell you" } else { say };
    let turns: String = i["turns"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|t| format!(", then {}", one_line(t, 60))).collect();
    let end = i["until"].as_i64().map(|u| format!(", until {}", hhmm(u))).or_else(|| i["times"].as_i64().map(|n| format!(", {n} times"))).unwrap_or_default();
    format!("{}{end}: {}{turns}", when(i), one_line(say, 60))
}

// When it is due, from what the AI gives: `in`, `at` with `date` or `days`, or `every`.
fn set(a: &Value, now: i64) -> Result<Value, String> {
    if let Some(secs) = a["in"].as_f64().filter(|s| *s > 0.0) {
        return Ok(json!({ "due": now + secs as i64 }));
    }
    let at = match a["at"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => Some(t.split_once(':').and_then(|(h, m)| Some((h.parse::<i32>().ok().filter(|h| (0..24).contains(h))?, m.parse::<i32>().ok().filter(|m| (0..60).contains(m))?))).map(|(h, m)| h * 60 + m).ok_or("Give at as HH:MM on a 24-hour clock")?),
        None => None,
    };
    let days = a["days"].as_array().into_iter().flatten().filter_map(Value::as_str).try_fold(0u8, |all, d| {
        let d = d.to_lowercase();
        Some(all | match d.as_str() {
            "day" => ANY,
            "weekday" => WORK,
            "weekend" => WEEKEND,
            d => weekday(d)?,
        })
    });
    let days = days.ok_or("Give days as names of weekdays, or day, weekday or weekend")?;
    match (at, a["every"].as_f64()) {
        (Some(minute), _) if days > 0 => Ok(json!({ "due": next(minute, days, now), "days": days })),
        (Some(minute), _) => {
            let Some(date) = a["date"].as_str().filter(|d| !d.is_empty()) else { return Ok(json!({ "due": next(minute, ANY, now) })) };
            let d: Vec<i32> = date.split('-').filter_map(|p| p.parse().ok()).collect();
            let [y, m, d] = d[..] else { return Err("Give date as YYYY-MM-DD".into()) };
            let due = moment_of(Tm { year: y - 1900, mon: m - 1, mday: d, ..local(now) }, 0, minute).0;
            if due > now { Ok(json!({ "due": due })) } else { Err("That moment has passed already".into()) }
        }
        (None, Some(every)) if every > 0.0 => {
            let every = (every as i64).max(10);
            Ok(json!({ "due": now + every, "every": every }))
        }
        _ if ["shows", "gone", "download", "done", "opens", "closes", "sound", "word", "quiet"].contains(&a["event"].as_str().unwrap_or("")) => Ok(json!({})),
        _ => Err("Say when: in, at, every, or event".into()),
    }
}

// Words the AI wrote get no more leave than the user gave: what they would send, pay or delete later has to be ordered now.
pub fn leave(sh: &Shared, say: &str) -> Result<(), String> {
    gate::wants(say).into_iter().try_for_each(|(k, mail)| hand::ordered(sh, Ok(Some((k, format!("the order \"{}\"", one_line(say, 80))))), mail))
}

// `own` is true when these are the user's own words, understood without the AI.
pub fn order(sh: &Shared, a: &Value, own: bool) -> Result<String, String> {
    match a["do"].as_str().unwrap_or("add") {
        "list" => {
            let mut all: Vec<Value> = keep(|v| listed(v, "wait").clone());
            all.sort_by_key(|i| i["due"].as_i64().unwrap_or(i64::MAX));
            let lines: Vec<String> = all.iter().map(line).collect();
            if own {
                paint::note(sh, "planned", "Planned", &lines, Some(20.0));
            }
            Ok(if lines.is_empty() { "Nothing is planned".into() } else { format!("Planned:\n{}", lines.join("\n")) })
        }
        "cancel" => {
            let which = a["which"].as_str().map(str::to_lowercase).unwrap_or_default();
            let kind = which.trim_end_matches('s').to_string();
            let gone: Vec<Value> = keep(|v| {
                let all = listed(v, "wait");
                let hit = |i: &Value| match which.as_str() {
                    "" | "last" | "all" => true,
                    _ => i["kind"] == json!(kind) || line(i).to_lowercase().contains(&which),
                };
                let many = which == "all" || which.ends_with('s') && ["timer", "alarm", "reminder"].contains(&kind.as_str());
                let last = all.iter().rposition(hit);
                let mut n = 0;
                all.extract_if(.., |i| {
                    n += 1;
                    if many { hit(i) } else { Some(n - 1) == last }
                })
                .collect()
            });
            if gone.is_empty() {
                return Err(format!("Dive has no such thing waiting{}", if which.is_empty() { String::new() } else { format!(": {which}") }));
            }
            gone.iter().for_each(|i| unpin(sh, i));
            Ok(format!("Cancelled: {}", gone.iter().map(line).collect::<Vec<_>>().join("; ")))
        }
        "add" => {
            let say = a["say"].as_str().map(str::trim).unwrap_or("");
            let (tell, happens) = (a["tell"] == true, a["event"].is_string());
            let tally = a["kind"] == "tally" && ["sound", "word"].contains(&a["event"].as_str().unwrap_or(""));
            let turns: Vec<&str> = a["turns"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).collect();
            let all = turns.join(", then ");
            let say = if say.is_empty() { all.as_str() } else { say };
            if say.is_empty() && !(tell && happens || tally) || say.chars().count() > 600 || turns.len() > 10 || turns.iter().any(|t| t.chars().count() > 600) {
                return Err("Give say: what to do or to tell then".into());
            }
            if ["shows", "gone", "done", "opens", "closes", "sound", "word"].contains(&a["event"].as_str().unwrap_or("")) && a["what"].as_str().is_none_or(|w| w.trim().is_empty()) {
                return Err("Give what: the words on the screen, or the app".into());
            }
            if !own && !tell {
                leave(sh, say)?;
                turns.iter().try_for_each(|t| leave(sh, t))?;
            }
            let mut due = if own && (a["due"].is_i64() || happens) { a.clone() } else { with(a.clone(), set(a, now())?) };
            if a["event"] == "sound" && let Some(what) = a["what"].as_str() {
                due["what"] = json!(noise::sound(what).ok_or(format!("Dive cannot tell that sound: {what}. It knows ones like snap, clap, whistle, knock, doorbell, phone, dog bark, baby crying, cough, alarm clock and siren"))?);
            }
            if a["event"] == "quiet" {
                due["what"] = json!(what_quiet(a).to_string());
            }
            if let Some(t) = a["until"].as_str().filter(|t| !t.is_empty()) {
                due["until"] = set(&json!({ "at": t, "date": a["date"] }), now())?["due"].clone();
            }
            if !turns.is_empty() || tally {
                due["again"] = json!(happens);
            }
            if !turns.is_empty() {
                due["turns"] = json!(turns);
            }
            let mut item = json!({ "id": crate::engine::now(), "set": now(), "say": say, "tell": tell });
            for k in ["kind", "due", "every", "days", "event", "what", "again", "turns", "times", "until"] {
                if !due[k].is_null() {
                    item[k] = due[k].clone();
                }
            }
            if tell && item["kind"].is_null() {
                item["kind"] = json!("reminder");
            }
            let full = keep(|v| {
                let all = listed(v, "wait");
                if all.len() < MOST {
                    all.push(item.clone());
                }
                all.len() >= MOST
            });
            if full {
                return Err(format!("There are {MOST} things waiting already; cancel some first"));
            }
            if item["kind"] == "timer" {
                countdown(sh, &item);
            }
            if tally {
                counted(sh, &item);
            }
            Ok(format!("Planned: {}", line(&item)))
        }
        other => Err(format!("Unknown: {other}. Use add, list or cancel")),
    }
}

// The few words that tell the user it was understood.
pub fn heard(tool: &str, a: &Value) -> String {
    match (tool, a["do"].as_str().unwrap_or("add")) {
        ("command", "save") => format!("Saved: say \"{}\".", a["name"].as_str().unwrap_or("")),
        ("command", "forget") => "Forgotten.".into(),
        ("later", "cancel") => "Cancelled.".into(),
        ("later", "add") if a["kind"] != "timer" => format!("{}.", when(a)),
        _ => String::new(),
    }
}

// The user's own words for an order.
pub fn command(sh: &Shared, a: &Value, own: bool) -> Result<String, String> {
    let name = words::plain(a["name"].as_str().unwrap_or(""));
    match a["do"].as_str().unwrap_or("save") {
        "list" => {
            let all: Vec<String> = keep(|v| v["own"].as_object().into_iter().flatten().map(|(k, say)| format!("\"{k}\": {}", say.as_str().unwrap_or(""))).collect());
            if own {
                paint::note(sh, "commands", "Your commands", &all, Some(20.0));
            }
            Ok(if all.is_empty() { "The user has no commands of their own yet".into() } else { all.join("\n") })
        }
        "forget" => {
            let key = keep(|v| v["own"].as_object_mut().and_then(|all| {
                let key = all.keys().find(|k| mac::norm(k) == mac::norm(&name))?.clone();
                all.remove(&key).map(|_| key)
            }));
            key.map(|k| format!("Forgot the command \"{k}\"")).ok_or(format!("There is no command \"{name}\""))
        }
        "save" => {
            let say = a["say"].as_str().map(str::trim).unwrap_or("");
            if name.is_empty() || name.split(' ').count() > 6 || say.is_empty() || say.chars().count() > if own { 1200 } else { 600 } {
                return Err("Give name, at most six words, and say: what to do then".into());
            }
            // Those words mean something by themselves, and must go on meaning only that.
            if reserved(&name) {
                return Err(format!("\"{name}\" already means something to Dive. Pick other words"));
            }
            if !own {
                leave(sh, say)?;
            }
            keep(|v| {
                if !v["own"].is_object() {
                    v["own"] = json!({});
                }
                v["own"][&name] = json!(say);
            });
            Ok(format!("From now on \"{name}\" means: {say}"))
        }
        other => Err(format!("Unknown: {other}. Use save, forget or list")),
    }
}

fn reserved(name: &str) -> bool {
    const TAKEN: [&str; 13] = ["no", "nope", "do it", "correct", "exactly", "sure", "please", "cancel", "stop", "never mind", "yep", "yup", "enough"];
    TAKEN.contains(&name) || words::after_stop(name).is_some() || words::nothing(name) || words::goes_on(name) || words::waits(name) || gate::weighs(name) || words::question(name)
}

// What the user's own command stands for, if that is all they said.
pub fn meant(said: &str) -> Option<String> {
    let said = mac::norm(quick::polite(said));
    keep(|v| v["own"].as_object()?.iter().find(|(k, _)| mac::norm(k) == said)?.1.as_str().map(String::from))
}

fn just_set(i: &Value) -> bool {
    now() - i["set"].as_i64().unwrap_or(0) < TAKES_BACK
}

// "Never mind", right after something was planned, is about that.
pub fn undoes(said: &str) -> bool {
    ["cancel", "cancel that", "cancel it", "never mind", "nevermind", "forget it", "forget that"].contains(&words::plain(quick::polite(said)).as_str()) && keep(|v| listed(v, "wait").last().is_some_and(just_set))
}

pub fn undone(sh: &Shared, said: &str) -> Option<String> {
    let i = undoes(said).then(|| keep(|v| listed(v, "wait").pop_if(|i| just_set(i)))).flatten()?;
    unpin(sh, &i);
    Some(format!("Cancelled: {}", line(&i)))
}

// What waits, the user's own commands and what Dive knows about them, for `put_back`.
pub fn kept() -> [Value; 3] {
    keep(|v| [json!(listed(v, "wait")), json!(listed(v, "facts")), v["own"].clone()])
}

// What changed between these two was for half a sentence, so it goes back to how it was. False if nothing changed.
pub fn put_back(sh: &Shared, was: &[Value; 3], then: &[Value; 3]) -> bool {
    let missing = |i: &Value, from: &Value| from.as_array().is_some_and(|all| all.iter().all(|x| x["id"] != i["id"]));
    let late = now();
    let (gone, back) = keep(|v| {
        for (k, i) in [("facts", 1), ("own", 2)] {
            if was[i] != then[i] {
                v[k] = was[i].clone();
            }
        }
        let all = listed(v, "wait");
        let gone: Vec<Value> = all.extract_if(.., |i| missing(i, &was[0]) && !missing(i, &then[0])).collect();
        // What came due meanwhile is not missing: it was done.
        let back: Vec<Value> = was[0].as_array().into_iter().flatten().filter(|i| missing(i, &then[0]) && i["due"].as_i64().is_none_or(|d| d > late)).cloned().collect();
        all.extend(back.iter().cloned());
        all.sort_by_key(|i| i["id"].as_u64());
        (gone, back)
    });
    gone.iter().for_each(|i| unpin(sh, i));
    back.iter().filter(|i| i["kind"] == "timer").for_each(|i| countdown(sh, i));
    if was[1] != then[1] {
        crate::memory::tell(sh);
    }
    !gone.is_empty() || !back.is_empty() || was[1..] != then[1..]
}

// "Don't send it" also counts for what was still to be sent later.
pub fn forbidden(sh: &Shared, said: &str) -> bool {
    if !gate::forbids(said) {
        return false;
    }
    let gone: Vec<Value> = keep(|v| listed(v, "wait").extract_if(.., |i| i["tell"] != true && gate::against(said, i["say"].as_str().unwrap_or(""))).collect());
    for i in &gone {
        sh.log(format!("Taken off, since you said \"{}\": {}", one_line(said, 80), line(i)));
        sh.send(json!({ "t": "said", "text": format!("Cancelled. {}", line(i)), "at": crate::engine::now(), "cut": false }));
    }
    !gone.is_empty()
}

fn pin(i: &Value) -> String {
    format!("{} {}", i["kind"].as_str().unwrap_or("reminder"), i["id"].as_u64().unwrap_or(0) % 10_000_000)
}

fn unpin(sh: &Shared, i: &Value) {
    let _ = paint::erase(sh, &pin(i));
}

fn countdown(sh: &Shared, i: &Value) {
    let end = i["due"].as_i64().unwrap_or(0) * 1000;
    let left = format!(
        "<b id=\"t\" style=\"font-size:30px;font-variant-numeric:tabular-nums\"></b><script>const f=()=>{{const s=Math.max(0,Math.round(({end}-Date.now())/1000)),p=n=>String(n).padStart(2,'0');t.textContent=(s>=3600?Math.floor(s/3600)+':'+p(Math.floor(s/60)%60):Math.floor(s/60))+':'+p(s%60)}};f();setInterval(f,250)</script>"
    );
    paint::panel(sh, &pin(i), "Timer", &left, 1, None);
}

fn what_quiet(a: &Value) -> u64 {
    a["what"].as_str().and_then(|w| w.parse().ok()).or(a["what"].as_u64()).unwrap_or(QUIET).clamp(2, 3600)
}

fn counted(sh: &Shared, i: &Value) {
    let what = i["what"].as_str().unwrap_or("").replace('_', " ");
    let n = i["n"].as_u64().unwrap_or(0);
    paint::panel(sh, &pin(i), &format!("\"{what}\""), &format!("<b style=\"font-size:30px;font-variant-numeric:tabular-nums\">{n}</b>"), 1, None);
}

// What is to be done this time, once the item is set to its next round or taken off when this was the last.
fn round(all: &mut Vec<Value>, at: usize, again: bool) -> Value {
    let mut now_on = all[at].clone();
    let i = &mut all[at];
    let turns: Vec<Value> = i["turns"].as_array().cloned().unwrap_or_default();
    let turn = i["turn"].as_u64().unwrap_or(0) as usize;
    if !turns.is_empty() {
        if turn > 0 {
            now_on["say"] = turns[turn - 1].clone();
        }
        i["turn"] = json!((turn + 1) % (turns.len() + 1));
    }
    let left = i["times"].as_i64().map(|t| t - 1);
    if let Some(left) = left {
        i["times"] = json!(left);
    }
    if !again || left.is_some_and(|l| l < 1) {
        all.remove(at);
    }
    now_on
}

// A sound or a word that was waited for: what to do for it now, or one more of what is counted.
fn heard_it(sh: &Shared, c: &Came) -> Vec<(Value, String)> {
    let (mut hits, n) = (Vec::new(), if let Came::Word(_, n) = c { *n } else { 1 });
    keep(|v| {
        let all = listed(v, "wait");
        let is = |i: &Value| match c {
            Came::Sound(s) => i["event"] == "sound" && i["what"] == json!(s),
            Came::Word(id, _) => i["id"] == json!(id),
        };
        let ids: Vec<Value> = all.iter().filter(|i| is(i)).map(|i| i["id"].clone()).collect();
        for id in ids {
            for _ in 0..n {
                let Some(at) = all.iter().position(|i| i["id"] == id) else { break };
                if all[at]["kind"] == "tally" {
                    all[at]["n"] = json!(all[at]["n"].as_u64().unwrap_or(0) + 1);
                    counted(sh, &all[at]);
                } else {
                    let again = all[at]["again"] == true;
                    hits.push(round(all, at, again));
                }
            }
        }
    });
    let news = match c {
        Came::Sound(s) => format!("You heard: {}", s.replace('_', " ")),
        Came::Word(..) => "They said the word it waits for".into(),
    };
    hits.into_iter().map(|i| (i, news.clone())).collect()
}

fn ring(sh: &Arc<Shared>, times: usize) {
    if mcp::dry() {
        return;
    }
    let sh = sh.clone();
    let halts = sh.halts.load(SeqCst);
    std::thread::spawn(move || {
        for _ in 0..times {
            if sh.halts.load(SeqCst) != halts {
                return;
            }
            #[cfg(target_os = "macos")]
            {
                let mut c = cmd("afplay");
                c.arg("/System/Library/Sounds/Glass.aiff");
                let _ = run(c, None, Duration::from_secs(5));
            }
            #[cfg(windows)]
            crate::wave::play(&PathBuf::from(std::env::var_os("windir").unwrap_or_default()).join("Media\\notify.wav"));
        }
    });
}

fn fire(sh: &Arc<Shared>, i: &Value, news: &str) {
    let say = i["say"].as_str().unwrap_or("");
    if i["tell"] == true {
        unpin(sh, i);
        let say = if say.is_empty() { news } else { say };
        let kind = i["kind"].as_str().unwrap_or("reminder");
        paint::note(sh, &pin(i), &format!("{} · {}", told(kind), hhmm(now())), &[say.to_string()], None);
        ring(sh, if kind == "reminder" { 1 } else { 5 });
        sh.log(format!("Reminded you: {say}"));
        lock(&sh.history).push(("Dive".into(), format!("(reminded the user: {say})")));
        return sh.remember("dive", say, "later");
    }
    let late = i["due"].as_i64().map_or(0, |d| now() - d);
    if late > LATE {
        sh.log(format!("Too late for \"{say}\", so it was not done"));
        return paint::note(sh, &pin(i), &format!("Missed at {}", hhmm(i["due"].as_i64().unwrap_or(0))), &[say.to_string()], None);
    }
    sh.log(format!("Its moment has come: {}", line(i)));
    crate::engine::due(sh, say.to_string(), news);
}

// What was seen of each thing that is waited for: the least and the most of it.
static SEEN: Mutex<Option<HashMap<u64, (usize, usize)>>> = Mutex::new(None);

// Whether it has happened: more of it than there ever was, or less. What was there from the start does not count.
fn came(id: u64, count: usize, more: bool) -> bool {
    let mut all = lock(&SEEN);
    let all = all.get_or_insert_with(HashMap::new);
    let Some((least, most)) = all.get_mut(&id) else {
        all.insert(id, (count, count));
        return false;
    };
    let yes = if more { count > *least } else { count == 0 && *most > 0 };
    if yes {
        (*least, *most) = (count, count);
    } else {
        (*least, *most) = (count.min(*least), count.max(*most));
    }
    yes
}

// What an app that is waited for looked like the last few minutes, and since when it has a Stop button or not.
struct Work {
    began: Instant,
    looks: Vec<(Instant, u64)>,
    stop: (bool, Instant),
    worked: bool,
    // It was done already, and has not started on anything new.
    rests: bool,
}

static WORK_ON: Mutex<Option<HashMap<u64, Work>>> = Mutex::new(None);

// Done is when its Stop button is gone, or when nothing changed for a while. A text cursor that blinks has two looks, so that many still count as nothing.
fn finished(id: u64, look: u64, stop: bool, at: Instant) -> bool {
    const GONE: Duration = Duration::from_secs(3);
    const STILL: Duration = Duration::from_secs(20);
    // Something can go on for long without a sign of it.
    const STUCK: Duration = Duration::from_secs(180);
    let mut all = lock(&WORK_ON);
    let w = all.get_or_insert_with(HashMap::new).entry(id).or_insert_with(|| Work { began: at, looks: Vec::new(), stop: (stop, at), worked: false, rests: false });
    if w.rests {
        if !stop && w.looks.iter().any(|l| l.1 == look) {
            return false;
        }
        *w = Work { began: at, looks: Vec::new(), stop: (stop, at), worked: false, rests: false };
    }
    if w.stop.0 != stop {
        w.stop = (stop, at);
    }
    w.worked |= stop;
    w.looks.push((at, look));
    w.looks.retain(|l| at - l.0 <= STUCK);
    let still = if stop { STUCK } else { STILL };
    let mut seen: Vec<u64> = w.looks.iter().filter(|l| at - l.0 <= still).map(|l| l.1).collect();
    seen.sort_unstable();
    seen.dedup();
    w.rests = w.worked && !stop && at - w.stop.1 >= GONE || at - w.began >= still && seen.len() <= 2;
    w.rests
}

// All that can be read in an app's window, as one number, and whether it has a button to stop what it does. In front its picture counts too.
fn state(app: &str) -> Option<(u64, bool)> {
    use std::hash::{Hash, Hasher};
    let pid = mac::owners().into_iter().find(|(_, n)| mac::norm(n) == mac::norm(app) || mac::norm(n).contains(&mac::norm(app)))?.0;
    let (all, whole) = crate::ax::things(pid, Duration::from_millis(600));
    let mut h = std::hash::DefaultHasher::new();
    let picture = if crate::ax::front() == Some(pid) { crate::list::front_area().ok().and_then(view::part) } else { None };
    if !(whole && all.len() > 5) && picture.is_none() {
        return None;
    }
    if whole {
        all.iter().for_each(|t| (&t.names, &t.value).hash(&mut h));
    }
    if let Some(p) = &picture {
        p.px.hash(&mut h);
    }
    let stop = all.iter().any(|t| t.what == quick::What::Button && t.names.iter().any(|n| mac::words(n).first().is_some_and(|f| f == "stop")));
    Some((h.finish(), stop))
}

fn downloads(since: i64) -> (usize, Vec<String>) {
    const HALF: [&str; 5] = ["crdownload", "download", "part", "partial", "opdownload"];
    let (mut half, mut done) = (0, Vec::new());
    for e in std::fs::read_dir(home().join("Downloads")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let new = || e.metadata().ok().and_then(|m| m.created().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).is_some_and(|t| t.as_secs() as i64 >= since);
        if name.rsplit_once('.').is_some_and(|(_, x)| HALF.contains(&x)) {
            half += 1;
        } else if !name.starts_with('.') && new() {
            done.push(name);
        }
    }
    (half, done)
}

// The screen without what the user keeps private, and without Dive's own window, which shows the very words that are waited for.
fn screen() -> Option<ink::Picture> {
    if let Some(f) = mcp::fake(crate::watch::Kind::Screen) {
        return ink::Picture::open(std::path::Path::new(&f));
    }
    if mcp::dry() || mac::may_see().is_err() {
        return None;
    }
    let p = view::now()?;
    let me = std::process::id() as i32;
    let own = mac::windows().into_iter().filter(|w| w.pid == me).map(|w| w.at);
    let ((sx, sy, sw, _), k) = (mac::screen(), p.w as f64 / mac::screen().2);
    debug_assert!(sw > 0.0);
    let hide: Vec<_> = private::areas().into_iter().map(|a| a.0).chain(own).map(|[x, y, w, h]| crate::face::Rect { x: (x - sx) * k, y: (y - sy) * k, w: w * k, h: h * k }).collect();
    p.without(&hide)
}

fn look(sh: &Arc<Shared>, all: &[Value], checked: &mut Option<Instant>) {
    let is = |i: &Value, k: &[&str]| i["event"].as_str().is_some_and(|e| k.contains(&e));
    let still = checked.is_some_and(|t| !mcp::dry() && !view::moved(t));
    let started = Instant::now();
    let seen = if all.iter().any(|i| is(i, &["shows", "gone"])) && !still { screen().map(|p| ink::words(&p, false)) } else { None };
    if seen.is_some() {
        *checked = Some(started);
    }
    let apps = if all.iter().any(|i| is(i, &["opens", "closes"])) && !mcp::dry() { mac::owners() } else { Vec::new() };
    for i in all {
        let (id, what) = (i["id"].as_u64().unwrap_or(0), i["what"].as_str().unwrap_or(""));
        let open = || usize::from(apps.iter().any(|(_, n)| mac::norm(n).contains(&mac::norm(what))));
        let news = match i["event"].as_str().unwrap_or("") {
            "shows" => seen.as_ref().filter(|w| came(id, ink::find(w, what).len(), true)).map(|_| format!("It says \"{what}\"")),
            "gone" => seen.as_ref().filter(|w| came(id, ink::find(w, what).len(), false)).map(|_| format!("It no longer says \"{what}\"")),
            "opens" if !mcp::dry() => came(id, open(), true).then(|| format!("{} opened", told(what))),
            "closes" if !mcp::dry() => came(id, open(), false).then(|| format!("{} closed", told(what))),
            "done" if !mcp::dry() => {
                let last = lock(&WORK_ON).as_ref().and_then(|w| w.get(&id)?.looks.last().map(|l| l.0));
                // Reading an app keeps it from its work for a moment.
                let soon = last.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
                let s = if soon { None } else { state(what) };
                s.filter(|(look, stop)| finished(id, *look, *stop, Instant::now())).map(|_| format!("{} is done", told(what)))
            }
            "quiet" => came(id, usize::from(noise::quiet().as_secs() >= what_quiet(i)), true).then(|| "It is quiet now".to_string()),
            "download" => {
                let (half, done) = downloads(i["last"].as_i64().or(i["set"].as_i64()).unwrap_or(0));
                // One that was under way may have begun, with its name, long before the user asked.
                let ended = came(id, half, false);
                (half == 0 && (ended || !done.is_empty())).then(|| done.last().map_or("Your download is done".into(), |f| format!("Downloaded {f}")))
            }
            _ => None,
        };
        let Some(news) = news else { continue };
        let this = keep(|v| {
            let all = listed(v, "wait");
            let at = all.iter().position(|x| x["id"] == i["id"])?;
            all[at]["last"] = json!(now() + 1);
            Some(round(all, at, i["again"] == true))
        });
        if let Some(i) = this {
            fire(sh, &i, &news);
        }
    }
}

// Takes out what is due, and sets what comes back to its next time.
fn ripe(v: &mut Value, now: i64) -> Vec<Value> {
    let all = listed(v, "wait");
    // One second of grace, so the round that falls right on the end still counts.
    all.retain(|i| i["until"].as_i64().is_none_or(|u| u + 1 >= now));
    let ids: Vec<Value> = all.iter().filter(|i| i["due"].as_i64().is_some_and(|d| d <= now)).map(|i| i["id"].clone()).collect();
    let mut due = Vec::new();
    for id in ids {
        let Some(at) = all.iter().position(|i| i["id"] == id) else { continue };
        let i = &mut all[at];
        let d = i["due"].as_i64().unwrap_or(now);
        let next = if let Some(every) = i["every"].as_i64().filter(|e| *e > 0) {
            Some(d + ((now - d) / every + 1) * every)
        } else {
            i["days"].as_u64().map(|days| {
                let t = local(d);
                next(t.hour * 60 + t.min, days as u8, now)
            })
        };
        let was = i["due"].take();
        i["due"] = json!(next.unwrap_or(d));
        let mut this = round(all, at, next.is_some());
        this["due"] = was;
        due.push(this);
    }
    due
}

pub fn serve(sh: Arc<Shared>) {
    let (mut orders, mut checked, mut last): (Vec<(Value, String)>, Option<Instant>, Instant) = (Vec::new(), None, Instant::now());
    keep(|v| listed(v, "wait").clone()).iter().filter(|i| i["kind"] == "tally").for_each(|i| counted(&sh, i));
    loop {
        let heard = noise::next(Duration::from_millis(250));
        let due = keep(|v| ripe(v, now())).into_iter().map(|i| (i, String::new()));
        for (i, news) in due.chain(heard.iter().flat_map(|c| heard_it(&sh, c))) {
            if i["tell"] == true { fire(&sh, &i, &news) } else { orders.push((i, news)) }
        }
        let by_ear = |kind: &str| keep(|v| listed(v, "wait").iter().filter(|i| i["event"] == json!(kind)).filter_map(|i| Some((i["id"].as_u64()?, i["what"].as_str()?.to_string()))).collect::<Vec<_>>());
        noise::want(&by_ear("sound").into_iter().map(|s| s.1).collect::<Vec<_>>(), &by_ear("word"));
        // An order waits its turn: Dive's other work, the user's sentence, and their answer to a question come first.
        if !orders.is_empty() && !sh.busy.load(SeqCst) && !sh.user_speaks() && !lock(&sh.orders).waits_for_answer() {
            let (i, news) = orders.remove(0);
            fire(&sh, &i, &news);
        }
        if last.elapsed() > Duration::from_millis(1500) && !sh.busy.load(SeqCst) {
            last = Instant::now();
            let all: Vec<Value> = keep(|v| listed(v, "wait").iter().filter(|i| i["event"].is_string()).cloned().collect());
            if !all.is_empty() {
                look(&sh, &all, &mut checked);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A Thursday, 17:00 on this Mac's own clock.
    fn five() -> i64 {
        moment_of(Tm { year: 126, mon: 11, mday: 24, ..local(0) }, 0, 17 * 60).0
    }

    fn told_as(said: &str) -> String {
        let Some((tool, a)) = understood(&quick::world().facing("notes"), said, five()) else { return "AI".into() };
        let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
        if tool == "command" || a["do"].is_string() {
            return format!("{tool} {} {}{}", s("do"), s("name") + &s("which"), if a["say"].is_string() { format!(" = {}", s("say")) } else { String::new() });
        }
        let at = a["due"].as_i64().map(|d| format!("{}{}", hhmm(d), match (d - five()) / 60 { m if d > tonight(five()) => format!(" +{}d", (m + 1020) / 1440), _ => String::new() }));
        let again = a["every"].as_i64().map(|e| format!(" every {e}")).or_else(|| a["days"].as_u64().map(|d| format!(" days {d}"))).unwrap_or_default();
        let on = a["event"].as_str().map_or(String::new(), |e| format!("{e}[{}]{}", s("what"), if a["again"] == true { " always" } else { "" }));
        format!("{}{again}{on} {}{}", at.unwrap_or_default(), if a["tell"] == true { "tell: " } else { "do: " }, s("say"))
    }

    #[test]
    fn a_new_time_for_an_event_is_not_when_to_move_it() {
        for said in ["Move piano to Friday at 4 p.m.", "Move piano to Friday at four", "Change the dentist to Monday at half past three"] {
            assert!(understood(&quick::world().facing("calendar"), said, five()).is_none(), "{said}");
        }
    }

    #[test]
    fn names_a_point_for_the_calendar_only_when_it_is_sure() {
        // A Tuesday.
        let mut t = local(0);
        (t.year, t.mon, t.mday) = (126, 11, 29);
        let now = moment_of(t, 0, 840).0;
        for (said, want) in [
            ("ten a.m.", Some("10:00")), ("10am", Some("10:00")), ("10 a.m.", Some("10:00")), ("14:30", Some("14:30")), ("half past eight in the evening", Some("20:30")), ("noon", Some("12:00")),
            ("Friday", Some("2027-01-01")), ("tomorrow at 3 pm", Some("2026-12-30 15:00")), ("3 pm on Monday", Some("2027-01-04 15:00")), ("today", Some("2026-12-29")),
            ("three", None), ("10:30", None), ("Tuesday", None), ("next week", None), ("the garden", None), ("Friday at three", None), ("Friday or Monday", None), ("red", None), ("", None), ("10 a.m. and call Tom", None),
        ] {
            assert_eq!(point(said, now).as_deref(), want, "{said}");
        }
    }

    #[test]
    fn knows_when_and_what() {
        for (said, want) in [
            ("In 10 minutes, open Discord.", "17:10 do: Open Discord"),
            ("Hey Dive, open Discord in ten minutes", "17:10 do: Open Discord"),
            ("In half an hour open Safari and turn the volume up", "17:30 do: Open Safari and turn the volume up"),
            ("In an hour and a half, send Tom that I'm on my way", "18:30 do: Send Tom that I'm on my way"),
            ("At 8 turn on dark mode", "20:00 do: Turn on dark mode"),
            ("At 4 turn on dark mode", "04:00 +1d do: Turn on dark mode"),
            ("Turn on dark mode at 9:30 p.m.", "21:30 do: Turn on dark mode"),
            ("At 8 in the morning, open Outlook", "08:00 +1d do: Open Outlook"),
            ("Tomorrow at 9 open Outlook", "09:00 +1d do: Open Outlook"),
            ("Every day at 8:15 open Outlook", "08:15 +1d days 127 do: Open Outlook"),
            ("Every evening at 7 turn on dark mode", "19:00 days 127 do: Turn on dark mode"),
            ("Every weekday at 9 am open Discord", "09:00 +1d days 62 do: Open Discord"),
            ("Every Monday at 10 am, open Notes", "10:00 +4d days 2 do: Open Notes"),
            ("Every 20 minutes remind me to drink water", "17:20 every 1200 tell: Drink water"),
            ("Remind me every hour to stand up", "18:00 every 3600 tell: Stand up"),
            ("Remind me in 20 minutes to check the oven.", "17:20 tell: Check the oven"),
            ("Remind me to check the oven in 20 minutes", "17:20 tell: Check the oven"),
            ("Remind me to call Mom at half past six", "18:30 tell: Call Mom"),
            ("Remind me at quarter to 6 that dinner is ready", "17:45 tell: Dinner is ready"),
            ("Remind me to stretch in 1 hour and 15 minutes", "18:15 tell: Stretch"),
            ("Make a reminder to water the plants tomorrow at ten.", "10:00 +1d tell: Water the plants"),
            ("Can you set a reminder for me to call Mom at half past six?", "18:30 tell: Call Mom"),
            ("Set a reminder for 8 to take the pizza out", "20:00 tell: Take the pizza out"),
            ("Create a new reminder for tomorrow at 9 that the plumber comes", "09:00 +1d tell: The plumber comes"),
            ("Set me a reminder in 20 minutes to check the oven", "17:20 tell: Check the oven"),
            ("Add a reminder every Monday at 10 am to put the bins out", "10:00 +4d days 2 tell: Put the bins out"),
            ("Set a timer for five minutes", "17:05 tell: Time's up"),
            ("Start a 90-second timer", "17:01 tell: Time's up"),
            ("10 minute timer please", "17:10 tell: Time's up"),
            ("Set an alarm for 7 am", "07:00 +1d tell: Your alarm"),
            ("Wake me up at 7:30", "19:30 tell: Wake up"),
            ("Wake me up tomorrow at 7:30", "07:30 +1d tell: Wake up"),
            ("When it says Done, tell me", "shows[Done] tell: "),
            ("When it says upload complete open Discord", "shows[Upload complete] do: Open Discord"),
            ("Let me know when it says \"Build succeeded\" on my screen", "shows[Build succeeded] tell: "),
            ("Tell me when the word Loading disappears", "gone[Loading] tell: "),
            ("As soon as my download is finished, open my downloads folder", "download[] do: Open my downloads folder"),
            ("Tell me when the download is done", "download[] tell: "),
            ("Tell me when Discord is done", "done[discord] tell: "),
            ("Let me know when it's finished", "done[notes] tell: "),
            ("When the download is done open Discord", "download[] do: Open Discord"),
            ("When the export is done, open Discord", "done[notes] do: Open Discord"),
            ("Whenever Spotify finishes, tell me", "done[spotify] always tell: "),
            ("When Spotify closes, open Discord", "closes[spotify] do: Open Discord"),
            ("Whenever Discord opens, turn the volume down", "opens[discord] always do: Turn the volume down"),
            ("When I say game time, open Discord and turn the volume up.", "command save game time = Open Discord and turn the volume up"),
            ("When I say lights out turn on dark mode", "command save lights out = Turn on dark mode"),
            ("When I say \"break\", remind me in 10 minutes to get back to work", "command save break = Remind me in 10 minutes to get back to work"),
            ("Cancel the timer", "later cancel timer"),
            ("Cancel all my reminders", "later cancel reminders"),
            ("What reminders do I have?", "later list "),
            ("Forget the command game time", "command forget game time"),
        ] {
            assert_eq!(told_as(said), want, "{said}");
        }
    }

    #[test]
    fn knows_sounds_words_and_ends() {
        for (said, want) in [
            ("Every time I snap my fingers, open Discord", "sound[finger_snapping] always do: Open Discord"),
            ("When I clap, turn the volume down", "sound[clapping] always do: Turn the volume down"),
            ("Tell me when someone knocks", "sound[knock] tell: "),
            ("Whenever the doorbell rings, pause the music", "sound[door_bell] always do: Pause the music"),
            ("Every time I say the word next, open Discord", "word[next] always do: Open Discord"),
            ("Whenever I say the word lights off turn on dark mode", "word[lights off] always do: Turn on dark mode"),
            ("When it's quiet, open Discord", "quiet[5] do: Open Discord"),
            ("Count how often I say like", "word[like] always do: "),
            ("Count how many times I cough", "sound[cough] always do: "),
            ("When I say next, open Discord", "command save next = Open Discord"),
        ] {
            assert_eq!(told_as(said), want, "{said}");
        }
        let end = |said: &str| understood(&quick::world().facing("notes"), said, five()).map(|(_, a)| (hhmm(a["until"].as_i64().unwrap_or(0) * i64::from(a["until"].is_i64())), a["times"].as_i64(), a["say"].as_str().unwrap_or("").to_string()));
        assert_eq!(end("Every 10 minutes remind me to stretch until 9"), Some(("21:00".into(), None, "Stretch".into())));
        assert_eq!(end("Remind me every 5 minutes to drink three times"), Some((hhmm(0), Some(3), "Drink".into())));
        assert_eq!(end("Remind me every 10 minutes to drink for an hour"), Some(("18:00".into(), None, "Drink".into())));
        assert_eq!(end("Every 20 minutes remind me to stand for two minutes").map(|e| (e.1, e.2)), Some((None, "Stand for two minutes".into())));
    }

    #[test]
    fn comes_back_until_its_end_and_takes_turns() {
        let at = five();
        let mut v = json!({ "wait": [{ "id": 1, "due": at, "every": 60, "times": 2, "say": "a" }, { "id": 2, "due": at, "every": 60, "until": at + 30, "say": "b" }, { "id": 3, "due": at, "every": 60, "say": "on", "turns": ["off", "half"] }] });
        let says = |v: &mut Value, at: i64| ripe(v, at).iter().map(|i| i["say"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join(" ");
        assert_eq!((says(&mut v, at), says(&mut v, at + 60), says(&mut v, at + 120), says(&mut v, at + 180)), ("a b on".into(), "a off".into(), "half".into(), "on".into()));
        assert_eq!(listed(&mut v, "wait").len(), 1);
    }

    #[test]
    fn hears_every_way_to_say_a_time() {
        for (said, want) in [
            ("Remind me tomorrow at three to call mom", "15:00 +1d tell: Call mom"),
            ("Remind me tomorrow at 12 to eat", "12:00 +1d tell: Eat"),
            ("Tomorrow at six thirty open Outlook", "18:30 +1d do: Open Outlook"),
            ("Tomorrow at 3 am open Outlook", "03:00 +1d do: Open Outlook"),
            ("Tomorrow at 8 open Outlook", "08:00 +1d do: Open Outlook"),
            ("On Friday at 2 open Outlook", "14:00 +1d do: Open Outlook"),
            ("On Friday at 2 at night open Outlook", "02:00 +1d do: Open Outlook"),
            ("On Friday at 12 at night open Outlook", "00:00 +2d do: Open Outlook"),
            ("Tomorrow night at 1 open Outlook", "01:00 +2d do: Open Outlook"),
            ("Tomorrow night at midnight open Outlook", "00:00 +2d do: Open Outlook"),
            ("Tonight at twelve, turn off dark mode", "00:00 +1d do: Turn off dark mode"),
            ("Tonight at 12:30 turn off dark mode", "00:30 +1d do: Turn off dark mode"),
            ("Tonight at quarter to one turn off dark mode", "00:45 +1d do: Turn off dark mode"),
            ("Tonight at quarter to twelve turn off dark mode", "23:45 do: Turn off dark mode"),
            ("Tonight at 2 turn off dark mode", "02:00 +1d do: Turn off dark mode"),
            ("Tonight at 9 turn off dark mode", "21:00 do: Turn off dark mode"),
            ("Tonight at 9 pm turn off dark mode", "21:00 do: Turn off dark mode"),
            ("At 2 at night turn off dark mode", "02:00 +1d do: Turn off dark mode"),
            ("At 10 at night turn off dark mode", "22:00 do: Turn off dark mode"),
            ("At 12 turn off dark mode", "00:00 +1d do: Turn off dark mode"),
            ("At 12 pm turn off dark mode", "12:00 +1d do: Turn off dark mode"),
            ("At noon turn off dark mode", "12:00 +1d do: Turn off dark mode"),
            ("At 12 in the afternoon turn off dark mode", "12:00 +1d do: Turn off dark mode"),
            ("This evening at 8 turn off dark mode", "20:00 do: Turn off dark mode"),
            ("Every night at 12 turn off dark mode", "00:00 +1d days 127 do: Turn off dark mode"),
            ("Every Friday night at 1 turn off dark mode", "01:00 +2d days 64 do: Turn off dark mode"),
            ("Every Saturday night at 12 turn off dark mode", "00:00 +3d days 1 do: Turn off dark mode"),
            ("Every night at 11 turn off dark mode", "23:00 days 127 do: Turn off dark mode"),
            ("Every weekday at 3 open Discord", "15:00 +1d days 62 do: Open Discord"),
            ("Every morning at 6 open Discord", "06:00 +1d days 127 do: Open Discord"),
            ("Remind me at ten past six to leave", "18:10 tell: Leave"),
            ("Remind me at ten to six to leave", "17:50 tell: Leave"),
            ("Remind me at ten to leave", "22:00 tell: Leave"),
            ("Remind me at five minutes past six to leave", "18:05 tell: Leave"),
            ("Remind me at twenty five to seven to leave", "18:35 tell: Leave"),
            ("Remind me at a quarter past eight to leave", "20:15 tell: Leave"),
            ("Remind me at six thirty to leave", "18:30 tell: Leave"),
            ("Remind me at six forty five to leave", "18:45 tell: Leave"),
            ("Remind me at six forty-five pm to leave", "18:45 tell: Leave"),
            ("Remind me at six oh five to leave", "18:05 tell: Leave"),
            ("Remind me to leave at ten past six", "18:10 tell: Leave"),
            ("Remind me at eight two people are coming", "20:00 tell: Two people are coming"),
            ("Set an alarm for ten to seven", "18:50 tell: Your alarm"),
            ("Wake me up tomorrow at 6", "06:00 +1d tell: Wake up"),
            ("Wake me up at six thirty tomorrow", "06:30 +1d tell: Wake up"),
            ("Set an alarm for tomorrow at 1", "13:00 +1d tell: Your alarm"),
            ("Remind me at ten past", "AI"),
        ] {
            assert_eq!(told_as(said), want, "{said}");
        }
    }

    #[test]
    fn leaves_what_is_not_clear() {
        for said in [
            "Open Discord", "Text Tom I'll be there in 10 minutes", "Write see you at 8", "Search for flights at 8", "Remind me to call mom", "Remind me in 3 days to call mom", "Make a reminder to call mom", "Make a reminder in 3 days to call mom", "Make a reminder in my Reminders to call mom at 8", "Make a reminder for the plants", "Set the reminder sound to loud", "Give Tom a reminder to call at 8", "When is the next train?", "When does the store open", "What time is it at 8", "At 8 I have a meeting",
            "In 10 minutes", "When you see a red car, tell me", "Tell me when dinner is ready", "Let me know when you're done", "Tell me a joke", "Tell me what it says", "Click next in 5 minutes", "In the subject write hello", "At the top click save", "Every time", "If it rains, tell me", "Stop the music", "Cancel my meeting", "Open the timer", "Close this in 10 minutes", "What did I say",
            "Set the volume to 30", "In Discord, open the settings", "Every time I clap, open Spotify, and the next time close it again",
        ] {
            assert_eq!(told_as(said), "AI", "{said}");
        }
    }

    #[test]
    fn waits_for_the_rest_of_a_condition() {
        for said in ["In ten minutes", "When I say game time", "When it says done", "When a download is done.", "Every day at eight.", "At 8 pm,"] {
            assert!(open_ended(said), "{said}");
        }
        for said in ["In ten minutes open Discord", "When I say game time, open Discord", "When is lunch?", "When does the game start", "Open Discord", "When it says done, tell me", "In the kitchen"] {
            assert!(!open_ended(said), "{said}");
        }
    }

    #[test]
    fn comes_back_at_the_next_time() {
        let at = five();
        let mut v = json!({ "wait": [{ "id": 1, "due": at }, { "id": 2, "due": at - 100, "every": 60 }, { "id": 3, "due": at, "days": 127 }, { "id": 4, "due": at + 1 }, { "id": 5, "event": "download" }] });
        let ids = |all: &[Value]| all.iter().filter_map(|i| i["id"].as_i64()).collect::<Vec<_>>();
        assert_eq!(ids(&ripe(&mut v, at)), [1, 2, 3]);
        let left = listed(&mut v, "wait").clone();
        assert_eq!((ids(&left), left[0]["due"].as_i64(), left[1]["due"].as_i64()), (vec![2, 3, 4, 5], Some(at + 20), Some(moment_of(local(at), 1, 1020).0)));
        assert!(ripe(&mut v, at).is_empty());
    }

    #[test]
    fn takes_times_from_the_ai() {
        let at = |a: Value| set(&a, five()).map(|v| hhmm(v["due"].as_i64().unwrap_or(0)));
        assert_eq!((at(json!({ "in": 90 })), at(json!({ "at": "08:05" })), at(json!({ "at": "20:00", "days": ["weekday"] }))), (Ok("17:01".into()), Ok("08:05".into()), Ok("20:00".into())));
        assert_eq!(set(&json!({ "at": "09:00", "date": "2026-12-31" }), five()).unwrap()["due"], json!(moment_of(local(five()), 7, 540).0));
        assert!(at(json!({ "at": "25:00" })).is_err() && at(json!({ "at": "09:00", "date": "2020-01-01" })).is_err() && at(json!({ "days": ["someday"], "at": "09:00" })).is_err() && at(json!({})).is_err());
        assert_eq!(set(&json!({ "event": "download" }), five()), Ok(json!({})));
    }

    #[test]
    fn only_what_is_new_counts_as_happening() {
        assert!(!came(u64::MAX, 1, true) && !came(u64::MAX, 1, true) && came(u64::MAX, 2, true) && !came(u64::MAX, 2, true));
        assert!(!came(u64::MAX, 0, true) && came(u64::MAX, 1, true));
        assert!(!came(u64::MAX - 1, 0, false) && !came(u64::MAX - 1, 2, false) && !came(u64::MAX - 1, 1, false) && came(u64::MAX - 1, 0, false));
    }

    #[test]
    fn notices_when_an_app_is_done() {
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        // With a Stop button: done once that is gone, however much it changed.
        assert!((0..60).step_by(3).all(|s| !finished(1, s / 9, true, at(s))) && !finished(1, 90, false, at(60)) && finished(1, 91, false, at(63)));
        // Without one: done once it is still, also with a cursor that blinks.
        assert!((0..30).step_by(3).all(|s| !finished(2, s, false, at(s))) && (30..45).step_by(3).all(|s| !finished(2, 100 + s % 2, false, at(s))));
        assert!((45..54).step_by(3).any(|s| finished(2, 100 + s % 2, false, at(s))));
        // It tells once, and again only after something new.
        assert!(!finished(2, 100, false, at(60)) && !finished(2, 7, true, at(63)) && !finished(2, 8, false, at(66)) && finished(2, 8, false, at(69)));
    }

    #[test]
    fn words_with_a_meaning_are_no_commands() {
        for name in ["stop", "yes", "send it", "go on", "wait", "okay", "never mind", "what is this", "don't open it"] {
            assert!(reserved(name), "{name}");
        }
        assert!(!reserved("game time") && !reserved("party") && !reserved("good night"));
    }
}
