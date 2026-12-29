// What this computer is, and what the things on it are called.
use std::path::Path;

#[cfg(target_os = "macos")]
mod names {
    pub const PC: &str = "Mac";
    pub const OS: &str = "macOS";
    pub const BIN: &str = "Trash";
    pub const BROWSER: &str = "Safari";
    // The app that shows folders, and those for text in a terminal, in small letters.
    pub const FOLDERS: &str = "finder";
    pub const TERMINALS: [&str; 4] = ["terminal", "iterm2", "warp", "ghostty"];
    pub const BROWSERS: [&str; 15] = ["safari", "google chrome", "chrome", "comet", "firefox", "arc", "brave", "brave browser", "microsoft edge", "edge", "opera", "vivaldi", "chromium", "dia", "atlas"];
    pub const MAILERS: [&str; 2] = ["mail", "microsoft outlook"];
    pub const NOTES: [&str; 1] = ["notes"];
    pub const WRITERS: [&str; 3] = ["textedit", "pages", "microsoft word"];
    pub const CALENDARS: [&str; 1] = ["calendar"];
}
#[cfg(windows)]
mod names {
    pub const PC: &str = "PC";
    pub const OS: &str = "Windows";
    pub const BIN: &str = "Recycle Bin";
    pub const BROWSER: &str = "Chrome";
    pub const FOLDERS: &str = "file explorer";
    pub const TERMINALS: [&str; 4] = ["terminal", "windows terminal", "terminal preview", "warp"];
    pub const BROWSERS: [&str; 21] = ["safari", "google chrome", "chrome", "comet", "firefox", "arc", "brave", "brave browser", "microsoft edge", "edge", "opera", "vivaldi", "chromium", "dia", "atlas", "opera browser", "opera gx", "opera gx browser", "zen", "zen browser", "chatgpt atlas"];
    pub const MAILERS: [&str; 5] = ["mail", "microsoft outlook", "outlook", "outlook (classic)", "outlook (new)"];
    pub const NOTES: [&str; 3] = ["sticky notes", "notepad", "onenote"];
    pub const WRITERS: [&str; 6] = ["notepad", "word", "microsoft word", "wordpad", "excel", "paint"];
    pub const CALENDARS: [&str; 3] = ["outlook", "outlook (classic)", "microsoft outlook"];
}
pub use names::*;

// To where the user can take it back, under the name it gets there.
#[cfg(target_os = "macos")]
pub fn discard(file: &Path, called: &str) -> Result<(), String> {
    std::fs::rename(file, crate::engine::home().join(".Trash").join(called)).map_err(|e| e.to_string())
}

#[cfg(windows)]
pub fn discard(file: &Path, called: &str) -> Result<(), String> {
    let named = file.with_file_name(called);
    std::fs::rename(file, &named).map_err(|e| e.to_string())?;
    crate::files::discard(&named)
}
