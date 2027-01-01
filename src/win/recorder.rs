// The recorder: a process of its own that writes the screen, and with it the microphone, into a film until its input closes.
use crate::ink::Picture;
use crate::sight::{Seen, Sight};
use crate::{mac, os, sight, wave};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Media::MediaFoundation::{
    IMFSinkWriter, MF_LOW_LATENCY, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_VERSION, MFAudioFormat_AAC, MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFMediaType_Audio, MFMediaType_Video, MFSTARTUP_FULL, MFShutdown, MFStartup, MFVideoFormat_H264, MFVideoFormat_RGB32, MFVideoInterlace_Progressive,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::core::{GUID, HSTRING};

const RATE: u64 = 30;
const SECOND: u64 = 10_000_000;
// What Windows' own encoder takes at most.
const WIDEST: usize = 4096;
const VOICE: u32 = 48_000;

fn both(a: u32, b: u32) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}

struct Film {
    to: IMFSinkWriter,
    video: u32,
    sound: Option<u32>,
    w: usize,
    h: usize,
}

// Only one thread at a time writes, behind a lock.
unsafe impl Send for Film {}

impl Film {
    fn new(file: &str, w: usize, h: usize, sound: bool) -> windows::core::Result<Self> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            let mut how = None;
            MFCreateAttributes(&mut how, 2)?;
            let how = how.ok_or_else(windows::core::Error::empty)?;
            how.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            how.SetUINT32(&MF_LOW_LATENCY, 0)?;
            let to = MFCreateSinkWriterFromURL(&HSTRING::from(file), None, &how)?;
            let kind = |sub: &GUID, bits: Option<u32>| -> windows::core::Result<_> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, both(w as u32, h as u32))?;
                t.SetUINT64(&MF_MT_FRAME_RATE, both(RATE as u32, 1))?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, both(1, 1))?;
                match bits {
                    Some(b) => t.SetUINT32(&MF_MT_AVG_BITRATE, b)?,
                    None => t.SetUINT32(&MF_MT_DEFAULT_STRIDE, w as u32 * 4)?,
                }
                Ok(t)
            };
            let video = to.AddStream(&kind(&MFVideoFormat_H264, Some(((w * h) as u32).saturating_mul(6).clamp(4_000_000, 40_000_000)))?)?;
            to.SetInputMediaType(video, &kind(&MFVideoFormat_RGB32, None)?, None)?;
            let voice = |sub: &GUID, each: u32| -> windows::core::Result<_> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, VOICE)?;
                t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
                t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, each)?;
                if *sub == MFAudioFormat_PCM {
                    t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
                }
                Ok(t)
            };
            let sound = if sound {
                let s = to.AddStream(&voice(&MFAudioFormat_AAC, 16_000)?)?;
                to.SetInputMediaType(s, &voice(&MFAudioFormat_PCM, VOICE * 2)?, None)?;
                Some(s)
            } else {
                None
            };
            to.BeginWriting()?;
            Ok(Self { to, video, sound, w, h })
        }
    }

    fn write(&self, stream: u32, data: &[u8], at: u64, long: u64) -> windows::core::Result<()> {
        unsafe {
            let b = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut to = std::ptr::null_mut();
            b.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
            b.Unlock()?;
            b.SetCurrentLength(data.len() as u32)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&b)?;
            s.SetSampleTime(at as i64)?;
            s.SetSampleDuration(long as i64)?;
            self.to.WriteSample(stream, &s)
        }
    }

    fn end(self) -> bool {
        unsafe {
            let ok = self.to.Finalize().is_ok();
            drop(self.to);
            let _ = MFShutdown();
            ok
        }
    }
}

// A ring around the mouse while a button is down.
fn ring(p: &mut Picture, (x, y): (f64, f64), k: f64) {
    let (far, near) = (22.0 * k, 17.0 * k);
    for py in ((y - far).max(0.0) as usize)..((y + far).ceil().max(0.0) as usize).min(p.h) {
        for px in ((x - far).max(0.0) as usize)..((x + far).ceil().max(0.0) as usize).min(p.w) {
            let d = (px as f64 - x).hypot(py as f64 - y);
            if (near..=far).contains(&d) {
                p.px[(py * p.w + px) * 4..][..3].copy_from_slice(&[255, 64, 32]);
            }
        }
    }
}

fn frame(whole: &Picture, [x, y, w, h]: [usize; 4], (fw, fh): (usize, usize), clicks: bool, out: &mut Vec<u8>) {
    let mut p = whole.clone();
    mac::put_pointer(&mut p);
    if clicks && [VK_LBUTTON, VK_RBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(i32::from(k.0)) } < 0) {
        let at = os::pixels(mac::pointer());
        ring(&mut p, (f64::from(at.x), f64::from(at.y)), os::factor());
    }
    let part = if (w, h) == (p.w, p.h) { p } else { Picture { w, h, px: (y..y + h).flat_map(|r| &p.px[(r * p.w + x) * 4..][..w * 4]).copied().collect() } };
    let part = if (w, h) == (fw, fh) { part } else { part.smaller(fw, fh) };
    out.clear();
    out.extend(part.px.as_chunks::<4>().0.iter().flat_map(|c| [c[2], c[1], c[0], 255]));
}

fn record(file: &str, secs: f64, sound: bool, clicks: bool, part: Option<[f64; 4]>) -> Result<(), String> {
    os::ready();
    sight::whole();
    let ends = Arc::new(AtomicBool::new(false));
    let told = ends.clone();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        told.store(true, SeqCst);
    });
    let feed = Sight::open(Duration::from_micros(1_000_000 / RATE), true)?;
    let Some(Seen::Picture(mut now)) = feed.next(Duration::from_secs(5)) else { return Err("Could not see the screen".into()) };
    let k = os::factor();
    let cut = part.map_or([0, 0, now.w, now.h], |[x, y, w, h]| {
        let (x, y) = (((x * k).round().max(0.0) as usize).min(now.w - 2), ((y * k).round().max(0.0) as usize).min(now.h - 2));
        [x, y, ((w * k).round() as usize).clamp(2, now.w - x), ((h * k).round() as usize).clamp(2, now.h - y)]
    });
    let less = (WIDEST as f64 / cut[2].max(cut[3]) as f64).min(1.0);
    let size = (((cut[2] as f64 * less) as usize / 2 * 2).max(2), ((cut[3] as f64 * less) as usize / 2 * 2).max(2));
    let film = Film::new(file, size.0, size.1, sound).map_err(|e| e.message())?;
    let (voice, video) = (film.sound, film.video);
    let film = Arc::new(Mutex::new(film));
    let start = Instant::now();
    let hears = voice.map(|stream| {
        let (film, ends) = (film.clone(), ends.clone());
        std::thread::spawn(move || {
            let Ok(mut mic) = wave::Mic::open(None) else { return };
            let (mut b, mut last, mut at) = ([0u8; 640], 0i32, None);
            while !ends.load(SeqCst) && mic.read_exact(&mut b).is_ok() {
                // Three where there was one: Windows writes no film with sound this coarse.
                let fine: Vec<u8> = b.as_chunks::<2>().0.iter().flat_map(|s| {
                    let (was, is) = (std::mem::replace(&mut last, i32::from(i16::from_le_bytes(*s))), i32::from(i16::from_le_bytes(*s)));
                    [1, 2, 3].map(|i| ((was * (3 - i) + is * i) / 3) as i16)
                }).flat_map(i16::to_le_bytes).collect();
                let long = fine.len() as u64 / 2 * SECOND / u64::from(VOICE);
                let from = *at.get_or_insert_with(|| (start.elapsed().as_nanos() as u64 / 100).saturating_sub(long));
                if crate::engine::lock(&film).write(stream, &fine, from, long).is_err() {
                    return;
                }
                at = Some(from + long);
            }
        })
    });
    let (mut n, mut bytes) = (0u64, Vec::new());
    let mut failed = None;
    while !ends.load(SeqCst) && start.elapsed().as_secs_f64() < secs {
        while let Some(s) = feed.next(Duration::ZERO) {
            if let Seen::Picture(p) = s && (p.w, p.h) == (now.w, now.h) {
                now = p;
            }
        }
        // A frame the PC is too slow for is left out; the ones after it stay on time.
        let due = start.elapsed().as_nanos() as u64 * RATE / 1_000_000_000;
        if due < n {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        frame(&now, cut, size, clicks, &mut bytes);
        if let Err(e) = crate::engine::lock(&film).write(video, &bytes, due * SECOND / RATE, SECOND / RATE) {
            failed = Some(e.message());
            break;
        }
        n = due + 1;
    }
    ends.store(true, SeqCst);
    if let Some(h) = hears {
        let _ = h.join();
    }
    let film = Arc::into_inner(film).ok_or("Still writing")?.into_inner().unwrap_or_else(|e| e.into_inner());
    debug_assert_eq!((film.w, film.h), size);
    let done = film.end();
    match failed {
        Some(e) => Err(e),
        None if done => Ok(()),
        None => Err("The film could not be closed".into()),
    }
}

pub fn run(a: &[String]) {
    let [secs, sound, clicks, part, file] = a else { return eprintln!("film SECONDS SOUND CLICKS PART FILE") };
    let part = part.split(',').map(|n| n.parse().ok()).collect::<Option<Vec<f64>>>().and_then(|v| v.try_into().ok());
    if let Err(e) = record(file, secs.parse().unwrap_or(1.0), sound == "true", clicks == "true", part) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
