// The screen as it is right now, kept at hand while Dive works. macOS takes a second or more to make one picture of it; a feed has it ready.
use crate::engine::{Shared, b64, lock};
use crate::face::Rect;
use crate::ink::Picture;
use crate::sight::{Seen, Sight, away};
use crate::watch::{Kind, Shots};
use crate::list::cuts;
use crate::{face, mac, mcp};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_millis(33);
// How long it stays open after the last use.
const STAYS: Duration = Duration::from_secs(20);

// Each change as the places it was in, with how much changed there: what changes at the same moment in two corners says nothing about what is between them.
type Moves = VecDeque<(Instant, Vec<(usize, [f64; 4])>)>;

// How many of the points looked at must differ.
const ENOUGH: usize = 60;

// Squares of the screen, a bit for each.
const SQUARE: f64 = 64.0;
type Squares = [u64; 64];
const NONE: Squares = [0; 64];
// How long something must have been moving all the time to count as going on by itself.
const USUAL: Duration = Duration::from_millis(750);

struct View {
    last: Option<Arc<Picture>>,
    // When something on the screen last changed, and what changed lately and where, in points.
    moved: Option<Instant>,
    moves: Moves,
    // Where it was moving already before Dive did anything, like a game or a video: that never comes to rest, and says nothing about what Dive did.
    usual: Squares,
    pressed: Option<[f64; 4]>,
    wanted: Option<Instant>,
}

static VIEW: Mutex<View> = Mutex::new(View { last: None, moved: None, moves: VecDeque::new(), usual: NONE, pressed: None, wanted: None });
static NEWS: Condvar = Condvar::new();
// When Dive last began to do something and when it was done, after which the screen takes a moment to follow.
static ACTED: Mutex<Option<(Instant, Instant)>> = Mutex::new(None);

pub fn serve(sh: Arc<Shared>) {
    let (mut told, mut seen) = (false, None);
    loop {
        let wanted = || sh.at_work() || lock(&VIEW).wanted.is_some_and(|w| w.elapsed() < STAYS);
        if mcp::dry() || !wanted() || away() {
            // In a rehearsal the list of what would be on the screen tells when that changed.
            let written = std::env::var("DIVE_THINGS").ok().filter(|_| mcp::dry()).and_then(|f| std::fs::metadata(f).ok()?.modified().ok());
            if written != seen {
                seen = written;
                let mut v = lock(&VIEW);
                v.moved = Some(Instant::now());
                v.moves.push_back((Instant::now(), vec![(ENOUGH, [0.0, 0.0, 1512.0, 982.0])]));
            }
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        match mac::may_see().and_then(|()| Sight::open(EVERY, true)) {
            Ok(feed) => {
                sh.send(json!({"t":"screenFeed","on":true}));
                let (mut checked, bar) = (Instant::now(), mac::visible().1);
                // The taskbar is at the bottom, and its clock and buttons change by themselves too.
                let floor = if cfg!(windows) { bar + mac::visible().3 } else { f64::MAX };
                loop {
                    match feed.next(EVERY) {
                        Some(Seen::Picture(p)) => {
                            let mut v = lock(&VIEW);
                            let what = v.last.as_ref().map(|l| changed(l, &p).and_then(|at| below(bar, at.into_iter().map(|(n, b)| (n, points(b, p.w))).filter(|(_, b)| b[1] < floor).collect())));
                            if what.as_ref().is_none_or(Option::is_some) {
                                v.moved = Some(Instant::now());
                            }
                            if let Some(at) = what.flatten() {
                                v.moves.push_back((Instant::now(), at));
                                if v.moves.len() > 40 {
                                    v.moves.pop_front();
                                }
                            }
                            v.last = Some(Arc::new(p));
                            NEWS.notify_all();
                        }
                        Some(Seen::Ended) => break,
                        None => {}
                    }
                    if checked.elapsed() > Duration::from_millis(500) {
                        checked = Instant::now();
                        if !wanted() || away() {
                            break;
                        }
                    }
                }
                sh.send(json!({"t":"screenFeed","on":false}));
                lock(&VIEW).last = None;
            }
            Err(e) => {
                if !std::mem::replace(&mut told, true) {
                    sh.log(format!("Pictures of the screen will be slow: {e}"));
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    }
}

// From the first and last pixel each way to a place on the screen.
fn points([x, y, to_x, to_y]: [usize; 4], wide: usize) -> [f64; 4] {
    let (sx, sy, sw, _) = mac::screen();
    let k = sw / wide as f64;
    [sx + x as f64 * k, sy + y as f64 * k, (to_x - x) as f64 * k, (to_y - y) as f64 * k]
}

// How much changed in each part of the picture, and its first and last pixel each way there. Leaves out a blinking text cursor and the seconds of the clock.
fn changed(a: &Picture, b: &Picture) -> Option<Vec<(usize, [usize; 4])>> {
    const STEP: usize = 4;
    const PART: usize = 32;
    if (a.w, a.h) != (b.w, b.h) {
        return Some(vec![(ENOUGH, [0, 0, b.w, b.h])]);
    }
    let mut parts = BTreeMap::new();
    for y in (0..a.h).step_by(STEP) {
        let row = y * a.w * 4..(y + 1) * a.w * 4;
        let (p, q) = (&a.px[row.clone()], &b.px[row]);
        if p != q {
            for (x, _) in p.as_chunks::<4>().0.iter().zip(q.as_chunks::<4>().0).enumerate().step_by(STEP).filter(|(_, (c, d))| (0..3).any(|i| c[i].abs_diff(d[i]) > 20)) {
                let (n, at) = parts.entry((y / PART, x / PART)).or_insert((0, [x, y, 0, 0]));
                *n += 1;
                *at = [at[0].min(x), at[1].min(y), at[2].max(x + STEP), at[3].max(y + STEP)];
            }
        }
    }
    (parts.values().map(|p| p.0).sum::<usize>() >= ENOUGH).then(|| parts.into_values().collect())
}

// The icons in the menu bar change by themselves, and say nothing about what Dive did.
fn below(bar: f64, mut at: Vec<(usize, [f64; 4])>) -> Option<Vec<(usize, [f64; 4])>> {
    at.retain(|(_, b)| b[1] + b[3] > bar);
    (at.iter().map(|p| p.0).sum::<usize>() >= ENOUGH).then_some(at)
}

fn square([x, y, w, h]: &[f64; 4]) -> (usize, usize) {
    let at = |v: f64| (v / SQUARE).clamp(0.0, 63.0) as usize;
    (at(y + h / 2.0), at(x + w / 2.0))
}

// Where something was moving all the time until now.
fn usual(moves: &Moves, now: Instant) -> Squares {
    let mut parts = [NONE; 3];
    for (at, all) in moves {
        let ago = now.saturating_duration_since(*at);
        if ago < USUAL {
            for (_, b) in all {
                let (y, x) = square(b);
                parts[(ago.as_millis() * 3 / USUAL.as_millis()) as usize][y] |= 1 << x;
            }
        }
    }
    std::array::from_fn(|y| parts.iter().fold(u64::MAX, |all, p| all & p[y]))
}

// The last change that matters: not the light of the pressed button itself, which goes a little beyond its edge, not what is usual, and only what is close to `near` if that is known.
fn stir(moves: &Moves, pressed: Option<[f64; 4]>, near: Option<[f64; 4]>, usual: &Squares) -> Option<(Instant, [f64; 4])> {
    let grown = |[x, y, w, h]: [f64; 4], by: f64| [x - by, y - by, w + 2.0 * by, h + 2.0 * by];
    let within = |b: &[f64; 4], a: [f64; 4]| b[0] >= a[0] && b[1] >= a[1] && b[0] + b[2] <= a[0] + a[2] && b[1] + b[3] <= a[1] + a[3];
    let known = |b: &[f64; 4]| usual[square(b).0] >> square(b).1 & 1 == 1;
    let counts = |b: &[f64; 4]| !known(b) && !pressed.is_some_and(|p| within(b, grown(p, 10.0))) && near.is_none_or(|n| cuts(b, &grown(n, 20.0)));
    moves.iter().rev().find_map(|(at, all)| {
        let those: Vec<_> = all.iter().filter(|p| counts(&p.1)).collect();
        let least = if near.is_some() { 1 } else { ENOUGH };
        (those.iter().map(|p| p.0).sum::<usize>() >= least).then(|| (*at, those[0].1))
    })
}

// The newest picture of the main screen in its full size. None if there is no feed, and the slow way is the only one.
pub fn now() -> Option<Arc<Picture>> {
    let mut v = lock(&VIEW);
    v.wanted = Some(Instant::now());
    if v.last.is_none() && !mcp::dry() {
        v = NEWS.wait_timeout_while(v, Duration::from_millis(1200), |v| v.last.is_none()).unwrap_or_else(|e| e.into_inner()).0;
    }
    v.last.clone()
}

fn slowly(file: PathBuf) -> Option<Picture> {
    let p = Picture::open(&file);
    let _ = std::fs::remove_file(&file);
    p
}

pub fn whole() -> Result<Arc<Picture>, String> {
    if let Some(p) = now() {
        return Ok(p);
    }
    slowly(mac::grab()?).map(Arc::new).ok_or("Could not see the screen".into())
}

// A part of the screen, given in points.
pub fn part(area: [f64; 4]) -> Option<Picture> {
    let Some(p) = now() else { return slowly(mac::grab_area(area).ok()?) };
    let ([x, y, w, h], (sx, sy, sw, _)) = (area, mac::screen());
    let k = p.w as f64 / sw;
    p.part(Rect { x: (x - sx) * k, y: (y - sy) * k, w: w * k, h: h * k })
}

// What the AI last saw, and where the windows were then: its next click is meant for that.
struct Shown {
    at: u64,
    picture: Arc<Picture>,
    windows: Vec<mac::Win>,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

pub fn shown(p: &Arc<Picture>) {
    *lock(&SHOWN) = Some(Shown { at: crate::engine::now(), picture: p.clone(), windows: mac::windows() });
}

// The same for pictures it gets while it keeps watching.
pub fn shown_now() {
    if mcp::dry() {
        return pretend();
    }
    let last = lock(&VIEW).last.clone();
    match last {
        Some(p) => shown(&p),
        None => *lock(&SHOWN) = None,
    }
}

const ELSEWHERE: &str = "Not clicked: since your last picture of the screen, something else has come to that spot. Take a screenshot and look again.";

// Whether a point of the screen still shows what the AI saw there.
pub fn still_there((x, y): (f64, f64), after: bool) -> Result<(), String> {
    let (at, was, then) = match &*lock(&SHOWN) {
        Some(s) => (s.at, s.picture.clone(), s.windows.clone()),
        None => return Ok(()),
    };
    let top = |all: &[mac::Win]| all.iter().find(|w| x >= w.at[0] && y >= w.at[1] && x < w.at[0] + w.at[2] && y < w.at[1] + w.at[3]).copied();
    if top(&then) != top(&mac::windows()) {
        return Err(ELSEWHERE.into());
    }
    // Only the user can have changed it without the AI knowing, or the steps of a plan before this one.
    let touched = after || mac::last_input() > at;
    match lock(&VIEW).last.clone().filter(|_| touched) {
        Some(p) if !alike(&was, &p, (x, y)) => Err(ELSEWHERE.into()),
        _ => Ok(()),
    }
}

// The same for the picture that stands in for the screen in a rehearsal.
pub fn pretend() {
    if let Some(p) = mcp::fake(Kind::Screen).and_then(|f| Picture::open(std::path::Path::new(&f))) {
        *lock(&SHOWN) = Some(Shown { at: 0, picture: Arc::new(p), windows: Vec::new() });
    }
}

pub fn pretend_there(at: (f64, f64)) -> Result<(), String> {
    let was = lock(&SHOWN).as_ref().map(|s| s.picture.clone());
    match was.zip(mcp::fake(Kind::Screen).and_then(|f| Picture::open(std::path::Path::new(&f)))) {
        Some((was, p)) if !alike(&was, &p, at) => Err(ELSEWHERE.into()),
        _ => Ok(()),
    }
}

// The little area around a point, in which a hover color or a text cursor may change.
fn alike(a: &Picture, b: &Picture, (x, y): (f64, f64)) -> bool {
    if (a.w, a.h) != (b.w, b.h) {
        return false;
    }
    let (sx, sy, sw, _) = mac::screen();
    let k = a.w as f64 / sw;
    let near = |v: f64, half: f64, most: usize| ((v - half) * k).max(0.0) as usize..(((v + half) * k).max(0.0) as usize).min(most);
    let (xs, ys) = (near(x - sx, 30.0, a.w), near(y - sy, 10.0, a.h));
    // Edges say what is there, whatever color it has.
    let edge = |p: &Picture, x: usize, y: usize| x + 1 < p.w && (0..3).any(|i| p.px[(y * p.w + x) * 4 + i].abs_diff(p.px[(y * p.w + x + 1) * 4 + i]) > 40);
    let (mut both, mut any) = (0, 0);
    for y in ys {
        for x in xs.clone() {
            let (p, q) = (edge(a, x, y), edge(b, x, y));
            any += usize::from(p || q);
            both += usize::from(p && q);
        }
    }
    any < 40 || both * 2 > any
}

pub fn moved(since: Instant) -> bool {
    let v = lock(&VIEW);
    stir(&v.moves, v.pressed, None, &NONE).is_some_and(|m| m.0 >= since)
}

// The same without what was moving by itself. Only for right after an action, as what is usual is looked at when one begins.
pub fn news(since: Instant) -> bool {
    let v = lock(&VIEW);
    stir(&v.moves, v.pressed, None, &v.usual).is_some_and(|m| m.0 >= since)
}

pub fn restless() -> bool {
    lock(&VIEW).usual != NONE
}

// From here on every change counts again.
pub fn all_counts() {
    lock(&VIEW).usual = NONE;
}

// Whether the screen has answered what Dive did last.
pub fn answered() -> bool {
    lock(&ACTED).is_none_or(|a| moved(a.0))
}

pub fn came_to_rest() -> bool {
    answered() && !moved(Instant::now() - Duration::from_millis(250))
}

// Whether Dive may go on by itself: what it did last shows and is still, or shows nothing.
pub fn free() -> bool {
    came_to_rest() || lock(&ACTED).is_none_or(|a| a.1.elapsed() > Duration::from_millis(500)) && !moved(Instant::now() - Duration::from_millis(250))
}

pub fn untouched(since: Instant) -> bool {
    lock(&ACTED).is_none_or(|a| a.1 < since)
}

pub fn acted(begins: bool) {
    let (now, mut a) = (Instant::now(), lock(&ACTED));
    let first = a.is_none_or(|a| a.1.elapsed() > Duration::from_secs(1));
    *a = Some((a.filter(|_| !begins).map_or(now, |a| a.0), now));
    if begins {
        let mut v = lock(&VIEW);
        v.pressed = None;
        // What came of an action of Dive or of the user's own hands is not usual.
        if first {
            let hands = crate::engine::now().saturating_sub(mac::last_input()) < USUAL.as_millis() as u64;
            v.usual = if hands { NONE } else { usual(&v.moves, now) };
        }
    }
}

// The button that is about to be pressed: macOS lights it up for a moment, which says nothing about the rest of the window.
pub fn pressing(at: Option<[f64; 4]>) {
    lock(&VIEW).pressed = at;
}

// Whether the screen has answered what Dive did and come to rest. A click shows within a few pictures, so then there is nothing left to wait for.
// What is looked up by its name is looked at once more right before it is clicked, so there the wait is shorter.
fn followed((began, done): (Instant, Instant), moved: Option<Instant>, stirred: Option<Instant>, named: bool, pressed: bool, now: Instant) -> bool {
    let [none, least, after, still] = if named { [35, 50, 10, 40] } else { [130, 150, 40, 70] };
    let ms = |since: Instant| now.saturating_duration_since(since).as_millis();
    // A button that was pressed for this long was lit up meanwhile, which can be too faint to be seen as a change.
    let lit = pressed && done.saturating_duration_since(began) >= Duration::from_millis(90);
    if !lit && moved.is_none_or(|m| m < began) {
        return ms(done) >= none;
    }
    ms(began) >= least && ms(done) >= after && stirred.is_none_or(|m| m < began || ms(m) >= still)
}

// Before the next step of a plan, which only has to do with what is near its place, and before the list that goes back to the AI. False if Dive was stopped.
pub fn follow(sh: &Shared, near: Option<[f64; 4]>) -> bool {
    follows(sh, near, near.is_some())
}

// What is only known by its place in a picture is compared with pictures alone, which are a little late: that and the AI's list are worth the longer wait.
pub fn follows(sh: &Shared, near: Option<[f64; 4]>, named: bool) -> bool {
    let (start, halts) = (Instant::now(), sh.halts.load(SeqCst));
    let Some(acted) = lock(&ACTED).filter(|a| a.1.elapsed() < Duration::from_secs(1)) else { return true };
    let rests = || {
        let v = lock(&VIEW);
        let last = |near| stir(&v.moves, v.pressed, near, &v.usual).map(|m| m.0);
        let pressed = named && v.pressed.is_some();
        if v.usual == NONE {
            return followed(acted, v.moved, last(near), named, pressed, Instant::now());
        }
        // What opens in the middle of a game cannot be told from the game, so a look at all of it gets a little longer.
        followed(acted, last(None), last(near), named, pressed, Instant::now()) && (near.is_some() || acted.1.elapsed() >= Duration::from_millis(400))
    };
    while start.elapsed() < Duration::from_millis(700) && !rests() {
        if sh.halts.load(SeqCst) != halts {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if start.elapsed() > Duration::from_millis(200) {
        let v = lock(&VIEW);
        sh.log(format!("Waited {} ms for the screen, which last changed at {:?}", start.elapsed().as_millis(), stir(&v.moves, v.pressed, near, &NONE).map(|m| m.1.map(f64::round))));
    }
    true
}

// After a click an app may take a while to show what comes of it.
pub fn answer(sh: &Shared, most: u64) {
    let Some((began, _)) = *lock(&ACTED) else { return };
    let halts = sh.halts.load(SeqCst);
    while began.elapsed() < Duration::from_millis(most) && !answered() && sh.halts.load(SeqCst) == halts {
        std::thread::sleep(Duration::from_millis(10));
    }
}

// Before a step that can do no harm: once the screen has answered the one before it, it only has to be still.
pub fn rest(sh: &Shared) {
    let (start, halts) = (Instant::now(), sh.halts.load(SeqCst));
    let Some(acted) = lock(&ACTED).filter(|a| a.1.elapsed() < Duration::from_secs(1)) else { return };
    while start.elapsed() < Duration::from_millis(700) && sh.halts.load(SeqCst) == halts {
        let last = { let v = lock(&VIEW); stir(&v.moves, v.pressed, None, &v.usual).map(|m| m.0) };
        if rested(acted, last, Instant::now()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn rested((began, done): (Instant, Instant), last: Option<Instant>, now: Instant) -> bool {
    let ms = |since: Instant| now.saturating_duration_since(since).as_millis();
    let [after, still] = if last.is_some_and(|m| m >= began) { [60, 80] } else { [250, 150] };
    ms(done) >= after && last.is_none_or(|m| ms(m) >= still)
}

// Waits until the screen has followed what Dive did and is still again, at most this long. False if Dive was stopped.
pub fn settle(sh: &Shared, wait: f64) -> bool {
    let (start, halts) = (Instant::now(), sh.halts.load(SeqCst));
    let acted = lock(&ACTED).map(|a| a.1).filter(|a| a.elapsed() < Duration::from_secs(1));
    let secs = Duration::from_secs_f64;
    // A page often shows an empty window first and is still for a moment, so a longer wait also asks for a longer stillness.
    let (least, quiet, most) = if wait > 0.0 {
        (secs(wait * 0.3), secs((wait * 0.25).clamp(0.3, 0.8)), secs(wait))
    } else if acted.is_some() {
        (Duration::ZERO, Duration::from_millis(150), Duration::from_millis(700))
    } else {
        return true;
    };
    let follows = acted.map_or(start, |a| a + Duration::from_millis(250));
    while start.elapsed() < most {
        if sh.halts.load(SeqCst) != halts {
            return false;
        }
        // A page that opens where a video was playing counts as a whole.
        let last = { let v = lock(&VIEW); if wait > 0.0 || v.usual == NONE { v.moved } else { stir(&v.moves, None, None, &v.usual).map(|m| m.0) } };
        let still = last.is_none_or(|m| m.elapsed() >= quiet);
        if still && start.elapsed() >= least && Instant::now() >= follows {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    true
}

// Whether what changed since then is still again. None if nothing did.
fn came(moves: &Moves, since: Instant, now: Instant) -> Option<bool> {
    stir(moves, None, None, &NONE).filter(|m| m.0 >= since).map(|m| now.saturating_duration_since(m.0) >= Duration::from_millis(400))
}

// Waits until something changes that is not Dive's own doing, and is still again. False if nothing did in this time, None if Dive was stopped.
pub fn change(sh: &Shared, most: Duration) -> Option<bool> {
    let (start, halts) = (Instant::now(), sh.halts.load(SeqCst));
    let own = lock(&ACTED).map(|a| a.1 + Duration::from_millis(500));
    // What the AI has seen already is no news.
    let seen = lock(&SHOWN).as_ref().and_then(|s| start.checked_sub(Duration::from_millis(crate::engine::now().saturating_sub(s.at))));
    let since = own.max(seen).unwrap_or(start);
    loop {
        if sh.halts.load(SeqCst) != halts {
            return None;
        }
        let news = came(&lock(&VIEW).moves, since, Instant::now());
        if news == Some(true) || start.elapsed() >= most {
            return Some(news.is_some());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

// The user is saying something that will need a look, so the feed can open by the time they are done.
pub fn soon() {
    lock(&VIEW).wanted = Some(Instant::now());
}

pub const HERE: &str = "[With this comes a picture of the screen as it is right now";

// The screen to go along with a request that points at something on it: asking for it takes the AI a round trip of about a second.
pub fn along(sh: &Shared) -> Option<Shots> {
    let (jpeg, said) = match mcp::fake(Kind::Screen) {
        Some(f) => {
            let p = Picture::open(std::path::Path::new(&f))?;
            (p.sized(p.w, p.h)?, format!("The screen, {}x{} pixels. The mouse is at {},{}. Use these pixels for click, drag, scroll and move_mouse.", p.w, p.h, p.w / 2, p.h / 2))
        }
        None => {
            now().filter(|_| settle(sh, 0.0))?;
            let ((w, h), p) = (mac::shot(), now()?);
            shown(&p);
            (p.sized(w as usize, h as usize)?, mac::about_screen())
        }
    };
    Some(Shots { note: format!("{HERE}, so you need no screenshot first. {said}] "), jpegs: vec![jpeg] })
}

pub const PART: &str = "Only that part, close up, only for looking. For click and the like go on using the pixels of the whole screen.";

// As large as the AI can make out, also when the part is small.
pub fn closer(p: &Picture) -> Option<Vec<u8>> {
    const WIDE: f64 = 1400.0;
    let k = (WIDE / p.w as f64).min(WIDE / p.h as f64).min(4.0);
    p.sized((p.w as f64 * k).round().max(1.0) as usize, (p.h as f64 * k).round().max(1.0) as usize)
}

// What the screenshot tool gives: the screen in the size the AI clicks in, and close-ups of the faces when asked for.
pub fn screenshot(sh: &Shared, a: &Value) -> Value {
    if now().is_none() {
        return json!({ "error": "no feed" });
    }
    if !settle(sh, a["wait"].as_f64().unwrap_or(0.0).clamp(0.0, 5.0)) {
        return json!({ "stop": true });
    }
    let n = |k: &str| a[k].as_f64();
    if let (Some(x), Some(y), Some(w), Some(h)) = (n("x"), n("y"), n("w").filter(|w| *w >= 8.0), n("h").filter(|h| *h >= 8.0)) {
        let ((l, t), k) = (mac::to_points(x - w / 2.0, y - h / 2.0), mac::scale());
        return match part([l, t, w * k, h * k]).and_then(|p| closer(&p)) {
            Some(jpeg) => json!({ "ok": true, "data": b64(&jpeg), "said": PART, "faces": [] }),
            None => json!({ "error": "no feed" }),
        };
    }
    let (w, h) = mac::shot();
    let Some((p, jpeg)) = now().and_then(|p| Some((p.clone(), p.sized(w as usize, h as usize)?))) else { return json!({ "error": "no feed" }) };
    shown(&p);
    let mut faces = Vec::new();
    if a["faces"] == true {
        let dir = std::env::temp_dir();
        let file = dir.join(format!("dive-faces-{}.jpg", std::process::id()));
        if p.jpeg().is_some_and(|j| std::fs::write(&file, j).is_ok()) {
            for f in face::close_ups(&file, &dir) {
                if let Ok(d) = std::fs::read(&f.file) {
                    faces.push(json!({ "x": f.at.0, "y": f.at.1, "data": b64(&d) }));
                }
                let _ = std::fs::remove_file(&f.file);
            }
        }
        let _ = std::fs::remove_file(&file);
    }
    json!({ "ok": true, "data": b64(&jpeg), "said": mac::about_screen(), "faces": faces })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_on_once_the_screen_has_answered() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let click = (at(0), at(77));
        let both = |acted, m: Option<Instant>, now| followed(acted, m, m, false, false, now);
        assert!(both(click, Some(at(60)), at(150)) && !both(click, Some(at(60)), at(140)));
        // Still moving, or nothing to see yet.
        assert!(!both(click, Some(at(130)), at(190)) && both(click, Some(at(130)), at(200)));
        assert!(!both(click, None, at(200)) && both(click, None, at(207)));
        let earlier = Some(t.checked_sub(Duration::from_millis(500)).unwrap());
        assert!(!both(click, earlier, at(200)) && both(click, earlier, at(207)));
        // Only the pressed button itself went on changing.
        let lit = (at(0), at(105));
        let slow = |acted, moved, stirred, pressed, now| followed(acted, moved, stirred, false, pressed, now);
        let quick = |acted, moved, stirred, pressed, now| followed(acted, moved, stirred, true, pressed, now);
        assert!(slow(lit, Some(at(140)), None, false, at(150)) && slow(lit, Some(at(140)), earlier, false, at(150)));
        assert!(!slow(lit, Some(at(140)), Some(at(110)), false, at(170)));
        // Its light was not seen: only a press that took its time makes up for that, and what comes with it still counts.
        assert!(slow(lit, None, None, true, at(150)) && !slow(lit, None, None, true, at(149)) && !slow(lit, None, None, false, at(234)));
        assert!(!slow((at(0), at(20)), None, None, true, at(149)) && slow((at(0), at(20)), None, None, true, at(150)));
        assert!(!slow(lit, Some(at(140)), Some(at(140)), true, at(209)) && slow(lit, Some(at(140)), Some(at(140)), true, at(210)));
        // By its name: sooner, but still after what comes with the press.
        assert!(quick(lit, None, None, true, at(115)) && !quick(lit, None, None, true, at(114)) && !quick((at(0), at(20)), None, None, true, at(54)));
        assert!(!quick((at(0), at(20)), Some(at(5)), None, true, at(49)) && quick((at(0), at(20)), Some(at(5)), None, true, at(50)));
        assert!(!quick(lit, Some(at(140)), Some(at(140)), true, at(179)) && quick(lit, Some(at(140)), Some(at(140)), true, at(180)));
        // Another kind of step goes on as soon as the screen has answered and is still, and without an answer as late as before.
        let press = (at(0), at(20));
        assert!(!rested(press, Some(at(50)), at(129)) && rested(press, Some(at(50)), at(130)) && !rested(press, Some(at(5)), at(79)) && rested(press, Some(at(5)), at(85)));
        assert!(!rested(press, None, at(269)) && rested(press, None, at(270)) && !rested((at(200), at(220)), Some(at(150)), at(400)));
        // After typing for long, what was typed last has to show as well.
        assert!(!both((at(0), at(900)), Some(at(880)), at(945)) && both((at(0), at(900)), Some(at(880)), at(950)));
    }

    #[test]
    fn leaves_out_the_menu_bar() {
        let (icon, menu) = ((90, [912.0, 10.0, 16.0, 18.0]), (90, [40.0, 20.0, 200.0, 300.0]));
        assert_eq!((below(33.0, vec![icon]), below(33.0, vec![icon, menu]), below(0.0, vec![icon])), (None, Some(vec![menu]), Some(vec![icon])));
    }

    #[test]
    fn waits_only_for_changes_that_matter_to_the_next_click() {
        let t = Instant::now();
        let (save, next) = ([100.0, 100.0, 120.0, 40.0], [224.0, 100.0, 120.0, 40.0]);
        let last = |all: &[[f64; 4]], pressed, near| stir(&all.iter().enumerate().map(|(i, b)| (t + Duration::from_millis(i as u64), vec![(ENOUGH, *b)])).collect(), pressed, near, &NONE).map(|m| m.1);
        let (light, spinner, sheet, over) = ([92.0, 94.0, 136.0, 52.0], [40.0, 400.0, 20.0, 20.0], [50.0, 50.0, 600.0, 300.0], [330.0, 130.0, 60.0, 60.0]);
        // The pressed button lights up right beside the next one, and a spinner turns elsewhere.
        assert_eq!((last(&[light, spinner], Some(save), Some(next)), last(&[light], None, Some(next))), (None, Some(light)));
        // What comes over the next button, or up to its edge, does matter.
        assert_eq!((last(&[sheet, light, spinner], Some(save), Some(next)), last(&[over, spinner], Some(save), Some(next))), (Some(sheet), Some(over)));
        // The light around a text field and something at the top of the screen, at the same moment.
        let both: Moves = [(t, vec![(ENOUGH, [382.0, 380.0, 750.0, 40.0]), (ENOUGH, [600.0, 10.0, 300.0, 30.0])])].into();
        assert_eq!((stir(&both, None, Some([758.0, 209.0, 120.0, 40.0]), &NONE), stir(&both, None, Some([800.0, 60.0, 80.0, 30.0]), &NONE)), (None, None));
        assert!(stir(&both, None, Some([700.0, 340.0, 80.0, 30.0]), &NONE).is_some() && stir(&both, None, None, &NONE).is_some());
        // The list for the AI is about the whole window.
        assert_eq!((last(&[spinner, light], Some(save), None), last(&[light], Some(save), None)), (Some(spinner), None));
    }

    #[test]
    fn does_not_wait_for_what_never_rests() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let (video, menu, flash) = ([300.0, 300.0, 20.0, 20.0], [900.0, 500.0, 20.0, 20.0], [100.0, 700.0, 20.0, 20.0]);
        // A video all along, something that only flashed, and a menu that came with the click.
        let mut moves: Moves = (0..20).map(|i| (at(i * 50), if i == 12 { vec![(ENOUGH, video), (ENOUGH, flash)] } else { vec![(ENOUGH, video)] })).collect();
        let known = usual(&moves, at(960));
        assert!(known != NONE && stir(&moves, None, None, &known) == Some((at(600), flash)));
        moves.push_back((at(1000), vec![(ENOUGH, video), (ENOUGH, menu)]));
        moves.push_back((at(1050), vec![(ENOUGH, video)]));
        assert_eq!((stir(&moves, None, None, &known), stir(&moves, None, None, &NONE).map(|m| m.0)), (Some((at(1000), menu)), Some(at(1050))));
        // One that stopped a while ago, or has only just begun, is not usual.
        assert!(usual(&moves, at(1400)) == NONE && usual(&moves.iter().skip(12).cloned().collect(), at(960)) == NONE);
        assert_eq!(square(&[5000.0, -5.0, 10.0, 2.0]), (0, 63));
    }

    // cargo test --release waits_beside_a_video -- --ignored --nocapture --test-threads=1
    #[test]
    #[ignore]
    fn waits_beside_a_video() {
        let (sh, _rx) = crate::engine::tests::shared();
        let video = std::thread::spawn(|| {
            for _ in 0..240 {
                let mut v = lock(&VIEW);
                v.moved = Some(Instant::now());
                v.moves.push_back((Instant::now(), vec![(ENOUGH, [300.0, 300.0, 20.0, 20.0])]));
                if v.moves.len() > 40 {
                    v.moves.pop_front();
                }
                drop(v);
                std::thread::sleep(EVERY);
            }
        });
        let took = |all: bool, wait: &dyn Fn()| {
            std::thread::sleep(Duration::from_millis(1100));
            acted(true);
            if all {
                all_counts();
            }
            acted(false);
            let t = Instant::now();
            wait();
            t.elapsed().as_millis()
        };
        for (what, wait) in [("before other keys", &(|| { settle(&sh, 0.0); }) as &dyn Fn()), ("before a click elsewhere", &|| { follow(&sh, Some([330.0, 330.0, 60.0, 60.0])); }), ("before the next list", &|| { follow(&sh, None); })] {
            let (old, new) = (took(true, wait), took(false, wait));
            println!("{what}: {old} ms before, {new} now");
            assert!(new + 200 < old, "{what}");
        }
        drop(video);
    }

    #[test]
    fn waits_for_what_comes_by_itself() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let moves: Moves = [100, 1500, 1700].map(|ms| (at(ms), vec![(ENOUGH, [0.0, 0.0, 50.0, 50.0])])).into();
        assert_eq!((came(&moves, at(500), at(1800)), came(&moves, at(500), at(2100))), (Some(false), Some(true)));
        assert_eq!((came(&moves, at(1800), at(5000)), came(&Moves::new(), t, at(5000))), (None, None));
    }

    #[test]
    fn a_text_cursor_is_no_change() {
        let p = Picture::from(include_bytes!("../scripts/ready.png")).unwrap();
        let at = |dirty: &[(usize, usize, usize, usize)]| {
            let mut q = Picture::from(include_bytes!("../scripts/ready.png")).unwrap();
            for (x, y, w, h) in dirty {
                for row in *y..y + h {
                    q.px[(row * p.w + x) * 4..(row * p.w + x + w) * 4].iter_mut().for_each(|v| *v = v.wrapping_add(128));
                }
            }
            changed(&p, &q)
        };
        let same = |dirty: &[(usize, usize, usize, usize)]| at(dirty).is_none();
        assert!(p.w > 100 && p.h > 60, "{}x{}", p.w, p.h);
        assert!(same(&[]) && same(&[(10, 10, 4, 40)]));
        assert!(!same(&[(0, 0, 100, 60)]));
        let two = at(&[(0, 0, 32, 32), (64, 32, 32, 32)]).unwrap();
        assert_eq!(two, [(64, [0, 0, 32, 32]), (64, [64, 32, 96, 64])]);
        let half = p.sized(p.w / 2, p.h / 2).and_then(|j| Picture::from(&j)).unwrap();
        assert_eq!((half.w, half.h), (p.w / 2, p.h / 2));
        let part = p.part(Rect { x: 10.0, y: 5.0, w: 40.0, h: 20.0 }).unwrap();
        assert_eq!((part.w, part.h, &part.px[..4]), (40, 20, &p.px[(5 * p.w + 10) * 4..][..4]));
    }
}
