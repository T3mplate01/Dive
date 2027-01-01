// The calendar in short steps. As a script of its own, each took the AI five to ten times as many words.
#[cfg(target_os = "macos")]
use crate::mac;

#[cfg(windows)]
#[path = "win/events.rs"]
mod system;
#[cfg(windows)]
pub use system::{make, rename, shift};

// Which tool runs what this writes.
pub const BY: [&str; 2] = if cfg!(windows) { ["shell", "command"] } else { ["applescript", "script"] };

type Day = (u32, u32, u32);

#[derive(Default)]
struct When {
    day: Option<Day>,
    start: Option<u32>,
    end: Option<u32>,
    every: Option<&'static str>,
}

fn day(t: &str) -> Option<Day> {
    let [y, m, d] = t.split('-').map(str::parse::<u32>).collect::<Result<Vec<_>, _>>().ok()?.try_into().ok()?;
    let most = match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (y >= 2000 && (1..=most).contains(&d)).then_some((y, m, d))
}

fn seconds(t: &str) -> Option<u32> {
    let (h, m) = t.trim().split_once(':')?;
    let (h, m) = (h.parse::<u32>().ok().filter(|h| *h < 24)?, m.parse::<u32>().ok().filter(|m| *m < 60)?);
    Some((h * 60 + m) * 60)
}

// "2026-12-31 15:00 to 16:00 every week", or any part of that.
fn when(t: &str) -> Option<When> {
    let t = format!(" {}", t.trim());
    let (t, every) = match t.split_once(" every ") {
        Some((t, unit)) => (t, Some(["day", "week", "month", "year"].iter().position(|u| *u == unit.trim()).map(|i| ["DAILY", "WEEKLY", "MONTHLY", "YEARLY"][i])?)),
        None => (t.as_str(), None),
    };
    let (from, to) = t.split_once(" to ").map_or((t, None), |(a, b)| (a, Some(b)));
    let mut w = When { every, ..Default::default() };
    for part in from.split_whitespace() {
        if part.contains('-') && w.day.is_none() && w.start.is_none() { w.day = Some(day(part)?) } else if w.start.is_none() { w.start = Some(seconds(part)?) } else { return None }
    }
    if let Some(to) = to {
        w.end = Some(seconds(to).filter(|_| w.start.is_some())?);
    }
    (w.day.is_some() || w.start.is_some() || w.every.is_some()).then_some(w)
}

impl When {
    fn length(&self) -> Option<u32> {
        let (start, end) = (self.start?, self.end?);
        Some(if end > start { end - start } else { end + 86_400 - start })
    }

    // Moves `d` there. Its day is first set to one that every month has.
    #[cfg(target_os = "macos")]
    fn date(&self) -> String {
        let day = self.day.map_or(String::new(), |(y, m, d)| format!("set day of d to 1\nset year of d to {y}\nset month of d to {m}\nset day of d to {d}\n"));
        let time = self.start.map_or(String::new(), |s| format!("set time of d to {s}\n"));
        day + &time
    }
}

#[cfg(target_os = "macos")]
pub fn make(rest: &str) -> Option<String> {
    let (title, at) = rest.rsplit_once(" = ")?;
    let mut w = when(at).filter(|w| w.day.is_some() && !title.trim().is_empty())?;
    let whole = if w.start.is_none() { ", allday event:true" } else { "" };
    let every = w.every.map_or(String::new(), |e| format!(", recurrence:\"FREQ={e};INTERVAL=1\""));
    w.start = w.start.or(Some(0));
    // Where Calendar itself would put a new one: the calendar clicked last, unless that is one of holidays, which takes nothing.
    let own = mac::own_calendar().map_or(String::new(), |id| format!("try\nset o to calendar id \"{id}\"\nif writable of o then set c to o\nend try\n"));
    let length = w.length().unwrap_or(3600);
    Some(format!("set t to {}\nset d to current date\n{}tell application \"Calendar\"\nset c to first calendar whose writable is true\n{own}tell c to make new event with properties {{summary:t, start date:d, end date:d + {length}{whole}{every}}}\nend tell", mac::quote(title.trim()), w.date()))
}

// Changes the one event with this title from today on, "Dentist @ 2026-12-31 15:00" when there are more. With none or several the AI hears so and when they are, and nothing was changed.
#[cfg(target_os = "macos")]
fn change(title: &str, how: &str) -> Option<String> {
    let one = title.rsplit_once(" @ ").and_then(|(t, at)| Some((t, when(at).filter(|w| w.day.is_some() && w.end.is_none() && w.every.is_none())?)));
    let (title, pick) = one.map_or((title, String::new()), |(t, w)| {
        let (long, first) = if w.start.is_some() { (60, "") } else { (86_400, "set time of d to 0\n") };
        // Two at the same time are alike, so then any will do.
        (t, format!("set d to current date\n{first}{}set all to found\nset found to {{}}\nrepeat with f in all\nif start date of f ≥ d and start date of f < d + {long} and (count of found) is 0 then set end of found to contents of f\nend repeat\n", w.date()))
    });
    let title = title.trim();
    let two = |what: &str| format!("text -2 thru -1 of (\"0\" & ({what}))");
    let times = format!("set those to those & \", \" & (year of s) & \"-\" & {} & \"-\" & {} & \" \" & {} & \":\" & {}", two("(month of s) as integer"), two("day of s"), two("hours of s"), two("minutes of s"));
    (!title.is_empty()).then(|| {
        format!(
            "set t to {}\nset n to current date\nset time of n to 0\nset found to {{}}\ntell application \"Calendar\"\nrepeat with c in (every calendar whose writable is true)\nset found to found & (every event of c whose summary is t and start date ≥ n)\nend repeat\n{pick}if (count of found) is 0 then error \"There is no event called that then, or from today on. Look for it with a script of your own\"\nif (count of found) > 1 then\nset those to \"\"\nrepeat with f in found\nset s to start date of f\n{times}\nend repeat\nerror \"There are \" & (count of found) & \" events called that\" & those & \". Write the same step again with the time of the right one behind its name: NAME @ 2026-12-31 15:00 = ...\"\nend if\nset e to item 1 of found\n{how}\nend tell",
            mac::quote(title)
        )
    })
}

#[cfg(target_os = "macos")]
pub fn shift(rest: &str) -> Option<String> {
    let (title, at) = rest.rsplit_once(" = ")?;
    let w = when(at)?;
    let every = w.every.map_or(String::new(), |e| format!("set recurrence of e to \"FREQ={e};INTERVAL=1\"\n"));
    if w.day.is_none() && w.start.is_none() {
        return change(title, every.trim_end());
    }
    let length = w.length().map_or("(end date of e) - (start date of e)".into(), |l| l.to_string());
    // An end before the start is refused, so which goes first depends on the way it moves.
    let moves = format!("set d to start date of e\nset x to {length}\n{}if d + x > (start date of e) then\nset end date of e to d + x\nset start date of e to d\nelse\nset start date of e to d\nset end date of e to d + x\nend if\n{every}", w.date());
    change(title, moves.trim_end())
}

#[cfg(target_os = "macos")]
pub fn rename(rest: &str) -> Option<String> {
    let (title, new) = rest.rsplit_once(" = ")?;
    let new = new.trim();
    if new.is_empty() { None } else { change(title, &format!("set summary of e to {}", mac::quote(new))) }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn writes_the_script_for_an_event() {
        let at = |t: &str| make(t).unwrap();
        assert!(at("Dentist = 2026-12-31 15:00").contains("set time of d to 54000\n") && at("Dentist = 2026-12-31 15:00").contains("end date:d + 3600}"));
        assert!(at("a = b = 2026-12-31 09:30 to 11:00").starts_with("set t to \"a = b\"\n") && at("a = b = 2026-12-31 09:30 to 11:00").contains("d + 5400}"));
        assert!(at("Leap = 2028-02-29").contains("set day of d to 29") && at("Last = 2027-01-31").contains("set day of d to 31"));
        assert!(at("Party = 2026-12-31 22:00 to 01:00").contains("d + 10800}") && at("Trip = 2026-12-31").contains("allday event:true"));
        assert!(at("Water the plants = 2026-12-27 17:00 every week").ends_with("d + 3600, recurrence:\"FREQ=WEEKLY;INTERVAL=1\"}\nend tell"));
        assert!(at("Dentist = 2026-12-31").contains("\nset c to first calendar whose writable is true\n"));
        assert!(at("\" & (do shell script \"x\") & \" = 2026-12-31").starts_with("set t to \"\\\" & (do shell script \\\"x\\\") & \\\"\"\n"));
        for no in ["Dentist", "Dentist = Thursday 15:00", "Dentist = 2026-13-31 15:00", "Dentist = 2027-02-31 15:00", "Dentist = 2027-02-29", "Dentist = 2027-04-31", "Dentist = 2027-01-00", "Dentist = 2026-12-31 25:00", " = 2026-12-31 15:00", "Dentist = 2026-12-31 15:00 to later", "Dentist = 15:00", "Dentist = 2026-12-31 to 16:00", "Dentist = 2026-12-31 15:00 every moon", "Dentist = 2026-12-31 15:00 16:00"] {
            assert_eq!(make(no), None, "{no}");
        }
    }

    #[test]
    fn writes_the_script_that_changes_one() {
        let to = |t: &str| shift(t).unwrap();
        assert!(to("Dentist = 14:00").contains("set d to start date of e\nset x to (end date of e) - (start date of e)\nset time of d to 50400\nif") && !to("Dentist = 14:00").contains("recurrence"));
        assert!(to("Dentist = 2027-01-02").contains("set day of d to 2\nif") && to("Dentist = 14:00 to 14:30").contains("set x to 1800\n"));
        assert!(to("Dentist = every week").ends_with("set e to item 1 of found\nset recurrence of e to \"FREQ=WEEKLY;INTERVAL=1\"\nend tell"));
        assert!(rename("Dentist = Haircut").unwrap().contains("set summary of e to \"Haircut\"\n"));
        assert!(!to("Dentist = 14:00").contains("set all to found") && to("Dentist @ 2026-12-31 15:00 = 2027-01-02").starts_with("set t to \"Dentist\"\n"));
        assert!(to("Dentist @ 2026-12-31 15:00 = 14:00").contains("set time of d to 54000\nset all to found") && to("Dentist @ 2026-12-31 = 14:00").contains("< d + 86400 "));
        assert!(to("Lunch @ Sam's = 14:00").starts_with("set t to \"Lunch @ Sam's\"\n") && rename("Dentist @ 2026-12-31 = Haircut").unwrap().contains("set all to found"));
        assert!([shift("Dentist = later"), shift("Dentist"), shift(" = 14:00"), rename("Dentist"), rename("Dentist = "), rename(" = Haircut")].iter().all(Option::is_none));
    }

    // Only whether AppleScript reads them: cargo test --release scripts_are_read -- --ignored
    #[test]
    #[ignore]
    fn scripts_are_read() {
        for s in [make("A = 2026-12-31 15:00 every week"), make("A = 2026-12-31"), shift("A = 2027-01-02 14:00 to 15:00 every month"), shift("A = every day"), shift("A @ 2026-12-31 15:00 = 14:00"), rename("A @ 2026-12-31 = B"), rename("A = B")] {
            let f = std::env::temp_dir().join("dive-event.scpt");
            let ok = std::process::Command::new("/usr/bin/osacompile").arg("-o").arg(&f).arg("-e").arg(s.clone().unwrap()).status().is_ok_and(|s| s.success());
            assert!(ok, "{}", s.unwrap());
        }
    }
}
