// Hears "uhhhh", "ummmm" and "theeee": one sound held for longer than speech does. Speech models leave those out of what they write down.
use std::collections::VecDeque;

const LAGS: usize = 24;
// Frames of 20 ms.
const HELD: usize = 21;
const RECENT: usize = 12;

#[derive(Default)]
pub struct Drawl {
    last: VecDeque<f32>,
    shape: [f32; LAGS],
    run: usize,
    since: Option<usize>,
}

impl Drawl {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn feed(&mut self, frame: &[i16]) {
        self.last.extend(frame.iter().map(|s| f32::from(*s)));
        while self.last.len() > frame.len() * 2 {
            self.last.pop_front();
        }
        self.since = self.since.map(|n| n + 1);
        let x: Vec<f32> = self.last.iter().copied().collect();
        let at = |lag: usize| x[lag..].iter().zip(&x).map(|(a, b)| a * b).sum::<f32>();
        let all = at(0).max(1.0);
        // A voice repeats itself 80 to 400 times a second.
        let voiced = (40..=200usize.min(x.len().saturating_sub(1))).step_by(2).map(|l| at(l) / all).fold(0.0, f32::max) > 0.3;
        let now: [f32; LAGS] = std::array::from_fn(|i| if i + 1 < x.len() { at(i + 1) / all } else { 0.0 });
        let off = (now.iter().zip(&self.shape).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / LAGS as f32).sqrt();
        if !voiced || off > 0.16 {
            (self.run, self.shape) = (usize::from(voiced), now);
            return;
        }
        self.run += 1;
        self.shape.iter_mut().zip(now).for_each(|(s, n)| *s = *s * 0.85 + n * 0.15);
        if self.run >= HELD {
            self.since = Some(0);
        }
    }

    // Whether what was said ended in one, `quiet` frames of silence ago.
    pub fn at_end(&self, quiet: usize) -> bool {
        self.since.is_some_and(|n| n <= quiet + RECENT)
    }

    #[cfg(test)]
    fn longest(clip: &[i16]) -> (usize, bool) {
        let (mut d, mut most) = (Self::default(), 0);
        clip.as_chunks::<320>().0.iter().for_each(|f| {
            d.feed(f);
            most = most.max(d.run);
        });
        (most, d.at_end(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hum(secs: f64, change: bool) -> Vec<i16> {
        (0..(16000.0 * secs) as usize)
            .map(|i| {
                let t = i as f64 / 16000.0;
                let high = if change { 500.0 + 900.0 * (t * 3.0).sin() } else { 500.0 };
                (1..12).map(|h| f64::from(h) * 120.0).map(|f| (-((f - high) / 250.0).powi(2)).exp() * (t * f * std::f64::consts::TAU).sin()).sum::<f64>() * 6000.0
            })
            .map(|v| v as i16)
            .collect()
    }

    #[test]
    fn one_held_sound_and_not_a_changing_one() {
        assert!(Drawl::longest(&hum(0.8, false)).1 && !Drawl::longest(&hum(0.25, false)).1);
        assert!(!Drawl::longest(&hum(1.0, true)).1);
        let mut d = Drawl::default();
        hum(0.8, false).as_chunks::<320>().0.iter().for_each(|f| d.feed(f));
        (0..60).for_each(|_| d.feed(&[0; 320]));
        assert!(!d.at_end(0) && d.at_end(60));
    }

    // Recordings (16 kHz, one channel) in DRAWL_IN, separated by commas.
    #[test]
    #[ignore]
    fn in_recordings() {
        for f in std::env::var("DRAWL_IN").unwrap_or_default().split(',') {
            let b = std::fs::read(f).expect("a recording");
            let clip: Vec<i16> = b[44..].as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect();
            let loud = |f: &[i16]| f.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / f.len() as f64 > 200f64.powi(2);
            let end = clip.as_chunks::<320>().0.iter().rposition(|f| loud(f)).map_or(0, |n| (n + 1) * 320);
            let (most, held) = Drawl::longest(&clip[..end]);
            println!("{f} {} ms {held}", most * 20);
        }
    }
}
