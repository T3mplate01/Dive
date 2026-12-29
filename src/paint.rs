// What Dive puts on the screen when asked: words and things in other colors, which stay with them as they move, and drawings.
use crate::engine::{Shared, b64, home, lock, run};
use crate::face::Rect;
use crate::ink::{self, Canvas, Look, Paint, Picture, Rgb, Sample, Span, Word};
use crate::{mac, view};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
struct Change {
    find: String,
    // Only some of its letters.
    part: String,
    letter: Option<usize>,
    // Only one of the places it is found, counted from the top or nearest to a point.
    nth: Option<usize>,
    near: Option<(f64, f64)>,
    // In points on the screen.
    area: Option<[f64; 4]>,
    from: Option<Rgb>,
    ink: Option<Paint>,
    back: Option<Paint>,
    // It disappears, or other words come in its place.
    gone: bool,
    say: Option<String>,
}

impl Change {
    fn cycles(&self) -> bool {
        [self.ink, self.back].contains(&Some(Paint::Cycle))
    }

    fn same_target(&self, o: &Change) -> bool {
        let words = |c: &Change| (ink::low(&c.find), ink::low(&c.part), c.letter, c.nth);
        let area = match (self.area, o.area) {
            (Some(a), Some(b)) => {
                let side = |k: usize| ((a[k] + a[k + 2]).min(b[k] + b[k + 2]) - a[k].max(b[k])).max(0.0);
                let both = side(0) * side(1);
                both > 0.5 * (a[2] * a[3] + b[2] * b[3] - both)
            }
            (a, b) => a == b,
        };
        words(self) == words(o) && self.near == o.near && self.from == o.from && area
    }
}

struct Rule {
    change: Change,
    // The windows it was found in, by number; None is the desktop or the menu bar. It never spreads to others.
    homes: Vec<Option<u32>>,
    // For one place out of several: the words around it, to know it again.
    around: Option<Vec<String>>,
    // For a thing instead of words: how it looks and where its window was, to find it again.
    looks: Option<(Sample, Option<mac::Win>)>,
    // For something taken away: what is around it, since the thing itself may move, like an ad.
    rim: Option<Sample>,
}

#[derive(Default)]
struct State {
    rules: Vec<Rule>,
    // The windows the colors on the screen are over: where to look, and what was there.
    over: Vec<((f64, f64), Option<mac::Win>)>,
    watched: bool,
    // The colors changed without a new look at the screen.
    stale: bool,
    // The windows with colors in them at the last look, as numbers.
    seen: Vec<u64>,
    // Personal details are covered with black, and these words too.
    cover: Option<Vec<String>>,
}

static STATE: Mutex<State> = Mutex::new(State { rules: Vec::new(), over: Vec::new(), watched: false, stale: false, seen: Vec::new(), cover: None });
// Each drawing's name, and whether it moves.
static DRAWN: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
// Dive's own small cards: where each begins and how tall it is.
static CARDS: Mutex<Vec<(String, f64, f64)>> = Mutex::new(Vec::new());
// macOS prepares its careful reading once for every new version of Dive, which takes half a minute; until then the quick one has to do.
static READY: AtomicBool = AtomicBool::new(false);

pub fn get_ready(sh: &Shared) {
    if let Ok(me) = std::env::current_exe() {
        let mut c = std::process::Command::new(me);
        c.arg("ready").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        if run(c, None, Duration::from_secs(180)).is_ok() {
            READY.store(true, SeqCst);
            sh.log("Ready to read small print on the screen");
        }
    }
}

fn read_change(v: &Value) -> Result<Option<Change>, String> {
    let s = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let n = |k: &str| v[k].as_u64().filter(|n| *n > 0).map(|n| n as usize);
    let paint = |k: &str| match s(k) {
        t if t.is_empty() => Ok(None),
        t => ink::color(&t).map(Some).ok_or(format!("I don't know the color {t}: give a hex color like #1f8a4c")),
    };
    let point = v["x"].as_f64().zip(v["y"].as_f64()).map(|(x, y)| mac::to_points(x, y));
    let size = v["w"].as_f64().zip(v["h"].as_f64()).filter(|(w, h)| *w > 0.0 && *h > 0.0).map(|(w, h)| (w * mac::scale(), h * mac::scale()));
    let area = point.zip(size).map(|((x, y), (w, h))| [x - w / 2.0, y - h / 2.0, w, h]);
    // "Everything blue" is the whole screen, not only its words.
    let all_of = !s("from").is_empty() && ["", "*"].contains(&s("find").as_str());
    let (_, _, sw, sh) = mac::screen();
    let undo = ["original", "normal", "none"].contains(&s("color").to_lowercase().as_str());
    let c = Change {
        find: if all_of { String::new() } else { s("find") },
        part: s("part"),
        letter: n("letter"),
        nth: n("nth"),
        near: point.filter(|_| area.is_none() && !s("find").is_empty() && !all_of),
        area: area.or(all_of.then_some([0.0, 0.0, sw, sh])),
        from: match paint("from")? {
            Some(Paint::One(c)) => Some(c),
            _ => None,
        },
        ink: if undo { None } else { paint("color")? },
        back: if undo { None } else { paint("background")? },
        gone: v["gone"] == true || v["with"].is_string(),
        say: v["with"].as_str().map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty()),
    };
    if undo {
        take_back(&c);
        return Ok(None);
    }
    if c.find.is_empty() && c.area.is_none() {
        return Err("Give find, the words on the screen, or x, y, w and h around a thing".into());
    }
    if c.say.is_some() && c.find.is_empty() {
        return Err("Give find, the words that are there now".into());
    }
    if !c.gone && c.ink.is_none() && c.back.is_none() {
        return Err("Give a color or a background".into());
    }
    Ok(Some(c))
}

// "original": the same words lose their colors, or everything does if none are named.
fn take_back(c: &Change) {
    let meets = |a: [f64; 4], b: [f64; 4]| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
    lock(&STATE).rules.retain(|r| match (c.find.is_empty(), c.area, r.change.area) {
        (false, ..) if c.find != "*" => (ink::low(&r.change.find) != ink::low(&c.find) && !says(&r.change, &c.find)) || !(c.part.is_empty() || ink::low(&c.part) == ink::low(&r.change.part)),
        (true, Some(a), Some(b)) => !meets(a, b),
        (true, Some(_), None) => true,
        _ => false,
    });
}

fn says(c: &Change, words: &str) -> bool {
    c.say.as_ref().is_some_and(|s| ink::low(s) == ink::low(words))
}

// Words that Dive put there itself are not on the real screen: a change to them is one to what is under them.
fn meant(rules: &[Rule], c: Change) -> Change {
    let Some(r) = rules.iter().map(|r| &r.change).find(|r| !c.find.is_empty() && says(r, &c.find)) else { return c };
    Change { ink: c.ink.or(r.ink), back: None, gone: true, say: if c.gone { c.say } else { r.say.clone() }, ..r.clone() }
}

pub fn middle(all: &[Word], place: &[Span]) -> (f64, f64) {
    let at = all[place[0].0].at;
    (at.x + at.w / 2.0, at.y + at.h / 2.0)
}

fn words_around(all: &[Word], place: &[Span]) -> Vec<String> {
    let (a, b) = (place[0].0 as isize, place[place.len() - 1].0 as isize);
    (a - 3..a).chain(b + 1..b + 4).map(|i| usize::try_from(i).ok().and_then(|i| all.get(i)).map_or(String::new(), |w| w.text.to_lowercase())).collect()
}

fn home_of(windows: &[mac::Win], (x, y): (f64, f64)) -> Option<mac::Win> {
    windows.iter().find(|w| x >= w.at[0] && y >= w.at[1] && x < w.at[0] + w.at[2] && y < w.at[1] + w.at[3]).copied()
}

struct Screen<'a> {
    p: &'a Picture,
    words: &'a [Word],
    windows: &'a [mac::Win],
    // Pixels of the picture for each point on the screen.
    dense: f64,
}

impl Screen<'_> {
    fn points(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (x / self.dense, y / self.dense)
    }

    fn home(&self, at: (f64, f64)) -> Option<u32> {
        home_of(self.windows, self.points(at)).map(|w| w.id)
    }

    fn pixels(&self, a: [f64; 4]) -> Rect {
        Rect { x: a[0] * self.dense, y: a[1] * self.dense, w: a[2] * self.dense, h: a[3] * self.dense }
    }
}

// Works out where a new change goes.
fn settle(change: Change, s: &Screen) -> Result<Rule, String> {
    let area = change.area.map(|a| s.pixels(a));
    if change.find.is_empty() {
        let a = area.unwrap_or_default();
        let mid = (a.x + a.w / 2.0, a.y + a.h / 2.0);
        let rim = if change.gone { ink::remember_around(s.p, a) } else { None };
        return Ok(Rule { homes: vec![s.home(mid)], around: None, rim, looks: ink::remember(s.p, a).map(|l| (l, home_of(s.windows, s.points(mid)))), change });
    }
    let mut places = ink::find(s.words, &change.find);
    if let Some(a) = area {
        places.retain(|p| {
            let (x, y) = middle(s.words, p);
            x >= a.x && y >= a.y && x <= a.x + a.w && y <= a.y + a.h
        });
    }
    if places.is_empty() {
        return Err(format!("\"{}\" is not on the screen", change.find));
    }
    let count = places.len();
    if let Some((x, y)) = change.near {
        let far = |p: &Vec<Span>| {
            let (px, py) = s.points(middle(s.words, p));
            (px - x).hypot(py - y)
        };
        places = places.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).into_iter().collect();
    } else if let Some(n) = change.nth {
        places.sort_by(|a, b| middle(s.words, a).1.total_cmp(&middle(s.words, b).1));
        places = places.into_iter().nth(n - 1).into_iter().collect();
        if places.is_empty() {
            return Err(format!("\"{}\" is only there {count} times", change.find));
        }
    }
    if (!change.part.is_empty() || change.letter.is_some()) && places.iter().all(|p| ink::letters(s.words, p, &change.part, change.letter).is_empty()) {
        return Err(format!("\"{}\" has no such letter", change.find));
    }
    let one = change.near.is_some() || change.nth.is_some();
    let mut homes: Vec<Option<u32>> = places.iter().map(|p| s.home(middle(s.words, p))).collect();
    homes.sort();
    homes.dedup();
    Ok(Rule { around: one.then(|| words_around(s.words, &places[0])), homes, looks: None, rim: None, change })
}

// Paints one change wherever it belongs now; returns a point in each place, in points on the screen.
fn paint(r: &Rule, s: &Screen, canvas: &mut Canvas, texts: &mut Vec<Value>) -> Vec<(f64, f64)> {
    let look = Look { ink: r.change.ink, back: r.change.back };
    let Some(mut places) = (!r.change.find.is_empty()).then(|| ink::find(s.words, &r.change.find)) else {
        let Some(((sample, was), a)) = r.looks.as_ref().zip(r.change.area) else { return Vec::new() };
        let moved = was.and_then(|w| s.windows.iter().find(|n| n.id == w.id).map(|n| (n.at[0] - w.at[0], n.at[1] - w.at[1]))).unwrap_or_default();
        let shift = ((moved.0 * s.dense).round(), (moved.1 * s.dense).round());
        let here = (shift.0 as isize, shift.1 as isize);
        let stays = || r.rim.as_ref().filter(|rim| ink::still_there(s.p, rim, here)).map(|_| shift.1);
        let Some(down) = ink::follow(s.p, sample, here).or_else(stays) else { return Vec::new() };
        let a = s.pixels(a);
        let a = Rect { x: a.x + shift.0, y: a.y + down, ..a };
        let mid = (a.x + a.w / 2.0, a.y + a.h / 2.0);
        let home = r.homes.contains(&s.home(mid));
        if home && r.change.gone {
            let (xs, ys) = s.p.bounds(a);
            ink::vanish(s.p, &xs, &ys, canvas);
            return vec![s.points(mid)];
        }
        let there = home && ink::paint_area(s.p, a, r.change.from, look, canvas);
        return if there { vec![s.points(mid)] } else { Vec::new() };
    };
    places.retain(|p| r.homes.contains(&s.home(middle(s.words, p))));
    if let Some(a) = &r.around {
        let alike = |p: &Vec<Span>| words_around(s.words, p).iter().zip(a).filter(|(x, y)| x == y).count();
        places = places.into_iter().max_by_key(alike).filter(|p| alike(p) * 2 >= a.len()).into_iter().collect();
    }
    let some = !r.change.part.is_empty() || r.change.letter.is_some();
    if r.change.gone {
        let mut done = Vec::new();
        for place in &places {
            let spans = if some { ink::letters(s.words, place, &r.change.part, r.change.letter) } else { place.clone() };
            let Some(was) = ink::vanish_text(s.p, s.words, &spans, canvas) else { continue };
            done.push(s.points(middle(s.words, place)));
            let Some(say) = &r.change.say else { continue };
            let old: Vec<String> = spans.iter().filter(|w| s.words[w.0].line == s.words[spans[0].0].line).map(|w| s.words[w.0].text.chars().skip(w.1.start).take(w.1.len()).collect()).collect();
            let color = match r.change.ink {
                Some(Paint::Rainbow) => "rainbow".into(),
                Some(Paint::Cycle) => "cycle".into(),
                Some(Paint::One(c)) => css(c),
                None => css(was.ink),
            };
            let k = s.dense;
            texts.push(json!({ "text": say, "old": old.join(" "), "x": was.at.x / k, "y": was.at.y / k, "w": was.at.w / k, "h": was.at.h / k, "room": was.room / k, "mid": was.mid.map(|m| m / k), "bold": was.bold, "color": color }));
        }
        return done;
    }
    places
        .iter()
        .filter(|p| ink::paint_text(s.p, s.words, &if some { ink::letters(s.words, p, &r.change.part, r.change.letter) } else { p.to_vec() }, look, canvas))
        .map(|p| s.points(middle(s.words, p)))
        .collect()
}

fn css(c: Rgb) -> String {
    format!("rgb({:.0},{:.0},{:.0})", c[0], c[1], c[2])
}

fn hide(sh: &Shared) {
    sh.send(json!({ "t": "paint", "hide": true }));
}

const BLACK: &str = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'><rect width='100%' height='100%'/></svg>";

fn black(at: [f64; 4]) -> Value {
    json!({ "x": at[0], "y": at[1], "w": at[2], "h": at[3], "src": BLACK })
}

// Email addresses, numbers long enough for a phone, a card or an account, and the words they named.
fn personal(all: &[Word], named: &[String]) -> Vec<Rect> {
    let mut hit = vec![false; all.len()];
    let line = |i: usize, j: usize| all.get(j).is_some_and(|w| w.line == all[i].line);
    let figures = |t: &str| t.chars().any(|c| c.is_ascii_digit()) && t.chars().all(|c| c.is_ascii_digit() || "+()-./".contains(c));
    let digits = |t: &str| t.chars().filter(char::is_ascii_digit).count();
    let date = |t: &str| {
        let p: Vec<usize> = t.split(['-', '/', '.']).map(str::len).collect();
        matches!(p[..], [4, 1..=2, 1..=2] | [1..=2, 1..=2, 4 | 2])
    };
    let amount = |t: &str| t.contains('.') && t.split('.').enumerate().all(|(i, p)| p.len() == 3 || i == 0 && (1..=3).contains(&p.len()));
    for i in 0..all.len() {
        let t = all[i].text.as_str();
        if let Some((name, host)) = t.split_once('@').filter(|(_, h)| h.contains('.')) {
            hit[i] = !host.is_empty();
            if name.is_empty() && i > 0 && line(i, i - 1) {
                hit[i - 1] = true;
            }
        }
        if figures(t) && (i == 0 || !line(i, i - 1) || !figures(&all[i - 1].text)) {
            let end = (i..all.len()).take_while(|j| line(i, *j) && figures(&all[*j].text)).last().unwrap_or(i);
            let whole: String = all[i..=end].iter().map(|w| w.text.as_str()).collect();
            if (8..=19).contains(&digits(&whole)) && !(i == end && (date(t) || amount(t))) {
                hit[i..=end].fill(true);
            }
        }
        // An account number: a country, two digits, and the rest in groups.
        let c: Vec<char> = t.chars().collect();
        if c.len() >= 4 && c[..2].iter().all(char::is_ascii_uppercase) && c[2..4].iter().all(char::is_ascii_digit) {
            let group = |t: &str| t.len() <= 4 && t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
            let end = (i + 1..all.len()).take_while(|j| line(i, *j) && group(&all[*j].text)).last().unwrap_or(i);
            if (15..=34).contains(&all[i..=end].iter().map(|w| w.text.len()).sum::<usize>()) {
                hit[i..=end].fill(true);
            }
        }
    }
    named.iter().flat_map(|n| ink::find(all, n)).flatten().for_each(|(i, _)| hit[i] = true);
    let mut boxes: Vec<(usize, Rect)> = Vec::new();
    for (i, w) in all.iter().enumerate().filter(|(i, _)| hit[*i]) {
        let pad = w.at.h * 0.2;
        let r = Rect { x: w.at.x - pad, y: w.at.y - pad, w: w.at.w + 2.0 * pad, h: w.at.h + 2.0 * pad };
        match boxes.last_mut() {
            // The gap between two of them would tell how they are divided.
            Some((last, b)) if *last + 1 == i && line(i, *last) => {
                let (x, y) = (b.x.min(r.x), b.y.min(r.y));
                *b = Rect { x, y, w: (b.x + b.w).max(r.x + r.w) - x, h: (b.y + b.h).max(r.y + r.h) - y };
                *last = i;
            }
            _ => boxes.push((i, r)),
        }
    }
    boxes.into_iter().map(|b| b.1).collect()
}

// Black over what is personal, on every window, until they say it can be seen again.
pub fn cover(sh: &Arc<Shared>, m: &Value) -> Result<String, String> {
    let mut st = lock(&STATE);
    if m["on"] == false {
        st.cover.take().ok_or("Nothing was covered")?;
        refresh(sh, &mut st, Vec::new(), true)?;
        return Ok("Nothing is covered any more".into());
    }
    let named = m["words"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|w| !w.is_empty()).map(String::from).collect();
    st.cover = Some(named);
    if let Err(e) = refresh(sh, &mut st, Vec::new(), true) {
        st.cover = None;
        return Err(e);
    }
    follow(sh, &mut st);
    Ok(format!("Covered: email addresses, phone, card and account numbers and the words you gave. New ones are covered within a second. {UNSEEN}"))
}

fn follow(sh: &Arc<Shared>, st: &mut State) {
    if !std::mem::replace(&mut st.watched, true) {
        let sh = sh.clone();
        std::thread::spawn(move || watch(&sh));
    }
}

fn look_of(p: &Picture, dense: f64, windows: &[mac::Win], rules: &[Rule]) -> Vec<u64> {
    let mut homes: Vec<Option<u32>> = rules.iter().flat_map(|r| r.homes.iter().copied()).collect();
    homes.sort();
    homes.dedup();
    if homes.contains(&None) {
        return vec![p.fingerprint([0.0, 0.0, p.w as f64, p.h as f64])];
    }
    windows.iter().filter(|w| homes.contains(&Some(w.id))).map(|w| p.fingerprint(w.at.map(|v| v * dense))).collect()
}

// Looks at the screen and shows every change where it belongs now. New ones are settled first. Unless forced, a screen that is still the same is left alone.
fn refresh(sh: &Shared, st: &mut State, new: Vec<Change>, force: bool) -> Result<(usize, Vec<String>), String> {
    let p = view::whole()?;
    let windows = mac::windows();
    let dense = p.w as f64 / mac::screen().2;
    let whole = [p.w as f64, p.h as f64];
    let look = |rules: &[Rule], covers: bool| if covers { vec![p.fingerprint([0.0, 0.0, whole[0], whole[1]])] } else { look_of(&p, dense, &windows, rules) };
    if new.is_empty() && !force && st.seen == look(&st.rules, st.cover.is_some()) {
        return Ok((0, Vec::new()));
    }
    let words = if st.cover.is_some() || new.iter().chain(st.rules.iter().map(|r| &r.change)).any(|c| !c.find.is_empty()) { ink::words(&p, READY.load(SeqCst)) } else { Vec::new() };
    let s = Screen { p: &p, words: &words, windows: &windows, dense };
    // What is there is colored, even when something else asked for is not.
    let (fresh, missing): (Vec<_>, Vec<_>) = new.into_iter().map(|c| settle(meant(&st.rules, c), &s)).partition(Result::is_ok);
    let (fresh, missing): (Vec<Rule>, Vec<String>) = (fresh.into_iter().flatten().collect(), missing.into_iter().filter_map(Result::err).collect());
    if fresh.is_empty() && !missing.is_empty() {
        return Err(missing.join(". "));
    }
    let count = fresh.len();
    for mut f in fresh {
        // New words for something that already had a color keep it.
        if f.change.say.is_some() && f.change.ink.is_none() {
            f.change.ink = st.rules.iter().find(|r| r.change.same_target(&f.change)).and_then(|r| r.change.ink);
        }
        st.rules.retain(|r| !r.change.same_target(&f.change));
        st.rules.push(f);
    }
    // What keeps changing color is laid apart from the rest, still in the order it was asked.
    let mut layers: Vec<(bool, Canvas)> = Vec::new();
    let mut spots: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut texts = Vec::new();
    for r in &st.rules {
        let cycles = r.change.cycles() && !r.change.gone;
        if layers.last().is_none_or(|l| l.0 != cycles) {
            layers.push((cycles, Canvas::new(&p)));
        }
        spots.extend(layers.last_mut().map(|l| paint(r, &s, &mut l.1, &mut texts)));
    }
    let newest = spots.iter().rev().take(count).map(Vec::len).max().unwrap_or(0);
    if count > 0 && spots.iter().rev().take(count).any(Vec::is_empty) {
        st.rules.truncate(spots.len() - count);
        return Err("Nothing there stands out enough to color".into());
    }
    let hidden: Vec<[f64; 4]> = st.cover.iter().flat_map(|named| personal(&words, named)).map(|r| [r.x, r.y, r.w, r.h].map(|v| v / dense)).collect();
    st.over = spots.concat().into_iter().chain(hidden.iter().map(|a| (a[0] + a[2] / 2.0, a[1] + a[3] / 2.0))).map(|at| (at, home_of(&windows, at))).collect();
    let mut all = laid(&s, &layers, &texts);
    all["all"].as_array_mut().into_iter().for_each(|l| l.extend(hidden.iter().map(|a| black(*a))));
    sh.send(all);
    st.seen = look(&st.rules, st.cover.is_some());
    Ok((newest, missing))
}

// What the screen layer shows.
fn laid(s: &Screen, layers: &[(bool, Canvas)], texts: &[Value]) -> Value {
    let all: Vec<Value> = layers
        .iter()
        .flat_map(|(cycles, canvas)| canvas.patches(s.p).into_iter().map(move |q| (*cycles, q)))
        .filter_map(|(cycles, q)| Some(json!({ "cycle": cycles, "x": q.x as f64 / s.dense, "y": q.y as f64 / s.dense, "w": q.w as f64 / s.dense, "h": q.h as f64 / s.dense, "src": format!("data:image/png;base64,{}", b64(&q.png(s.p)?)) })))
        .collect();
    json!({ "t": "paint", "all": all, "texts": texts })
}

// Otherwise the AI looks, sees nothing new and does it all again.
pub const UNSEEN: &str = "The user sees it; your screenshots never show your own colors and drawings, so there is nothing to check.";

fn colored(n: usize, m: &Value) -> String {
    let where_ = if n == 1 { String::new() } else { format!(" everywhere it is on the screen, {n} places") };
    let all = |k: &str| m.as_array().is_some_and(|l| l.iter().all(|c| !c[k].is_null()));
    let did = if all("with") { "Changed the words" } else if all("gone") { "Gone from view" } else { "Colored" };
    format!("{did}{where_}. {UNSEEN}")
}

pub fn recolor(sh: &std::sync::Arc<Shared>, m: &Value) -> Result<String, String> {
    let list = m.as_array().filter(|l| !l.is_empty()).ok_or("Give at least one change")?;
    let before = lock(&STATE).rules.len();
    let new = list.iter().map(read_change).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect::<Vec<_>>();
    let mut st = lock(&STATE);
    if new.is_empty() {
        let gone = before - st.rules.len();
        if gone == 0 {
            return Err("That has no color of mine".into());
        }
        refresh(sh, &mut st, new, true)?;
        return Ok("The original colors are back".into());
    }
    let (n, missing) = refresh(sh, &mut st, new, true)?;
    follow(sh, &mut st);
    if !missing.is_empty() {
        return Ok(format!("{} But {}.", colored(n, m), missing.join(", ")));
    }
    Ok(colored(n, m))
}

// The same check on a picture file instead of the screen, for trying things without showing them.
pub fn try_recolor(file: &Path, m: &Value) -> Result<String, String> {
    let p = Picture::open(file).ok_or("Could not see the screen")?;
    let words = ink::words(&p, false);
    let s = Screen { p: &p, words: &words, windows: &[], dense: p.w as f64 / mac::screen().2 };
    let mut canvas = Canvas::new(&p);
    let mut n = 0;
    for c in m.as_array().filter(|l| !l.is_empty()).ok_or("Give at least one change")? {
        if let Some(c) = read_change(c)? {
            n = n.max(paint(&settle(c, &s)?, &s, &mut canvas, &mut Vec::new()).len());
        }
    }
    Ok(colored(n, m))
}

pub fn clear(sh: &Shared) {
    let mut st = lock(&STATE);
    (st.rules, st.over) = (Vec::new(), Vec::new());
    lock(&DRAWN).clear();
    lock(&BOUND).clear();
    // "Clear the screen" is about drawings; what is personal is only shown again when they say so.
    if st.cover.is_some() {
        st.stale = true;
        return sh.send(json!({ "t": "erase" }));
    }
    sh.send(json!({ "t": "paint", "all": [] }));
    sh.send(json!({ "t": "erase" }));
}

// Colors lie over the screen, so they have to follow what is under them. They hide at once when it scrolls or its window moves,
// and come back in the right place when it is still.
fn watch(sh: &Shared) {
    const CALM: Duration = Duration::from_millis(220);
    // Pages also change by themselves.
    const LOOK_AGAIN: Duration = Duration::from_secs(3);
    // Smooth scrolling and slow pages go on moving after the last scroll or key.
    const SETTLED: Duration = Duration::from_millis(600);
    let mut again = LOOK_AGAIN;
    let (mut hidden, mut stir, mut since, mut looked) = (false, mac::stirred(), None::<(Instant, Instant)>, Instant::now());
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let mut st = lock(&STATE);
        if st.rules.is_empty() && st.cover.is_none() {
            (st.watched, st.stale) = (false, false);
            return;
        }
        let now = mac::stirred();
        let windows = mac::windows();
        let left = st.over.iter().any(|(at, was)| home_of(&windows, *at) != *was);
        let scrolled = now.scrolls != stir.scrolls && home_of(&windows, mac::pointer()).is_none_or(|w| st.cover.is_some() || st.rules.iter().any(|r| r.homes.contains(&Some(w.id))));
        if left || scrolled {
            if !std::mem::replace(&mut hidden, true) {
                match &st.cover {
                    // Nobody may see it in the moment it moves.
                    Some(_) => {
                        let mut over: Vec<[f64; 4]> = st.over.iter().filter_map(|o| o.1).map(|w| w.id).filter_map(|id| windows.iter().find(|w| w.id == id)).chain(home_of(&windows, mac::pointer()).iter()).map(|w| w.at).collect();
                        over.dedup();
                        sh.send(json!({ "t": "paint", "all": over.into_iter().map(black).collect::<Vec<_>>(), "texts": [] }));
                    }
                    None => hide(sh),
                }
            }
            st.over.clear();
        }
        // Typing seldom changes what is colored, and it is a lot of keys.
        if left || now.scrolls != stir.scrolls || now.clicks != stir.clicks || (now.keys != stir.keys && looked.elapsed() > LOOK_AGAIN) {
            since = Some((since.map_or_else(Instant::now, |s| s.0), Instant::now()));
        }
        stir = now;
        let force = std::mem::take(&mut st.stale) || hidden;
        let due = (force && !hidden) || since.map_or(looked.elapsed() > again, |(first, last)| last.elapsed() > CALM || (!hidden && first.elapsed() > CALM * 4));
        if due {
            st.rules.retain(|r| r.homes.iter().any(|h| h.is_none_or(mac::window_exists)));
            if refresh(sh, &mut st, Vec::new(), force).is_ok() {
                hidden = false;
            }
            again = if since.is_some() || st.cover.is_some() { SETTLED } else { LOOK_AGAIN };
            (since, looked) = (None, Instant::now());
        }
    }
}

const PICTURE_MAX: u64 = 12_000_000;

// A picture file named in a drawing goes in as data, since a drawing cannot load anything itself.
fn with_pictures(svg: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = svg;
    while let Some(i) = rest.find("href=") {
        let (before, after) = rest.split_at(i + 5);
        out += before;
        let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'').ok_or("Put quotes around href")?;
        let (link, tail) = after[1..].split_once(quote).ok_or("Put quotes around href")?;
        let file = link.strip_prefix("file://").unwrap_or(link).replace("%20", " ");
        let path = file.strip_prefix("~/").map_or_else(|| file.clone().into(), |f| home().join(f));
        if let Some(piece) = link.strip_prefix("screen:") {
            out += &format!("{quote}{}{quote}", piece_of_screen(piece)?);
        } else if link.starts_with('#') || link.starts_with("data:") {
            out += &format!("{quote}{link}{quote}");
        } else if !path.is_absolute() {
            return Err(format!("{link} is not on this {}: give a picture file's full path", crate::here::PC));
        } else {
            if std::fs::metadata(&path).map_err(|e| format!("{link}: {e}"))?.len() > PICTURE_MAX {
                return Err(format!("{link} is too big to show"));
            }
            let kind = match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
                "jpg" | "jpeg" => "jpeg",
                "svg" => "svg+xml",
                k @ ("png" | "gif" | "webp" | "heic" | "tiff" | "bmp") => k,
                _ => return Err(format!("{link} is not a picture")),
            }
            .to_string();
            out += &format!("{quote}data:image/{kind};base64,{}{quote}", b64(&std::fs::read(&path).map_err(|e| format!("{link}: {e}"))?));
        }
        rest = tail;
    }
    Ok(out + rest)
}

// A copy of a part of the screen, given like 100,200,300,150 in the pixels of the screenshots.
fn piece_of_screen(at: &str) -> Result<String, String> {
    let n: Vec<f64> = at.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    let [x, y, w, h] = <[f64; 4]>::try_from(n).ok().filter(|n| n[2] >= 1.0 && n[3] >= 1.0).ok_or("Write a piece of the screen as screen:x,y,width,height")?;
    if crate::mcp::dry() {
        return Ok("data:image/png;base64,".into());
    }
    let ((l, t), k) = (mac::to_points(x, y), mac::scale());
    let png = view::part([l, t, w * k, h * k]).and_then(|p| p.png()).ok_or("Could not see that piece of the screen")?;
    Ok(format!("data:image/png;base64,{}", b64(&png)))
}

// "Tom & Jerry" is what people write; a drawing needs "Tom &amp; Jerry".
fn plain_ands(svg: &str) -> String {
    let mut parts = svg.split('&');
    let mut out = parts.next().unwrap_or("").to_string();
    for p in parts {
        let entity = p.split_once(';').is_some_and(|(e, _)| !e.is_empty() && e.len() < 9 && e.chars().all(|c| c.is_ascii_alphanumeric() || c == '#'));
        out += if entity { "&" } else { "&amp;" };
        out += p;
    }
    out
}

// SVG that covers the screen, in the same pixels as the screenshots, checked and as one address.
pub fn drawing(svg: &str) -> Result<String, String> {
    let body = svg.trim();
    if body.is_empty() {
        return Err("Give the SVG to draw".into());
    }
    let (w, h) = mac::shot();
    let whole = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 {w} {h}\" preserveAspectRatio=\"none\" font-family=\"-apple-system,system-ui,sans-serif\">{}</svg>",
        plain_ands(body)
    );
    if let Some(e) = ink::xml_error(&whole) {
        return Err(format!("The SVG has a mistake: {}", e.lines().next().unwrap_or("")));
    }
    Ok(format!("data:image/svg+xml;base64,{}", b64(with_pictures(&whole)?.as_bytes())))
}

// A live thing on the screen, like a clock: a small page of its own, without the internet.
pub fn widget(html: &str, m: &Value) -> Result<Value, String> {
    let n = |k: &str| m[k].as_f64();
    let (Some(x), Some(y), Some(w), Some(h)) = (n("x"), n("y"), n("w"), n("h")) else { return Err("With html also give x, y, w and h: its top left corner and its size".into()) };
    if w < 1.0 || h < 1.0 {
        return Err("Its size is too small".into());
    }
    let (l, t) = mac::to_points(x, y);
    Ok(json!({ "html": html, "x": l, "y": t, "w": w, "h": h, "k": mac::scale() }))
}

// How dark everything around the window in front is; 0 is not at all.
static FOCUS: AtomicU64 = AtomicU64::new(0);

pub fn focus(sh: &Arc<Shared>, dark: f64) {
    let dark = dark.clamp(0.0, 95.0) as u64;
    if FOCUS.swap(dark, SeqCst) > 0 || dark == 0 {
        return sh.send(json!({ "t": "focus", "dark": dark }));
    }
    let sh = sh.clone();
    std::thread::spawn(move || {
        let mut last = Value::Null;
        while let dark @ 1.. = FOCUS.load(SeqCst) {
            let now = json!({ "t": "focus", "dark": dark, "at": mac::windows().first().map(|w| w.at) });
            if now != last {
                sh.send(now.clone());
                last = now;
            }
            std::thread::sleep(Duration::from_millis(70));
        }
        sh.send(json!({ "t": "focus", "dark": 0 }));
    });
}

// A small dark card at the right of the screen. The next one comes below those that are still there.
pub fn panel(sh: &Shared, name: &str, title: &str, inside: &str, lines: usize, seconds: Option<f64>) {
    const WIDE: f64 = 300.0;
    let (w, h) = mac::shot();
    let tall = (44.0 + 20.0 * lines as f64).min(f64::from(h) * 0.7);
    let top = {
        let mut cards = lock(&CARDS);
        cards.retain(|c| c.0 != name && lock(&DRAWN).iter().any(|d| d.0 == c.0));
        let free = |top: &f64| cards.iter().all(|c| top + tall <= c.1 || *top >= c.1 + c.2);
        let top = std::iter::once(54.0).chain(cards.iter().map(|c| c.1 + c.2 + 10.0)).filter(free).fold(f64::from(h) - tall - 10.0, f64::min);
        cards.push((name.to_string(), top, tall));
        top
    };
    let html = format!(
        "<div style=\"box-sizing:border-box;height:100%;padding:10px 14px;border-radius:14px;background:rgba(24,24,30,.94);color:#fff;font-size:14px;line-height:20px;overflow:hidden\"><div style=\"font-size:11px;line-height:16px;color:#b9b4d6\">{}</div>{inside}</div>",
        escaped(title)
    );
    if let Err(e) = draw(sh, &json!({ "name": name, "html": html, "x": f64::from(w) - WIDE - 14.0, "y": top, "w": WIDE, "h": tall, "seconds": seconds })) {
        sh.log(e);
    }
}

pub fn note(sh: &Shared, name: &str, title: &str, lines: &[String], seconds: Option<f64>) {
    let none = ["Nothing yet".to_string()];
    let lines = if lines.is_empty() { &none[..] } else { lines };
    // About 38 letters fit on a line.
    let rows: usize = lines.iter().map(|l| l.chars().count().div_ceil(38).max(1)).sum();
    let inside: String = lines.iter().map(|l| format!("<div>{}</div>", escaped(l))).collect();
    panel(sh, name, title, &inside, rows, seconds);
}

pub fn escaped(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn names(all: &[(String, bool)]) -> String {
    all.iter().map(|n| n.0.as_str()).collect::<Vec<_>>().join(", ")
}

pub fn draw(sh: &Shared, m: &Value) -> Result<String, String> {
    let name = m["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("Give the drawing a short name")?;
    let seconds = m["seconds"].as_f64().filter(|s| *s > 0.0);
    let live = m["html"].as_str().map(str::trim).filter(|h| !h.is_empty());
    if let Some(html) = live {
        sh.send(json!({ "t": "draw", "name": name, "live": widget(html, m)?, "seconds": seconds }));
    } else {
        sh.send(json!({ "t": "draw", "name": name, "src": drawing(m["svg"].as_str().unwrap_or(""))?, "seconds": seconds }));
    }
    lock(&BOUND).retain(|b| b.name.as_deref() != Some(name));
    if m["window"] == true
        && let Some(w) = mac::windows().first()
    {
        let key = bound(*w, (w.at[0] + w.at[2] / 2.0, w.at[1] + 12.0), Some(name.to_string()));
        sh.send(json!({ "t": "bind", "name": name, "win": key }));
    }
    let mut all = lock(&DRAWN);
    all.retain(|n| n.0 != name);
    // A clock or a timer is not something that must go at a "stop".
    all.push((name.to_string(), live.is_none() && m["svg"].as_str().unwrap_or("").contains("<animate")));
    Ok(format!("Drawn. On the screen now: {}. {UNSEEN}", names(&all)))
}

// A drawing or a mark that belongs to a window: where that was then, and a place that must not be covered by another.
struct Bound {
    // Two marks in one window may have been made before and after it moved.
    key: u64,
    win: mac::Win,
    spot: (f64, f64),
    name: Option<String>,
}

static BOUND: Mutex<Vec<Bound>> = Mutex::new(Vec::new());
static KEY: AtomicU64 = AtomicU64::new(0);

fn bound(win: mac::Win, spot: (f64, f64), name: Option<String>) -> u64 {
    let key = KEY.fetch_add(1, SeqCst) + 1;
    lock(&BOUND).push(Bound { key, win, spot, name });
    key
}

// Which window a mark is in, so it goes along with that.
pub fn bind(at: (f64, f64)) -> Option<u64> {
    home_of(&mac::windows(), at).map(|win| bound(win, at, None))
}

// How far a window moved, and whether what is on it can be seen.
fn shift(all: &[mac::Win], b: &Bound) -> Option<(f64, f64, bool)> {
    let w = all.iter().find(|w| w.id == b.win.id)?;
    let (dx, dy) = (w.at[0] - b.win.at[0], w.at[1] - b.win.at[1]);
    Some((dx, dy, home_of(all, (b.spot.0 + dx, b.spot.1 + dy)).is_some_and(|h| h.id == w.id)))
}

pub fn serve(sh: &Shared) {
    let mut last = Vec::new();
    loop {
        std::thread::sleep(Duration::from_millis(if last.is_empty() { 200 } else { 50 }));
        let mut bound = lock(&BOUND);
        if bound.is_empty() {
            last.clear();
            continue;
        }
        let all = mac::windows();
        let mut now = Vec::new();
        bound.retain(|b| {
            let n = (b.key, shift(&all, b));
            let gone = n.1.is_none() && !mac::window_exists(b.win.id);
            if gone || !last.contains(&n) {
                let (dx, dy, on) = n.1.unwrap_or_default();
                sh.send(json!({ "t": "win", "id": b.key, "dx": dx, "dy": dy, "on": on, "gone": gone, "keep": n.1.is_none() }));
            }
            now.push(n);
            !gone
        });
        last = now;
    }
}

// Everything drawn in the window in front.
pub fn erase_here(sh: &Shared) -> Result<String, String> {
    let id = mac::windows().first().map(|w| w.id).ok_or("There is no window in front")?;
    let gone: Vec<Bound> = lock(&BOUND).extract_if(.., |b| b.win.id == id).collect();
    if gone.is_empty() {
        return Err("Nothing is drawn in this window".into());
    }
    lock(&DRAWN).retain(|d| !gone.iter().any(|b| b.name.as_deref() == Some(&d.0)));
    gone.iter().for_each(|b| sh.send(json!({ "t": "win", "id": b.key, "gone": true })));
    Ok("Removed from this window".into())
}

// Where words are on the screen, a box for each line of them, in points.
pub fn lines_of(what: &str, nth: Option<usize>) -> Result<Vec<[f64; 4]>, String> {
    let p = view::whole()?;
    let words = ink::words(&p, READY.load(SeqCst));
    let k = p.w as f64 / mac::screen().2;
    boxes_of(&words, what, nth).map(|all| all.into_iter().map(|r| [r.x, r.y, r.w, r.h].map(|v| v / k)).collect())
}

fn boxes_of(words: &[Word], what: &str, nth: Option<usize>) -> Result<Vec<Rect>, String> {
    let places = ink::find(words, what);
    let place = places.get(nth.unwrap_or(1).max(1) - 1).ok_or(format!("\"{what}\" is not on the screen{}", if places.is_empty() { String::new() } else { format!(" that often, only {} times", places.len()) }))?;
    let mut all: Vec<(usize, Rect)> = Vec::new();
    for (i, _) in place {
        let w = &words[*i];
        match all.last_mut().filter(|l| l.0 == w.line) {
            Some((_, b)) => {
                let (x, y) = (b.x.min(w.at.x), b.y.min(w.at.y));
                *b = Rect { x, y, w: (b.x + b.w).max(w.at.x + w.at.w) - x, h: (b.y + b.h).max(w.at.y + w.at.h) - y };
            }
            None => all.push((w.line, w.at)),
        }
    }
    Ok(all.into_iter().map(|a| a.1).collect())
}

pub fn erase(sh: &Shared, name: &str) -> Result<String, String> {
    lock(&BOUND).retain(|b| b.name.as_deref() != Some(name));
    let mut all = lock(&DRAWN);
    let Some(i) = all.iter().position(|n| n.0.eq_ignore_ascii_case(name)) else {
        return Err(if all.is_empty() { "Nothing is drawn on the screen".into() } else { format!("No drawing is called {name}. There is: {}", names(&all)) });
    };
    sh.send(json!({ "t": "erase", "name": all.remove(i).0 }));
    Ok("Removed".into())
}

// The user closed it, or its time was up.
pub fn gone(name: &str) {
    lock(&DRAWN).retain(|n| n.0 != name);
}

// "Stop": what keeps changing color goes back to how it was, and drawings that move go away. What stands still stays.
pub fn calm(sh: &Shared) -> bool {
    let mut st = lock(&STATE);
    let before = st.rules.len();
    st.rules.retain(|r| !r.change.cycles());
    let ended = st.rules.len() < before;
    if ended {
        hide(sh);
        st.stale = true;
    }
    let mut all = lock(&DRAWN);
    let moving: Vec<String> = all.iter().filter(|n| n.1).map(|n| n.0.clone()).collect();
    all.retain(|n| !n.1);
    for name in &moving {
        sh.send(json!({ "t": "erase", "name": name }));
    }
    ended || !moving.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, x: f64, y: f64) -> Word {
        Word { text: text.into(), line: y as usize, at: Rect { x, y, w: 40.0, h: 16.0 } }
    }

    #[test]
    fn a_change_needs_a_target_and_a_color() {
        assert!(read_change(&json!({ "color": "red" })).is_err());
        assert!(read_change(&json!({ "find": "more" })).is_err());
        assert!(read_change(&json!({ "find": "more", "color": "blurple" })).unwrap_err().contains("hex"));
        let c = read_change(&json!({ "find": "more", "part": "o", "color": "red" })).unwrap().unwrap();
        assert!(c.part == "o" && c.ink.is_some() && c.area.is_none());
        let a = read_change(&json!({ "x": 100, "y": 100, "w": 40, "h": 20, "background": "#123456" })).unwrap().unwrap();
        assert!(a.area.is_some() && a.near.is_none());
        assert!(c.same_target(&Change { ink: a.back, ..c.clone() }) && !c.same_target(&a));
        let gone = read_change(&json!({ "find": "sale", "gone": true })).unwrap().unwrap();
        assert!(gone.gone && gone.say.is_none() && read_change(&json!({ "x": 9, "y": 9, "w": 5, "h": 5, "with": "hi" })).is_err());
    }

    #[test]
    fn covers_what_is_personal() {
        let line = |t: &str, y: f64| t.split(' ').enumerate().map(|(i, w)| word(w, i as f64 * 50.0, y)).collect::<Vec<_>>();
        let n = |t: &str| personal(&line(t, 0.0), &["Leah Smith".into()]).len();
        for t in ["Mail me at sam@example.com now", "Call +31 6 1234 5678 today", "Card 4111 1111 1111 1111 Visa", "To NL91 ABNA 0417 1643 00 please", "NL91ABNA0417164300", "Dear Leah Smith and others", "0612345678"] {
            assert_eq!(n(t), 1, "{t}");
        }
        for t in ["Meeting on 2026-12-29 at 14:02", "It costs 1.234.567.890 now", "Room 12 on floor 3", "29/12/2026", "Ask @sam about it", "Version 2.10.3"] {
            assert_eq!(n(t), 0, "{t}");
        }
        let one = personal(&line("Card 4111 1111 x", 0.0), &[]);
        assert!(one.len() == 1 && one[0].x < 50.0 && one[0].x + one[0].w > 140.0);
    }

    #[test]
    fn words_are_found_line_by_line() {
        let all: Vec<Word> = [("save", 0.0, 1.0), ("your", 50.0, 1.0), ("work", 0.0, 20.0), ("save", 90.0, 40.0)].iter().map(|(t, x, y)| word(t, *x, *y)).collect();
        let r = boxes_of(&all, "save your work", None).unwrap();
        assert_eq!((r.len(), r[0].w, r[1].y), (2, 90.0, 20.0));
        assert_eq!(boxes_of(&all, "save", Some(2)).unwrap()[0].x, 90.0);
        assert!(boxes_of(&all, "save", Some(3)).unwrap_err().contains("only 2") && boxes_of(&all, "nope", None).is_err());
    }

    #[test]
    fn a_drawing_goes_along_with_its_window() {
        let w = |id, x| mac::Win { id, pid: 0, at: [x, 0.0, 200.0, 100.0] };
        let b = Bound { key: 1, win: w(7, 0.0), spot: (50.0, 50.0), name: None };
        assert_eq!(shift(&[w(7, 30.0)], &b), Some((30.0, 0.0, true)));
        assert_eq!(shift(&[w(9, 40.0), w(7, 30.0)], &b), Some((30.0, 0.0, false)));
        assert_eq!(shift(&[w(9, 40.0)], &b), None);
    }

    #[test]
    fn its_own_words_can_be_changed_again() {
        let c = read_change(&json!({ "find": "Sale", "with": "Free  stuff" })).unwrap().unwrap();
        assert!(c.gone && c.say.as_deref() == Some("Free stuff"));
        let rules = [Rule { change: c, homes: vec![None], around: None, looks: None, rim: None }];
        let red = meant(&rules, read_change(&json!({ "find": "free stuff", "color": "red" })).unwrap().unwrap());
        assert!(red.find == "Sale" && red.say.as_deref() == Some("Free stuff") && red.ink.is_some());
        let gone = meant(&rules, read_change(&json!({ "find": "Free stuff", "gone": true })).unwrap().unwrap());
        assert!(gone.find == "Sale" && gone.gone && gone.say.is_none());
        let other = meant(&rules, read_change(&json!({ "find": "Contact", "gone": true })).unwrap().unwrap());
        assert_eq!(other.find, "Contact");
    }

    #[test]
    fn one_place_is_known_again_by_its_words() {
        let all: Vec<Word> = ["read", "more", "about", "cats", "read", "more", "about", "dogs"].iter().enumerate().map(|(i, t)| word(t, i as f64 * 50.0, 0.0)).collect();
        let second = ink::find(&all, "more")[1].clone();
        assert_eq!(words_around(&all, &second), ["about", "cats", "read", "about", "dogs", ""]);
        let w = |id, x| mac::Win { id, pid: 0, at: [x, 0.0, 200.0, 100.0] };
        assert_eq!(home_of(&[w(7, 100.0), w(9, 0.0)], (150.0, 50.0)).map(|w| w.id), Some(7));
        assert_eq!(home_of(&[w(7, 100.0), w(9, 0.0)], (50.0, 50.0)).map(|w| w.id), Some(9));
        assert_eq!(home_of(&[w(7, 100.0)], (50.0, 50.0)), None);
    }

    // Changes on a picture file, written out as what the screen layer would get: INK_IN, INK_DO (a list like the tools take), INK_OUT.
    #[test]
    #[ignore]
    fn on_a_picture() {
        let of = |k: &str| std::env::var(k).unwrap_or_default();
        let p = Picture::open(Path::new(&of("INK_IN"))).expect("a picture");
        let words = ink::words(&p, true);
        let s = Screen { p: &p, words: &words, windows: &[], dense: p.w as f64 / 1280.0 };
        let (mut canvas, mut texts) = (Canvas::new(&p), Vec::new());
        for c in serde_json::from_str::<Value>(&of("INK_DO")).unwrap().as_array().unwrap() {
            let mut change = read_change(c).unwrap().unwrap();
            // Here an area is given in points.
            change.area = c["w"].as_f64().map(|w| [c["x"].as_f64().unwrap() - w / 2.0, c["y"].as_f64().unwrap() - c["h"].as_f64().unwrap() / 2.0, w, c["h"].as_f64().unwrap()]);
            println!("{c}: {:?}", settle(change, &s).map(|r| paint(&r, &s, &mut canvas, &mut texts).len()));
        }
        println!("{texts:?}");
        std::fs::write(of("INK_OUT"), laid(&s, &[(false, canvas)], &texts).to_string()).unwrap();
    }

    #[test]
    fn drawings_are_mended_or_refused() {
        assert_eq!(plain_ands("Tom & Jerry &amp; &#9733; R&D"), "Tom &amp; Jerry &amp; &#9733; R&amp;D");
        assert!(drawing("<text x='9' y='9'>Tom & Jerry</text>").unwrap().starts_with("data:image/svg+xml;base64,"));
        assert!(drawing("<circle r='3'").unwrap_err().contains("mistake") && drawing(" ").is_err());
        assert!(drawing("<image href='https://example.com/a.png'/>").unwrap_err().contains(&format!("not on this {}", crate::here::PC)));
        assert!(drawing("<image href='/nope/a.png'/>").is_err() && piece_of_screen("1,2,3").is_err());
        assert!(widget("<b>hi</b>", &json!({ "x": 1, "y": 1 })).is_err() && widget("<b>hi</b>", &json!({ "x": 1, "y": 1, "w": 90, "h": 40 })).is_ok());
        let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/icon.png");
        assert!(with_pictures(&format!("<image href=\"{}\"/><use href=\"#a\"/>", icon.display())).unwrap().contains("data:image/png;base64,iVBOR"));
    }
}
