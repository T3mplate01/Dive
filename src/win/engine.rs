use super::{Command, Path, PathBuf, Stdio, fs, home, rehearsal};
use crate::os;
use std::ffi::OsString;
use std::os::windows::process::CommandExt;
use std::process::Child;
use std::sync::OnceLock;
use windows::Win32::Foundation::{FILETIME, HANDLE, SYSTEMTIME, WAIT_OBJECT_0};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::System::Time::{FileTimeToSystemTime, GetDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTime};

// No black window for what Dive runs.
const HIDDEN: u32 = 0x0800_0000;

pub fn folder() -> PathBuf {
    rehearsal().unwrap_or_else(|| std::env::var_os("LOCALAPPDATA").map_or_else(|| home().join("AppData\\Local"), PathBuf::from).join("Dive"))
}

fn places() -> Vec<PathBuf> {
    let env = |k: &str, rest: &str| std::env::var_os(k).map(|d| PathBuf::from(d).join(rest));
    let own = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.to_path_buf()));
    let usual = [env("USERPROFILE", ".local\\bin"), env("USERPROFILE", ".cargo\\bin"), env("LOCALAPPDATA", "Programs\\OpenAI\\Codex\\bin"), env("LOCALAPPDATA", "Microsoft\\WinGet\\Links"), env("APPDATA", "npm"), env("LOCALAPPDATA", "Microsoft\\WindowsApps")];
    own.into_iter().chain(usual.into_iter().flatten()).chain(std::env::var_os("PATH").iter().flat_map(std::env::split_paths)).collect()
}

pub fn path_env() -> OsString {
    let mut all: Vec<PathBuf> = Vec::new();
    for p in places() {
        if !all.contains(&p) {
            all.push(p);
        }
    }
    std::env::join_paths(all).unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

fn found(name: &str) -> Option<PathBuf> {
    if name.contains(['\\', '/']) {
        return Some(PathBuf::from(name));
    }
    let ends: &[&str] = if name.to_lowercase().ends_with(".exe") { &[""] } else { &[".exe", ".cmd"] };
    places().into_iter().flat_map(|d| ends.iter().map(move |e| d.join(format!("{name}{e}")))).find(|p| p.is_file())
}

// What npm puts there is a script that starts the program. That one is started itself, as a script cannot be handed long texts.
fn behind(script: &Path) -> Option<(PathBuf, Option<PathBuf>)> {
    let t = fs::read_to_string(script).ok()?;
    let dir = script.parent()?;
    let inner = t.split('"').filter_map(|p| p.strip_prefix("%dp0%\\").or_else(|| p.strip_prefix("%~dp0\\"))).rfind(|p| p.contains("node_modules"))?;
    let what = dir.join(inner);
    if what.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return what.is_file().then_some((what, None));
    }
    let node = Some(dir.join("node.exe")).filter(|p| p.is_file()).or_else(|| found("node"))?;
    what.is_file().then_some((node, Some(what)))
}

pub fn cmd(name: &str) -> Command {
    let file = found(name);
    let script = file.as_ref().filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd"))).and_then(|f| behind(f));
    let mut c = match (script, file) {
        (Some((program, first)), _) => {
            let mut c = Command::new(program);
            c.args(first);
            c
        }
        (None, Some(f)) => Command::new(f),
        (None, None) => Command::new(name),
    };
    c.env("PATH", path_env()).creation_flags(HIDDEN);
    c
}

pub fn piped(mut c: Command) -> Result<Child, String> {
    c.creation_flags(HIDDEN);
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())
}

// A process and all it started, itself first. Windows gives the number of one that ended to another, so a child must be younger than its parent.
fn tree(pid: u32) -> Vec<u32> {
    let all = os::processes();
    let mut tree = vec![(pid, os::started(pid).unwrap_or(0))];
    let mut i = 0;
    while i < tree.len() {
        let (parent, since) = tree[i];
        for (p, _, _) in all.iter().filter(|(p, of, _)| *of == parent && *p != parent) {
            if let Some(t) = os::started(*p).filter(|t| *t >= since && !tree.iter().any(|x| x.0 == *p)) {
                tree.push((*p, t));
            }
        }
        i += 1;
    }
    tree.into_iter().map(|t| t.0).collect()
}

pub fn end_tree(pid: u32) {
    let mut last = Vec::new();
    // What it starts while it is being ended is found the next time.
    for _ in 0..5 {
        let all = tree(pid);
        if all == last || all.iter().filter(|p| os::end(**p)).count() == 0 {
            return;
        }
        last = all;
    }
}

// An app Dive opened for the user counts as started by Dive too, but is theirs: only what has no window goes.
pub fn end_started() {
    let shown: Vec<u32> = os::tops().into_iter().filter(|h| os::proper(*h)).map(os::owner).collect();
    let me = std::process::id();
    let mut spared: Vec<u32> = Vec::new();
    for p in tree(me).into_iter().skip(1) {
        if shown.contains(&p) || spared.contains(&p) {
            spared.extend(tree(p));
        }
    }
    tree(me).into_iter().skip(1).filter(|p| !spared.contains(p)).for_each(|p| {
        os::end(p);
    });
}

pub fn end_left(noted: &Path, program: &str) -> bool {
    let Some(id) = fs::read_to_string(noted).ok().and_then(|s| s.trim().parse::<u32>().ok()) else { return false };
    let first = |p: &str| p.rsplit(['\\', '/']).next().unwrap_or(p).split_whitespace().next().unwrap_or("").to_lowercase().trim_end_matches(".exe").to_string();
    let all = os::processes();
    let Some((_, parent, name)) = all.iter().find(|p| p.0 == id) else { return false };
    let alone = *parent == std::process::id() || !all.iter().any(|p| p.0 == *parent) || os::started(*parent).zip(os::started(id)).is_some_and(|(a, b)| a > b);
    alone && first(name) == first(program) && os::end(id)
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn moment(at: Option<i64>) -> SYSTEMTIME {
    let mut out = SYSTEMTIME::default();
    let Some(at) = at else { return unsafe { GetLocalTime() } };
    let n = ((at + 11_644_473_600) * 10_000_000) as u64;
    let t = FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 };
    unsafe {
        let mut world = SYSTEMTIME::default();
        let _ = FileTimeToSystemTime(&t, &mut world);
        let _ = SystemTimeToTzSpecificLocalTime(None, &world, &mut out);
    }
    out
}

fn zone() -> String {
    let mut z = Default::default();
    let on = unsafe { GetDynamicTimeZoneInformation(&mut z) };
    let off = -(z.Bias + if on == 2 { z.DaylightBias } else { z.StandardBias });
    format!("UTC{}{:02}:{:02}", if off < 0 { '-' } else { '+' }, off.abs() / 60, off.abs() % 60)
}

// The moment, or now, in the way `date` writes it on other computers.
pub fn date(at: Option<i64>, how: &str) -> String {
    let t = moment(at);
    let day = DAYS[usize::from(t.wDayOfWeek) % 7];
    let month = MONTHS[usize::from(t.wMonth).clamp(1, 12) - 1];
    how.replace("%-d", &t.wDay.to_string())
        .replace("%A", day)
        .replace("%B", month)
        .replace("%Y", &t.wYear.to_string())
        .replace("%m", &format!("{:02}", t.wMonth))
        .replace("%d", &format!("{:02}", t.wDay))
        .replace("%H", &format!("{:02}", t.wHour))
        .replace("%M", &format!("{:02}", t.wMinute))
        .replace("%S", &format!("{:02}", t.wSecond))
        .replace("%Z", &zone())
}

pub use crate::wave::Mic as Recorder;

// A group of its own, so what the user presses in a terminal does not reach it.
pub fn apart(c: &mut Command) -> &mut Command {
    const OWN_GROUP: u32 = 0x200;
    c.creation_flags(HIDDEN | OWN_GROUP)
}

// Whether the program that started this one is gone.
pub fn orphaned() -> bool {
    static PARENT: OnceLock<usize> = OnceLock::new();
    let kept = PARENT.get_or_init(|| {
        let me = std::process::id();
        let parent = os::processes().into_iter().find(|p| p.0 == me).map(|p| p.1);
        // A younger one only got the number of the one that ended.
        let parent = parent.filter(|p| os::started(*p).zip(os::started(me)).is_some_and(|(a, b)| a <= b));
        parent.and_then(|p| unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, p) }.ok()).map_or(0, |h| h.0 as usize)
    });
    *kept == 0 || unsafe { WaitForSingleObject(HANDLE(*kept as *mut _), 0) } == WAIT_OBJECT_0
}

pub fn runs_on() -> String {
    let key = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let read = |name: &str| os::registry(key, name).unwrap_or_default();
    let build = read("CurrentBuild");
    // Windows 11 still calls itself 10 there.
    let name = if build.parse::<u32>().is_ok_and(|b| b >= 22000) { read("ProductName").replace("Windows 10", "Windows 11") } else { read("ProductName") };
    format!("{name} {} ({build})", read("DisplayVersion"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{run, run_until};
    use std::cell::RefCell;
    use std::time::Duration;

    fn alive(id: u32) -> bool {
        os::processes().iter().any(|p| p.0 == id)
    }

    fn soon(ok: &dyn Fn() -> bool) -> bool {
        (0..100).any(|_| {
            ok() || {
                std::thread::sleep(Duration::from_millis(20));
                false
            }
        })
    }

    #[test]
    fn starts_programs_wherever_they_are() {
        assert!(cmd("cmd").get_program().to_string_lossy().to_lowercase().ends_with("cmd.exe") && cmd("no-such-program").get_program() == "no-such-program");
        let mut c = cmd("cmd");
        c.args(["/c", "echo %PATH%"]);
        assert!(run(c, None, Duration::from_secs(5)).unwrap().contains("Microsoft\\WindowsApps"));
    }

    // Scripts of npm are read, and what they start is started itself.
    #[test]
    fn sees_what_a_script_starts() {
        let d = std::env::temp_dir().join(format!("dive-npm-{}", std::process::id()));
        fs::create_dir_all(d.join("node_modules\\x")).unwrap();
        let (exe, js, script) = (d.join("node_modules\\x\\x.exe"), d.join("node_modules\\x\\cli.js"), d.join("x.cmd"));
        fs::write(&exe, "").unwrap();
        fs::write(&js, "").unwrap();
        fs::write(&script, "@ECHO off\r\n\"%dp0%\\node_modules\\x\\x.exe\"   %*\r\n").unwrap();
        assert_eq!(behind(&script), Some((exe, None)));
        fs::write(d.join("node.exe"), "").unwrap();
        fs::write(&script, "IF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n)\r\n\"%_prog%\"  \"%dp0%\\node_modules\\x\\cli.js\" %*\r\n").unwrap();
        assert_eq!(behind(&script), Some((d.join("node.exe"), Some(js))));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn stopping_ends_all_that_the_command_started() {
        let mut c = cmd("cmd");
        c.args(["/c", "start /b ping -n 21 127.0.0.1 >nul & ping -n 22 127.0.0.1 >nul"]);
        let seen = RefCell::new(Vec::new());
        let r = run_until(c, None, Duration::from_secs(10), &|| {
            *seen.borrow_mut() = tree(std::process::id()).into_iter().filter(|p| os::program(*p) == "ping").collect();
            seen.borrow().len() > 1
        });
        assert_eq!(r.unwrap_err(), "was stopped");
        assert!(soon(&|| seen.borrow().iter().all(|p| !alive(*p))), "{seen:?}");
    }

    #[test]
    fn ends_only_its_own_leftovers() {
        let noted = std::env::temp_dir().join(format!("dive-left-{}", std::process::id()));
        // The one that starts it is gone at once.
        let mut c = cmd("powershell");
        c.args(["-NoProfile", "-Command", "(Start-Process ping -ArgumentList '-n 71 127.0.0.1' -WindowStyle Hidden -PassThru).Id"]);
        let left = run(c, None, Duration::from_secs(20)).unwrap().trim().to_string();
        let id: u32 = left.parse().unwrap();
        fs::write(&noted, &left).unwrap();
        assert!(!end_left(&noted, "ffmpeg ") && alive(id), "another program");
        assert!(end_left(&noted, "ping ") && soon(&|| !alive(id)) && !end_left(&noted, "ping "));

        let mut user = cmd("cmd").args(["/c", "ping -n 72 127.0.0.1 >nul"]).spawn().unwrap();
        let of = || os::processes().into_iter().find(|p| p.1 == user.id() && p.2.to_lowercase().contains("ping")).map(|p| p.0);
        assert!(soon(&|| of().is_some()));
        let id = of().unwrap();
        fs::write(&noted, id.to_string()).unwrap();
        assert!(!end_left(&noted, "ping ") && alive(id), "somebody still uses it");
        os::end(id);
        user.wait().unwrap();
        fs::remove_file(&noted).unwrap();
        assert!(!end_left(&noted, "ping "));
    }
}
