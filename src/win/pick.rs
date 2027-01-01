// Windows' file window takes a path straight into its field for names, so nothing has to be typed.
use super::{STOPPED, name, shelf, spot, until};
use crate::{ax, os};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible, PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COMMAND, WM_SETTEXT};

// Windows gives such a field no more than this.
const LONGEST: usize = 30_000;

fn write((window, field, button): (HWND, HWND, HWND), text: &str) -> bool {
    const OPEN: usize = 1;
    let t = os::wide(text);
    unsafe {
        SendMessageTimeoutW(field, WM_SETTEXT, WPARAM(0), LPARAM(t.as_ptr() as isize), SMTO_ABORTIFHUNG, 1500, None).0 != 0 && PostMessageW(Some(window), WM_COMMAND, WPARAM(OPEN), LPARAM(button.0 as isize)).is_ok()
    }
}

pub fn choose(all: &[PathBuf], stop: &dyn Fn() -> bool) -> Result<String, String> {
    let at = ax::picking().ok_or("No file window is open")?;
    let gone = || !unsafe { IsWindow(Some(at.0)).as_bool() && IsWindowVisible(at.0).as_bool() };
    let refused = || Err("The file window did not take the path. Take a screenshot".to_string());
    if let [one] = all {
        if !write(at, &one.display().to_string()) {
            return refused();
        }
    } else {
        let dir = |p: &PathBuf| p.parent().map(Path::to_path_buf);
        let same = dir(&all[0]).filter(|d| all.iter().all(|p| dir(p).as_ref() == Some(d)));
        let (dir, names) = match same {
            Some(d) => (d, all.iter().map(|p| name(p)).collect::<Vec<_>>()),
            None => {
                let d = spot(all, &shelf())?;
                let mut names: Vec<String> = std::fs::read_dir(&d).map_err(|e| e.to_string())?.flatten().map(|e| name(&e.path())).collect();
                names.sort();
                (d, names)
            }
        };
        let names: String = names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(" ");
        if names.len() > LONGEST {
            return Err("Those are too many names for one file window. Put in fewer at a time".into());
        }
        if !write(at, &dir.display().to_string()) {
            return refused();
        }
        // It empties the field once it shows that folder.
        until(2500, stop, || os::value(at.1).is_empty());
        std::thread::sleep(Duration::from_millis(100));
        if stop() {
            return Err(STOPPED.into());
        }
        if !write(at, &names) {
            return refused();
        }
    }
    if !until(4000, stop, gone) {
        return Err(if stop() { STOPPED.into() } else { "The file window is still open. Take a screenshot to see why".into() });
    }
    let names: Vec<String> = all.iter().take(8).map(|p| name(p)).collect();
    let more = if all.len() > names.len() { format!(" and {} more", all.len() - names.len()) } else { String::new() };
    Ok(format!("Put in {}{more}. Take a screenshot to see how the app took it", names.join(", ")))
}
