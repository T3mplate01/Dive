// What can be used in the window in front, as a numbered list for the AI: a picture takes it longer to read, and a place in it says nothing about what is there.
use crate::ahead::Own;
use crate::engine::{Shared, lock, one_line};
use crate::quick::{self, Thing, What};
use crate::{ax, ink, mac, mcp, paint, private, view};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MOST: usize = 150;
// With fewer than this to use, the app does not say enough about itself and the picture comes along.
const FEW: usize = 6;
const READS: Duration = Duration::from_millis(400);
// A list read this long ago still counts, and three times as long if nothing moved since; what is pointed at is looked up again anyway.
const FRESH: Duration = Duration::from_millis(600);

#[derive(Clone, Default)]
struct Read {
    app: String,
    all: Vec<Thing>,
    whole: bool,
}

pub struct List {
    pub text: String,
    // Whether it says enough to do without a picture.
    pub enough: bool,
}

pub const BY_NUMBER: &str = "Click one by its number, without a screenshot.";
pub const BY_NAME: &str = "Click one by its name, without a screenshot.";

static LAST: Mutex<Option<(Instant, Read)>> = Mutex::new(None);
// Numbers go on counting, so one from an earlier list never means something else.
static READING: Mutex<()> = Mutex::new(());
static BESIDE: Mutex<BTreeMap<usize, String>> = Mutex::new(BTreeMap::new());
static KNOWN: Mutex<(usize, VecDeque<(usize, Thing)>)> = Mutex::new((0, VecDeque::new()));

fn read() -> Read {
    if mcp::dry() {
        let app = mcp::front();
        let all = if private::is(&app, "") { Vec::new() } else { quick::pretended().unwrap_or_default() };
        return Read { app, all: usable(all, &crate::game::areas(&[]), [0.0, 0.0, f64::MAX, f64::MAX]), whole: true };
    }
    let Some(pid) = ax::front() else { return Read::default() };
    let top = mac::named_windows().into_iter().find(|w| w.pid == pid && w.at[3] > 60.0);
    let app = top.as_ref().map_or(String::new(), |w| w.app.clone());
    if top.is_some_and(|w| private::is(&w.app, &w.title)) {
        return Read { app, ..Default::default() };
    }
    // macOS takes a while to list its windows, and meanwhile the app can answer.
    let ((all, whole), floats, hidden) = std::thread::scope(|s| {
        // An open menu or pop-up is not in the list.
        let floats = s.spawn(|| {
            let plain = mac::windows();
            mac::all_windows().iter().any(|w| w.pid == pid && !plain.contains(w))
        });
        let hidden = s.spawn(|| private::areas().into_iter().map(|a| a.0).collect::<Vec<_>>());
        (ax::things(pid, READS), floats.join().unwrap(), hidden.join().unwrap())
    });
    let (x, y, w, h) = mac::screen();
    Read { app, all: usable(all, &hidden, [x, y, w, h]), whole: whole && !floats }
}

fn on(a: &[f64; 4], (x, y): (f64, f64)) -> bool {
    x >= a[0] && y >= a[1] && x < a[0] + a[2] && y < a[1] + a[3]
}

pub fn cuts(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

// What shows and can be used, from top to bottom, and other words as far as there is room.
fn usable(all: Vec<Thing>, hidden: &[[f64; 4]], screen: [f64; 4]) -> Vec<Thing> {
    let shows = |t: &Thing| on(&screen, quick::middle(&t.at)) && !hidden.iter().any(|h| cuts(h, &t.at));
    let (texts, mut kept): (Vec<Thing>, Vec<Thing>) = all.into_iter().filter(shows).partition(|t| t.what == What::Text);
    kept.truncate(MOST);
    let free = |t: &Thing, kept: &[Thing]| t.names[0].chars().count() <= 80 && !kept.iter().any(|k| k.what != What::Row && on(&k.at, quick::middle(&t.at)));
    for t in texts {
        // A row that says what is written in it goes by those words too.
        if let Some(row) = kept.iter_mut().find(|k| k.what == What::Row && on(&k.at, quick::middle(&t.at)) && k.names[0].contains(&t.names[0])) {
            row.names.extend(t.names);
            continue;
        }
        if kept.len() * 3 < MOST * 2 && free(&t, &kept) {
            kept.push(t);
        }
    }
    kept.sort_by_key(|t| ((t.at[1] + t.at[3] / 2.0) as i64 / 12, t.at[0] as i64));
    kept
}

// The user is saying something that will need it.
pub fn soon() {
    std::thread::spawn(|| {
        let Ok(_only) = READING.try_lock() else { return };
        if lock(&LAST).as_ref().is_none_or(|l| l.0.elapsed() > FRESH / 2) {
            let (t, r) = (Instant::now(), read());
            *lock(&LAST) = Some((t, r));
        }
    });
}

fn line(n: usize, t: &Thing, by: Option<&String>) -> String {
    let kind = match t.what {
        What::Button => "button",
        What::Tab => "tab",
        What::Link => "link",
        What::Menu => "menu",
        What::Field => "field",
        What::Check => "checkbox",
        What::Text => "text",
        What::Row => "row",
    };
    let (x, y) = mac::to_picture(quick::middle(&t.at));
    let value = if t.value.is_empty() { String::new() } else { format!(" = {}", one_line(&t.value, 60)) };
    let by = by.map_or(String::new(), |b| format!(" [{b}]"));
    format!("{n} {kind} {}{by} {x},{y}{value}", one_line(&t.names[0], if t.what == What::Row { 100 } else { 60 }))
}

// What stands by each of several things with one name, like the product at its "Add to cart". An AI that does not think gets that wrong from the places alone.
fn besides(all: &[Thing]) -> Vec<Option<String>> {
    let low = |t: &Thing| t.names[0].to_lowercase();
    let mut out = vec![None; all.len()];
    let once: Vec<usize> = (0..all.len()).filter(|&i| all[i].what != What::Menu && low(&all[i]).chars().filter(|c| c.is_alphabetic()).count() > 2 && all.iter().filter(|o| low(o) == low(&all[i])).count() == 1).collect();
    let gap = |a: &[f64; 4], b: &[f64; 4], i: usize| (b[i] - a[i] - a[i + 2]).max(a[i] - b[i] - b[i + 2]).max(0.0);
    type Way = fn(&[f64; 4], &[f64; 4]) -> bool;
    let ways: [Way; 3] = [|d, c| d[1] < c[1] + c[3] / 2.0 && c[1] + c[3] / 2.0 < d[1] + d[3] || c[1] < d[1] + d[3] / 2.0 && d[1] + d[3] / 2.0 < c[1] + c[3], |d, c| c[1] >= d[1] + d[3] - 1.0, |d, c| c[1] + c[3] <= d[1] + 1.0];
    for i in 0..all.len() {
        let same: Vec<usize> = (0..all.len()).filter(|&o| all[o].what == all[i].what && low(&all[o]) == low(&all[i])).collect();
        if same.len() < 2 || same[0] != i || matches!(all[i].what, What::Text | What::Menu) {
            continue;
        }
        let picks = ways.map(|fits| {
            let near = |d: &[f64; 4]| once.iter().copied().filter(|&c| fits(d, &all[c].at)).min_by_key(|&c| (gap(d, &all[c].at, 0) + gap(d, &all[c].at, 1)) as i64);
            let p: Vec<Option<usize>> = same.iter().map(|&s| near(&all[s].at)).collect();
            // One that would stand for two of them tells nothing.
            p.iter().map(|c| c.filter(|c| p.iter().filter(|o| **o == Some(*c)).count() == 1)).collect::<Vec<_>>()
        });
        let [row, below, above] = [0, 1, 2].map(|w: usize| picks[w].iter().flatten().count());
        // Under or over it only when that is plain, as a wrong name is worse than none.
        let way = if row * 3 >= same.len() * 2 { 0 } else if below == same.len() && above < below { 1 } else if above == same.len() && below < above { 2 } else { continue };
        for (s, c) in same.iter().zip(&picks[way]) {
            out[*s] = c.map(|c| one_line(&all[c].names[0], 40));
        }
    }
    out
}

fn write(sh: &Shared, r: Read) -> List {
    let used = r.all.iter().filter(|t| !matches!(t.what, What::Text | What::Menu)).count();
    let mut k = lock(&KNOWN);
    let (mut lines, by, mut beside) = (Vec::new(), besides(&r.all), lock(&BESIDE));
    if beside.len() > MOST * 4 {
        beside.clear();
    }
    for (t, by) in r.all.into_iter().zip(by) {
        k.0 += 1;
        lines.push(line(k.0, &t, by.as_ref()));
        let n = k.0;
        if let Some(b) = by {
            beside.insert(n, b);
        }
        k.1.push_back((n, t));
    }
    while k.1.len() > MOST * 4 {
        k.1.pop_front();
    }
    if lines.is_empty() {
        return List { text: String::new(), enough: false };
    }
    sh.log(format!("Sent a list of {} things in {}", lines.len(), r.app));
    // What the next click is compared with.
    view::shown_now();
    List { text: format!("[What is in the window in front now, {}: number, kind, name, place. {BY_NUMBER}\n{}]\n", r.app, lines.join("\n")), enough: r.whole && used >= FEW }
}

// To go along with an order that does something on the screen.
pub fn along(sh: &Shared, own: &mut Own) -> List {
    let _done = lock(&READING);
    let ready = lock(&LAST).take().filter(|l| view::untouched(l.0) && (l.0.elapsed() < FRESH || l.0.elapsed() < FRESH * 3 && !view::moved(l.0))).map(|l| l.1);
    // One from just before the form opened does not have its fields yet.
    let has = |r: &Read| own.is_empty() || own.iter().any(|(field, _)| quick::called(&r.all, &format!("{field} field")).is_some());
    let mut r = ready.filter(has).unwrap_or_else(read);
    // By the time the AI may act these are in there. Told so, it does not stop to think about them.
    own.retain(|(field, text)| {
        let Some(at) = quick::called(&r.all, &format!("{field} field")).filter(|t| t.value.trim().is_empty()).map(|t| t.at) else { return false };
        r.all.iter_mut().filter(|t| t.what == What::Field && t.at == at).for_each(|t| t.value.clone_from(text));
        true
    });
    write(sh, r)
}

// The same once what Dive just did shows.
pub fn after(sh: &Shared) -> List {
    let start = Instant::now();
    loop {
        view::follow(sh, None);
        let (t, r) = (Instant::now(), read());
        // A question or a page that only came up during the reading is what the AI has to know about.
        if !view::news(t) || start.elapsed() > Duration::from_millis(300) {
            return write(sh, r);
        }
    }
}

// The part of the window in front that can be seen, in points.
pub fn front_area() -> Result<[f64; 4], String> {
    let front = ax::front();
    let w = mac::named_windows().into_iter().find(|w| Some(w.pid) == front && w.at[3] > 60.0).ok_or("There is no window in front")?;
    if private::is(&w.app, &w.title) {
        return Err("The user keeps that window private".into());
    }
    let ((sx, sy, sw, sh), [x, y, w, h]) = (mac::screen(), w.at);
    let (left, top) = (x.max(sx), y.max(sy));
    Ok([left, top, (x + w).min(sx + sw) - left, (y + h).min(sy + sh) - top])
}

// Where these words are in the window in front, or else what it says now and how far its middle is, for scrolling on.
pub fn seen(words: &str) -> Result<Value, String> {
    let at = front_area()?;
    let [left, top, ..] = at;
    let p = view::part(at).ok_or("Could not see the screen")?;
    let all = ink::words(&p, false);
    if let Some(place) = ink::find(&all, words).first() {
        let ((px, py), k) = (paint::middle(&all, place), at[2] / p.w as f64);
        let (x, y) = mac::to_picture((left + px * k, top + py * k));
        return Ok(json!({ "ok": true, "x": x, "y": y }));
    }
    let (x, y) = mac::to_picture(quick::middle(&at));
    Ok(json!({ "ok": true, "view": all.iter().map(|w| &w.text).collect::<Vec<_>>(), "middle": [x, y], "tall": at[3] }))
}

fn agrees(t: &Thing, name: &str) -> bool {
    let low = name.to_lowercase();
    quick::called(std::slice::from_ref(t), name).is_some() || t.names.iter().map(|n| n.to_lowercase()).any(|n| !n.is_empty() && (n.contains(&low) || low.contains(&n)))
}

// Whether the thing with that number goes by the name that came with it. A quick AI reads a number wrong more often than a name.
fn named(a: &Value) -> bool {
    let name = a["on"].as_str().unwrap_or("");
    name.is_empty() || lock(&KNOWN).1.iter().find(|k| a["n"].as_u64() == Some(k.0 as u64)).is_some_and(|k| agrees(&k.1, name))
}

// "Print 13": the number tells which of several with that name. In "Week 53" it is part of the name.
pub fn goes_by(n: u64, name: &str) -> bool {
    !name.is_empty() && named(&json!({ "n": n, "on": name }))
}

// "Add [Milk]", the way the list tells one of several, or "Flag 602,64", a name with its place.
pub fn told(on: &str) -> Option<(u64, String)> {
    let flat = |s: &str| s.to_lowercase().replace(['[', ']', '(', ')'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let (k, beside, on) = (lock(&KNOWN), lock(&BESIDE), flat(on));
    let fits = |n: &usize, t: &Thing| {
        let ((x, y), name) = (mac::to_picture(quick::middle(&t.at)), flat(&t.names[0]));
        // A number or place behind it adds nothing, and is wrong more often than the name.
        let bare = on.trim_end_matches(|c: char| c.is_ascii_digit() || c == ',').trim_end();
        on.starts_with(&name) && (on == format!("{name} {x},{y}") || beside.get(n).map(|b| flat(&format!("{name} {b}"))).is_some_and(|b| on == b || bare == b))
    };
    k.1.iter().rev().find(|(n, t)| fits(n, t)).map(|(n, t)| (*n as u64, t.names[0].clone()))
}

pub fn name_of(n: u64) -> Option<String> {
    lock(&KNOWN).1.iter().find(|k| k.0 as u64 == n).map(|(i, t)| lock(&BESIDE).get(i).map_or(t.names[0].clone(), |b| format!("{} [{b}]", t.names[0])))
}

// Whether the last lists have something by this name.
pub fn known(name: &str) -> bool {
    lock(&KNOWN).1.iter().any(|(_, t)| quick::called(std::slice::from_ref(t), name).is_some())
}

// The same word for word.
pub fn named_so(name: &str) -> bool {
    lock(&KNOWN).1.iter().any(|(_, t)| t.names.iter().any(|n| n.eq_ignore_ascii_case(name)))
}

// What a click is meant for in the last lists; of everything its own words fit, as "message" may well be "Send message".
pub fn meant(a: &Value) -> Vec<Thing> {
    let number = a["n"].as_u64().filter(|_| named(a));
    let fits = |n: usize, t: &Thing| match number {
        Some(m) => m == n as u64,
        None => !(a["x"].is_number() && a["y"].is_number()) && quick::called(std::slice::from_ref(t), a["on"].as_str().unwrap_or("")).is_some(),
    };
    lock(&KNOWN).1.iter().filter(|(n, t)| fits(*n, t)).map(|(_, t)| t.clone()).collect()
}

pub fn around(all: &[Thing]) -> Option<[f64; 4]> {
    all.iter().map(|t| t.at).reduce(|a, b| {
        let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
        [x, y, (a[0] + a[2]).max(b[0] + b[2]) - x, (a[1] + a[3]).max(b[1] + b[3]) - y]
    })
}

// The same things where they are now, if they are all still there.
pub fn moved(all: &[Thing]) -> Option<Vec<Thing>> {
    all.iter().map(|t| Some(Thing { at: ax::again(t)?, ..t.clone() })).collect()
}

// Whether there is one thing that goes by this name now, or by something like it once nothing more is coming.
pub fn shows(name: &str, rests: bool) -> bool {
    let all = read().all;
    if rests { quick::called(&all, name) } else { quick::surely(&all, name) }.is_some()
}

pub fn has(s: &quick::Sought) -> bool {
    quick::pick(&read().all, s).is_some()
}

// Whether exactly one thing in the window is called that.
pub fn once(name: &str) -> bool {
    let name = mac::norm(name);
    read().all.iter().filter(|t| t.path.is_empty() && t.names.iter().any(|n| mac::norm(n) == name)).count() == 1
}

// The one thing with exactly this name that leads somewhere: no field, and nothing that is switched on or off.
pub fn leads(name: &str) -> Option<((f64, f64), String)> {
    let r = read();
    let t = quick::surely(&r.all, name).filter(|t| matches!(t.what, What::Button | What::Tab | What::Link | What::Text | What::Row))?;
    let at = quick::middle(&t.at);
    (mcp::dry() || ax::at(at.0, at.1).0.iter().any(|n| t.names.contains(n))).then(|| (at, t.names[0].clone()))
}

// A screenshot alone doesn't change the hit test. Check again, but don't
// send another click until the target is actually reachable.
#[derive(PartialEq)]
struct Blocked {
    app: String,
    title: String,
    at: [f64; 4],
    over: Vec<String>,
}

static BLOCKED: Mutex<Option<Blocked>> = Mutex::new(None);

pub fn new_order() {
    *lock(&BLOCKED) = None;
}

fn clear_path(blocked: &mut Option<Blocked>, app: &str, target: &Thing, over: &[String]) -> Result<(), String> {
    if over.iter().any(|a| target.names.contains(a)) {
        *blocked = None;
        return Ok(());
    }
    let hit = Blocked { app: app.into(), title: target.names[0].clone(), at: target.at, over: over.to_vec() };
    if blocked.as_ref() == Some(&hit) {
        return Err("Not clicked: still covered. Use a different operation or ask the user. Do not retry this click.".into());
    }
    *blocked = Some(hit);
    Err(format!("Not clicked: something else lies over \"{}\". Use another operation or wait for the obstruction to clear.", one_line(&target.names[0], 60)))
}

#[cfg(test)]
#[test]
fn covered_click_needs_a_change() {
    let mut blocked = None;
    let mut target = Thing { names: vec!["Atlas".into()], at: [10., 10., 40., 20.], what: What::Tab, path: vec![], value: String::new(), el: None };
    assert!(clear_path(&mut blocked, "Comet", &target, &["Overlay".into()]).is_err());
    assert!(clear_path(&mut blocked, "Comet", &target, &["Overlay".into()]).is_err());
    assert!(clear_path(&mut blocked, "Comet", &target, &["Atlas".into()]).is_ok());
    target.at[0] += 20.;
    assert!(clear_path(&mut blocked, "Comet", &target, &["Atlas".into()]).is_ok());
}

// Looks up again, right before the click, what a number or a name stands for: the middle of it and its name.
pub fn find(n: Option<usize>, name: &str) -> Result<((f64, f64), String), String> {
    let (n, name) = match n {
        Some(n) if !named(&json!({ "n": n, "on": name })) => {
            let (whole, r) = (format!("{n} {name}"), read());
            // "3 results" may be a name itself.
            return find(None, if quick::called(&r.all, &whole).is_some() { &whole } else { name });
        }
        n => (n, name),
    };
    let was = match n {
        Some(n) => Some(lock(&KNOWN).1.iter().find(|k| k.0 == n && n > 0).map(|k| k.1.clone()).ok_or(format!("Not clicked: there is no number {n} in the last lists. Take a screenshot"))?),
        None => None,
    };
    if let Some((t, at)) = was.as_ref().and_then(|t| Some((t, still(t)?))) {
        return Ok((at, t.names[0].clone()));
    }
    // What the step before this one opened may still be on its way.
    let until = Instant::now() + if mcp::dry() || view::untouched(Instant::now() - Duration::from_secs(1)) { Duration::ZERO } else { Duration::from_millis(700) };
    let look = |r: &Read| match &was {
        Some(t) => same(&r.all, t).cloned(),
        None => quick::called(&r.all, name).cloned(),
    };
    let mut r = read();
    let mut hit = look(&r);
    while hit.is_none() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(30));
        r = read();
        hit = look(&r);
    }
    let what = was.as_ref().map_or(name, |t| t.names[0].as_str());
    let Some(t) = hit else {
        return Err(format!("Not clicked: \"{}\" is {}. Take a screenshot and look again", one_line(what, 60), if n.is_some() { "no longer there" } else { "not there, or more than once" }));
    };
    let at = quick::middle(&t.at);
    let title = t.names[0].clone();
    // For what the next step asks about it. No list has a number 0.
    lock(&KNOWN).1.push_back((0, t.clone()));
    // Something else may lie over it.
    if !mcp::dry() && t.what != What::Field && !(t.what == What::Row && ax::reaches(&t, at)) {
        clear_path(&mut lock(&BLOCKED), &r.app, &t, &ax::at(at.0, at.1).0)?;
    }
    Ok((at, title))
}

// The middle of that very thing as it is now, if it shows and nothing lies over it. Reading the whole window again takes up to 0.4 s.
fn still(t: &Thing) -> Option<(f64, f64)> {
    let at = ax::again(t).filter(|_| !mcp::dry())?;
    let ((x, y, w, h), mid) = (mac::screen(), quick::middle(&at));
    let shows = on(&[x, y, w, h], mid) && !private::areas().iter().any(|(a, _)| cuts(a, &at));
    // The field to write in often says no name when it is asked what is there.
    (shows && (matches!(t.what, What::Field | What::Row) && ax::reaches(t, mid) || ax::at(mid.0, mid.1).0.iter().any(|a| t.names.contains(a)))).then_some(mid)
}

// The same thing in a new reading: with several alike, the one closest to where it was, unless that is not clear.
fn same<'a>(all: &'a [Thing], was: &Thing) -> Option<&'a Thing> {
    let far = |t: &Thing| (t.at[0] - was.at[0]).hypot(t.at[1] - was.at[1]);
    let mut like: Vec<&Thing> = all.iter().filter(|t| t.what == was.what && t.names == was.names).collect();
    like.sort_by(|a, b| far(a).total_cmp(&far(b)));
    match like.as_slice() {
        [one] => Some(one),
        [a, b, ..] if far(a) < 4.0 && far(b) > 8.0 => Some(a),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn thing(what: What, name: &str, at: [f64; 4]) -> Thing {
        Thing { names: vec![name.into()], what, at, path: Vec::new(), value: String::new(), el: None }
    }

    const SCREEN: [f64; 4] = [0.0, 0.0, 1512.0, 982.0];
    // These share what was in the last lists.
    static ALONE: Mutex<()> = Mutex::new(());

    #[test]
    fn a_row_goes_by_the_words_in_it() {
        let all = vec![
            thing(What::Row, "Unread, Sender: Leah, Subject: Trip", [300.0, 200.0, 250.0, 60.0]),
            thing(What::Text, "Leah", [310.0, 205.0, 60.0, 16.0]),
            thing(What::Text, "9:14", [500.0, 205.0, 40.0, 16.0]),
            thing(What::Button, "Flag", [520.0, 230.0, 20.0, 20.0]),
        ];
        let kept = usable(all, &[], SCREEN);
        let names: Vec<_> = kept.iter().map(|t| (t.what, t.names.join("|"))).collect();
        assert_eq!(names.len(), 3);
        assert!(names.contains(&(What::Row, "Unread, Sender: Leah, Subject: Trip|Leah".into())) && names.contains(&(What::Text, "9:14".into())) && names.contains(&(What::Button, "Flag".into())));
        assert!(quick::called(&kept, "Leah").is_some_and(|t| t.what == What::Row) && line(7, kept.iter().find(|t| t.what == What::Row).unwrap(), None).starts_with("7 row Unread, Sender: Leah"));
    }

    #[test]
    fn leaves_out_what_is_private_or_out_of_sight() {
        let all = vec![
            thing(What::Field, "Subject", [100.0, 200.0, 400.0, 20.0]),
            thing(What::Button, "Send", [100.0, 100.0, 60.0, 20.0]),
            thing(What::Text, "Send", [110.0, 102.0, 40.0, 16.0]),
            thing(What::Text, "New message", [100.0, 60.0, 90.0, 16.0]),
            thing(What::Button, "Copy password", [900.0, 300.0, 60.0, 20.0]),
            thing(What::Text, "correct horse", [980.0, 300.0, 100.0, 20.0]),
            thing(What::Button, "Far below", [100.0, 2000.0, 60.0, 20.0]),
        ];
        let names = |hidden: &[[f64; 4]]| usable(all.clone(), hidden, SCREEN).into_iter().map(|t| t.names[0].clone()).collect::<Vec<_>>();
        assert_eq!(names(&[[850.0, 250.0, 400.0, 300.0]]), ["New message", "Send", "Subject"]);
        assert_eq!(names(&[SCREEN]), Vec::<String>::new());
        assert_eq!(names(&[]).len(), 5);
        let many = (0..400).map(|i| thing(if i % 2 == 0 { What::Text } else { What::Link }, &format!("x{i}"), [f64::from(i % 20) * 50.0, f64::from(i / 20) * 30.0, 20.0, 10.0])).collect();
        assert_eq!(usable(many, &[], SCREEN).len(), MOST);
    }

    #[test]
    fn tells_what_stands_by_each_of_several() {
        let _alone = lock(&ALONE);
        // A list with a box before each line, and a grid with a heart over each product.
        let mut all = vec![];
        for (i, t) in ["Return the books", "Call grandma", "Water the plants"].iter().enumerate() {
            let y = 130.0 + i as f64 * 52.0;
            all.extend([thing(What::Check, "Mark as completed", [300.0, y, 26.0, 26.0]), thing(What::Text, t, [340.0, y, 500.0, 26.0])]);
        }
        assert_eq!(besides(&all).into_iter().step_by(2).collect::<Vec<_>>(), ["Return the books", "Call grandma", "Water the plants"].map(|s| Some(s.to_string())));
        assert!(besides(&all).iter().skip(1).step_by(2).all(Option::is_none));
        let mut shop = vec![thing(What::Text, "Size", [30.0, 200.0, 100.0, 22.0])];
        for (i, t) in ["Court white", "Smash black", "Samba green", "Skool black"].iter().enumerate() {
            let (x, y) = (330.0 + (i % 2) as f64 * 290.0, 400.0 + (i / 2) as f64 * 340.0);
            shop.extend([thing(What::Button, "Add to wishlist", [x + 220.0, y - 200.0, 34.0, 34.0]), thing(What::Link, t, [x, y, 200.0, 24.0]), thing(What::Text, "79.95", [x, y + 30.0, 80.0, 22.0])]);
        }
        assert_eq!(besides(&shop).into_iter().flatten().collect::<Vec<_>>(), ["Court white", "Smash black", "Samba green", "Skool black"]);
        lock(&KNOWN).1.extend([(9101, shop[1].clone()), (9102, shop[4].clone())]);
        lock(&BESIDE).insert(9102, "Smash black".into());
        assert_eq!((told("Add to wishlist [Smash black] 99"), name_of(9102)), (Some((9102, "Add to wishlist".into())), Some("Add to wishlist [Smash black]".into())));
        assert_eq!((told("Add to wishlist [Smash black]"), told("add to wishlist Smash black"), told("Add to wishlist"), told("Add to wishlist [Samba]")), (Some((9102, "Add to wishlist".into())), Some((9102, "Add to wishlist".into())), None, None));
        lock(&KNOWN).1.retain(|k| k.0 < 9000);
    }

    #[test]
    fn a_name_corrects_its_number() {
        let _alone = lock(&ALONE);
        lock(&KNOWN).1.extend([(9001, thing(What::Button, "Print page", [0.0; 4])), (9002, thing(What::Button, "Reload it", [0.0; 4])), (9003, thing(What::Link, "9001 results", [0.0; 4]))]);
        let names = |n: u64, on: &str| meant(&json!({ "n": n, "on": on })).into_iter().map(|t| t.names[0].clone()).collect::<Vec<_>>();
        assert_eq!((names(9001, ""), names(9001, "Print")), (vec!["Print page".to_string()], vec!["Print page".to_string()]));
        assert_eq!((names(9001, "Reload it"), names(9009, "Reload it"), names(9002, "Nowhere to be seen")), (vec!["Reload it".to_string()], vec!["Reload it".to_string()], Vec::new()));
        // Two events of which it wrote only the beginning of the name, and the number behind that.
        lock(&KNOWN).1.extend([(9201, thing(What::Button, "Clean my room, 14:00 to 15:00", [500.0, 500.0, 90.0, 20.0])), (9202, thing(What::Button, "Clean my room, 17:00 to 18:00", [600.0, 500.0, 90.0, 20.0]))]);
        assert!(!known("Clean my room") && !named_so("Clean my room 9202") && goes_by(9202, "Clean my room") && !goes_by(9001, "Clean my room"));
        assert!(goes_by(9001, "Print page") && !goes_by(9001, "Week") && !goes_by(9009, "Print page"));
        lock(&KNOWN).1.retain(|k| k.0 < 9000);
    }

    // What a click by number waits for in the window in front. Only reads: cargo test --release what_a_click -- --ignored --nocapture
    #[test]
    #[ignore]
    fn what_a_click_waits_for() {
        let timed = |what: &str, f: &mut dyn FnMut() -> usize| {
            let mut all: Vec<(u128, usize)> = (0..15).map(|_| (Instant::now(), f())).map(|(t, n)| (t.elapsed().as_micros(), n)).collect();
            all.sort_unstable();
            println!("{what}: {:.1} ms, slowest {:.1} ({})", all[7].0 as f64 / 1000.0, all[14].0 as f64 / 1000.0, all[7].1);
        };
        let r = read();
        println!("in front: {}, all of it: {}", r.app, r.whole);
        timed("the whole window again", &mut || read().all.len());
        let these: Vec<&Thing> = r.all.iter().filter(|t| t.what != What::Text).collect();
        let found: Vec<bool> = these.iter().map(|t| still(t).is_some_and(|a| a == quick::middle(&t.at))).collect();
        println!("asked for directly: {} of {}", found.iter().filter(|f| **f).count(), found.len());
        for t in these.iter().zip(&found).filter(|(_, f)| **f).map(|(t, _)| t).take(3) {
            timed(&format!("  {:?} directly", t.what), &mut || usize::from(still(t).is_some()));
        }
        let mid = these.first().map_or((400.0, 400.0), |t| quick::middle(&t.at));
        timed("what is at a point", &mut || ax::at(mid.0, mid.1).0.len());
        timed("a question of macOS", &mut || usize::from(mac::question().is_some()));
        timed("private areas", &mut || private::areas().len());
        timed("windows", &mut || mac::windows().len());
        timed("where the keys go", &mut || ax::focus().field.len());
    }

    #[test]
    fn knows_what_a_click_is_meant_for() {
        let _alone = lock(&ALONE);
        *lock(&KNOWN) = (2, [(1, thing(What::Button, "Send message", SCREEN)), (2, thing(What::Tab, "Timers", SCREEN))].into());
        let of = |a: Value| meant(&a).iter().flat_map(|t| t.names.clone()).collect::<Vec<_>>();
        assert_eq!((of(json!({ "n": 2 })), of(json!({ "on": "the message button" })), of(json!({ "on": "the timers tab" }))), (vec!["Timers".to_string()], vec!["Send message".to_string()], vec!["Timers".to_string()]));
        assert!(of(json!({ "n": 3 })).is_empty() && of(json!({ "on": "Alarms" })).is_empty() && of(json!({ "x": 1, "y": 1, "on": "Timers" })).is_empty() && of(json!({})).is_empty());
        *lock(&KNOWN) = (2, [(1, thing(What::Tab, "Timers", [10.0, 10.0, 50.0, 20.0])), (2, thing(What::Tab, "Timers", [100.0, 40.0, 50.0, 20.0]))].into());
        assert_eq!((around(&meant(&json!({ "n": 1 }))), around(&meant(&json!({ "on": "the timers tab" }))), around(&meant(&json!({ "on": "Alarms" })))), (Some([10.0, 10.0, 50.0, 20.0]), Some([10.0, 10.0, 140.0, 50.0]), None));
        lock(&KNOWN).1.clear();
    }

    #[test]
    fn finds_the_same_thing_again() {
        let was = thing(What::Button, "Add", [100.0, 100.0, 40.0, 20.0]);
        let moved = thing(What::Button, "Add", [100.0, 160.0, 40.0, 20.0]);
        assert_eq!(same(std::slice::from_ref(&moved), &was).unwrap().at[1], 160.0);
        assert_eq!(same(&[moved.clone(), was.clone()], &was).unwrap().at[1], 100.0);
        // Two alike, and neither is where it was: clicking either would be a guess.
        assert!(same(&[moved, thing(What::Button, "Add", [300.0, 100.0, 40.0, 20.0])], &was).is_none());
        assert!(same(&[thing(What::Button, "Remove", was.at)], &was).is_none() && same(&[thing(What::Field, "Add", was.at)], &was).is_none());
    }
}
