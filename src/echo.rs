// Tells the Mac's own sound, like a video or a call, from somebody talking in the room, so what a video says is never taken for an order.
use crate::engine::lock;
use crate::sight::{Seen, Sight};
use std::collections::VecDeque;
#[cfg(target_os = "macos")]
use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const RATE: f32 = 16000.0;
const FRAME: usize = 320;
const BANDS: usize = 4;
// Laptop speakers give little below the first, and rooms swallow what is above the last.
const EDGES: [f32; BANDS + 1] = [300.0, 700.0, 1400.0, 2800.0, 5600.0];
const KEPT: usize = 50 * 45;
// Listened to only while there is something to hear, and a little longer for what comes next.
const STAYS: Duration = Duration::from_secs(30);
const LEAST: usize = 30;
const SAME: f32 = 0.6;
// So much of the loudness may come from elsewhere before somebody must be talking over it.
const REST: f32 = 0.12;

type Loud = [f32; BANDS];

#[cfg(windows)]
pub use crate::wave::playing;

#[cfg(target_os = "macos")]
#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(object: u32, what: *const [u32; 3], n: u32, extra: *const c_void, size: *mut u32) -> i32;
    fn AudioObjectGetPropertyData(object: u32, what: *const [u32; 3], n: u32, extra: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
}

#[cfg(target_os = "macos")]
pub const fn code(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

#[cfg(target_os = "macos")]
fn ask(object: u32, what: &[u8; 4]) -> Vec<u32> {
    let what = [code(what), code(b"glob"), 0];
    let mut size = 0u32;
    unsafe {
        if AudioObjectGetPropertyDataSize(object, &what, 0, std::ptr::null(), &mut size) != 0 {
            return Vec::new();
        }
        let mut all = vec![0u32; size as usize / 4];
        let got = AudioObjectGetPropertyData(object, &what, 0, std::ptr::null(), &mut size, all.as_mut_ptr().cast());
        all.truncate(if got == 0 { size as usize / 4 } else { 0 });
        all
    }
}

// Whether another program has the speakers in use.
#[cfg(target_os = "macos")]
pub fn playing() -> bool {
    let me = std::process::id();
    ask(1, b"prs#").into_iter().any(|p| ask(p, b"piro") == [1] && ask(p, b"ppid") != [me])
}

// How loud each part of the sound is, 50 times a second.
#[derive(Default)]
struct Ear {
    low: [[f32; 2]; BANDS + 1],
    rest: Vec<f32>,
}

impl Ear {
    fn hear(&mut self, samples: impl Iterator<Item = f32>) -> Vec<Loud> {
        self.rest.extend(samples);
        let whole = self.rest.len() / FRAME * FRAME;
        let all: Vec<f32> = self.rest.drain(..whole).collect();
        let k = EDGES.map(|f| 1.0 - (-2.0 * std::f32::consts::PI * f / RATE).exp());
        all.chunks(FRAME)
            .map(|frame| {
                let mut sum = [0f32; BANDS];
                for x in frame {
                    for (low, k) in self.low.iter_mut().zip(k) {
                        low[0] += k * (x - low[0]);
                        low[1] += k * (low[0] - low[1]);
                    }
                    for (i, s) in sum.iter_mut().enumerate() {
                        *s += (self.low[i + 1][1] - self.low[i][1]).powi(2);
                    }
                }
                sum.map(|s| (s / FRAME as f32 + 1e-10).ln())
            })
            .collect()
    }
}

struct Heard {
    ear: Ear,
    all: VecDeque<Loud>,
    // When the newest of them sounded.
    at: Option<Instant>,
}

static OWN: Mutex<Option<Heard>> = Mutex::new(None);
static WANTED: Mutex<Option<Instant>> = Mutex::new(None);

pub fn wanted() {
    *lock(&WANTED) = Some(Instant::now());
}

pub fn serve(say: impl Fn(&str)) {
    let mut told = false;
    loop {
        let on = || lock(&WANTED).is_some_and(|w| w.elapsed() < STAYS) && playing() && !crate::sight::away();
        if crate::mcp::dry() || !on() {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        *lock(&OWN) = Some(Heard { ear: Ear::default(), all: VecDeque::new(), at: None });
        let open = crate::mac::access().0.then(Sight::sound).flatten();
        if open.is_none() && !std::mem::replace(&mut told, true) {
            say(&format!("Dive cannot tell your {}'s own sound from yours yet", crate::here::PC));
        }
        while let Some(s) = &open
            && on()
            && !matches!(s.next(Duration::from_millis(500)), Some(Seen::Ended))
        {}
        let failed = open.is_none();
        drop(open);
        *lock(&OWN) = None;
        std::thread::sleep(Duration::from_secs(if failed { 20 } else { 0 }));
    }
}

pub fn own(samples: &[f32]) {
    crate::captions::hear(samples);
    if let Some(h) = lock(&OWN).as_mut() {
        let new = h.ear.hear(samples.iter().copied());
        h.all.extend(new);
        let over = h.all.len().saturating_sub(KEPT);
        h.all.drain(..over);
        h.at = Some(Instant::now());
    }
}

// Whether what the microphone heard, up to `end`, is only what the Mac itself played.
pub fn is(samples: &[i16], end: Instant) -> bool {
    // It arrives at the microphone a little later, and neither side says exactly when.
    const BEFORE: i64 = 15;
    const AFTER: i64 = 40;
    let own = lock(&OWN);
    let Some((h, at)) = own.as_ref().and_then(|h| Some((h, h.at?))) else { return false };
    let mic = Ear::default().hear(samples.iter().map(|s| f32::from(*s) / 32768.0));
    // Where the last frame of the microphone lies among those of the Mac.
    let gap = |a: Instant, b: Instant| a.saturating_duration_since(b).as_millis() as i64 / 20;
    let last = h.all.len() as i64 - 1 - gap(at, end) + gap(end, at);
    let all: Vec<Loud> = h.all.iter().copied().collect();
    let (same, rest) = alike(&mic, &all, last - AFTER..=last + BEFORE);
    same >= SAME && rest <= REST
}

// How well the louder and softer moments of both go together, 1 being exactly, at the best of these places for the last frame.
// And which part of what the microphone heard the Mac's sound does not account for there.
fn alike(mic: &[Loud], own: &[Loud], ends: std::ops::RangeInclusive<i64>) -> (f32, f32) {
    let best = ends.map(|end| {
        let first = end - mic.len() as i64 + 1;
        let pairs: Vec<(&Loud, &Loud)> = mic.iter().enumerate().filter_map(|(i, m)| Some((m, own.get(usize::try_from(first + i as i64).ok()?)?))).collect();
        // Most of it must be there to compare.
        if pairs.len() < LEAST || pairs.len() * 3 < mic.len() {
            return (0.0, pairs);
        }
        ((0..BANDS).map(|b| together(pairs.iter().map(|(m, o)| (m[b], o[b])))).sum::<f32>() / BANDS as f32, pairs)
    });
    let Some((same, pairs)) = best.max_by(|a, b| a.0.total_cmp(&b.0)).filter(|b| b.0 > 0.0) else { return (0.0, 1.0) };
    let (mut all, mut rest) = (0.0, 0.0);
    for b in 0..BANDS {
        // A room keeps a sound for a moment.
        let mut hangs = 0f32;
        let both: Vec<(f32, f32)> = pairs.iter().map(|(m, o)| {
            hangs = o[b].exp().max(hangs * 0.6);
            (m[b].exp(), hangs)
        }).collect();
        let mut loud: Vec<&(f32, f32)> = both.iter().collect();
        loud.sort_by(|x, y| y.1.total_cmp(&x.1));
        let mut gains: Vec<f32> = loud[..loud.len() / 2].iter().map(|(m, o)| m / o).collect();
        gains.sort_by(f32::total_cmp);
        let gain = gains[gains.len() * 2 / 5];
        all += both.iter().map(|(m, _)| m).sum::<f32>();
        rest += both.iter().map(|(m, o)| (m - 3.0 * gain * o).max(0.0)).sum::<f32>();
    }
    (same, rest / all)
}

fn together(pairs: impl Iterator<Item = (f32, f32)> + Clone) -> f32 {
    let n = pairs.clone().count() as f32;
    let (a, b) = pairs.clone().fold((0.0, 0.0), |(a, b), (x, y)| (a + x / n, b + y / n));
    let (xy, xx, yy) = pairs.fold((0.0, 0.0, 0.0), |(xy, xx, yy), (x, y)| (xy + (x - a) * (y - b), xx + (x - a).powi(2), yy + (y - b).powi(2)));
    if xx * yy > 0.0 { xy / (xx * yy).sqrt() } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(f: &str) -> Vec<f32> {
        let d = std::fs::read(f).unwrap();
        d[44..].as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0).collect()
    }

    // DIVE_ECHO: a folder with v*.wav, what a video says, and u*.wav, what the user says. Shows how the scores of both lie apart.
    #[test]
    #[ignore]
    fn measure() {
        let dir = std::env::var("DIVE_ECHO").unwrap();
        let named = |c: char| {
            let mut all: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav") && p.file_name().unwrap().to_string_lossy().starts_with(c)).collect();
            all.sort();
            all.into_iter().map(|p| clip(&p.to_string_lossy())).collect::<Vec<_>>()
        };
        let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        // A room: the sound itself, then ever softer echoes of it.
        let room = |v: &[f32], fades: f32, lag: usize| {
            let r = voice(5, 4000);
            let taps: Vec<(usize, f32)> = (0..400).map(|i| (i * (fades * 40.0) as usize + 1, r[i * 7 % 4000].signum() * 0.25 * (-7.0 * i as f32 / 400.0).exp())).collect();
            (0..v.len()).map(|i| i.checked_sub(lag).map_or(0.0, |i| 0.6 * v[i] + taps.iter().filter_map(|(d, k)| Some(k * v[i.checked_sub(*d)?])).sum::<f32>())).collect::<Vec<f32>>()
        };
        let score = |mic: &[f32], own: &[f32]| {
            let hiss = voice(11, mic.len());
            let (m, o) = (Ear::default().hear(mic.iter().zip(hiss).map(|(x, h)| x + h * 0.004)), Ear::default().hear(own.iter().copied()));
            let last = o.len() as i64 - 1;
            alike(&m, &o, last - 40..=last + 15)
        };
        let show = |what: &str, all: Vec<(f32, f32)>| {
            let of = |v: Vec<f32>| v.iter().map(|x| format!("{x:.2}")).collect::<Vec<_>>().join(" ");
            println!("{what}: taken for its own {} of {} | same {} | rest {}", all.iter().filter(|a| a.0 >= SAME && a.1 <= REST).count(), all.len(), of(all.iter().map(|a| a.0).collect()), of(all.iter().map(|a| a.1).collect()));
        };
        for (i, v) in named('v').iter().enumerate() {
            let all = [0.2, 0.5, 0.9].iter().flat_map(|f| [1600, 4800, 8000].map(|lag| (*f, lag))).map(|(f, lag)| {
                let m = room(v, f, lag);
                let k = 0.02 / rms(&m);
                score(&m.iter().map(|x| x * k).collect::<Vec<_>>(), v)
            });
            show(&format!("video {i}"), all.collect());
            for louder in [0.0, 6.0, 15.0] {
                let all = named('u').into_iter().map(|u| {
                    let n = v.len().min(u.len() + 4000);
                    let e = room(&v[..n], 0.5, 3200);
                    let (a, b) = (0.03 / rms(&u), 0.03 / rms(&e) / 10f32.powf(louder / 20.0));
                    score(&(0..n).map(|i| u.get(i).unwrap_or(&0.0) * a + e[i] * b).collect::<Vec<_>>(), &v[..n])
                });
                show(&format!("  user {louder} dB louder than it"), all.collect());
            }
        }
    }

    // Two voices saying different things, made of noise that swells and fades like speech.
    fn voice(seed: u32, n: usize) -> Vec<f32> {
        let mut r = seed;
        let mut next = move || {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            r as f32 / u32::MAX as f32
        };
        let mut loud = 0.0;
        (0..n).map(|i| {
            if i % 2400 == 0 {
                loud = next().powi(3);
            }
            (next() - 0.5) * loud
        }).collect()
    }

    #[test]
    fn knows_its_own_sound() {
        let (video, user) = (voice(7, 48000), voice(99, 48000));
        let later = |v: &[f32], by: usize, k: f32| [vec![0.0; by], v[..v.len() - by].iter().map(|x| x * k).collect()].concat();
        let score = |mic: &[f32]| {
            let (m, o) = (Ear::default().hear(mic.iter().copied()), Ear::default().hear(video.iter().copied()));
            let last = o.len() as i64 - 1;
            let (same, rest) = alike(&m, &o, last - 40..=last + 15);
            same >= SAME && rest <= REST
        };
        let faint = later(&video, 3200, 0.1);
        assert!(score(&faint) && score(&later(&video, 6400, 0.02)));
        let over: Vec<f32> = user.iter().zip(&faint).map(|(u, v)| u + v).collect();
        assert!(!score(&user) && !score(&over));
        assert!(!is(&[0; 16000], Instant::now()));
    }
}
