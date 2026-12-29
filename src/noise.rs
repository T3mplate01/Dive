// Sounds that are a moment to do something, like a snap or a knock, and words that count wherever in a sentence they are said.
use crate::engine::lock;
use crate::face::{Obj, objc_autoreleasePoolPop, objc_autoreleasePoolPush, objc_msgSend, sel_registerName};
use crate::sight::{Kept, add_methods, class, tell};
use crate::words;
use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[link(name = "SoundAnalysis", kind = "framework")]
unsafe extern "C" {
    static SNClassifierIdentifierVersion1: Obj;
}

const RATE: f64 = 16000.0;
const NONE: Obj = std::ptr::null_mut();
// macOS looks at no less than half a second at a time; four looks in each keep the wait short.
const WINDOW: i64 = 8000;
const OVERLAP: f64 = 0.75;
// shortcut: set without recordings of the user's own room, measure again when it misses or makes up sounds.
const SURE: f64 = 0.7;
const OVER: f64 = 0.3;

// What people call it, and what macOS does.
const NAMES: [(&str, &str); 44] = [
    ("snap", "finger_snapping"), ("clap", "clapping"), ("whistl", "whistling"), ("knock", "knock"), ("doorbell", "door_bell"), ("door bell", "door_bell"),
    ("door slam", "door_slam"), ("slam", "door_slam"), ("phone", "telephone_bell_ringing"), ("ringtone", "ringtone"), ("alarm clock", "alarm_clock"),
    ("smoke", "smoke_detector"), ("fire alarm", "smoke_detector"), ("siren", "siren"), ("bark", "dog_bark"), ("dog", "dog_bark"), ("meow", "cat_meow"), ("cat", "cat_meow"),
    ("baby", "baby_crying"), ("crying", "crying_sobbing"), ("cries", "crying_sobbing"), ("cough", "cough"), ("sneez", "sneeze"), ("laugh", "laughter"), ("applau", "applause"), ("cheer", "cheering"),
    ("glass", "glass_breaking"), ("typing", "typing_computer_keyboard"), ("vacuum", "vacuum_cleaner"), ("microwave", "microwave_oven"), ("beep", "beep"),
    ("tap on", "tap"), ("tap the", "tap"), ("thunder", "thunder"), ("rain", "rain"), ("music", "music"), ("sing", "singing"), ("hum", "humming"), ("yell", "yell"), ("scream", "screaming"),
    ("snor", "snoring"), ("car horn", "car_horn"), ("honk", "car_horn"), ("water", "water_tap_faucet"),
];

pub fn text(t: &str) -> Obj {
    let c = CString::new(t.replace('\0', "")).unwrap_or_default();
    unsafe { tell!(class(c"NSString"), c"stringWithUTF8String:", c.as_ptr() => *const c_char; Obj) }
}

fn pooled<T>(f: impl FnOnce() -> T) -> T {
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let r = f();
        objc_autoreleasePoolPop(pool);
        r
    }
}

fn request() -> Option<Kept> {
    unsafe {
        let r = tell!(class(c"SNClassifySoundRequest"), c"alloc"; Obj);
        let r = tell!(r, c"initWithClassifierIdentifier:error:", SNClassifierIdentifierVersion1 => Obj, NONE => Obj; Obj);
        (!r.is_null()).then_some(Kept(r))
    }
}

fn known() -> &'static [String] {
    static ALL: OnceLock<Vec<String>> = OnceLock::new();
    ALL.get_or_init(|| pooled(|| unsafe {
        let Some(r) = request() else { return Vec::new() };
        let all = tell!(r.0, c"knownClassifications"; Obj);
        (0..tell!(all, c"count"; usize)).map(|i| {
            let t = tell!(all, c"objectAtIndex:", i => usize; Obj);
            CStr::from_ptr(tell!(t, c"UTF8String"; *const c_char)).to_string_lossy().into_owned()
        }).collect()
    }))
}

// "I snap my fingers", "the doorbell rings", "knock": which sound that is.
pub fn sound(said: &str) -> Option<&'static str> {
    let said = words::plain(said);
    let starts = |n: &str| said == n || said.starts_with(n) || said.contains(&format!(" {n}"));
    NAMES.iter().find(|(n, _)| starts(n)).map(|n| n.1).or_else(|| known().iter().find(|k| k.replace('_', " ") == said).map(String::as_str))
}

pub enum Came {
    Sound(String),
    // The item of `later` it is for, and how often it was said.
    Word(u64, usize),
}

static CAME: (Mutex<VecDeque<Came>>, Condvar) = (Mutex::new(VecDeque::new()), Condvar::new());

fn came(c: Came) {
    lock(&CAME.0).push_back(c);
    CAME.1.notify_all();
}

// What came meanwhile, as soon as anything does.
pub fn next(most: Duration) -> Vec<Came> {
    let mut all = CAME.1.wait_timeout_while(lock(&CAME.0), most, |c| c.is_empty()).unwrap_or_else(|e| e.into_inner()).0;
    all.drain(..).collect()
}

#[derive(Default)]
struct Wanted {
    sounds: Vec<(String, bool)>,
    words: Vec<(u64, Vec<String>, usize)>,
}

static WANTED: Mutex<Wanted> = Mutex::new(Wanted { sounds: Vec::new(), words: Vec::new() });
static LISTENS: AtomicBool = AtomicBool::new(false);
static IN: Mutex<Option<Sender<Vec<i16>>>> = Mutex::new(None);
// The last loud moment, and the last moment the microphone heard anything at all.
static LOUD: Mutex<Option<(Instant, Instant)>> = Mutex::new(None);

// What is waited for now. Nothing is listened to when there is nothing.
pub fn want(sounds: &[String], said: &[(u64, String)]) {
    let mut w = lock(&WANTED);
    w.sounds.retain(|s| sounds.contains(&s.0));
    for s in sounds {
        if !w.sounds.iter().any(|x| x.0 == *s) {
            w.sounds.push((s.clone(), false));
        }
    }
    w.words.retain(|x| said.iter().any(|s| s.0 == x.0));
    for (id, what) in said {
        if !w.words.iter().any(|x| x.0 == *id) {
            w.words.push((*id, words::list(what), 0));
        }
    }
    let on = !w.sounds.is_empty();
    drop(w);
    if on && !LISTENS.swap(true, SeqCst) {
        let (tx, rx) = mpsc::channel();
        *lock(&IN) = Some(tx);
        std::thread::spawn(move || listen(&rx));
    } else if !on && LISTENS.swap(false, SeqCst) {
        lock(&IN).take();
    }
}

// Each 20 ms the microphone hears while Dive is not muted.
pub fn feed(frame: &[i16], loud: bool) {
    let now = Instant::now();
    {
        let mut l = lock(&LOUD);
        // After a pause of the microphone nobody knows how long it was quiet.
        let last = l.filter(|l| !loud && now - l.1 < Duration::from_secs(1)).map_or(now, |l| l.0);
        *l = Some((last, now));
    }
    if LISTENS.load(SeqCst)
        && let Some(to) = lock(&IN).as_ref()
    {
        let _ = to.send(frame.to_vec());
    }
}

// How long it has been quiet around the Mac.
pub fn quiet() -> Duration {
    lock(&LOUD).filter(|l| l.1.elapsed() < Duration::from_secs(1)).map_or(Duration::ZERO, |l| l.1 - l.0)
}

// Each snap once, however many looks it is seen in.
fn rises(on: &mut bool, sure: f64) -> bool {
    let was = std::mem::replace(on, sure >= if *on { OVER } else { SURE });
    *on && !was
}

extern "C" fn found(_me: Obj, _sel: Obj, _request: Obj, result: Obj) {
    for (name, on) in &mut lock(&WANTED).sounds {
        let sure = unsafe {
            let c = tell!(result, c"classificationForIdentifier:", text(name) => Obj; Obj);
            if c.is_null() { 0.0 } else { tell!(c, c"confidence"; f64) }
        };
        // A clap in a video is not the user's.
        if rises(on, sure) && !crate::echo::is(&lock(&RECENT), Instant::now()) {
            came(Came::Sound(name.clone()));
        }
    }
}

// The last second, to compare with what the Mac itself plays.
static RECENT: Mutex<Vec<i16>> = Mutex::new(Vec::new());

fn observer() -> Obj {
    static CLASS: OnceLock<usize> = OnceLock::new();
    let c = *CLASS.get_or_init(|| add_methods(c"DiveNoise", Some(c"SNResultsObserving"), &[(c"request:didProduceResult:", found as *const c_void, c"v@:@@")]) as usize);
    unsafe { tell!(c as Obj, c"new"; Obj) }
}

struct Listener {
    analyzer: Kept,
    format: Kept,
    _observer: Kept,
    at: i64,
}

impl Listener {
    fn new() -> Option<Self> {
        pooled(|| unsafe {
            let format = tell!(class(c"AVAudioFormat"), c"alloc"; Obj);
            let format = Kept(tell!(format, c"initStandardFormatWithSampleRate:channels:", RATE => f64, 1 => u32; Obj));
            let analyzer = tell!(class(c"SNAudioStreamAnalyzer"), c"alloc"; Obj);
            let analyzer = Kept(tell!(analyzer, c"initWithFormat:", format.0 => Obj; Obj));
            let (request, observer) = (request()?, Kept(observer()));
            tell!(request.0, c"setWindowDuration:", crate::sight::Time::of(WINDOW, RATE as i32) => crate::sight::Time; ());
            tell!(request.0, c"setOverlapFactor:", OVERLAP => f64; ());
            tell!(analyzer.0, c"addRequest:withObserver:error:", request.0 => Obj, observer.0 => Obj, NONE => Obj; bool).then_some(Self { analyzer, format, _observer: observer, at: 0 })
        })
    }

    fn hear(&mut self, samples: &[i16]) {
        pooled(|| unsafe {
            let buffer = tell!(class(c"AVAudioPCMBuffer"), c"alloc"; Obj);
            let buffer = Kept(tell!(buffer, c"initWithPCMFormat:frameCapacity:", self.format.0 => Obj, samples.len() as u32 => u32; Obj));
            if buffer.0.is_null() {
                return;
            }
            tell!(buffer.0, c"setFrameLength:", samples.len() as u32 => u32; ());
            let to = *tell!(buffer.0, c"floatChannelData"; *const *mut f32);
            samples.iter().enumerate().for_each(|(i, s)| *to.add(i) = f32::from(*s) / 32768.0);
            tell!(self.analyzer.0, c"analyzeAudioBuffer:atAudioFramePosition:", buffer.0 => Obj, self.at => i64; ());
            self.at += samples.len() as i64;
        });
    }
}

fn listen(rx: &Receiver<Vec<i16>>) {
    const PIECE: usize = 1600;
    let Some(mut l) = Listener::new() else { return };
    let mut some = Vec::new();
    lock(&RECENT).clear();
    while let Ok(frame) = rx.recv() {
        some.extend(frame);
        if some.len() >= PIECE {
            crate::echo::wanted();
            {
                let mut recent = lock(&RECENT);
                recent.extend(&some);
                let over = recent.len().saturating_sub(RATE as usize);
                recent.drain(..over);
            }
            l.hear(&some);
            some.clear();
        }
    }
}

fn times(said: &[String], what: &[String]) -> usize {
    if what.is_empty() { 0 } else { said.windows(what.len()).filter(|w| *w == what).count() }
}

// What the user is saying, so far or whole. True when it was nothing but words that are waited for.
pub fn says(said: &str) -> bool {
    let all = words::list(said);
    let mut only = false;
    for (id, what, seen) in &mut lock(&WANTED).words {
        let n = times(&all, what);
        if n > *seen {
            came(Came::Word(*id, n - *seen));
            *seen = n;
        }
        only |= n > 0 && n * what.len() == all.len();
    }
    only
}

// The sentence is over, so the same words count anew.
pub fn over() {
    lock(&WANTED).words.iter_mut().for_each(|w| w.2 = 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_counts_once_however_often_the_sentence_is_heard() {
        let _one = lock(&ALONE);
        next(Duration::ZERO);
        want(&[], &[(7, "like".into()), (8, "next slide".into())]);
        assert!(!says("it was like") && !says("it was like really like good"));
        assert!(!says("it was like really like good so next slide"));
        let got: Vec<(u64, usize)> = next(Duration::ZERO).into_iter().filter_map(|c| if let Came::Word(i, n) = c { Some((i, n)) } else { None }).collect();
        assert_eq!(got, [(7, 1), (7, 1), (8, 1)]);
        over();
        assert!(says("Like, like!") && next(Duration::ZERO).len() == 1);
        want(&[], &[]);
        assert!(!says("like"));
    }

    pub static ALONE: Mutex<()> = Mutex::new(());

    #[test]
    fn knows_what_people_call_a_sound() {
        for (said, is) in [("I snap my fingers", "finger_snapping"), ("someone knocks", "knock"), ("the doorbell rings", "door_bell"), ("I whistle", "whistling"), ("my dog barks", "dog_bark"), ("the baby cries", "baby_crying"), ("chainsaw", "chainsaw")] {
            assert_eq!(sound(said), Some(is), "{said}");
        }
        assert!(sound("it says Done").is_none() && sound("Discord opens").is_none() && NAMES.iter().all(|n| known().iter().any(|k| k == n.1)));
    }

    #[test]
    fn a_sound_counts_once() {
        let mut on = false;
        let all: Vec<bool> = [0.1, 0.7, 0.9, 0.5, 0.4, 0.2, 0.75].iter().map(|s| rises(&mut on, *s)).collect();
        assert_eq!(all, [false, true, false, false, false, false, true]);
    }

    // DIVE_NOISE: a folder with recordings named after what is in them, like snap-1.wav, 16 kHz and one channel.
    #[test]
    #[ignore]
    fn hears_recordings() {
        let _one = lock(&ALONE);
        for e in std::fs::read_dir(std::env::var("DIVE_NOISE").unwrap()).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "wav")) {
            let d = std::fs::read(e.path()).unwrap();
            let name = e.file_name().to_string_lossy().into_owned();
            let wants: Vec<String> = ["finger_snapping", "clapping", "door_bell", "knock", "whistling", "dog_bark", "cough"].map(String::from).to_vec();
            next(Duration::ZERO);
            want(&wants, &[]);
            let t = Instant::now();
            for f in d[44..].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect::<Vec<_>>().chunks(320) {
                feed(f, false);
            }
            std::thread::sleep(Duration::from_millis(1500));
            println!("{name}: {:?} in {} ms", next(Duration::ZERO).iter().filter_map(|c| if let Came::Sound(s) = c { Some(s.clone()) } else { None }).collect::<Vec<_>>(), t.elapsed().as_millis());
            want(&[], &[]);
        }
    }
}
