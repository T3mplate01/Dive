// The shortcuts that work in every app, which the user can change or clear.
#[cfg(target_os = "macos")]
use crate::face::{Obj, objc_getClass, objc_msgSend, sel_registerName};
#[cfg(target_os = "macos")]
use crate::sight::tell;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

pub const OWN: [&str; 2] = ["key_talk", "key_write"];
static IDS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

fn read(v: &str) -> Option<HotKey> {
    let k: HotKey = v.parse().ok()?;
    let f = (Code::F1 as u32..=Code::F20 as u32).contains(&(k.key as u32));
    // By itself, or with only Shift, it would take a key they type with.
    (f || k.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META)).then_some(k)
}

pub fn fits(v: &str) -> bool {
    v.is_empty() || v.len() < 40 && read(v).is_some()
}

#[cfg(target_os = "macos")]
const NAMED: [&str; 3] = ["Control", "Option", "Command"];
#[cfg(windows)]
const NAMED: [&str; 3] = ["Ctrl", "Alt", "Win"];

// "ctrl+shift+KeyD" as people say it: "Control+Shift+D".
pub fn said(v: &str) -> String {
    let part = |p: &str| match p {
        "ctrl" => NAMED[0].into(),
        "alt" => NAMED[1].into(),
        "shift" => "Shift".into(),
        "cmd" => NAMED[2].into(),
        _ => p.trim_start_matches("Key").trim_start_matches("Digit").to_string(),
    };
    v.split('+').map(part).collect::<Vec<_>>().join("+")
}

#[cfg(target_os = "macos")]
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn CopySymbolicHotKeys(all: *mut Obj) -> i32;
}

// Whether macOS has a shortcut of its own on these keys, like Command+Space for Spotlight: that one can win.
#[cfg(target_os = "macos")]
pub fn systems(v: &str) -> bool {
    let said = said(v).to_lowercase();
    let Some((mods, key)) = said.rsplit_once('+') else { return false };
    let Some(code) = crate::mac::key_code(key) else { return false };
    let held = mods.split('+').map(|m| match m { "command" => 256, "shift" => 512, "option" => 2048, _ => 4096 }).sum::<isize>();
    unsafe {
        let mut all: Obj = std::ptr::null_mut();
        if CopySymbolicHotKeys(&mut all) != 0 || all.is_null() {
            return false;
        }
        let key = |k: &std::ffi::CStr| tell!(objc_getClass(c"NSString".as_ptr()), c"stringWithUTF8String:", k.as_ptr() => *const std::ffi::c_char; Obj);
        let names = [c"kHISymbolicHotKeyCode", c"kHISymbolicHotKeyModifiers", c"kHISymbolicHotKeyEnabled"].map(key);
        let found = (0..tell!(all, c"count"; usize)).any(|i| {
            let one = tell!(all, c"objectAtIndex:", i => usize; Obj);
            let [k, m, on] = names.map(|n| tell!(tell!(one, c"objectForKey:", n => Obj; Obj), c"integerValue"; isize));
            on != 0 && k == code as isize && m & 0x1B00 == held
        });
        tell!(all, c"release"; ());
        found
    }
}

// The ones Windows keeps for itself, or gives to nobody else while an app has them.
#[cfg(windows)]
pub fn systems(v: &str) -> bool {
    let said = said(v).to_lowercase();
    let held: Vec<&str> = said.split('+').collect();
    held.contains(&"win") || ["alt+tab", "alt+shift+tab", "alt+escape", "alt+space", "alt+f4", "ctrl+escape", "ctrl+shift+escape", "ctrl+alt+delete", "ctrl+alt+tab"].contains(&said.as_str())
}

pub struct Keys {
    all: Option<GlobalHotKeyManager>,
    held: [Option<HotKey>; 2],
}

impl Keys {
    pub fn new(pressed: impl Fn(&'static str) + Send + Sync + 'static) -> Self {
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state == HotKeyState::Pressed
                && let Some(i) = IDS.iter().position(|id| id.load(SeqCst) == e.id)
            {
                pressed(OWN[i]);
            }
        }));
        Keys { all: GlobalHotKeyManager::new().ok(), held: [None; 2] }
    }

    // The old one stays when the new one cannot be had.
    pub fn set(&mut self, name: &str, v: &str) -> Result<(), String> {
        let i = OWN.iter().position(|n| *n == name).ok_or("No such shortcut")?;
        let new = read(v);
        if new == self.held[i] {
            return Ok(());
        }
        if new.is_some() && new == self.held[1 - i] {
            return Err(format!("Dive already uses {}", said(v)));
        }
        let all = self.all.as_ref().ok_or(if cfg!(windows) { "Windows gives Dive no shortcuts" } else { "macOS gives Dive no shortcuts" })?;
        if let Some(k) = new {
            all.register(k).map_err(|_| format!("{} is taken by another app", said(v)))?;
        }
        if let Some(old) = self.held[i].take() {
            let _ = all.unregister(old);
        }
        IDS[i].store(new.map_or(0, |k| k.id()), SeqCst);
        self.held[i] = new;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_shortcuts_that_leave_typing_alone() {
        for ok in ["", "ctrl+Space", "ctrl+shift+Space", "alt+KeyD", "cmd+shift+Period", "F5", "shift+F6", "ctrl+alt+Digit1"] {
            assert!(fits(ok), "{ok}");
        }
        for bad in ["Space", "KeyA", "shift+KeyA", "ctrl", "ctrl+", "ctrl+KeyA+KeyB", "ctrl+nonsense"] {
            assert!(!fits(bad), "{bad}");
        }
        assert_eq!(said("ctrl+shift+KeyD"), format!("{}+Shift+D", NAMED[0]));
        assert_eq!(said("cmd+Digit1"), format!("{}+1", NAMED[2]));
    }
}
