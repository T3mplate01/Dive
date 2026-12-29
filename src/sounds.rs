// A short sound when Dive starts to listen and when it stops, for who wants to hear it.
#[cfg(target_os = "macos")]
use crate::engine::cmd;
use crate::engine::{Shared, lock, wav};
use crate::prefs;
#[cfg(target_os = "macos")]
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LASTS: Duration = Duration::from_millis(600);
static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

// Two soft notes, going up or down.
fn notes(up: bool) -> Vec<i16> {
    const EACH: usize = 1700;
    let pair = if up { [587.3f32, 880.0] } else { [880.0, 587.3] };
    pair.iter().flat_map(|f| (0..EACH).map(move |i| {
        let t = i as f32 / 16000.0;
        let swell = (i as f32 / 160.0).min(1.0) * (-t * 26.0).exp();
        ((t * f * std::f32::consts::TAU).sin() * swell * 7000.0) as i16
    })).collect()
}

// Its own sound is no voice.
pub fn on() -> bool {
    lock(&UNTIL).is_some_and(|t| Instant::now() < t)
}

pub fn play(sh: &Shared, up: bool) {
    if !prefs::is(sh, "sounds", "on") || crate::mcp::dry() {
        return;
    }
    let file = sh.dir.join("work").join(if up { "listens.wav" } else { "rests.wav" });
    if std::fs::write(&file, wav(&notes(up))).is_err() {
        return;
    }
    *lock(&UNTIL) = Some(Instant::now() + LASTS);
    #[cfg(target_os = "macos")]
    std::thread::spawn(move || cmd("afplay").arg(file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status());
    #[cfg(windows)]
    std::thread::spawn(move || crate::wave::play(&file));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_short_and_soft() {
        for up in [true, false] {
            let n = notes(up);
            let loud = n.iter().map(|s| s.unsigned_abs()).max().unwrap();
            assert!(n.len() < 16000 / 4 && (2000..8000).contains(&loud), "{} {loud}", n.len());
        }
        assert!(!on());
    }
}
