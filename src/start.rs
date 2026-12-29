// What the window asks macOS for: whether Dive may hear, and which folder the user picks.
use crate::face::{Obj, objc_getClass, objc_msgSend, sel_registerName};
use crate::sight::tell;
use block2::RcBlock;
use std::ffi::{CStr, c_char};

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeAudio: Obj;
}

// "ask" as long as macOS has not asked the user yet.
pub fn hears() -> &'static str {
    match unsafe { tell!(objc_getClass(c"AVCaptureDevice".as_ptr()), c"authorizationStatusForMediaType:", AVMediaTypeAudio => Obj; isize) } {
        0 => "ask",
        3 => "yes",
        _ => "no",
    }
}

// Must run on the main thread. Nothing waits for it meanwhile.
pub fn pick_folder(then: impl Fn(String) + 'static) {
    unsafe {
        let p = tell!(objc_getClass(c"NSOpenPanel".as_ptr()), c"openPanel"; Obj);
        tell!(p, c"setCanChooseFiles:", false => bool; ());
        tell!(p, c"setCanChooseDirectories:", true => bool; ());
        tell!(p, c"setCanCreateDirectories:", true => bool; ());
        let panel = p as usize;
        let done = RcBlock::new(move |answer: isize| {
            let url = tell!(panel as Obj, c"URL"; Obj);
            if answer == 1 && !url.is_null() {
                let path = tell!(tell!(url, c"path"; Obj), c"UTF8String"; *const c_char);
                then(CStr::from_ptr(path).to_string_lossy().into_owned());
            }
        });
        tell!(p, c"beginWithCompletionHandler:", RcBlock::as_ptr(&done).cast() => Obj; ());
    }
}
