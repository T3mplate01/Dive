// Live feeds of the screen and the camera inside the app itself. Taking pictures one by one starts everything up again each time, which measured 1 to 2 seconds each.
use crate::engine::lock;
use crate::face::{Obj, objc_autoreleasePoolPop, objc_autoreleasePoolPush, objc_getClass, objc_msgSend, sel_registerName};
use crate::ink::Picture;
use crate::mac;
use block2::RcBlock;
use objc2::runtime::Bool;
use std::ffi::{CStr, c_char, c_void};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

#[link(name = "ScreenCaptureKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeVideo: Obj;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    safe fn CGMainDisplayID() -> u32;
    safe fn CGDisplayIsAsleep(display: u32) -> bool;
    fn CGSessionCopyCurrentDictionary() -> Obj;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRetain(v: Obj) -> Obj;
    fn CFRelease(v: Obj);
    fn CFStringCreateWithCString(alloc: Obj, text: *const c_char, encoding: u32) -> Obj;
    fn CFDictionaryContainsKey(d: Obj, key: Obj) -> bool;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMSampleBufferGetImageBuffer(buffer: Obj) -> Obj;
    fn CMSampleBufferGetDataBuffer(buffer: Obj) -> Obj;
    fn CMBlockBufferGetDataLength(block: Obj) -> usize;
    fn CMBlockBufferCopyDataBytes(block: Obj, from: usize, len: usize, to: *mut c_void) -> i32;
}

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    fn VTCreateCGImageFromCVPixelBuffer(pixels: Obj, options: Obj, image: *mut Obj) -> i32;
}

unsafe extern "C" {
    fn objc_allocateClassPair(parent: Obj, name: *const c_char, extra: usize) -> Obj;
    fn class_addMethod(class: Obj, name: Obj, f: *const c_void, types: *const c_char) -> bool;
    fn objc_registerClassPair(class: Obj);
    fn objc_getProtocol(name: *const c_char) -> Obj;
    fn class_addProtocol(class: Obj, protocol: Obj) -> bool;
    fn dispatch_queue_create(name: *const c_char, attributes: Obj) -> Obj;
}

// Core Media's CMTime.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Time {
    value: i64,
    scale: i32,
    flags: u32,
    epoch: i64,
}

impl Time {
    pub fn of(value: i64, scale: i32) -> Self {
        Time { value, scale, flags: 1, epoch: 0 }
    }
}

const NONE: Obj = std::ptr::null_mut();
const WAIT: Duration = Duration::from_secs(4);

// Something Objective-C gave us to keep.
pub struct Kept(pub Obj);

// These are only made, handed over and let go, never changed from two sides.
unsafe impl Send for Kept {}
unsafe impl Sync for Kept {}

impl Drop for Kept {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

fn keep(v: Obj) -> Option<Kept> {
    (!v.is_null()).then(|| Kept(unsafe { CFRetain(v) }))
}

pub fn class(name: &CStr) -> Obj {
    unsafe { objc_getClass(name.as_ptr()) }
}

macro_rules! tell {
    ($to:expr, $name:literal $(, $v:expr => $t:ty)* ; $back:ty) => {{
        let raw = objc_msgSend as unsafe extern "C" fn();
        let f: unsafe extern "C" fn(Obj, Obj $(, $t)*) -> $back = std::mem::transmute(raw);
        f($to, sel_registerName($name.as_ptr()) $(, $v)*)
    }};
}
pub(crate) use tell;

// A class of its own with these methods, for macOS to call.
pub fn add_methods(name: &CStr, protocol: Option<&CStr>, all: &[(&CStr, *const c_void, &CStr)]) -> Obj {
    unsafe {
        let c = objc_allocateClassPair(class(c"NSObject"), name.as_ptr(), 0);
        for (name, f, types) in all {
            class_addMethod(c, sel_registerName(name.as_ptr()), *f, types.as_ptr());
        }
        if let Some(p) = protocol.map(|p| objc_getProtocol(p.as_ptr())).filter(|p| !p.is_null()) {
            class_addProtocol(c, p);
        }
        objc_registerClassPair(c);
        c
    }
}

// Asks for something that comes back later on another thread.
fn later(ask: impl FnOnce(Obj)) -> Option<Kept> {
    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(move |got: Obj, _error: Obj| drop(tx.send(keep(got))));
    ask(RcBlock::as_ptr(&block).cast());
    rx.recv_timeout(WAIT).ok().flatten()
}

pub enum Seen {
    // From the screen only when something on it changed.
    Picture(Picture),
    // macOS or the user, from the menu bar, ended it.
    Ended,
}

// Where the pictures of each feed go, by the object that gets them. There is one camera at most.
static SCREEN: Mutex<Vec<(usize, Sender<Seen>)>> = Mutex::new(Vec::new());
static CAMERA: Mutex<Option<(Sender<Seen>, u32, Instant)>> = Mutex::new(None);

fn picture(buffer: Obj) -> Option<Picture> {
    unsafe {
        let pixels = CMSampleBufferGetImageBuffer(buffer);
        let mut image = NONE;
        // While nothing on the screen changes there is no picture in it.
        if pixels.is_null() || VTCreateCGImageFromCVPixelBuffer(pixels, NONE, &mut image) != 0 {
            return None;
        }
        Picture::of(Kept(image).0)
    }
}

const SOUND: isize = 1;

fn sound(buffer: Obj) -> Vec<f32> {
    unsafe {
        let block = CMSampleBufferGetDataBuffer(buffer);
        let len = if block.is_null() { 0 } else { CMBlockBufferGetDataLength(block) / 4 };
        let mut all = vec![0f32; len];
        if len > 0 && CMBlockBufferCopyDataBytes(block, 0, len * 4, all.as_mut_ptr().cast()) != 0 {
            all.clear();
        }
        all
    }
}

fn to(me: Obj) -> Option<Sender<Seen>> {
    lock(&SCREEN).iter().find(|s| s.0 == me as usize).map(|s| s.1.clone())
}

extern "C" fn screened(me: Obj, _sel: Obj, _stream: Obj, buffer: Obj, kind: isize) {
    if kind == SOUND {
        return crate::echo::own(&sound(buffer));
    }
    if let Some(to) = to(me)
        && let Some(p) = picture(buffer).and_then(crate::private::cover)
    {
        let _ = to.send(Seen::Picture(p));
    }
}

extern "C" fn ended(me: Obj, _sel: Obj, _stream: Obj, _error: Obj) {
    if let Some(to) = to(me) {
        let _ = to.send(Seen::Ended);
    }
}

// Time between two pictures from the camera, in milliseconds.
static FILM: AtomicU64 = AtomicU64::new(1000);

pub fn film_every(every: Duration) {
    FILM.store(every.as_millis() as u64, SeqCst);
}

// The camera gives thirty a second and the first ones are still dark.
extern "C" fn filmed(_me: Obj, _sel: Obj, _output: Obj, buffer: Obj, _connection: Obj) {
    const DARK: u32 = 12;
    let mut to = lock(&CAMERA);
    let Some((to, count, last)) = to.as_mut() else { return };
    *count += 1;
    // Its own pictures do not come at exactly the same distance.
    if (*count == DARK || *count > DARK && last.elapsed() + Duration::from_millis(8) >= Duration::from_millis(FILM.load(SeqCst)))
        && let Some(p) = picture(buffer)
    {
        *last = Instant::now();
        let _ = to.send(Seen::Picture(p));
    }
}

// The object macOS tells about each picture.
fn listener() -> Obj {
    static CLASS: OnceLock<usize> = OnceLock::new();
    let class = *CLASS.get_or_init(|| {
        add_methods(c"DiveSight", None, &[
            (c"stream:didOutputSampleBuffer:ofType:", screened as *const c_void, c"v@:@^vq"),
            (c"stream:didStopWithError:", ended as *const c_void, c"v@:@@"),
            (c"captureOutput:didOutputSampleBuffer:fromConnection:", filmed as *const c_void, c"v@:@^v@"),
        ]) as usize
    });
    unsafe { tell!(class as Obj, c"new"; Obj) }
}

fn all(list: Obj) -> impl Iterator<Item = Obj> {
    unsafe { (0..tell!(list, c"count"; usize)).map(move |i| tell!(list, c"objectAtIndex:", i => usize; Obj)) }
}

fn forget(listener: Obj) {
    lock(&SCREEN).retain(|s| s.0 != listener as usize);
}

#[derive(Clone, Copy, PartialEq)]
enum Of {
    // Every pixel the screen has and no mouse on it.
    Sharp,
    // The size of a screenshot.
    Shot,
    // What the Mac plays, without what Dive itself plays.
    Sound,
}

// A feed of the main screen, without Dive's own floating things on it, or of the sound.
pub struct Sight {
    stream: Kept,
    listener: Kept,
    seen: Receiver<Seen>,
}

impl Sight {
    pub fn open(every: Duration, sharp: bool) -> Result<Self, String> {
        Self::of(every, if sharp { Of::Sharp } else { Of::Shot }).ok_or("Could not see the screen".to_string())
    }

    pub fn sound() -> Option<Self> {
        Self::of(Duration::from_secs(60), Of::Sound)
    }

    fn of(every: Duration, of: Of) -> Option<Self> {
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let made = Self::make(every, of);
            objc_autoreleasePoolPop(pool);
            made
        }
    }

    unsafe fn make(every: Duration, of: Of) -> Option<Self> {
        unsafe {
            let content = later(|block| tell!(class(c"SCShareableContent"), c"getShareableContentExcludingDesktopWindows:onScreenWindowsOnly:completionHandler:", false => bool, true => bool, block => Obj; ()))?;
            let display = all(tell!(content.0, c"displays"; Obj)).find(|d| tell!(*d, c"displayID"; u32) == CGMainDisplayID())?;
            let mine = tell!(class(c"NSMutableArray"), c"array"; Obj);
            for w in all(tell!(content.0, c"windows"; Obj)) {
                let app = tell!(w, c"owningApplication"; Obj);
                if !app.is_null() && tell!(app, c"processID"; i32) == std::process::id() as i32 && tell!(w, c"windowLayer"; isize) != 0 {
                    tell!(mine, c"addObject:", w => Obj; ());
                }
            }
            let filter = tell!(class(c"SCContentFilter"), c"alloc"; Obj);
            let filter = Kept(tell!(filter, c"initWithDisplay:excludingWindows:", display => Obj, mine => Obj; Obj));
            let config = Kept(tell!(class(c"SCStreamConfiguration"), c"new"; Obj));
            let (w, h) = match of {
                Of::Sharp => {
                    let (_, _, w, h) = mac::screen();
                    let k = f64::from(tell!(filter.0, c"pointPixelScale"; f32)).max(1.0);
                    (w * k, h * k)
                }
                Of::Shot => {
                    let (w, h) = mac::shot();
                    (f64::from(w), f64::from(h))
                }
                Of::Sound => (2.0, 2.0),
            };
            if of == Of::Sound {
                tell!(config.0, c"setCapturesAudio:", true => bool; ());
                tell!(config.0, c"setExcludesCurrentProcessAudio:", true => bool; ());
                tell!(config.0, c"setSampleRate:", 16000 => isize; ());
                tell!(config.0, c"setChannelCount:", 1 => isize; ());
            }
            tell!(config.0, c"setWidth:", w.round() as usize => usize; ());
            tell!(config.0, c"setHeight:", h.round() as usize => usize; ());
            tell!(config.0, c"setShowsCursor:", of == Of::Shot => bool; ());
            tell!(config.0, c"setMinimumFrameInterval:", Time::of(every.as_millis() as i64, 1000) => Time; ());
            let listener = Kept(listener());
            let stream = tell!(class(c"SCStream"), c"alloc"; Obj);
            let stream = Kept(tell!(stream, c"initWithFilter:configuration:delegate:", filter.0 => Obj, config.0 => Obj, listener.0 => Obj; Obj));
            let (tx, seen) = mpsc::channel();
            lock(&SCREEN).push((listener.0 as usize, tx));
            let queue = dispatch_queue_create(c"app.dive.sight".as_ptr(), NONE);
            if stream.0.is_null() || !tell!(stream.0, c"addStreamOutput:type:sampleHandlerQueue:error:", listener.0 => Obj, if of == Of::Sound { SOUND } else { 0 } => isize, queue => Obj, NONE => Obj; bool) {
                forget(listener.0);
                return None;
            }
            let (tx, started) = mpsc::channel();
            let block = RcBlock::new(move |error: Obj| {
                let _ = tx.send(error.is_null());
            });
            tell!(stream.0, c"startCaptureWithCompletionHandler:", RcBlock::as_ptr(&block).cast() => Obj; ());
            if !started.recv_timeout(WAIT).is_ok_and(|ok| ok) {
                forget(listener.0);
                return None;
            }
            Some(Self { stream, listener, seen })
        }
    }

    pub fn next(&self, wait: Duration) -> Option<Seen> {
        self.seen.recv_timeout(wait).ok()
    }
}

impl Drop for Sight {
    fn drop(&mut self) {
        let (tx, stopped) = mpsc::channel();
        let block = RcBlock::new(move |_error: Obj| {
            let _ = tx.send(());
        });
        unsafe { tell!(self.stream.0, c"stopCaptureWithCompletionHandler:", RcBlock::as_ptr(&block).cast() => Obj; ()) };
        let _ = stopped.recv_timeout(WAIT);
        forget(self.listener.0);
    }
}

const NOT_ALLOWED: &str = "I may not use the camera. Allow Dive under System Settings, Privacy & Security, Camera.";

// The camera, which is on for as long as this exists.
pub struct Camera {
    session: Kept,
    _listener: Kept,
    seen: Receiver<Seen>,
}

impl Camera {
    pub fn open() -> Result<Self, String> {
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let made = Self::make();
            objc_autoreleasePoolPop(pool);
            made
        }
    }

    unsafe fn make() -> Result<Self, String> {
        unsafe {
            let device = class(c"AVCaptureDevice");
            let allowed = match tell!(device, c"authorizationStatusForMediaType:", AVMediaTypeVideo => Obj; isize) {
                // Never asked: the user answers macOS now.
                0 => {
                    let (tx, answer) = mpsc::channel();
                    let block = RcBlock::new(move |yes: Bool| {
                        let _ = tx.send(yes.as_bool());
                    });
                    tell!(device, c"requestAccessForMediaType:completionHandler:", AVMediaTypeVideo => Obj, RcBlock::as_ptr(&block).cast() => Obj; ());
                    answer.recv_timeout(Duration::from_secs(60)).unwrap_or(false)
                }
                n => n == 3,
            };
            if !allowed {
                return Err(NOT_ALLOWED.into());
            }
            let name = |d: Obj| CStr::from_ptr(tell!(tell!(d, c"localizedName"; Obj), c"UTF8String"; *const c_char)).to_string_lossy().into_owned();
            let device = all(tell!(device, c"devicesWithMediaType:", AVMediaTypeVideo => Obj; Obj))
                .find(|d| Some(name(*d)).is_some_and(|n| n.contains("Camera") && !n.contains("Desk View")))
                .or_else(|| Some(tell!(device, c"defaultDeviceWithMediaType:", AVMediaTypeVideo => Obj; Obj)).filter(|d| !d.is_null()))
                .ok_or("No camera found")?;
            let input = tell!(class(c"AVCaptureDeviceInput"), c"deviceInputWithDevice:error:", device => Obj, NONE => Obj; Obj);
            let session = Kept(tell!(class(c"AVCaptureSession"), c"new"; Obj));
            let output = Kept(tell!(class(c"AVCaptureVideoDataOutput"), c"new"; Obj));
            let listener = Kept(listener());
            if input.is_null() || !tell!(session.0, c"canAddInput:", input => Obj; bool) || !tell!(session.0, c"canAddOutput:", output.0 => Obj; bool) {
                return Err("Could not open the camera".into());
            }
            tell!(session.0, c"addInput:", input => Obj; ());
            tell!(session.0, c"addOutput:", output.0 => Obj; ());
            tell!(output.0, c"setSampleBufferDelegate:queue:", listener.0 => Obj, dispatch_queue_create(c"app.dive.camera".as_ptr(), NONE) => Obj; ());
            let (tx, seen) = mpsc::channel();
            *lock(&CAMERA) = Some((tx, 0, Instant::now()));
            tell!(session.0, c"startRunning"; ());
            Ok(Self { session, _listener: listener, seen })
        }
    }

    pub fn next(&self, wait: Duration) -> Option<Seen> {
        self.seen.recv_timeout(wait).ok()
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        *lock(&CAMERA) = None;
        unsafe { tell!(self.session.0, c"stopRunning"; ()) };
    }
}

// Nobody is looking at a locked or sleeping screen.
pub fn away() -> bool {
    unsafe {
        let d = CGSessionCopyCurrentDictionary();
        if d.is_null() {
            return true;
        }
        let key = CFStringCreateWithCString(NONE, c"CGSSessionScreenIsLocked".as_ptr(), 0x0800_0100);
        let locked = CFDictionaryContainsKey(d, key);
        CFRelease(key);
        CFRelease(d);
        locked || CGDisplayIsAsleep(CGMainDisplayID())
    }
}
