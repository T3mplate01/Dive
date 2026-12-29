// The windows of Dive that lie over everything, who has the keyboard, and the menus.
use muda::accelerator::{Accelerator, CMD_OR_CTRL, Code as Key, Modifiers};
use muda::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tao::platform::macos::{WindowBuilderExtMacOS, WindowExtMacOS};
use tao::window::{Window, WindowBuilder};
use wry::{WebView, WebViewBuilder, WebViewExtMacOS};

// Below the menu bar.
pub const TOP: f64 = 38.0;

pub fn view<'a>() -> WebViewBuilder<'a> {
    WebViewBuilder::new()
}

// For Dive's own pages, whose words are those of a Mac already.
pub fn own<'a>(page: String) -> WebViewBuilder<'a> {
    view().with_html(page)
}

pub fn keys(_: &WebView, _browses: bool) {}

// The pages draw their own shadows; the system's trails behind what moves, and goes around every letter.
pub fn bare(w: WindowBuilder) -> WindowBuilder {
    w.with_has_shadow(false)
}

pub fn put(page: WebViewBuilder, w: &Window) -> wry::Result<WebView> {
    page.build(w)
}

pub fn show(w: &Window) {
    w.set_visible(true);
}

pub fn unseen(w: &Window, on: bool) {
    w.set_content_protection(on);
}

// Whether clicks go through it to the apps under it.
pub fn through(w: &Window, pass: bool) {
    let _ = w.set_ignore_cursor_events(pass);
}

pub fn menus() {
    let edit = Submenu::with_items("Edit", true, &[
        &PredefinedMenuItem::undo(None), &PredefinedMenuItem::redo(None), &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::cut(None), &PredefinedMenuItem::copy(None), &PredefinedMenuItem::paste(None), &PredefinedMenuItem::select_all(None),
    ]).expect("menu");
    let app = Submenu::with_items("Dive", true, &[
        &PredefinedMenuItem::about(None, None), &PredefinedMenuItem::separator(),
        &MenuItem::with_id("do-settings", "Settings…", true, Some(Accelerator::new(CMD_OR_CTRL, Key::Comma))), &MenuItem::with_id("do-stop", "Stop", true, Some(Accelerator::new(CMD_OR_CTRL | Modifiers::SHIFT, Key::Period))),
        &MenuItem::with_id("do-report", "Report a Problem…", true, None), &PredefinedMenuItem::separator(), &PredefinedMenuItem::hide(None),
        &PredefinedMenuItem::hide_others(None), &PredefinedMenuItem::separator(), &PredefinedMenuItem::quit(None),
    ]).expect("menu");
    let win = Submenu::with_items("Window", true, &[&PredefinedMenuItem::minimize(None), &PredefinedMenuItem::close_window(None)]).expect("menu");
    let key = |id: &str, name: &str, k: Key| MenuItem::with_id(id, name, true, Some(Accelerator::new(CMD_OR_CTRL, k)));
    let browse = Submenu::with_items("Browser", true, &[
        &key("web-address", "Search or Open Address…", Key::KeyL), &key("web-reload", "Reload Page", Key::KeyR), &key("web-back", "Back", Key::BracketLeft), &key("web-forward", "Forward", Key::BracketRight),
    ]).expect("menu");
    Menu::with_items(&[&app, &edit, &browse, &win]).expect("menu").init_for_nsapp();
}

type Obj = *mut std::ffi::c_void;

#[link(name = "objc")]
unsafe extern "C" {
    fn sel_registerName(name: *const std::ffi::c_char) -> Obj;
    fn objc_getClass(name: *const std::ffi::c_char) -> Obj;
    fn object_setClass(obj: Obj, class: Obj) -> Obj;
    fn objc_allocateClassPair(from: Obj, name: *const std::ffi::c_char, extra: usize) -> Obj;
    fn objc_registerClassPair(class: Obj);
    fn class_addMethod(class: Obj, sel: Obj, does: *const std::ffi::c_void, types: *const std::ffi::c_char) -> bool;
    fn objc_msgSend();
}

extern "C" fn may_type(_: Obj, _: Obj) -> bool {
    crate::field::types()
}

fn panel() -> Obj {
    unsafe {
        let name = c"DivePanel".as_ptr();
        let new = objc_allocateClassPair(objc_getClass(c"NSPanel".as_ptr()), name, 0);
        if !new.is_null() {
            class_addMethod(new, sel_registerName(c"canBecomeKeyWindow".as_ptr()), may_type as *const std::ffi::c_void, c"B@:".as_ptr());
            objc_registerClassPair(new);
        }
        objc_getClass(name)
    }
}

// Gives the keyboard to the field at the logo, or back to the app the user is in, which stays in front all along.
pub fn keyboard(w: &Window, page: &WebView, on: bool) {
    let send: unsafe extern "C" fn(Obj, Obj, isize) = unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    let tell = |what: &std::ffi::CStr| unsafe { send(w.ns_window(), sel_registerName(what.as_ptr()), 0) };
    if on {
        tell(c"makeKeyWindow");
        let _ = page.focus();
    } else {
        tell(c"orderOut:");
        tell(c"orderFrontRegardless");
    }
}

#[repr(C)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

// The island is pinned at the top of its screen. Its page always reaches over the whole screen below the menu bar, and the window shows only this part of it.
// Were the page to change size with the window, macOS would show its old picture in the wrong place until it had drawn itself again.
pub fn resize(w: &Window, page: &WebView, (left, width, height): (f64, f64, f64)) {
    let below = w.primary_monitor().map_or(900.0, |m| m.size().to_logical::<f64>(m.scale_factor()).height);
    let (x, y, all) = w.current_monitor().or_else(|| w.primary_monitor()).map_or((0.0, 0.0, (1440.0, 900.0)), |m| {
        let (sf, p) = (m.scale_factor(), m.position());
        (p.x as f64 / sf, p.y as f64 / sf, m.size().to_logical::<f64>(sf).into())
    });
    let all: (f64, f64) = (all.0, all.1 - TOP);
    let size = (width.min(all.0), height.min(all.1));
    let page = &*page.webview() as *const _ as Obj;
    unsafe {
        let sel = |name: &std::ffi::CStr| sel_registerName(name.as_ptr());
        let send = objc_msgSend as unsafe extern "C" fn();
        let mask: unsafe extern "C" fn(Obj, Obj, usize) = std::mem::transmute(send);
        let place: unsafe extern "C" fn(Obj, Obj, Rect) = std::mem::transmute(send);
        let show: unsafe extern "C" fn(Obj, Obj, Rect, bool) = std::mem::transmute(send);
        // Both change before macOS draws again. It counts up from the bottom, in a window and on the main screen.
        mask(page, sel(c"setAutoresizingMask:"), 0);
        place(page, sel(c"setFrame:"), Rect { x: -left, y: size.1 - all.1, w: all.0, h: all.1 });
        show(w.ns_window(), sel(c"setFrame:display:"), Rect { x: x + left, y: below - y - TOP - size.1, w: size.0, h: size.1 }, true);
    }
}

// macOS shows only panels over another app's full-screen space, and only a panel that never activates its app
// can be clicked without pulling the user out of theirs. Must run before the page goes in, which starts observing the window's class,
// and on a window never shown before: one shown as a plain window stays on the desktop if Dive starts behind a full-screen app.
pub fn float_over_everything(w: &Window, level: Option<isize>) {
    let send: unsafe extern "C" fn(Obj, Obj, isize) -> isize = unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    let ns = w.ns_window();
    unsafe {
        let sel = |name: &std::ffi::CStr| sel_registerName(name.as_ptr());
        object_setClass(ns, panel());
        send(ns, sel(c"setStyleMask:"), send(ns, sel(c"styleMask"), 0) | 1 << 7);
        send(ns, sel(c"setHidesOnDeactivate:"), 0);
        // The style alone is ignored on a window that already exists.
        let quiet = sel(c"_setPreventsActivation:");
        if send(ns, sel(c"respondsToSelector:"), quiet as isize) & 0xff != 0 {
            send(ns, quiet, 1);
        }
        if let Some(l) = level {
            send(ns, sel(c"setLevel:"), l);
        }
        send(ns, sel(c"setCollectionBehavior:"), 1 | 1 << 4 | 1 << 6 | 1 << 8);
        send(ns, sel(c"orderFrontRegardless"), 0);
    }
}

// macOS takes a see-through window that is always on top for a covered one. WebKit then stops its frames and fades,
// which leaves the progress bar, the pill with its stop button and the drawings invisible.
pub fn never_hidden(page: &WebView) {
    let send: unsafe extern "C" fn(Obj, Obj, isize) -> isize = unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    let page = &*page.webview() as *const _ as Obj;
    unsafe {
        let notice = sel_registerName(c"_setWindowOcclusionDetectionEnabled:".as_ptr());
        if send(page, sel_registerName(c"respondsToSelector:".as_ptr()), notice as isize) & 0xff != 0 {
            send(page, notice, 0);
        }
    }
}
