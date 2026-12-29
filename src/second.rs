// A second opinion on what was said: macOS's own recognizer, which writes along while the user talks and is done a moment after they are.
// It mishears more than whisper does, but not the same things: what both hear alike is right, and needs no slower model.
use crate::engine::{cmd, lock};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Stdio};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Said {
    pub text: String,
    // Where its last word ended, in seconds from where the stretch began.
    pub end: f64,
}

#[derive(Default)]
struct State {
    ready: bool,
    turn: u8,
    so_far: String,
    // From before the pause, for as long as it has not got that far again.
    old: String,
    said: Option<(u8, Said)>,
}

#[derive(Default)]
pub struct Second {
    line: Mutex<Option<SyncSender<Vec<u8>>>>,
    child: Mutex<Option<Child>>,
    state: Arc<(Mutex<State>, Condvar)>,
}

// About ten seconds of sound: were it ever to stop taking any, the microphone must not wait for it.
const QUEUE: usize = 600;

fn order(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut b = vec![kind];
    b.extend_from_slice(&(data.len() as u32).to_le_bytes());
    b.extend_from_slice(data);
    b
}

impl Second {
    pub fn start(&self) -> Result<(), String> {
        self.start_as("listen.pid")
    }

    // Each one keeps the number of its helper in a file of its own, to end it if Dive could not.
    pub fn start_as(&self, noted: &str) -> Result<(), String> {
        self.stop();
        let tool = crate::engine::beside("listen").ok_or("its helper is missing")?;
        let pid = crate::engine::own_dir().join(noted);
        crate::engine::end_left(&pid, &tool);
        let mut child = cmd(&tool).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        let _ = std::fs::write(&pid, child.id().to_string());
        let (mut to, from) = (child.stdin.take().ok_or("no stdin")?, child.stdout.take().ok_or("no stdout")?);
        let (tx, rx) = sync_channel::<Vec<u8>>(QUEUE);
        std::thread::spawn(move || {
            for b in rx {
                if to.write_all(&b).is_err() {
                    return;
                }
            }
        });
        *lock(&self.line) = Some(tx);
        *lock(&self.child) = Some(child);
        let state = self.state.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(from).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
                let mut s = lock(&state.0);
                if let Some(t) = v["so_far"].as_str() {
                    s.so_far = t.trim().into();
                } else if let Some(n) = v["turn"].as_u64() {
                    s.said = Some((n as u8, Said { text: crate::words::addresses(v["text"].as_str().unwrap_or("").trim()), end: v["end"].as_f64().unwrap_or(0.0) }));
                    state.1.notify_all();
                } else if v["ready"] == true {
                    s.ready = true;
                }
            }
            lock(&state.0).ready = false;
            state.1.notify_all();
        });
        Ok(())
    }

    pub fn ready(&self) -> bool {
        lock(&self.state.0).ready
    }

    pub fn died(&self) -> bool {
        lock(&self.child).as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(Some(_))))
    }

    pub fn stop(&self) {
        *lock(&self.line) = None;
        if let Some(mut c) = lock(&self.child).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        *lock(&self.state.0) = State::default();
    }

    fn put(&self, b: Vec<u8>) {
        let mut line = lock(&self.line);
        if line.as_ref().is_some_and(|l| matches!(l.try_send(b), Err(TrySendError::Full(_) | TrySendError::Disconnected(_)))) {
            *line = None;
            lock(&self.state.0).ready = false;
        }
    }

    // The user starts to say something, or goes on after a pause. What was asked before is no longer worth waiting for.
    pub fn begin(&self) {
        let mut s = lock(&self.state.0);
        s.turn = s.turn.wrapping_add(1);
        self.state.1.notify_all();
        s.old.clear();
        if s.ready {
            s.so_far.clear();
            drop(s);
            self.put(order(b'n', &[]));
        }
    }

    // They go on after a pause: it made up its mind there, so it hears all of it anew.
    pub fn again(&self, samples: &[i16]) {
        let was = self.so_far();
        self.begin();
        lock(&self.state.0).old = was;
        self.feed(samples);
    }

    pub fn feed(&self, samples: &[i16]) {
        if self.ready() {
            self.put(order(b'a', &samples.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>()));
        }
    }

    // They paused: it is to make up its mind about everything so far. Gives what to ask `said` for.
    pub fn settle(&self) -> u8 {
        let mut s = lock(&self.state.0);
        s.turn = s.turn.wrapping_add(1);
        let turn = s.turn;
        if s.ready {
            drop(s);
            self.put(order(b'f', &[turn]));
        }
        turn
    }

    pub fn said(&self, turn: u8, wait: Duration) -> Option<Said> {
        let until = Instant::now() + wait;
        let mut s = lock(&self.state.0);
        loop {
            if let Some((_, said)) = s.said.as_ref().filter(|(n, _)| *n == turn) {
                return Some(said.clone());
            }
            let left = until.saturating_duration_since(Instant::now());
            if !s.ready || s.turn != turn || left.is_zero() {
                return None;
            }
            s = self.state.1.wait_timeout(s, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
    }

    // What it has written down so far, while they are still talking.
    pub fn so_far(&self) -> String {
        let s = lock(&self.state.0);
        if s.old.len() > s.so_far.len() { s.old.clone() } else { s.so_far.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_only_for_an_answer_that_can_come() {
        let s = Second::default();
        let t0 = Instant::now();
        assert_eq!(s.said(s.settle(), Duration::from_secs(5)), None);
        assert!(t0.elapsed() < Duration::from_millis(200));
        lock(&s.state.0).ready = true;
        let turn = s.settle();
        assert_eq!(s.said(turn, Duration::from_millis(30)), None);
        let (state, said) = (s.state.clone(), Said { text: "Open Safari.".into(), end: 1.2 });
        let later = said.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            lock(&state.0).said = Some((turn, later));
            state.1.notify_all();
        });
        assert_eq!(s.said(turn, Duration::from_secs(5)), Some(said));
        let t0 = Instant::now();
        s.begin();
        assert_eq!(s.said(s.settle().wrapping_sub(1), Duration::from_secs(5)), None);
        assert!(t0.elapsed() < Duration::from_millis(200));
        assert_eq!(order(b'f', &[7]), [b'f', 1, 0, 0, 0, 7]);
    }

    // Recordings (16 kHz, one channel) in DIVE_CLIPS, separated by commas, at the speed of speech.
    #[test]
    #[ignore]
    fn hears_recordings() {
        let s = Second::default();
        s.start().unwrap();
        while !s.ready() {
            std::thread::sleep(Duration::from_millis(5));
        }
        for f in std::env::var("DIVE_CLIPS").unwrap().split(',') {
            let b = std::fs::read(f).unwrap();
            let clip: Vec<i16> = b[44..].as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect();
            s.begin();
            let t0 = Instant::now();
            for (i, frame) in clip.chunks(320).enumerate() {
                s.feed(frame);
                std::thread::sleep((Duration::from_millis(20) * (i as u32 + 1)).saturating_sub(t0.elapsed()));
            }
            let (turn, t1) = (s.settle(), Instant::now());
            let said = s.said(turn, Duration::from_secs(2));
            println!("HEARD {} ms {said:?} so far {:?}", t1.elapsed().as_millis(), s.so_far());
        }
        s.stop();
    }
}
