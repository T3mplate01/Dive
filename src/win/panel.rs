// The windows of Dive that lie over everything, and who has the keyboard.
use crate::engine::lock;
use crate::{mac, os};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use tao::event::Event;
use tao::event_loop::EventLoopBuilder;
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_7, ICoreWebView2Environment6};
use webview2_com::PrintToPdfCompletedHandler;
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, HWND_TOPMOST, IsWindow, LWA_ALPHA, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WDA_EXCLUDEFROMCAPTURE, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};
use windows::core::{HSTRING, Interface};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

// Just off the edge of the screen, as there is no menu bar.
pub const TOP: f64 = 6.0;

// All pages of Dive share one browser, so it must be started the same way for each. Edge stops the frames of windows it takes for covered,
// which leaves the progress bar, the pill with its stop button and the drawings invisible.
pub fn view<'a>() -> WebViewBuilder<'a> {
    WebViewBuilder::new().with_additional_browser_args(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion,IntensiveWakeUpThrottling --disable-background-timer-throttling --disable-backgrounding-occluded-windows --disable-renderer-backgrounding",
    )
}

// Where that browser keeps its things. Must run before the first page is made.
pub fn ready() {
    unsafe { std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", crate::engine::own_dir().join("web")) };
    os::ready();
}

pub fn bare(w: WindowBuilder) -> WindowBuilder {
    w.with_undecorated_shadow(false)
}

// By itself, as it does not change size with the window.
pub fn put(page: WebViewBuilder, w: &Window) -> wry::Result<WebView> {
    page.build_as_child(w)
}

pub fn show(_: &Window) {}

pub fn unseen(_: &Window, _: bool) {}

pub fn never_hidden(_: &WebView) {}

pub fn menus() {}

fn hwnd(w: &Window) -> HWND {
    HWND(w.hwnd() as *mut _)
}

// Not by tao, which would take away what float_over_everything gave it.
fn change(h: HWND, on: u32, off: u32) {
    unsafe { SetWindowLongPtrW(h, GWL_EXSTYLE, (GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & !off | on) as isize) };
}

// Whether clicks go through it to the apps under it.
pub fn through(w: &Window, pass: bool) {
    let h = hwnd(w);
    if pass { change(h, WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0, 0) } else { change(h, WS_EX_LAYERED.0, WS_EX_TRANSPARENT.0) }
    unsafe {
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
    }
}

// Over every other window, out of the taskbar and Alt+Tab, and never in front as an app.
pub fn float_over_everything(w: &Window, _level: Option<isize>) {
    let h = hwnd(w);
    change(h, WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0, WS_EX_APPWINDOW.0);
    unsafe {
        // Dive's pictures of the screen show the screen, not Dive.
        if std::env::var_os("DIVE_SEE_LAYER").is_none() {
            let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
        }
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED);
    }
}

static LAST: Mutex<(f64, f64, f64)> = Mutex::new((0.0, 0.0, 0.0));

// The island is pinned at the top of the main screen. Its page always reaches over the whole screen below that, and the window shows only this part of it.
pub fn resize(w: &Window, page: &WebView, (left, width, height): (f64, f64, f64)) {
    *lock(&LAST) = (left, width, height);
    let (_, _, sw, sh) = mac::screen();
    let all = (sw, sh - TOP);
    let size = (width.min(all.0), height.min(all.1));
    let k = os::factor();
    let px = |v: f64| (v * k).round() as i32;
    let _ = page.set_bounds(wry::Rect { position: LogicalPosition::new(-left, 0.0).into(), size: LogicalSize::new(all.0, all.1).into() });
    unsafe {
        let _ = SetWindowPos(hwnd(w), Some(HWND_TOPMOST), px(left), px(TOP), px(size.0), px(size.1), SWP_NOACTIVATE);
    }
}

// The screen got another size.
pub fn again(island: &Window, page: &WebView, layer: &Window) {
    let last = *lock(&LAST);
    resize(island, page, last);
    let (_, _, sw, sh) = mac::screen();
    let k = os::factor();
    unsafe {
        let _ = SetWindowPos(hwnd(layer), Some(HWND_TOPMOST), 0, 0, (sw * k).round() as i32, (sh * k).round() as i32, SWP_NOACTIVATE);
    }
}

// A window that is open, so its page keeps going, but that nobody sees.
pub fn aside(w: &Window, on: bool) {
    let h = hwnd(w);
    if on { change(h, WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0, WS_EX_APPWINDOW.0) } else { change(h, WS_EX_APPWINDOW.0, WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) }
    unsafe {
        let cloak = i32::from(on);
        let _ = DwmSetWindowAttribute(h, DWMWA_CLOAK, (&raw const cloak).cast(), 4);
        if on {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
    }
}

static BEFORE: AtomicU32 = AtomicU32::new(0);

// Gives the keyboard to the field at the logo, or back to the app the user is in.
pub fn keyboard(w: &Window, page: &WebView, on: bool) {
    let h = hwnd(w);
    let front = unsafe { GetForegroundWindow() };
    if on {
        if front != h {
            BEFORE.store(os::number(front), SeqCst);
        }
        change(h, 0, WS_EX_NOACTIVATE.0);
        os::raise(h);
        let _ = page.focus();
    } else {
        change(h, WS_EX_NOACTIVATE.0, 0);
        let back = os::hwnd(BEFORE.swap(0, SeqCst));
        if front == h && unsafe { IsWindow(Some(back)) }.as_bool() {
            os::raise(back);
        }
    }
}

// Prints a page to a PDF of A4 and is done.
pub fn print(page: &str, to: &str) {
    enum Now {
        Shown,
        Done(bool),
    }
    ready();
    let all = EventLoopBuilder::<Now>::with_user_event().build();
    let w = WindowBuilder::new().with_visible(false).with_inner_size(LogicalSize::new(794.0, 1123.0)).build(&all);
    let url = format!("file:///{}", page.replace('%', "%25").replace('#', "%23").replace('?', "%3F").replace(' ', "%20").replace('\\', "/"));
    let shown = all.create_proxy();
    let page = w.ok().and_then(|w| {
        let p = view().with_url(url).with_on_page_load_handler(move |e, _| if matches!(e, wry::PageLoadEvent::Finished) { drop(shown.send_event(Now::Shown)) }).build(&w).ok()?;
        Some((w, p))
    });
    let Some((_w, page)) = page else { std::process::exit(1) };
    let (to, told) = (HSTRING::from(to), all.create_proxy());
    let begin = move || -> windows::core::Result<()> {
        unsafe {
            let how = page.environment().cast::<ICoreWebView2Environment6>()?.CreatePrintSettings()?;
            how.SetPageWidth(8.27)?;
            how.SetPageHeight(11.69)?;
            how.SetShouldPrintBackgrounds(true)?;
            let told = told.clone();
            page.webview().cast::<ICoreWebView2_7>()?.PrintToPdf(&to, &how, &PrintToPdfCompletedHandler::create(Box::new(move |r, ok| {
                let _ = told.send_event(Now::Done(r.is_ok() && ok));
                Ok(())
            })))
        }
    };
    all.run(move |e, _, _| match e {
        Event::UserEvent(Now::Shown) => {
            if let Err(e) = begin() {
                eprintln!("{}", e.message());
                std::process::exit(1);
            }
        }
        Event::UserEvent(Now::Done(ok)) => std::process::exit(i32::from(!ok)),
        _ => {}
    });
}
