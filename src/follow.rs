// While they present, the line on the screen they are talking about lights up.
use crate::engine::{Shared, lock};
use crate::ink::{self, Word};
use crate::{mac, view, words};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

static ON: AtomicBool = AtomicBool::new(false);
static SAID: (Mutex<Option<Vec<String>>>, Condvar) = (Mutex::new(None), Condvar::new());

pub fn on() -> bool {
    ON.load(SeqCst)
}

fn wish(said: &str) -> Option<bool> {
    let s = words::plain(crate::quick::polite(said));
    let is = |all: &[&str]| all.iter().any(|p| s == *p || s.starts_with(&format!("{p} ")));
    if is(&["stop following along", "stop following me", "stop following my presentation", "stop highlighting", "stop highlighting what i say", "done presenting", "i'm done presenting", "the presentation is over"]) {
        return Some(false);
    }
    is(&["follow along with what i say", "follow along with what i'm saying", "follow along while i present", "follow along with my presentation", "follow my presentation", "highlight what i'm saying", "highlight what i say", "highlight what i'm talking about", "highlight what i talk about", "highlight the words as i say them", "highlight along while i present", "highlight along while i talk", "highlight along with what i say"]).then_some(true)
}

pub fn meant(sh: &Shared, text: &str) -> Option<Result<String, String>> {
    let want = wish(text)?;
    if !want {
        return ON.swap(false, SeqCst).then(|| {
            sh.send(json!({ "t": "follow" }));
            SAID.1.notify_all();
            Ok("Stopped following".into())
        });
    }
    if !crate::mcp::dry() {
        if let Err(e) = mac::may_see() {
            return Some(Err(e));
        }
        if !ON.swap(true, SeqCst) {
            let Some(app) = crate::aside::APP.get().cloned() else { return Some(Err("Not running".into())) };
            std::thread::spawn(move || go(&app));
        }
    }
    Some(Ok("Following along. Say my name for anything else".into()))
}

// What they said so far of this sentence.
pub fn hears(said: &str) {
    if on() {
        *lock(&SAID.0) = Some(words::list(said));
        SAID.1.notify_all();
    }
}

const SMALL: [&str; 40] = ["the", "a", "an", "and", "or", "but", "of", "to", "in", "on", "at", "for", "with", "is", "are", "was", "be", "it", "its", "it's", "this", "that", "these", "those", "we", "you", "i", "our", "your", "my", "so", "as", "by", "from", "have", "has", "can", "will", "here", "there"];

// The line that shares most with their last words. One word alone is enough only when the line is hardly more than that.
fn best(all: &[Word], said: &[String]) -> Option<usize> {
    let last: Vec<&String> = said.iter().rev().filter(|w| !SMALL.contains(&w.as_str())).take(7).collect();
    let mut found: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < all.len() {
        let line = all[i].line;
        let end = i + all[i..].iter().take_while(|w| w.line == line).count();
        let has: Vec<String> = all[i..end].iter().flat_map(|w| words::list(&w.text)).filter(|w| !SMALL.contains(&w.as_str())).collect();
        let shared = last.iter().filter(|w| has.contains(w)).count();
        if (shared >= 2 || shared == 1 && has.len() <= 2) && found.is_none_or(|f| shared > f.1) {
            found = Some((line, shared));
        }
        i = end;
    }
    found.map(|f| f.0)
}

fn go(sh: &Arc<Shared>) {
    let (mut read, mut shown): (Option<(u64, Vec<Word>)>, _) = (None, None);
    while on() {
        let said = {
            let got = SAID.1.wait_timeout_while(lock(&SAID.0), Duration::from_millis(500), |s| s.is_none()).unwrap_or_else(|e| e.into_inner());
            { got.0 }.take()
        };
        let Some(said) = said else { continue };
        let Some(p) = view::now() else { continue };
        let look = p.fingerprint([0.0, 0.0, p.w as f64, p.h as f64]);
        if read.as_ref().is_none_or(|r| r.0 != look) {
            read = Some((look, ink::words(&p, false)));
        }
        let Some((_, all)) = &read else { continue };
        let Some(line) = best(all, &said) else { continue };
        let k = p.w as f64 / mac::screen().2;
        let on_it: Vec<&Word> = all.iter().filter(|w| w.line == line).collect();
        let side = |f: &dyn Fn(&Word) -> f64, max: bool| on_it.iter().map(|w| f(w)).fold(if max { f64::MIN } else { f64::MAX }, |a, b| if max { a.max(b) } else { a.min(b) });
        let (l, t, r, b) = (side(&|w| w.at.x, false), side(&|w| w.at.y, false), side(&|w| w.at.x + w.at.w, true), side(&|w| w.at.y + w.at.h, true));
        let at = [l / k, t / k, (r - l) / k, (b - t) / k].map(f64::round);
        if shown != Some(at) {
            sh.send(json!({ "t": "follow", "at": at }));
            shown = Some(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::Rect;

    #[test]
    fn finds_the_line_they_are_at() {
        assert_eq!((wish("Follow along with my presentation"), wish("Hey Dive, highlight what I'm saying"), wish("Stop following along"), wish("Highlight the title")), (Some(true), Some(true), Some(false), None));
        let mut all = Vec::new();
        for (line, t) in ["Why bees matter", "Bees pollinate most of our food", "Their number went down since 1990", "Questions"].iter().enumerate() {
            all.extend(t.split(' ').map(|w| Word { text: w.into(), line, at: Rect { x: 0.0, y: 0.0, w: 9.0, h: 9.0 } }));
        }
        let at = |said: &str| best(&all, &words::list(said));
        assert_eq!((at("so bees matter a lot and here is why"), at("did you know they pollinate a lot of the food"), at("their number has gone down"), at("do you have any questions"), at("let me drink some water")), (Some(0), Some(1), Some(2), Some(3), None));
    }
}
