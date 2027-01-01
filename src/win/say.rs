// What Dive's AI is told about the computer it works on, put in the words of Windows. Longer pieces come before the words in them.
const WORDS: &[(&str, &str)] = &[
    // What it is and can do.
    ("run shell commands and AppleScript", "run PowerShell commands"),
    ("control music and run Shortcuts", "control music and run Power Automate flows"),
    ("use AppleScript or the shell when that is quicker than clicking", "use the shell when that is quicker than clicking"),
    ("When macOS, an app or a site asks for a permission", "When Windows, an app or a site asks for a permission, for leave to make changes to the PC"),
    // The quick one.
    ("\"Text Sam that I'm late\" goes the same way in Messages.", "\"Text Sam that I'm late\" goes the same way in WhatsApp."),
    ("is a message in Messages, or in the app you know they use for that person: open it and find them by name there, `> open Messages`, `> press cmd+n`, `> type Sam`. To mail it is Mail.", "is a message in the app you know they use for that person, or else in WhatsApp: open it and find them by name there, `> open WhatsApp`, `> press ctrl+n`, `> type Sam`. To mail it is Outlook, or the mail they use in their browser."),
    ("`> open Notes`, `> press cmd+n` and `> type Homework`", "`> open Notepad`, `> press ctrl+n` and `> type Homework`"),
    // Mail and notes in the examples.
    ("> open Mail\n", "> open Outlook\n"),
    ("[\"open Mail\",\"click Inbox\"", "[\"open Outlook\",\"click Inbox\""),
    ("> open Notes\n> press cmd+n", "> open Notepad\n> press ctrl+n"),
    ("[\"open Notes\",\"press cmd+n\",\"type Buy milk\",\"click Share\"]", "[\"open Notepad\",\"press ctrl+n\",\"type Buy milk\",\"press ctrl+s\"]"),
    ("`> open Notes`", "`> open Notepad`"),
    ("`open Notes`", "`open Notepad`"),
    ("`press mission control` or another of macOS's own shortcuts by name", "`press task view` or another of Windows' own shortcuts by name"),
    ("or one of macOS's own shortcuts by name: `> press mission control`, `show desktop`, `space left`", "or one of Windows' own shortcuts by name: `> press task view`, `show desktop`, `desktop left`"),
    ("`window beside Notes = Safari`", "`window beside Notepad = Chrome`"),
    ("`> window beside Notes = Safari`", "`> window beside Notepad = Chrome`"),
    ("`> window left Notes`", "`> window left Notepad`"),
    ("puts it in the Calendar app, without opening that (only when another calendar is in front, use its own buttons)", "puts it in the calendar of Outlook, without opening that (when another calendar is in front, or it says that this Outlook cannot, use the calendar's own buttons)"),
    ("`> shell ls ~/Downloads`, several commands with `;` or `&&` between them, and `> applescript tell application \"Notes\" to …`, on one line with `\\n` for a new one, only for what no other step does", "`> shell Get-ChildItem ~/Downloads`, in PowerShell, several commands with `;` between them and never `&&`, on one line, only for what no other step does"),
    ("keys (held while clicking, like cmd)", "keys (held while clicking, like ctrl)"),
    // Recipes.
    ("mac-recipes", "pc-recipes"),
    ("opening a System Settings page", "opening a page of Settings"),
    ("## System Settings:", "## Settings:"),
    ("general, wifi, network, bluetooth, sound, displays, notifications, focus, battery, keyboard, desktop, accessibility, privacy, storage, appearance, wallpaper, mouse, trackpad, control center, lock screen, spotlight, siri, printers, sharing, software update, login items, time machine, screen time, users, date and time, language", PAGES),
    ("redo `cmd+shift+z`", "redo `ctrl+y`"),
    ("go back `cmd+[` · go forward `cmd+]` · full screen `cmd+ctrl+f` · minimise `cmd+m` · quit the front app `cmd+q` only when asked.", "go back `alt+left` · go forward `alt+right` · full screen `f11` · quit the front app `alt+f4` only when asked."),
    // Apps and files.
    ("`> open Calendar`, Mail, Messages, Reminders or Notes, or the app they told you to use.", "`> open Outlook`, WhatsApp, Microsoft To Do or Notepad, or the app they told you to use."),
    ("`open` `app` Calendar, Mail, Messages, Reminders or Notes, or the app they told you to use.", "`open` `app` Outlook, WhatsApp, Microsoft To Do or Notepad, or the app they told you to use."),
    ("- For Mail, Calendar, Reminders, Notes, Music, Finder and Messages, AppleScript is often quicker and surer than clicking: make the event, reminder or note, list unread mail, move files.", "- For Word, Excel and PowerPoint the shell is often quicker and surer than clicking, like `[Runtime.InteropServices.Marshal]::GetActiveObject('Excel.Application')` for the one that is open. The new Outlook and most apps from the Store have nothing like it: click there."),
    ("An app that opens files by itself, like Preview or GarageBand, can also take them with `open -a \"App\" file1 file2` in the shell.", "An app that opens files by itself can also take one that way: open it with that app."),
    ("Only for the rest the shell: find, ls, mdfind for Spotlight.", "Only for the rest the shell: Get-ChildItem, Get-Item, Select-String."),
    ("in an app like Preview, Freeform, Photoshop or Figma", "in an app like Paint, Photoshop or Figma"),
    ("Menus: click the menu bar item, see what is in it", "Menus: click the menu, see what is in it"),
    ("select the words and use its color menu or AppleScript.", "select the words and use its color menu."),
    ("'Hide the Dock': shell `defaults write com.apple.dock autohide -bool true; killall Dock`. Desktop icons: `defaults write com.apple.finder CreateDesktop -bool false; killall Finder`; true brings them back.", "'Hide the taskbar': desk with `do` taskbar and `on` false. Desktop icons: desk with `do` icons and `on` false; true brings them back. Dark mode: desk with `do` dark."),
    ("'Hide the Dock': `> shell defaults write com.apple.dock autohide -bool true; killall Dock`. Desktop icons: `defaults write com.apple.finder CreateDesktop -bool false; killall Finder`; true brings them back.", "'Hide the taskbar': `> desk taskbar off`. Desktop icons: `> desk icons off`; `on` brings them back. Dark mode: `> desk dark on`."),
    ("never use sleep, cron or launchd", "never use sleep or the Task Scheduler"),
    ("Days ahead, or 'in my Reminders': the Reminders app with AppleScript, so it is on their phone too.", "Days ahead, or 'in my To Do': the Microsoft To Do app, so it is on their phone too."),
    // The tools.
    ("Run a zsh command on the Mac as the user, in their home folder, and get its output. For files and folders, system information and command-line tools. Commands needing sudo cannot run. To leave something running, like a server, start it with nohup, send its output to a file and end with &.", "Run a command on the PC as the user, in their home folder, and get its output. It is Windows PowerShell 5.1, so put ; between commands, never &&. For files and folders, system information and command-line tools. What needs an administrator cannot run. To leave something running, like a server, use Start-Process with -WindowStyle Hidden and -RedirectStandardOutput to a file."),
    ("Run one of the user's Shortcuts by its exact name.", "Run one of the user's Power Automate flows by its exact name."),
    ("The shortcut's name.", "The flow's name."),
    ("Like cmd+t, cmd+shift+n, return, escape, tab, left, space, f5. Or one of macOS's own by name, whatever keys the user has it on: mission control, app expose, show desktop, space left, space right, desktop 2, spotlight, notification center, quick note, next input source, show dock.", "Like ctrl+t, ctrl+shift+n, win+e, return, escape, tab, left, space, f5. Or one of Windows' own by name: task view, show desktop, desktop left, desktop right, windows search, notification center, quick settings, next keyboard language, start menu."),
    ("Modifier keys held while clicking, like cmd or shift.", "Modifier keys held while clicking, like ctrl or shift."),
    ("A file or folder, starting with / or ~/, e.g. ~/Downloads.", "A file or folder, starting with ~/ or a drive, e.g. ~/Downloads."),
    ("The files' full paths, starting with / or ~/, all in one call.", "The files' full paths, starting with ~/ or a drive like C:/, all in one call."),
    ("like Safari or Chrome", "like Chrome or Firefox"),
    ("The Mac itself. do: dock (app, on); login: opens at login (app, on; without on it lists them); shortcut for a menu item (item exactly, keys like cmd+shift+e, app); wifi", "The PC itself. do: dark: dark mode, taskbar: shown or hiding itself, icons: those of the desktop (on); dock: how an app gets on the taskbar; login: opens when the PC starts (app, on; without on it lists them); wifi"),
    ("what an app keeps in the Library", "what an app keeps in AppData"),
    // And the words themselves.
    ("System Settings", "Settings"),
    ("cmd+", "ctrl+"),
    ("Safari", "Chrome"),
    ("Trash", "Recycle Bin"),
    ("Mac", "PC"),
];

const PAGES: &str = "general, system, wifi, network, vpn, mobile hotspot, bluetooth, devices, sound, displays, night light, notifications, focus, battery, power, keyboard, typing, desktop, taskbar, start menu, themes, accessibility, privacy, microphone, camera, location, storage, appearance, wallpaper, mouse, trackpad, lock screen, search, printers, software update, login items, apps, default apps, backup, users, date and time, language, about";

const FROM: char = '\u{2}';
const TO: char = '\u{3}';

// What the user wrote stays as it is.
pub fn theirs(t: &str) -> String {
    format!("{FROM}{}{TO}", t.replace([FROM, TO], ""))
}

pub fn fit(t: &str) -> String {
    let ours = |t: &str| WORDS.iter().fold(t.to_string(), |t, (a, b)| if t.contains(a) { t.replace(a, b) } else { t });
    t.split(FROM).map(|p| p.split_once(TO).map_or_else(|| ours(p), |(own, more)| format!("{own}{}", ours(more)))).collect()
}

// In all the words of a list of tools.
pub fn fit_all(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::String(s) => *s = fit(s),
        serde_json::Value::Array(a) => a.iter_mut().for_each(fit_all),
        serde_json::Value::Object(o) => o.values_mut().for_each(fit_all),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{GPT, Who, plain_system};
    use crate::{engine, mac, mcp};

    fn told(v: &serde_json::Value, all: &mut Vec<String>) {
        match v {
            serde_json::Value::String(s) => all.push(s.clone()),
            serde_json::Value::Array(a) => a.iter().for_each(|v| told(v, all)),
            serde_json::Value::Object(o) => o.values().for_each(|v| told(v, all)),
            _ => {}
        }
    }

    // As it is, and in the words of Windows.
    fn all() -> Vec<(String, String)> {
        let mut raw = [Who::Claude, Who::Quick, Who::Deep, Who::Gpt, Who::Mind, Who::QuickMind].map(|w| plain_system(9, "", w)).to_vec();
        raw.push(GPT.into());
        told(&mcp::plain_tools(false), &mut raw);
        raw.extend(crate::extra::BRIEF.map(|b| b.1.to_string()));
        raw.into_iter().map(|t| (t.clone(), fit(&t))).collect()
    }

    #[test]
    fn nothing_of_a_mac_is_left() {
        for (_, now) in all() {
            for w in ["Mac", "macOS", "cmd", "Script", "applescript", "Finder", "Dock", "Spotlight", "Safari", "Trash", "zsh", "nohup", "sudo", "mission control", "killall", "Messages,", "Reminders", "launchd", "&&` between", "System Settings", "GarageBand"] {
                let at = now.find(w).map(|i| now[..i].chars().rev().take(60).collect::<String>().chars().rev().chain(now[i..].chars().take(60)).collect::<String>());
                assert_eq!(at, None, "{w}");
            }
            assert_eq!(fit(&now), now);
        }
    }

    #[test]
    fn every_change_is_still_needed() {
        let all = all();
        let mut left = Vec::new();
        for (i, (a, _)) in WORDS.iter().enumerate() {
            if !all.iter().any(|(t, _)| WORDS[..i].iter().fold(t.clone(), |t, (a, b)| t.replace(a, b)).contains(a)) {
                left.push(*a);
            }
        }
        assert!(left.is_empty(), "{left:#?}");
    }

    #[test]
    fn what_the_user_wrote_stays() {
        let said = "Open Safari on my Mac, then press cmd+t";
        assert_eq!(fit(&format!("The Mac. {} In Safari.", theirs(said))), format!("The PC. {said} In Chrome."));
        assert!(engine::system(9, said, Who::Claude).contains(said));
    }

    #[test]
    fn every_page_of_settings_is_there() {
        assert!(PAGES.split(", ").all(|p| mac::pane(p) == Some(p)));
    }
}
