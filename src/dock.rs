// What a right click on Dive's icon in the Dock offers. macOS adds Quit itself.
use crate::engine::Shared;
use crate::face::{Obj, objc_getClass, objc_msgSend, sel_registerName};
use crate::prefs;
use crate::sight::tell;
use muda::{ContextMenu, Menu, MenuItem, PredefinedMenuItem};
use std::cell::RefCell;
use std::ffi::{c_char, c_void};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, OnceLock};

static SH: OnceLock<Arc<Shared>> = OnceLock::new();
thread_local! {
    // macOS uses it after it was handed over.
    static SHOWN: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

unsafe extern "C" {
    fn object_getClass(obj: Obj) -> Obj;
    fn class_addMethod(class: Obj, sel: Obj, does: *const c_void, types: *const c_char) -> bool;
}

// Made anew each time, so it says what a click would do now.
fn made(sh: &Shared) -> Option<Menu> {
    let item = |id: &str, name: &str, on: bool| MenuItem::with_id(id, name, on, None);
    let (muted, hidden) = (sh.muted.load(SeqCst), prefs::is(sh, "logo", "hidden"));
    let all = [
        item("do-stop", "Stop", sh.at_work() || crate::watch::on()),
        item("do-type", "Type to Dive", true),
        item("do-mute", if muted { "Unmute" } else { "Mute" }, !sh.local),
        item("do-logo", if hidden { "Show Logo" } else { "Hide Logo" }, true),
    ];
    let more = [item("do-settings", "Settings…", true), item("do-report", "Report a Problem…", true)];
    let m = Menu::new();
    m.append_items(&[&all[0], &all[1], &all[2], &all[3], &PredefinedMenuItem::separator(), &more[0], &more[1]]).ok()?;
    Some(m)
}

extern "C" fn menu(_: Obj, _: Obj, _: Obj) -> Obj {
    let Some(m) = SH.get().and_then(|sh| made(sh)) else { return std::ptr::null_mut() };
    let ns = m.ns_menu();
    SHOWN.set(Some(m));
    ns
}

pub fn connect(sh: Arc<Shared>) {
    let _ = SH.set(sh);
    unsafe {
        let app = tell!(objc_getClass(c"NSApplication".as_ptr()), c"sharedApplication"; Obj);
        let minds = tell!(app, c"delegate"; Obj);
        if minds.is_null() {
            return;
        }
        class_addMethod(object_getClass(minds), sel_registerName(c"applicationDockMenu:".as_ptr()), menu as *const c_void, c"@@:@".as_ptr());
        // It looks up what its delegate can do when it gets one.
        tell!(app, c"setDelegate:", minds => Obj; ());
    }
}
