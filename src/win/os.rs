// What the Windows parts share: processes, windows, apps and folders.
use crate::engine::{home, lock};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoIncrementMTAUsage, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Threading::{GetCurrentThreadId, OpenProcess, OpenProcessToken, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, SHGetKnownFolderItem, SHGetKnownFolderPath, SIGDN,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumChildWindows, EnumWindows, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetLayeredWindowAttributes, GetWindowLongPtrW, GetWindowPlacement, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow,
    IsIconic, IsWindowVisible, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, SendMessageTimeoutW, SMTO_ABORTIFHUNG, SetForegroundWindow, ShowWindow, WINDOWPLACEMENT, WM_GETTEXT, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_NOACTIVATE, WS_POPUP, WS_CAPTION, GetWindow, GW_OWNER,
    WS_EX_TRANSPARENT,
};
use windows::core::{BOOL, GUID, HSTRING, PCWSTR, PWSTR};

// What Windows knows a file on a disk by, which stays the same when it is renamed.
pub fn mark(p: &Path) -> Option<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    let f = std::fs::File::open(p).ok()?;
    let mut about = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut about) }.ok()?;
    Some((about.dwVolumeSerialNumber, u64::from(about.nFileIndexHigh) << 32 | u64::from(about.nFileIndexLow)))
}

// A text Windows keeps for the whole PC.
pub fn registry(path: &str, name: &str) -> Option<String> {
    let (mut buf, mut n) = ([0u16; 512], 1024u32);
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut n)) }.is_ok().then(|| text(&buf))
}

// Every event Dive sends carries this, so it can tell its own clicks and keys from the user's.
pub const MAGIC: usize = 0x4449_5645;

pub fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}

pub fn text(t: &[u16]) -> String {
    String::from_utf16_lossy(&t[..t.iter().position(|c| *c == 0).unwrap_or(t.len())])
}

pub unsafe fn taken(p: PWSTR) -> Option<String> {
    unsafe {
        let t = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        t
    }
}

// Lets every thread use Windows' own objects, and gives Dive the screen's real pixels.
pub fn ready() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoIncrementMTAUsage();
    });
}

// Pixels in one point: 1.5 on a screen that is set to 150 %.
pub fn factor() -> f64 {
    ready();
    let (mut x, mut y) = (96, 96);
    unsafe {
        let _ = GetDpiForMonitor(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY), MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    f64::from(x) / 96.0
}

pub fn points(r: RECT) -> [f64; 4] {
    let k = factor();
    [f64::from(r.left) / k, f64::from(r.top) / k, f64::from(r.right - r.left) / k, f64::from(r.bottom - r.top) / k]
}

pub fn pixels((x, y): (f64, f64)) -> POINT {
    let k = factor();
    POINT { x: (x * k).round() as i32, y: (y * k).round() as i32 }
}

pub fn hwnd(id: u32) -> HWND {
    HWND(id as usize as *mut c_void)
}

pub fn number(h: HWND) -> u32 {
    h.0 as usize as u32
}

pub fn class(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

// What is in a field of an ordinary window.
pub fn value(h: HWND) -> String {
    let (mut buf, mut n) = (vec![0u16; 4096], 0);
    unsafe { SendMessageTimeoutW(h, WM_GETTEXT, WPARAM(buf.len()), LPARAM(buf.as_mut_ptr() as isize), SMTO_ABORTIFHUNG, 300, Some(&mut n)) };
    text(&buf[..n.min(buf.len())])
}

pub fn title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}

extern "system" fn collect(h: HWND, to: LPARAM) -> BOOL {
    unsafe { (*(to.0 as *mut Vec<HWND>)).push(h) };
    true.into()
}

pub fn tops() -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut all as isize));
    }
    all
}

pub fn children(h: HWND) -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumChildWindows(Some(h), Some(collect), LPARAM(&raw mut all as isize));
    }
    all
}

// The process a window belongs to. Apps from the Store show theirs in the frame of another one.
pub fn owner(h: HWND) -> u32 {
    let frame = pid(h);
    if class(h) != "ApplicationFrameWindow" {
        return frame;
    }
    static KNOWN: Mutex<Option<HashMap<u32, u32>>> = Mutex::new(None);
    let inner = children(h).into_iter().find(|c| class(*c) == "Windows.UI.Core.CoreWindow").map(pid).filter(|p| *p != frame);
    let mut known = lock(&KNOWN);
    let known = known.get_or_insert_default();
    match inner {
        Some(p) => {
            known.insert(number(h), p);
            p
        }
        // While it is minimized its own part is somewhere else.
        None => known.get(&number(h)).copied().filter(|p| exe(*p).is_some()).unwrap_or(frame),
    }
}

pub fn style(h: HWND) -> (u32, u32) {
    unsafe { (GetWindowLongPtrW(h, GWL_STYLE) as u32, GetWindowLongPtrW(h, GWL_EXSTYLE) as u32) }
}

pub fn cloaked(h: HWND) -> bool {
    let mut on = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut on).cast(), 4) }.is_ok() && on != 0
}

// Without the invisible edge to drag it by.
pub fn frame(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32).is_err() {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut r);
        }
    }
    r
}

pub struct Top {
    pub hwnd: HWND,
    pub pid: u32,
    pub floating: bool,
    pub at: RECT,
}

const DESKTOP: [&str; 6] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Composition.DesktopWindowContentBridge", "EdgeUiInputTopWndClass"];

// Menus, lists and tips that hang over the window they belong to.
pub fn pops(h: HWND) -> bool {
    const ALWAYS: [&str; 6] = ["#32768", "Xaml_WindowedPopupClass", "Microsoft.UI.Content.PopupWindowSiteBridge", "ComboLBox", "DropDown", "tooltips_class32"];
    let (own, ex) = style(h);
    ALWAYS.contains(&class(h).as_str()) || own & WS_POPUP.0 != 0 && own & WS_CAPTION.0 != WS_CAPTION.0 && title(h).is_empty() && (ex & (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) != 0 || unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| !o.is_invalid()))
}

pub fn seen(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || cloaked(h) {
            return false;
        }
        let (mut alpha, mut flags) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut flags)).is_err() || !flags.contains(LWA_ALPHA) || alpha > 12
    }
}

// What is on the screen, front to back, without the desktop and the taskbar.
pub fn shown() -> Vec<Top> {
    tops().into_iter().filter(|h| seen(*h) && !DESKTOP.contains(&class(*h).as_str())).map(|h| Top { hwnd: h, pid: owner(h), floating: style(h).1 & WS_EX_TOPMOST.0 != 0, at: frame(h) }).filter(|t| {
        // What lets every click through lies over the screen and is no window to the user.
        let through = style(t.hwnd).1 & (WS_EX_TRANSPARENT.0 | windows::Win32::UI::WindowsAndMessaging::WS_EX_LAYERED.0) == WS_EX_TRANSPARENT.0 | windows::Win32::UI::WindowsAndMessaging::WS_EX_LAYERED.0;
        !through && t.at.right > t.at.left && t.at.bottom > t.at.top
    }).collect()
}

// The windows a person would call windows, also minimized ones, front to back.
pub fn proper(h: HWND) -> bool {
    let (_, ex) = style(h);
    unsafe { IsWindowVisible(h).as_bool() && !cloaked(h) && ex & WS_EX_TOOLWINDOW.0 == 0 && !title(h).is_empty() && !DESKTOP.contains(&class(h).as_str()) }
}

pub fn exe(pid: u32) -> Option<PathBuf> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut buf, mut n) = ([0u16; 1024], 1024u32);
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_FORMAT(0), PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])))
    }
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

// How an app calls itself in its own file.
fn described(p: &Path) -> Option<String> {
    let file = HSTRING::from(p.as_os_str());
    unsafe {
        let n = GetFileVersionInfoSizeW(&file, None);
        let mut data = vec![0u8; n as usize];
        GetFileVersionInfoW(&file, None, n, data.as_mut_ptr().cast()).ok()?;
        let (mut at, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
        let lang = VerQueryValueW(data.as_ptr().cast(), &HSTRING::from("\\VarFileInfo\\Translation"), &mut at, &mut len).as_bool() && len >= 4;
        let (a, b) = if lang { (*(at as *const u16), *(at as *const u16).add(1)) } else { (0x0409, 0x04B0) };
        if !VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(format!("\\StringFileInfo\\{a:04x}{b:04x}\\FileDescription")), &mut at, &mut len).as_bool() || len == 0 {
            return None;
        }
        Some(text(std::slice::from_raw_parts(at as *const u16, len as usize)).trim().to_string()).filter(|t| !t.is_empty())
    }
}

#[derive(Clone, Debug)]
pub struct App {
    pub name: String,
    // What Windows opens it by.
    pub id: String,
    pub exe: Option<PathBuf>,
}

impl App {
    pub fn path(&self) -> PathBuf {
        PathBuf::from(format!("shell:AppsFolder\\{}", self.id))
    }
}

const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };

fn listed() -> Vec<App> {
    let on_its_own = std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut all = Vec::new();
        let items = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None).and_then(|f| f.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems));
        if let Ok(items) = items {
            loop {
                let mut one = [None];
                if items.Next(&mut one, None).is_err() {
                    break;
                }
                let Some(i) = one[0].take() else { break };
                let said = |how: SIGDN| i.GetDisplayName(how).ok().and_then(|p| taken(p));
                if let (Some(name), Some(id)) = (said(SIGDN_NORMALDISPLAY), said(SIGDN_PARENTRELATIVEPARSING)) {
                    let exe = windows::core::Interface::cast::<IShellItem2>(&i).ok().and_then(|i| i.GetString(&TARGET).ok()).and_then(|p| taken(p)).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty());
                    all.push(App { name, id, exe });
                }
            }
        }
        CoUninitialize();
        all
    });
    let mut all = on_its_own.join().unwrap_or_default();
    // Papers and sites that programs put in the Start menu are no apps.
    all.retain(|a| !a.id.starts_with("http") && a.exe.as_ref().is_none_or(|e| e.extension().is_none_or(|x| x.eq_ignore_ascii_case("exe") || x.eq_ignore_ascii_case("msc"))));
    all
}

// The apps in the Start menu. Asking Windows takes a while, so it is done again behind the user's back.
pub fn apps() -> Vec<App> {
    static KEPT: Mutex<(Option<Instant>, Vec<App>)> = Mutex::new((None, Vec::new()));
    ready();
    let mut kept = lock(&KEPT);
    match kept.0 {
        None => *kept = (Some(Instant::now()), listed()),
        Some(t) if t.elapsed() > Duration::from_secs(20) => {
            kept.0 = Some(Instant::now());
            std::thread::spawn(|| {
                let all = listed();
                if !all.is_empty() {
                    lock(&KEPT).1 = all;
                }
            });
        }
        _ => {}
    }
    kept.1.clone()
}

fn model(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut n, mut buf) = (512u32, [0u16; 512]);
        let ok = GetApplicationUserModelId(p, &mut n, Some(PWSTR(buf.as_mut_ptr()))).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| text(&buf[..n as usize]))
    }
}

pub fn app_at(p: &Path) -> Option<App> {
    apps().into_iter().find(|a| same(&a.path(), p))
}

pub fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

// Whether a process is this app.
pub fn runs(pid: u32, app: &App) -> bool {
    let file = exe(pid);
    // The menu starts some, like Discord, through a program that then goes away.
    let beside = |e: &Path, f: &Path| stem(e).eq_ignore_ascii_case("update") && f.starts_with(e.parent().unwrap_or(e));
    app.exe.as_ref().zip(file.as_ref()).is_some_and(|(e, f)| same(e, f) || beside(e, f)) || model(pid).is_some_and(|m| m.eq_ignore_ascii_case(&app.id))
}

pub fn name_of(pid: u32) -> String {
    static KNOWN: Mutex<Option<HashMap<PathBuf, String>>> = Mutex::new(None);
    let Some(file) = exe(pid) else { return String::new() };
    let store = file.components().any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps") || c.as_os_str().eq_ignore_ascii_case("SystemApps") || c.as_os_str().eq_ignore_ascii_case("ImmersiveControlPanel"));
    if let Some(n) = lock(&KNOWN).get_or_insert_default().get(&file) {
        return n.clone();
    }
    let all = apps();
    let name = if stem(&file).eq_ignore_ascii_case("explorer") {
        "File Explorer".to_string()
    } else {
        let id = if store { model(pid) } else { None };
        id.and_then(|m| all.iter().find(|a| a.id.eq_ignore_ascii_case(&m)).map(|a| a.name.clone())).or_else(|| all.iter().find(|a| a.exe.as_ref().is_some_and(|e| same(e, &file))).map(|a| a.name.clone())).or_else(|| described(&file)).unwrap_or_else(|| stem(&file))
    };
    lock(&KNOWN).get_or_insert_default().insert(file, name.clone());
    name
}

pub fn program(pid: u32) -> String {
    exe(pid).map(|p| stem(&p).to_lowercase()).unwrap_or_default()
}

// The app's own windows, front to back.
pub fn windows_of(app: &App) -> Vec<HWND> {
    let mut known: HashMap<u32, bool> = HashMap::new();
    tops().into_iter().filter(|h| proper(*h)).filter(|h| { let p = owner(*h); *known.entry(p).or_insert_with(|| runs(p, app)) }).collect()
}

fn blank_key() {
    // A key that does nothing: whoever sent the last one may bring a window to the front.
    let k = |up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: MAGIC, ..Default::default() } } };
    unsafe { SendInput(&[k(false), k(true)], size_of::<INPUT>() as i32) };
}

pub fn raise(h: HWND) -> bool {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        } else if !IsWindowVisible(h).as_bool() {
            let _ = ShowWindow(h, SW_SHOW);
        }
        let front = || GetForegroundWindow() == h;
        if front() {
            return true;
        }
        blank_key();
        let _ = SetForegroundWindow(h);
        if !front() {
            let other = GetForegroundWindow();
            let (me, them) = (GetCurrentThreadId(), GetWindowThreadProcessId(other, None));
            if them != 0 && !IsHungAppWindow(other).as_bool() {
                use windows::Win32::System::Threading::AttachThreadInput;
                let joined = AttachThreadInput(me, them, true).as_bool();
                let _ = BringWindowToTop(h);
                let _ = SetForegroundWindow(h);
                if joined {
                    let _ = AttachThreadInput(me, them, false);
                }
            }
        }
        let t = Instant::now();
        while !front() && t.elapsed() < Duration::from_millis(200) {
            std::thread::sleep(Duration::from_millis(5));
        }
        front()
    }
}

pub fn maximized(h: HWND) -> bool {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(h, &mut p) }.is_ok() && p.showCmd == windows::Win32::UI::WindowsAndMessaging::SW_SHOWMAXIMIZED.0 as u32
}

// Opens a file, a page or an app the way a double-click does.
pub fn launch(what: &str, with: Option<&str>) -> Result<Option<u32>, String> {
    ready();
    let (file, with, open) = (wide(what), with.map(wide), wide("open"));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: if what.starts_with("shell:") { PCWSTR::null() } else { PCWSTR(open.as_ptr()) },
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: with.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        blank_key();
        ShellExecuteExW(&mut i).map_err(|e| e.message())?;
        let p = (!i.hProcess.is_invalid()).then(|| windows::Win32::System::Threading::GetProcessId(i.hProcess));
        if !i.hProcess.is_invalid() {
            let _ = CloseHandle(i.hProcess);
        }
        Ok(p)
    }
}

// One argument the way programs on Windows take a line apart.
pub fn quoted(a: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in a.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
                continue;
            }
            _ => slashes = 0,
        }
        if c != '\\' {
            out.push(c);
        } else {
            out.push('\\');
        }
    }
    out.push_str(&"\\".repeat(slashes));
    out.push('"');
    out
}

// Brings what was just started to the front once it has a window: Windows only lets it blink in the taskbar otherwise.
pub fn follow(was: Vec<HWND>, is: impl Fn(HWND) -> bool + Send + 'static) {
    let was: Vec<u32> = was.into_iter().map(number).collect();
    std::thread::spawn(move || {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(12) {
            if let Some(h) = tops().into_iter().find(|h| proper(*h) && !was.contains(&number(*h)) && is(*h)) {
                if unsafe { GetForegroundWindow() } != h {
                    raise(h);
                }
                return;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    });
}

pub fn processes() -> Vec<(u32, u32, String)> {
    let mut all = Vec::new();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut p).is_ok();
        while more {
            all.push((p.th32ProcessID, p.th32ParentProcessID, text(&p.szExeFile)));
            more = Process32NextW(list, &mut p).is_ok();
        }
        let _ = CloseHandle(list);
    }
    all
}

pub fn started(pid: u32) -> Option<u64> {
    let mut t = [windows::Win32::Foundation::FILETIME::default(); 4];
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let [a, b, c, d] = &mut t;
        let ok = windows::Win32::System::Threading::GetProcessTimes(p, a, b, c, d).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| u64::from(t[0].dwHighDateTime) << 32 | u64::from(t[0].dwLowDateTime))
    }
}

pub fn end(pid: u32) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let done = TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        done
    }
}

// Whether a program runs with more rights than Dive: Windows keeps Dive's clicks and keys away from it.
pub fn above(pid: u32) -> bool {
    fn raised(p: HANDLE) -> Option<bool> {
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(p, TOKEN_QUERY, &mut token).ok()?;
            let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0);
            let ok = GetTokenInformation(token, TokenElevation, Some((&raw mut e).cast()), size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
            let _ = CloseHandle(token);
            ok.then_some(e.TokenIsElevated != 0)
        }
    }
    static ME: OnceLock<bool> = OnceLock::new();
    if *ME.get_or_init(|| raised(unsafe { windows::Win32::System::Threading::GetCurrentProcess() }) == Some(true)) {
        return false;
    }
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let up = raised(p);
        let _ = CloseHandle(p);
        // Windows does not even tell about those.
        up != Some(false)
    }
}

// Also where the user or OneDrive has put it somewhere else.
pub fn known(name: &str) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Screenshots, FOLDERID_Startup, FOLDERID_Videos};
    let id = match name.to_lowercase().as_str() {
        "desktop" => FOLDERID_Desktop,
        "documents" => FOLDERID_Documents,
        "downloads" => FOLDERID_Downloads,
        "pictures" => FOLDERID_Pictures,
        "music" => FOLDERID_Music,
        "movies" | "videos" => FOLDERID_Videos,
        "screenshots" => FOLDERID_Screenshots,
        "startup" => FOLDERID_Startup,
        _ => return None,
    };
    unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok().and_then(|p| taken(p)) }.map(PathBuf::from)
}

pub fn expand(p: &str) -> PathBuf {
    let Some(rest) = p.strip_prefix('~').filter(|r| r.is_empty() || r.starts_with(['/', '\\'])) else { return PathBuf::from(p.replace('/', "\\")) };
    let rest = rest.trim_start_matches(['/', '\\']).replace('/', "\\");
    let (first, more) = rest.split_once('\\').unwrap_or((&rest, ""));
    let base = if first.is_empty() { home() } else { known(first).unwrap_or_else(|| home().join(first)) };
    if more.is_empty() { base } else { base.join(more) }
}

pub fn ask(h: HWND, what: u32, a: usize, b: isize, most: Duration) -> bool {
    unsafe { SendMessageTimeoutW(h, what, WPARAM(a), LPARAM(b), SMTO_ABORTIFHUNG, most.as_millis() as u32, None).0 != 0 }
}
