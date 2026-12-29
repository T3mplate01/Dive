// Answers questions beside the hands: from the moment one is asked, also while the user is still talking or Dive is busy with something else.
use crate::brain::{Claude, Ev};
use crate::engine::{self, CAM, DEEP, HANDS, QUIET, Shared, Who, brief, clock, history_text, lock, now};
use crate::watch::{self, Kind};
use crate::{memory, quick, trip};
use crate::words;
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Thought {
    n: u64,
    text: String,
    whole: String,
    via: &'static str,
    note: String,
    ended: Instant,
    draft: bool,
    // Dive's own look at something, not a question.
    own: Option<Kind>,
}

struct Item {
    n: u64,
    // Empty for what Dive wants to say by itself about what it sees.
    text: String,
    // What can be shown of the answer so far.
    live: String,
    done: bool,
    // Which stretch of speech it came from, since the end of a sentence can change what the start of it meant.
    stretch: u64,
    // Asked in the middle of a sentence: worth nothing unless the sentence really ends there.
    draft: bool,
}

// Each one is a request to the AI, so one stretch of talking gets only so many.
const DRAFTS: u64 = 4;
static DRAFTED: AtomicU64 = AtomicU64::new(0);

static LIST: Mutex<Vec<Item>> = Mutex::new(Vec::new());
static POOL: Mutex<Vec<(Claude, usize)>> = Mutex::new(Vec::new());
// The one that follows the screen, so it knows what it saw and said before.
static EYES: Mutex<Option<Claude>> = Mutex::new(None);
static SHOWN: Mutex<String> = Mutex::new(String::new());
// When the answer that is being shown began to show.
static FIRST: Mutex<Option<Instant>> = Mutex::new(None);
static COUNT: AtomicU64 = AtomicU64::new(0);
static STRETCH: AtomicU64 = AtomicU64::new(0);

// Every question stays in a mind's conversation, so after this many a new one takes over.
const USES: usize = 14;
// Every picture is read again with each look, so after this many a new one takes over.
const PICTURES: usize = 14;
const LIMIT: Duration = Duration::from_secs(75);

pub fn has(text: &str) -> bool {
    lock(&LIST).iter().any(|i| words::alike(&i.text, text))
}

// Whether this whole question is being worked on; a draft of exactly this becomes the real thing.
pub fn sure(text: &str) -> bool {
    lock(&LIST).iter_mut().filter(|i| i.draft && words::same(&i.text, text)).for_each(|i| i.draft = false);
    lock(&LIST).iter().any(|i| !i.draft && words::alike(&i.text, text))
}

// Thinks about a sentence that is still being said, instead of about the shorter version of it.
pub fn draft(sh: &Shared, text: &str, whole: &str) -> bool {
    if lock(&LIST).iter().any(|i| words::same(&i.text, text)) || DRAFTED.load(SeqCst) >= DRAFTS {
        return false;
    }
    DRAFTED.fetch_add(1, SeqCst);
    put(sh, thought(text, whole, "voice", Instant::now(), "", true))
}

// False if there is no second mind to ask.
pub fn ask(sh: &Shared, text: &str, whole: &str, via: &'static str, ended: Instant, note: &str) -> bool {
    put(sh, thought(text, whole, via, ended, note, false))
}

pub fn free() -> bool {
    lock(&LIST).is_empty()
}

// Dive's own look at the screen. Anything the user asks comes before it.
pub fn own(sh: &Shared, k: Kind) -> bool {
    free() && put(sh, Thought { own: Some(k), ..thought("", "", "look", Instant::now(), "", false) })
}

pub fn look_away(all: bool) {
    lock(&LIST).retain(|i| !i.text.is_empty());
    if all {
        lock(&EYES).take();
    }
}

fn thought(text: &str, whole: &str, via: &'static str, ended: Instant, note: &str, draft: bool) -> Thought {
    Thought { n: COUNT.fetch_add(1, SeqCst) + 1, text: text.into(), whole: whole.into(), via, note: note.into(), ended, draft, own: None }
}

fn put(sh: &Shared, t: Thought) -> bool {
    if *lock(&sh.provider) != "claude" {
        return false;
    }
    let n = t.n;
    let mut all = lock(&LIST);
    all.retain(|i| !i.draft && !i.text.is_empty());
    all.push(Item { n, text: t.text.clone(), live: String::new(), done: false, stretch: STRETCH.load(SeqCst), draft: t.draft });
    drop(all);
    let sent = lock(&sh.thoughts).send(t).is_ok();
    if !sent {
        drop_item(n);
    }
    sent
}

// All of what was said is known now: a question that turned out to be only the start of another one is let go.
pub fn settle(said: &str) {
    let all = words::sentences(said);
    let now = STRETCH.load(SeqCst);
    let fits = |i: &Item, s: &str| if i.draft { words::same(s, &i.text) } else { words::alike(s, &i.text) };
    let mut list = lock(&LIST);
    list.retain(|i| i.stretch != now || i.text.is_empty() || all.iter().any(|s| fits(i, s)) || fits(i, said));
    list.iter_mut().for_each(|i| i.draft = false);
}

pub fn next_stretch() {
    DRAFTED.store(0, SeqCst);
    STRETCH.fetch_add(1, SeqCst);
}

pub fn clear() {
    lock(&LIST).clear();
    lock(&SHOWN).clear();
}

// Whether a question is being answered.
pub fn busy() -> bool {
    lock(&LIST).iter().any(|i| !i.draft && !i.done && !i.text.is_empty())
}

fn drop_item(n: u64) {
    lock(&LIST).retain(|i| i.n != n);
}

fn unsure(n: u64) -> bool {
    lock(&LIST).iter().any(|i| i.n == n && i.draft)
}

fn wanted(n: u64) -> bool {
    lock(&LIST).iter().any(|i| i.n == n)
}

fn held(sh: &Shared) -> bool {
    let talking = sh.words.load(SeqCst) && (sh.hearing.load(SeqCst) || sh.parsing.load(SeqCst));
    sh.user_speaks() || (sh.holding.load(SeqCst) && talking)
}

// Shows the answers in the order they were asked, as far as they are there.
fn reveal(sh: &Shared, via: &str) {
    if held(sh) {
        return;
    }
    let mut all = lock(&LIST);
    if all.iter().any(|i| i.draft) {
        return;
    }
    let ready = all.iter().take_while(|i| i.done).count();
    let text = all.iter().take(ready + 1).map(|i| i.live.as_str()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
    let mut shown = lock(&SHOWN);
    if !text.is_empty() && shown.is_empty() && via != "look" {
        sh.log(format!("Answer started {} ms after you finished", lock(&sh.last_voice).elapsed().as_millis()));
        *lock(&FIRST) = Some(Instant::now());
    }
    if ready < all.len() {
        if !text.is_empty() && *shown != text {
            sh.send(json!({ "t": "partial", "text": text }));
            *shown = text;
        }
        return;
    }
    let answered: Vec<String> = all.drain(..).filter(|i| !i.live.is_empty()).map(|i| if i.text.is_empty() { format!("what you saw on their screen with \"{}\"", i.live) } else { format!("\"{}\" with \"{}\"", i.text, i.live) }).collect();
    shown.clear();
    drop((all, shown));
    if text.is_empty() {
        return;
    }
    lock(&sh.notes).push(format!("[You already answered {}] ", answered.join(" and ")));
    lock(&sh.history).push(("Dive".into(), text.clone()));
    lock(&sh.orders).said(&text);
    engine::keep_talking(sh);
    crate::hand::retire(sh);
    sh.send(json!({ "t": "said", "text": text, "at": now(), "cut": false }));
    sh.remember("dive", &text, via);
}

fn set(n: u64, live: &str, done: bool) {
    if let Some(i) = lock(&LIST).iter_mut().find(|i| i.n == n) {
        i.live = live.to_string();
        i.done = done;
    }
}

// Two minds wait ready, so a question never waits for one to start, also when the first went to a guess at what the question would be.
const READY: usize = 2;

fn start(sh: &Shared) -> Result<Claude, String> {
    let cfg = lock(&sh.cfg).mind();
    let mut c = Claude::spawn(&sh.dir.join("work"), &cfg, if cfg.quick() { Who::QuickMind } else { Who::Mind })?;
    if cfg.quick() {
        c.prime();
    }
    Ok(c)
}

// What it sees by itself is judged with a little thought: without any, it misses half of what is plain to see.
fn eyes(sh: &Shared) -> Option<Claude> {
    let cfg = engine::Config { effort: "low".into(), ..lock(&sh.cfg).mind() };
    Claude::spawn(&sh.dir.join("work"), &cfg, Who::Mind).ok()
}

// Many looks a second: the first one should not wait for the AI to start and to read what it is told.
pub fn wake(sh: &Shared, ready: bool) {
    if *lock(&sh.provider) == "claude" && lock(&EYES).is_none() {
        let mut new = eyes(sh);
        if let Some(c) = new.as_mut().filter(|_| ready) {
            c.prime();
        }
        let mut now = lock(&EYES);
        if now.is_none() {
            *now = new;
        }
    }
}

pub fn warm(sh: &Shared) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    while *lock(&sh.provider) == "claude" && lock(&POOL).len() < READY {
        let Ok(c) = start(sh) else { return };
        lock(&POOL).push((c, 0));
    }
}

pub fn reset(sh: &Shared) {
    lock(&POOL).clear();
    lock(&EYES).take();
    warm(sh);
}

pub fn serve(sh: Arc<Shared>, rx: Receiver<Thought>) {
    warm(&sh);
    for t in rx {
        let sh = sh.clone();
        std::thread::spawn(move || {
            let own = t.own.is_some();
            if !own && show(&sh, &t) {
                return;
            }
            let eyes = if own { Some(lock(&EYES)).and_then(|mut e| e.take()).or_else(|| eyes(&sh)).map(|c| (c, 0)) } else { None };
            // The one that has waited longest: it is up and running for sure.
            let mind = eyes.or_else(|| Some(lock(&POOL)).filter(|p| !p.is_empty()).map(|mut p| p.remove(0)));
            // The next one starts while this one thinks.
            warm(&sh);
            let mind = mind.or_else(|| start(&sh).ok().map(|c| (c, 0)));
            let Some((c, used)) = mind else {
                drop_item(t.n);
                if let Some(k) = t.own {
                    return watch::looked(&sh, k, false);
                }
                return engine::to_hands(&sh, t.text, t.via, t.ended, t.note);
            };
            let kept = think(&sh, c, &t);
            if let Some(k) = t.own {
                *lock(&EYES) = kept.filter(|c| c.shots < PICTURES && watch::on());
                watch::looked(&sh, k, false);
            } else if let Some(c) = kept
                && used + 1 < USES
                && c.shots == 0
            {
                let mut pool = lock(&POOL);
                if pool.len() < 2 {
                    pool.push((c, used + 1));
                }
            }
            warm(&sh);
        });
    }
}

// "Where is the export button?" needs no thinking if there is one thing on the screen with that name.
fn show(sh: &Shared, t: &Thought) -> bool {
    let alone = t.note.is_empty() && words::alike(&t.whole, &t.text);
    let Some(s) = quick::asked(&t.text).filter(|_| alone) else { return false };
    let Some(there) = quick::find(sh, &s, true) else { return false };
    while (held(sh) || unsure(t.n)) && wanted(t.n) {
        std::thread::sleep(Duration::from_millis(10));
    }
    if wanted(t.n) {
        drop_item(t.n);
        // A drawing goes away with the next request, so this has to count as one.
        if !sh.busy.load(SeqCst) {
            sh.turn.fetch_add(1, SeqCst);
        }
        let r = quick::show(sh, &there);
        sh.log(format!("{r} ({} ms after you finished)", lock(&sh.last_voice).elapsed().as_millis()));
        sh.send(json!({ "t": "did", "text": r }));
        engine::did(sh, &t.text, &r, t.via);
        trip::end((!t.draft).then_some(t.ended), "at once");
    }
    true
}

// So much of what was just said goes along, in characters.
const NEAR: usize = 3000;

const ANSWER: &str = "[That was a question to you. Answer it now, in the usual few words. Only if it was plainly meant for somebody else, or came from a video, reply [[QUIET]] once more.]";

// Runs one question to its answer. Gives the mind back if it can be asked again.
fn think(sh: &Shared, mut c: Claude, t: &Thought) -> Option<Claude> {
    let room = words::room(&t.text);
    let most = room.unwrap_or(0).max(lock(&sh.cfg).words);
    let mut ask = clock();
    let own = t.own.is_some();
    if !own {
        ask += &memory::known();
        ask += &memory::reminds(&sh.dir, &t.text, NEAR);
    }
    ask += &lock(&sh.orders).reminder();
    let past = history_text(sh, NEAR);
    if !past.is_empty() {
        ask += &format!("[Just before this]\n{past}\n");
    }
    if sh.busy.load(SeqCst) {
        let d = lock(&sh.doing).clone();
        ask += &format!("[Your hands are busy right now with: \"{}\". Done so far: {}] ", d.0, if d.1.is_empty() { "nothing yet".into() } else { d.1.join("; ") });
    }
    if !words::alike(&t.whole, &t.text) {
        ask += &format!("[All of what the user said: \"{}\". Answer only the question below; the rest is taken care of] ", t.whole);
    }
    if let Some(n) = room {
        ask += &format!("[This answer may be up to {n} words long] ");
    }
    let told = || lock(&sh.history).push(("User".into(), t.text.clone()));
    if !t.draft && !own {
        told();
    }
    let give_up = || {
        // What looks like an order halfway through a sentence is none until the sentence is over.
        while unsure(t.n) {
            std::thread::sleep(Duration::from_millis(10));
        }
        if !wanted(t.n) {
            return None;
        }
        drop_item(t.n);
        if own {
            return None;
        }
        if t.draft {
            told();
        }
        engine::to_hands(sh, t.text.clone(), t.via, t.ended, t.note.clone());
        None
    };
    let mark = if own {
        ""
    } else if t.via == "typed" || engine::just_named(sh) {
        "[Said to you] "
    } else {
        engine::HEARD
    };
    let seen = watch::shots(t.own).or_else(|| (!own && (words::aims(&t.text) || words::points(&t.text))).then(|| crate::view::along(sh)).flatten()).unwrap_or_default();
    if own && seen.jpegs.is_empty() {
        drop_item(t.n);
        return Some(c);
    }
    let game = if seen.jpegs.is_empty() { crate::game::note() } else { String::new() };
    let ask = format!("{ask}{game}{}{}{}{mark}{}", seen.note, t.note, crate::scribe::picked(&t.text), t.text);
    if c.ask_about(&ask, &seen.jpegs).is_err() {
        return give_up();
    }
    let (mut start, mut all, mut looked, mut drew, mut again) = (Instant::now(), String::new(), false, false, false);
    let (asked, mut word) = (start, None);
    let mut deep = false;
    loop {
        if !wanted(t.n) {
            // Let go: it is stopped, and used again once it has.
            c.interrupt();
            let end = Instant::now();
            while end.elapsed() < Duration::from_secs(3) {
                match c.next(Duration::from_millis(50)) {
                    Ok(Ev::Done(_)) => return Some(c),
                    Err(RecvTimeoutError::Disconnected) => return None,
                    _ => {}
                }
            }
            return None;
        }
        match c.next(Duration::from_millis(30)) {
            Err(RecvTimeoutError::Timeout) if start.elapsed() < if deep { LIMIT * 4 } else { LIMIT } => {}
            Err(_) => return give_up(),
            Ok(Ev::Delta(d)) => {
                all.push_str(&d);
                if !d.trim().is_empty() {
                    word.get_or_insert_with(Instant::now);
                }
                if !own && !all.trim_start().starts_with('[') && !engine::wrote_a_call(&all) {
                    let live = engine::so_far(&all, most);
                    if !words::clueless(&live) {
                        set(t.n, &live, false);
                        reveal(sh, t.via);
                    }
                }
            }
            Ok(Ev::Tool(what)) => {
                c.shots += usize::from(what.starts_with("screenshot"));
                drew |= what.starts_with("draw ") || what.starts_with("show ");
                sh.log(format!("Looking for the answer: {}", engine::one_line(&what, 120)));
                all.clear();
            }
            Ok(Ev::Done(Ok(r))) => {
                let said = if all.trim().is_empty() { r } else { all };
                let (said, acted) = if let Some(k) = t.own.filter(|_| wanted(t.n)) { watch::verdict(sh, k, said) } else { (said, false) };
                drew |= acted;
                // Said to Dive itself, a question always gets an answer.
                if (said.contains(DEEP) || said.contains(QUIET) && mark.starts_with("[Said") && lock(&sh.cfg).quick()) && !deep && !own {
                    while unsure(t.n) && wanted(t.n) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    if !wanted(t.n) {
                        return Some(c);
                    }
                    let cfg = lock(&sh.cfg).deep();
                    sh.log(format!("{} answers that: it takes more thought", crate::brain::model_name(&cfg.claude_model)));
                    let Ok(d) = Claude::spawn(&sh.dir.join("work"), &cfg, Who::Mind) else { return give_up() };
                    c = d;
                    if c.ask_about(&ask, &seen.jpegs).is_err() {
                        return give_up();
                    }
                    (deep, start, all) = (true, Instant::now(), String::new());
                    continue;
                }
                if let Some(rate) = engine::looking(&said) {
                    while unsure(t.n) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    if wanted(t.n) {
                        if t.draft {
                            told();
                        }
                        drop_item(t.n);
                        if !lock(&SHOWN).is_empty() {
                            lock(&SHOWN).clear();
                            sh.send(json!({ "t": "partial", "text": "" }));
                        }
                        watch::go_on(sh, t.own, &t.text, rate);
                        if !own && watch::awaits(&t.text) {
                            lock(&sh.history).push(("Dive".into(), engine::UNDERSTOOD.into()));
                            sh.send(json!({ "t": "said", "text": engine::UNDERSTOOD, "at": now(), "cut": false }));
                            sh.remember("dive", engine::UNDERSTOOD, t.via);
                        }
                    }
                    return (!deep).then_some(c);
                }
                if [HANDS, CAM].iter().any(|s| said.contains(s)) || engine::wrote_a_call(&said) {
                    give_up();
                    return (!deep).then_some(c);
                }
                let text = brief(&said.replace(QUIET, ""), true, most);
                if text.is_empty() && !own && !again && words::question(&t.text) {
                    while unsure(t.n) && wanted(t.n) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    if !wanted(t.n) {
                        return Some(c);
                    }
                    if c.ask(ANSWER).is_err() {
                        return give_up();
                    }
                    sh.log("It left a question open, so it is asked again");
                    (start, again, all) = (Instant::now(), true, String::new());
                    continue;
                }
                if words::clueless(&text) && !looked && !own && c.ask(engine::FIND_OUT).is_ok() {
                    sh.log(format!("\"{text}\" is no answer, so it looks it up"));
                    (start, looked, all) = (Instant::now(), true, String::new());
                    continue;
                }
                if text.is_empty() {
                    drop_item(t.n);
                    match t.own {
                        Some(k) if !acted => sh.log(format!("Looked at {}: nothing to say", k.what())),
                        None => sh.log("Stayed quiet"),
                        _ => {}
                    }
                }
                set(t.n, &text, true);
                while (held(sh) || unsure(t.n)) && wanted(t.n) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if t.draft && wanted(t.n) {
                    told();
                }
                let said = own && (drew || !text.is_empty()) && wanted(t.n);
                let mine = !own && wanted(t.n);
                reveal(sh, t.via);
                if mine {
                    let key = (!t.draft).then_some(t.ended);
                    trip::mark(key, "asked", asked);
                    trip::mark(key, "word", word.unwrap_or(asked));
                    if let Some(at) = lock(&FIRST).take() {
                        trip::mark(key, "shown", at);
                    }
                    trip::end(key, "question");
                }
                if let Some(k) = t.own.filter(|_| said) {
                    watch::looked(sh, k, true);
                }
                // The quick one answers the next question.
                return (!deep).then_some(c);
            }
            Ok(Ev::Done(Err(_)) | Ev::Lost) => return give_up(),
            Ok(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_a_question_is_let_go() {
        clear();
        let add = |n, t: &str| lock(&LIST).push(Item { n, text: t.into(), live: String::new(), done: false, stretch: STRETCH.load(SeqCst), draft: false });
        add(1, "Who wrote Dracula?");
        add(2, "What's the capital?");
        settle("Who wrote Dracula? And what's the capital of France?");
        assert!(wanted(1) && !wanted(2) && has("who wrote dracula"));
        // What was asked before is not touched by the next thing said.
        next_stretch();
        settle("Open Safari.");
        assert!(wanted(1));
        clear();
        assert!(!wanted(1));
        // "Who is the president of South" may not answer "Who is the president of South Korea".
        let draft = |n, t: &str| lock(&LIST).push(Item { n, text: t.into(), live: String::new(), done: false, stretch: STRETCH.load(SeqCst), draft: true });
        draft(3, "Who is the president of South?");
        settle("Who is the president of South Korea?");
        assert!(!wanted(3));
        draft(4, "Who is the president of South Korea?");
        assert!(unsure(4) && !sure("Who is the president of South?"));
        settle("Hey Dive, who is the president of South Korea?");
        assert!(wanted(4) && !unsure(4));
        clear();
    }
}
