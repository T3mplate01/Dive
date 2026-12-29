// The AI gets an order at the first short pause, before the words are certain. Until they are, nothing it wants to do gets through, and what turned out to be other words is taken back.
use crate::engine::lock;
use crate::{engine, gate, words};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

// A field and what they said for it.
pub type Own = Vec<(&'static str, String)>;

pub struct Guess {
    pub text: String,
    // Everything else that the user's own words decide about the message.
    pub key: String,
    pub ask: String,
    pub jpegs: Vec<Vec<u8>>,
    // What Dive fills in itself once the words are certain, and which field it is for.
    pub own: Own,
    pub epoch: u64,
    pub at: Instant,
}

impl Guess {
    pub fn fits(&self, text: &str, key: &str, epoch: u64) -> bool {
        let same = if gate::waits(text) || gate::waits(&self.text) { words::same } else { words::alike };
        // What it opened is open: "Open up look, write…" is then the same as "Open Outlook, write…".
        let opened = key.contains(&format!("{}Opened ", engine::DONE));
        let rest = |t: &str| words::sounding(engine::first_clause(t).filter(|_| opened).map_or(t, |c| &t[c.len()..]));
        self.epoch == epoch && words::sounding(&self.key).eq_ignore_ascii_case(&words::sounding(key)) && same(&rest(&self.text), &rest(text))
    }
}

// Longer than the longest silence after which an order still counts as the end of what was said.
pub const KEPT: Duration = Duration::from_millis(2500);
pub const MOST: Duration = Duration::from_secs(20);

struct Door {
    // Goes up whenever a guess was wrong.
    n: u64,
    shut: bool,
    // What comes now was still meant for the wrong words, until the AI starts to answer the next message.
    stale: bool,
}

static DOOR: Mutex<Door> = Mutex::new(Door { n: 0, shut: false, stale: false });
static NEWS: Condvar = Condvar::new();

pub fn shut() {
    lock(&DOOR).shut = true;
}

pub fn right() {
    lock(&DOOR).shut = false;
    NEWS.notify_all();
}

pub fn wrong() {
    let mut d = lock(&DOOR);
    *d = Door { n: d.n + 1, shut: false, stale: true };
    NEWS.notify_all();
}

pub fn answers() {
    lock(&DOOR).stale = false;
}

// Waits until it is known whether what the AI wants to do now is for what the user really said.
pub fn certain() -> bool {
    let d = lock(&DOOR);
    let n = d.n;
    !d.stale && NEWS.wait_while(d, |d| d.shut && d.n == n).unwrap_or_else(|e| e.into_inner()).n == n
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn nothing_gets_through_before_the_words_are_certain() {
        let ask = || {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || tx.send(certain()));
            rx
        };
        let soon = |rx: &mpsc::Receiver<bool>| rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let waits = |rx: &mpsc::Receiver<bool>| rx.recv_timeout(Duration::from_millis(60)).is_err();
        assert!(soon(&ask()));
        shut();
        let a = ask();
        assert!(waits(&a));
        right();
        assert!(soon(&a) && soon(&ask()));
        shut();
        let b = ask();
        assert!(waits(&b));
        wrong();
        assert!(!soon(&b) && !soon(&ask()), "late ones of the wrong guess");
        shut();
        assert!(!soon(&ask()), "still before the next answer");
        answers();
        let c = ask();
        assert!(waits(&c));
        right();
        assert!(soon(&c));
    }

    #[test]
    fn fits_only_the_same_order() {
        let g = |t: &str| Guess { text: t.into(), key: "k".into(), ask: String::new(), jpegs: Vec::new(), own: Vec::new(), epoch: 1, at: Instant::now() };
        assert!(g("Open the first video").fits("open first video, please.", "k", 1));
        assert!(!g("Open the first video").fits("Open the third video", "k", 1));
        assert!(g("Write a mail to sam@example.com about dragons.").fits("Write a mail to Sam at example.com about dragons", "k", 1) && !g("Write a mail to sam@example.com").fits("Write a mail to Pam at example.com", "k", 1));
        let open = format!("{}Opened outlook] ", crate::engine::DONE);
        let done = Guess { key: open.clone(), ..g("Open up look, write a mail to Tom about chess") };
        assert!(done.fits("Open Outlook, write a mail to Tom about chess.", &open, 1) && !done.fits("Open Outlook, write a mail to Tim about chess.", &open, 1));
        assert!(!g("Open up look, write a mail to Tom").fits("Open Outlook, write a mail to Tom", "k", 1));
        assert!(g("Add a card, right in it that I'm late").fits("Add a card, write in it that I'm late", "k", 1) && !g("Buy it").fits("By it", "k", 1));
        assert!(!g("Open the first video").fits("Open the first video", "other", 1) && !g("Open the first video").fits("Open the first video", "k", 2));
        assert!(g("Send it to Mia.").fits("send it to Mia", "k", 1) && !g("Send it to Mia").fits("Send a it to Mia", "k", 1));
    }
}
