// The field at the logo, and who has the keyboard while it is open.
use crate::engine::{Shared, lock};
use crate::prefs;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

type Tell = Box<dyn Fn(bool) + Send>;
static TELL: OnceLock<Mutex<Tell>> = OnceLock::new();
static OPEN: AtomicBool = AtomicBool::new(false);
// Dive's hands have the keyboard for now, although the field is open.
static LENT: AtomicBool = AtomicBool::new(false);
static HANDED: AtomicBool = AtomicBool::new(false);
static LAST: AtomicU64 = AtomicU64::new(0);

pub fn connect(tell: Tell) {
    let _ = TELL.set(Mutex::new(tell));
}

pub fn open() -> bool {
    OPEN.load(SeqCst)
}

// Only then may a window without a title bar get the keyboard.
#[cfg(any(target_os = "macos", test))]
pub fn types() -> bool {
    open() && !LENT.load(SeqCst)
}

// True when it was not so yet.
pub fn set_open(on: bool) -> bool {
    LENT.store(false, SeqCst);
    HANDED.store(false, SeqCst);
    OPEN.swap(on, SeqCst) != on
}

// The keyboard has changed hands.
pub fn handed(on: bool) {
    HANDED.store(on, SeqCst);
}

// What Dive types and presses goes to the user's app, also while they are writing to Dive.
pub fn lend(on: bool) {
    LAST.store(crate::engine::now(), SeqCst);
    let Some(tell) = TELL.get().filter(|_| on && open() && !LENT.swap(true, SeqCst)) else { return };
    HANDED.store(false, SeqCst);
    lock(tell)(true);
    for _ in 0..40 {
        if HANDED.load(SeqCst) || !open() {
            // The app takes a moment to notice.
            return std::thread::sleep(Duration::from_millis(15));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

// Gives the keyboard back to the field once Dive's hands rest: for good, or between two steps when the user wants to go on typing.
pub fn serve(sh: &Shared) {
    loop {
        std::thread::sleep(Duration::from_millis(50));
        if !LENT.load(SeqCst) {
            continue;
        }
        let rests = crate::engine::now().saturating_sub(LAST.load(SeqCst));
        let enough = if prefs::is(sh, "focus", "on") { 350 } else if sh.at_work() { 2500 } else { 200 };
        if rests > enough && LENT.swap(false, SeqCst) {
            TELL.get().iter().for_each(|tell| lock(tell)(false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hands_the_keyboard_over_only_while_it_is_open() {
        static TOLD: AtomicU64 = AtomicU64::new(0);
        connect(Box::new(|on| {
            TOLD.fetch_add(1, SeqCst);
            handed(on);
        }));
        lend(true);
        assert!(TOLD.load(SeqCst) == 0 && !types());
        assert!(set_open(true) && !set_open(true) && types());
        lend(true);
        lend(true);
        assert!(TOLD.load(SeqCst) == 1 && open() && !types());
        assert!(set_open(false) && !types());
    }
}
