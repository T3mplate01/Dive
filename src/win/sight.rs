// Live feeds of the screen and the camera inside the app itself. Windows tells what changed on the screen the moment it does, so nothing is copied while nothing happens.
use crate::engine::lock;
use crate::ink::Picture;
use crate::{mac, os};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Capture::Frames::{MediaFrameReader, MediaFrameSourceKind};
use windows::Media::Capture::{MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference, StreamingCaptureMode};
use windows::Storage::Streams::{Buffer, DataReader};
use windows::Win32::Foundation::{E_ACCESSDENIED, HANDLE, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource};
use windows::Win32::System::Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING, PowerSettingRegisterNotification};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
use windows::core::Interface;

pub enum Seen {
    // From the screen only when something on it changed.
    Picture(Picture),
    // Windows ended it.
    Ended,
}

struct Feed {
    id: u64,
    every: Duration,
    sharp: bool,
    to: Sender<Seen>,
    last: Instant,
    // Something changed since its last picture.
    owed: bool,
}

static FEEDS: Mutex<Vec<Feed>> = Mutex::new(Vec::new());
static RUNS: AtomicBool = AtomicBool::new(false);
static COUNT: AtomicU64 = AtomicU64::new(1);

fn size() -> (i32, i32) {
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

fn plain(pointer: bool) -> Option<Picture> {
    let (w, h) = size();
    mac::capture([0, 0, w, h], pointer)
}

struct Copy {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    from: IDXGIOutputDuplication,
    own: Option<(ID3D11Texture2D, u32, u32)>,
}

enum Got {
    Picture(Picture),
    Pointer,
    Nothing,
    Lost,
}

impl Copy {
    // The main screen begins at 0, 0, whatever graphics card it hangs on.
    fn open() -> windows::core::Result<Self> {
        unsafe {
            let cards: IDXGIFactory1 = CreateDXGIFactory1()?;
            let mut i = 0;
            loop {
                let card = cards.EnumAdapters1(i)?;
                i += 1;
                let mut n = 0;
                while let Ok(screen) = card.EnumOutputs(n) {
                    n += 1;
                    let d = screen.GetDesc()?;
                    let upright = d.Rotation == DXGI_MODE_ROTATION_IDENTITY || d.Rotation == DXGI_MODE_ROTATION_UNSPECIFIED;
                    if !d.AttachedToDesktop.as_bool() || (d.DesktopCoordinates.left, d.DesktopCoordinates.top) != (0, 0) || !upright {
                        continue;
                    }
                    let (mut device, mut context) = (None, None);
                    D3D11CreateDevice(&card, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
                    let (Some(device), Some(context)) = (device, context) else { return Err(windows::core::Error::from_thread()) };
                    let from = screen.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)?;
                    return Ok(Self { device, context, from, own: None });
                }
            }
        }
    }

    fn next(&mut self, wait: Duration) -> Got {
        unsafe {
            let (mut about, mut what) = (DXGI_OUTDUPL_FRAME_INFO::default(), None::<IDXGIResource>);
            if let Err(e) = self.from.AcquireNextFrame(wait.as_millis() as u32, &mut about, &mut what) {
                return if e.code() == DXGI_ERROR_WAIT_TIMEOUT { Got::Nothing } else { Got::Lost };
            }
            let got = if about.LastPresentTime == 0 {
                if about.LastMouseUpdateTime == 0 { Got::Nothing } else { Got::Pointer }
            } else {
                what.and_then(|w| w.cast::<ID3D11Texture2D>().ok()).and_then(|t| self.read(&t)).map_or(Got::Lost, Got::Picture)
            };
            if self.from.ReleaseFrame().is_err() { Got::Lost } else { got }
        }
    }

    unsafe fn read(&mut self, t: &ID3D11Texture2D) -> Option<Picture> {
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            t.GetDesc(&mut d);
            if d.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
                return None;
            }
            let (w, h) = (d.Width, d.Height);
            if self.own.as_ref().is_none_or(|o| (o.1, o.2) != (w, h)) {
                d.Usage = D3D11_USAGE_STAGING;
                d.BindFlags = 0;
                d.MiscFlags = 0;
                d.MipLevels = 1;
                d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                let mut own = None;
                self.device.CreateTexture2D(&d, None, Some(&mut own)).ok()?;
                self.own = Some((own?, w, h));
            }
            let own = &self.own.as_ref()?.0;
            self.context.CopyResource(own, t);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(own, 0, D3D11_MAP_READ, 0, Some(&mut m)).ok()?;
            let row = m.RowPitch as usize;
            let p = Picture::bgr(w as usize, h as usize, std::slice::from_raw_parts(m.pData.cast::<u8>(), row * (h as usize - 1) + w as usize * 4), row);
            self.context.Unmap(own, 0);
            Some(p)
        }
    }
}

fn small(p: &Picture) -> Picture {
    let (w, h) = mac::shot();
    let mut p = p.clone();
    mac::put_pointer(&mut p);
    p.smaller(w as usize, h as usize)
}

// Gives the picture to every feed that has not had it, as far as its time has come.
fn give(p: &Picture, owed: bool) {
    let mut feeds = lock(&FEEDS);
    let mut tiny = None;
    for f in feeds.iter_mut() {
        f.owed |= owed;
        if f.owed && f.last.elapsed() >= f.every {
            (f.owed, f.last) = (false, Instant::now());
            let own = if f.sharp { p.clone() } else { tiny.get_or_insert_with(|| small(p)).clone() };
            let _ = f.to.send(Seen::Picture(own));
        }
    }
}

// How long until the next feed may have a picture again.
fn due() -> Duration {
    lock(&FEEDS).iter().map(|f| f.every.saturating_sub(f.last.elapsed())).min().unwrap_or_default()
}

// One for all feeds, as Windows gives each app only one of these for a screen.
fn run() {
    let (mut copy, mut failed, mut last): (Option<Copy>, u32, Option<Picture>) = (None, 0, None);
    loop {
        {
            let feeds = lock(&FEEDS);
            if feeds.is_empty() {
                // Under the lock, so a new one either finds it running or starts it.
                RUNS.store(false, SeqCst);
                return;
            }
        }
        std::thread::sleep(due().min(Duration::from_millis(50)));
        // A locked screen, or one that asks for an administrator, cannot be copied for a while.
        if copy.is_none() && failed < 3 {
            match Copy::open() {
                Ok(c) => copy = Some(c),
                Err(e) if e.code() == E_ACCESSDENIED => std::thread::sleep(Duration::from_millis(200)),
                Err(_) => {
                    failed += 1;
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        let got = match &mut copy {
            Some(c) => c.next(Duration::from_millis(25)),
            None => plain(false).map_or(Got::Nothing, |p| if last.as_ref().is_some_and(|l| l.px == p.px) { Got::Nothing } else { Got::Picture(p) }),
        };
        match got {
            Got::Picture(p) => {
                failed = if copy.is_some() { 0 } else { failed };
                if copy.is_none() {
                    last = Some(p.clone());
                }
                if let Some(p) = covered(p) {
                    give(&p, true);
                    *lock(&NEWEST) = Some(p);
                }
            }
            Got::Pointer => {
                let p = lock(&NEWEST).take();
                if let Some(p) = p {
                    lock(&FEEDS).iter_mut().filter(|f| !f.sharp).for_each(|f| f.owed = true);
                    give(&p, false);
                    *lock(&NEWEST) = Some(p);
                }
            }
            Got::Nothing => {
                let p = lock(&NEWEST).take();
                if let Some(p) = p {
                    give(&p, false);
                    *lock(&NEWEST) = Some(p);
                }
            }
            Got::Lost => {
                copy = None;
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

// Set where the pictures stay with the user, who may see everything.
static WHOLE: AtomicBool = AtomicBool::new(false);

pub fn whole() {
    WHOLE.store(true, SeqCst);
}

fn covered(p: Picture) -> Option<Picture> {
    if WHOLE.load(SeqCst) { Some(p) } else { crate::private::cover(p) }
}

// The last picture, for a feed whose time had not come yet when it did.
static NEWEST: Mutex<Option<Picture>> = Mutex::new(None);

enum From {
    Screen(u64),
    Sound(#[allow(dead_code)] crate::wave::Own),
}

// A feed of the main screen, without Dive's own floating things on it, or of the sound.
pub struct Sight {
    from: From,
    seen: Receiver<Seen>,
}

impl Sight {
    // With every pixel the screen has and no mouse on it, or the size of a screenshot.
    pub fn open(every: Duration, sharp: bool) -> Result<Self, String> {
        os::ready();
        let first = plain(false).and_then(covered).ok_or("Could not see the screen")?;
        let (to, seen) = mpsc::channel();
        let _ = to.send(Seen::Picture(if sharp { first } else { small(&first) }));
        let id = COUNT.fetch_add(1, SeqCst);
        let mut feeds = lock(&FEEDS);
        feeds.push(Feed { id, every, sharp, to, last: Instant::now(), owed: false });
        if !RUNS.swap(true, SeqCst) {
            *lock(&NEWEST) = None;
            std::thread::spawn(run);
        }
        Ok(Self { from: From::Screen(id), seen })
    }

    pub fn sound() -> Option<Self> {
        let (to, seen) = mpsc::channel();
        let own = crate::wave::Own::open(crate::echo::own, move || drop(to.send(Seen::Ended)))?;
        Some(Self { from: From::Sound(own), seen })
    }

    pub fn next(&self, wait: Duration) -> Option<Seen> {
        self.seen.recv_timeout(wait).ok()
    }
}

impl Drop for Sight {
    fn drop(&mut self) {
        if let From::Screen(id) = self.from {
            lock(&FEEDS).retain(|f| f.id != id);
        }
    }
}

const NOT_ALLOWED: &str = "I may not use the camera. Turn on camera access for desktop apps in Windows Settings, under Privacy & security, Camera.";
// The first pictures of a camera are still dark.
const DARK: Duration = Duration::from_millis(400);

// Time between two pictures from the camera, in milliseconds.
static FILM: AtomicU64 = AtomicU64::new(1000);

pub fn film_every(every: Duration) {
    FILM.store(every.as_millis() as u64, SeqCst);
}

// The camera, which is on for as long as this exists.
pub struct Camera {
    camera: MediaCapture,
    reader: MediaFrameReader,
    began: Mutex<(Option<Instant>, Option<Instant>)>,
}

impl Camera {
    pub fn open() -> Result<Self, String> {
        os::ready();
        Self::make().map_err(|e| if e.code() == E_ACCESSDENIED { NOT_ALLOWED.into() } else if e.code().is_ok() { "No camera found".into() } else { format!("Could not open the camera: {}", e.message()) })
    }

    fn make() -> windows::core::Result<Self> {
        let camera = MediaCapture::new()?;
        let how = MediaCaptureInitializationSettings::new()?;
        how.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
        how.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
        camera.InitializeWithSettingsAsync(&how)?.join()?;
        let color = camera.FrameSources()?.into_iter().filter_map(|s| s.Value().ok()).find(|s| s.Info().and_then(|i| i.SourceKind()).is_ok_and(|k| k == MediaFrameSourceKind::Color)).ok_or_else(windows::core::Error::empty)?;
        let reader = camera.CreateFrameReaderAsync(&color)?.join()?;
        reader.StartAsync()?.join()?;
        Ok(Self { camera, reader, began: Mutex::new((None, None)) })
    }

    fn picture(&self) -> Option<Picture> {
        let b = self.reader.TryAcquireLatestFrame().ok()?.VideoMediaFrame().ok()?.SoftwareBitmap().ok()?;
        let b = SoftwareBitmap::ConvertWithAlpha(&b, BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore).ok()?;
        let (w, h) = (b.PixelWidth().ok()? as usize, b.PixelHeight().ok()? as usize);
        let all = Buffer::Create((w * h * 4) as u32).ok()?;
        b.CopyToBuffer(&all).ok()?;
        let mut px = vec![0u8; w * h * 4];
        DataReader::FromBuffer(&all).ok()?.ReadBytes(&mut px).ok()?;
        Some(Picture::bgr(w, h, &px, w * 4))
    }

    pub fn next(&self, wait: Duration) -> Option<Seen> {
        let t = Instant::now();
        let mut began = lock(&self.began);
        loop {
            let every = Duration::from_millis(FILM.load(SeqCst));
            if let Some(p) = self.picture() {
                let first = *began.0.get_or_insert_with(Instant::now);
                if first.elapsed() >= DARK && began.1.is_none_or(|l| l.elapsed() + Duration::from_millis(8) >= every) {
                    began.1 = Some(Instant::now());
                    return Some(Seen::Picture(p));
                }
            }
            if t.elapsed() >= wait {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        let _ = self.reader.StopAsync().and_then(|s| s.join());
        let _ = self.reader.Close();
        let _ = self.camera.Close();
    }
}

static DARKENED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn lit(_: *const std::ffi::c_void, _: u32, what: *const std::ffi::c_void) -> u32 {
    if !what.is_null() {
        DARKENED.store(unsafe { (*what.cast::<POWERBROADCAST_SETTING>()).Data[0] } == 0, SeqCst);
    }
    0
}

// Nobody is looking at a locked or sleeping screen.
pub fn away() -> bool {
    static TOLD: OnceLock<()> = OnceLock::new();
    TOLD.get_or_init(|| {
        // Windows keeps it for as long as Dive runs.
        let how = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(lit), Context: std::ptr::null_mut() }));
        let mut kept = std::ptr::null_mut();
        unsafe {
            let _ = PowerSettingRegisterNotification(&GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_CALLBACK, HANDLE((&raw mut *how).cast()), &mut kept);
        }
    });
    if DARKENED.load(SeqCst) {
        return true;
    }
    unsafe {
        let Ok(d) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) else { return true };
        let mut name = [0u16; 64];
        let known = GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(name.as_mut_ptr().cast()), size_of_val(&name) as u32, None).is_ok();
        let _ = CloseDesktop(d);
        known && !os::text(&name).eq_ignore_ascii_case("default")
    }
}
