// Sound in and out: the microphone, what the PC itself plays, and Dive's own short sounds.
use crate::os;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync, AudioSessionStateActive, EDataFlow, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient, IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE, PlaySoundW, SND_FILENAME, SND_NODEFAULT, SND_SYNC, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
use windows::Win32::System::Com::{BLOB, CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IAgileObject, IAgileObject_Impl};
use windows::Win32::System::Threading::{AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{Interface, PCWSTR, Ref, implement, w};

const RATE: u32 = 16000;
const PCM: u16 = 1;
const FLOAT: u16 = 3;

fn format(tag: u16) -> WAVEFORMATEX {
    let bytes = if tag == FLOAT { 4 } else { 2 };
    WAVEFORMATEX { wFormatTag: tag, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * bytes, nBlockAlign: bytes as u16, wBitsPerSample: bytes as u16 * 8, cbSize: 0 }
}

fn devices() -> windows::core::Result<IMMDeviceEnumerator> {
    os::ready();
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn device(flow: EDataFlow) -> windows::core::Result<(IMMDevice, String)> {
    unsafe {
        let d = devices()?.GetDefaultAudioEndpoint(flow, eConsole)?;
        let id = d.GetId()?;
        let name = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as *const _));
        Ok((d, name))
    }
}

struct Event(HANDLE);

unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

// Hands over what comes in until it is told to end, the device goes away or another one becomes the usual one.
fn listen(client: &IAudioClient, more: u32, tag: u16, on: &AtomicBool, usual: Option<&dyn Fn() -> bool>, mut got: impl FnMut(&[u8]) -> bool) -> windows::core::Result<()> {
    unsafe {
        let _ = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut 0);
        let how = format(tag);
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | more, 2_000_000, 0, &how, None)?;
        let ready = Event(CreateEventW(None, false, false, None)?);
        client.SetEventHandle(ready.0)?;
        let from: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let mut checked = Instant::now();
        let mut quiet = Vec::new();
        while on.load(SeqCst) {
            let told = WaitForSingleObject(ready.0, 200) == WAIT_OBJECT_0;
            if checked.elapsed() > Duration::from_secs(1) {
                checked = Instant::now();
                if usual.is_some_and(|same| !same()) {
                    break;
                }
            }
            if !told {
                // Without this a device that is gone would look like silence.
                client.GetCurrentPadding()?;
            }
            while from.GetNextPacketSize()? > 0 {
                let (mut at, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                from.GetBuffer(&mut at, &mut n, &mut flags, None, None)?;
                let len = n as usize * usize::from(how.nBlockAlign);
                let more = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || at.is_null() {
                    quiet.resize(len, 0);
                    got(&quiet[..len])
                } else {
                    got(std::slice::from_raw_parts(at, len))
                };
                from.ReleaseBuffer(n)?;
                if !more {
                    on.store(false, SeqCst);
                    break;
                }
            }
        }
        let _ = client.Stop();
        Ok(())
    }
}

// The microphone, or for tests a recording at the speed of one: 16 kHz, one channel, two bytes each.
pub struct Mic {
    from: Receiver<Vec<u8>>,
    rest: Vec<u8>,
    at: usize,
    on: Arc<AtomicBool>,
}

impl Mic {
    pub fn open(file: Option<&str>) -> io::Result<Self> {
        let (to, from) = mpsc::sync_channel(500);
        let on = Arc::new(AtomicBool::new(true));
        let goes = on.clone();
        match file {
            Some(f) => {
                let all = std::fs::read(f)?;
                std::thread::spawn(move || play_back(&all, &goes, &to));
            }
            None => {
                std::thread::spawn(move || record(&goes, &to));
            }
        }
        Ok(Self { from, rest: Vec::new(), at: 0, on })
    }
}

fn play_back(all: &[u8], on: &AtomicBool, to: &SyncSender<Vec<u8>>) {
    let start = all.windows(4).position(|w| w == b"data").map_or(0, |i| i + 8).min(all.len());
    let t = Instant::now();
    for (i, part) in all[start..].chunks(640).enumerate() {
        std::thread::sleep((Duration::from_millis(20) * i as u32).saturating_sub(t.elapsed()));
        if !on.load(SeqCst) || to.send(part.to_vec()).is_err() {
            return;
        }
    }
}

fn record(on: &AtomicBool, to: &SyncSender<Vec<u8>>) {
    let mut failed = 0;
    // Unplugging a headset or choosing another microphone is no reason to stop listening.
    while on.load(SeqCst) && failed < 3 {
        let began = Instant::now();
        let r = device(eCapture).and_then(|(d, id)| {
            let client: IAudioClient = unsafe { d.Activate(CLSCTX_ALL, None)? };
            let same = || device(eCapture).is_ok_and(|n| n.1 == id);
            listen(&client, 0, PCM, on, Some(&same), |b| to.send(b.to_vec()).is_ok())
        });
        failed = if began.elapsed() > Duration::from_secs(3) { 0 } else { failed + 1 };
        if r.is_err_and(|e| e.code() == E_ACCESSDENIED) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100 * failed));
    }
}

impl Read for Mic {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.at == self.rest.len() {
            match self.from.recv() {
                Ok(r) => (self.rest, self.at) = (r, 0),
                Err(_) => return Ok(0),
            }
        }
        let n = b.len().min(self.rest.len() - self.at);
        b[..n].copy_from_slice(&self.rest[self.at..][..n]);
        self.at += n;
        Ok(n)
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.on.store(false, SeqCst);
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct Told(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Told_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

impl IAgileObject_Impl for Told_Impl {}

// Everything the PC plays except what Dive itself does. Only newer Windows can leave that out.
fn others() -> windows::core::Result<IAudioClient> {
    unsafe {
        let mut what = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 { ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: std::process::id(), ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE } },
        };
        let how = std::mem::ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 { vt: VT_BLOB, Anonymous: PROPVARIANT_0_0_0 { blob: BLOB { cbSize: size_of_val(&what) as u32, pBlobData: (&raw mut what).cast() } }, ..Default::default() }),
            },
        });
        let (tx, done) = mpsc::channel();
        let told: IActivateAudioInterfaceCompletionHandler = Told(tx).into();
        let going = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*how), &told)?;
        let _ = done.recv_timeout(Duration::from_secs(3));
        let (mut ok, mut client) = (windows::core::HRESULT(-1), None);
        going.GetActivateResult(&mut ok, &mut client)?;
        ok.ok()?;
        client.ok_or_else(windows::core::Error::empty)?.cast()
    }
}

// What the PC plays, for as long as this exists.
pub struct Own {
    on: Arc<AtomicBool>,
    runs: Option<JoinHandle<()>>,
}

impl Own {
    pub fn open(got: fn(&[f32]), ended: impl FnOnce() + Send + 'static) -> Option<Self> {
        let on = Arc::new(AtomicBool::new(true));
        let goes = on.clone();
        let (tx, started) = mpsc::channel();
        let runs = std::thread::spawn(move || {
            let mut give = |b: &[u8]| {
                got(&b.as_chunks::<4>().0.iter().map(|x| f32::from_le_bytes(*x)).collect::<Vec<_>>());
                let _ = tx.send(());
                true
            };
            os::ready();
            let r = others().and_then(|c| listen(&c, AUDCLNT_STREAMFLAGS_LOOPBACK, FLOAT, &goes, None, &mut give));
            if r.is_err() && goes.load(SeqCst) {
                let _ = device(eRender).and_then(|(d, id)| {
                    let client: IAudioClient = unsafe { d.Activate(CLSCTX_ALL, None)? };
                    let same = || device(eRender).is_ok_and(|n| n.1 == id);
                    listen(&client, AUDCLNT_STREAMFLAGS_LOOPBACK, FLOAT, &goes, Some(&same), &mut give)
                });
            }
            ended();
        });
        // Without any sound nothing comes either, so only an early end is a failure.
        match started.recv_timeout(Duration::from_millis(300)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => None,
            _ => Some(Self { on, runs: Some(runs) }),
        }
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        self.on.store(false, SeqCst);
        if let Some(r) = self.runs.take() {
            let _ = r.join();
        }
    }
}

// Whether another program has the speakers in use.
pub fn playing() -> bool {
    others_play().unwrap_or(false)
}

fn others_play() -> windows::core::Result<bool> {
    unsafe {
        let m: IAudioSessionManager2 = device(eRender)?.0.Activate(CLSCTX_ALL, None)?;
        let all = m.GetSessionEnumerator()?;
        for i in 0..all.GetCount()? {
            let s = all.GetSession(i)?;
            if s.GetState()? == AudioSessionStateActive && s.cast::<IAudioSessionControl2>()?.GetProcessId().is_ok_and(|p| p != 0 && p != std::process::id()) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

// Plays a file to its end, or until the next one.
pub fn play(file: &Path) {
    let f = os::wide(&file.to_string_lossy());
    unsafe {
        let _ = PlaySoundW(PCWSTR(f.as_ptr()), None, SND_FILENAME | SND_SYNC | SND_NODEFAULT);
    }
}
