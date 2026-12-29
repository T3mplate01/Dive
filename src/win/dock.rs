// Dive's icon next to the clock. A click opens Dive, a right click offers what the Dock does on a Mac, and Quit.
use crate::engine::Shared;
use crate::{os, prefs};
use muda::{ContextMenu, Menu, MenuItem, PredefinedMenuItem};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, FindWindowW, IDI_APPLICATION, LoadIconW, PostMessageW, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, WM_APP, WM_DISPLAYCHANGE, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

static SH: OnceLock<Arc<Shared>> = OnceLock::new();
static ANEW: AtomicU32 = AtomicU32::new(0);
const TOUCHED: u32 = WM_APP + 1;

type Tell = Box<dyn Fn(&str) + Send + Sync>;
static TELL: OnceLock<Tell> = OnceLock::new();

// Who hears what was chosen here.
pub fn tells(f: Tell) {
    let _ = TELL.set(f);
}

pub fn tell(what: &str) {
    if let Some(f) = TELL.get() {
        f(what);
    }
}

// Made anew each time, so it says what a click would do now.
fn made(sh: &Shared) -> Option<Menu> {
    let item = |id: &str, name: &str, on: bool| MenuItem::with_id(id, name, on, None);
    let (muted, hidden) = (sh.muted.load(SeqCst), prefs::is(sh, "logo", "hidden"));
    let all = [
        item("do-stop", "Stop", sh.at_work() || crate::watch::on()),
        item("do-type", "Type to Dive", true),
        item("do-mute", if muted { "Unmute" } else { "Mute" }, true),
        item("do-logo", if hidden { "Show Logo" } else { "Hide Logo" }, true),
    ];
    let more = [item("do-settings", "Settings…", true), item("do-report", "Report a Problem…", true), item("do-quit", "Quit Dive", true)];
    let m = Menu::new();
    m.append_items(&[&all[0], &all[1], &all[2], &all[3], &PredefinedMenuItem::separator(), &more[0], &more[1], &PredefinedMenuItem::separator(), &more[2]]).ok()?;
    Some(m)
}

fn icon(h: HWND) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: TOUCHED, ..Default::default() };
    d.hIcon = own_icon();
    d.szTip.iter_mut().zip("Dive".encode_utf16()).for_each(|(a, b)| *a = b);
    d
}

fn own_icon() -> windows::Win32::UI::WindowsAndMessaging::HICON {
    unsafe {
        let me = GetModuleHandleW(None).unwrap_or_default();
        #[allow(clippy::manual_dangling_ptr)]
        LoadIconW(Some(me.into()), PCWSTR(1 as *const u16)).or_else(|_| LoadIconW(None, IDI_APPLICATION)).unwrap_or_default()
    }
}

extern "system" fn told(h: HWND, what: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if what == TOUCHED {
        match b.0 as u32 {
            WM_LBUTTONUP => tell("do-open"),
            WM_RBUTTONUP => {
                if let Some(m) = SH.get().and_then(|sh| made(sh)) {
                    unsafe {
                        // Without these it stays open when the user clicks elsewhere.
                        let _ = SetForegroundWindow(h);
                        m.show_context_menu_for_hwnd(h.0 as isize, None);
                        let _ = PostMessageW(Some(h), WM_NULL, WPARAM(0), LPARAM(0));
                    }
                }
            }
            _ => {}
        }
        return LRESULT(0);
    }
    if what == WM_DISPLAYCHANGE {
        tell("do-fit");
    }
    // The taskbar started anew and lost it.
    if what != 0 && what == ANEW.load(SeqCst) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &icon(h));
        }
    }
    unsafe { DefWindowProcW(h, what, a, b) }
}

static MINE: AtomicU32 = AtomicU32::new(0);

// Must run on the main thread.
pub fn connect(sh: Arc<Shared>) {
    let _ = SH.set(sh);
    unsafe {
        let me = GetModuleHandleW(None).unwrap_or_default();
        ANEW.store(RegisterWindowMessageW(w!("TaskbarCreated")), SeqCst);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(told), hInstance: me.into(), lpszClassName: w!("DiveTray"), ..Default::default() });
        if let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("DiveTray"), w!("Dive tray"), WS_POPUP, 0, 0, 0, 0, None, None, Some(me.into()), None) {
            MINE.store(os::number(h), SeqCst);
            let _ = Shell_NotifyIconW(NIM_ADD, &icon(h));
        }
    }
}

// Whether Dive is open already. That one then shows itself, so opening it again is no second Dive.
pub fn runs() -> bool {
    if crate::engine::rehearsal().is_some() {
        return false;
    }
    unsafe {
        let Ok(h) = FindWindowW(w!("DiveTray"), None) else { return false };
        let _ = AllowSetForegroundWindow(os::owner(h));
        PostMessageW(Some(h), TOUCHED, WPARAM(0), LPARAM(WM_LBUTTONUP as isize)).is_ok()
    }
}

pub fn gone() {
    let h = MINE.swap(0, SeqCst);
    if h != 0 {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &icon(os::hwnd(h)));
        }
    }
}
