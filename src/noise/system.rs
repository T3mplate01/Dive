use super::{RATE, judge};
use crate::face::{Obj, objc_autoreleasePoolPop, objc_autoreleasePoolPush, objc_msgSend, sel_registerName};
use crate::sight::{Kept, add_methods, class, tell};
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::OnceLock;

#[link(name = "SoundAnalysis", kind = "framework")]
unsafe extern "C" {
    static SNClassifierIdentifierVersion1: Obj;
}

const NONE: Obj = std::ptr::null_mut();
// macOS looks at no less than half a second at a time; four looks in each keep the wait short.
const WINDOW: i64 = 8000;
const OVERLAP: f64 = 0.75;

fn text(t: &str) -> Obj {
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

pub fn known() -> &'static [String] {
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

extern "C" fn found(_me: Obj, _sel: Obj, _request: Obj, result: Obj) {
    judge(|name| unsafe {
        let c = tell!(result, c"classificationForIdentifier:", text(name) => Obj; Obj);
        if c.is_null() { 0.0 } else { tell!(c, c"confidence"; f64) }
    });
}

fn observer() -> Obj {
    static CLASS: OnceLock<usize> = OnceLock::new();
    let c = *CLASS.get_or_init(|| add_methods(c"DiveNoise", Some(c"SNResultsObserving"), &[(c"request:didProduceResult:", found as *const c_void, c"v@:@@")]) as usize);
    unsafe { tell!(c as Obj, c"new"; Obj) }
}

pub struct Listener {
    analyzer: Kept,
    format: Kept,
    _observer: Kept,
    at: i64,
}

impl Listener {
    pub fn new() -> Option<Self> {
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

    pub fn hear(&mut self, samples: &[i16]) {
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
