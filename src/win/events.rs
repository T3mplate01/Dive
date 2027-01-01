// The calendar of Outlook, the only one on Windows that lets a program in without an account of its own.
use super::{When, when};
use crate::mac::quote;

const OPEN: &str = "$t = [type]::GetTypeFromProgID('Outlook.Application')\nif (-not $t) { throw 'This PC has no calendar that takes this from outside. Put it in the calendar the user has, an app or a site, on the screen' }\n$o = [Activator]::CreateInstance($t)\n";

fn repeats(every: &str) -> String {
    let kind = match every {
        "DAILY" => 0,
        "WEEKLY" => 1,
        "MONTHLY" => 2,
        _ => 5,
    };
    format!("$r = $e.GetRecurrencePattern()\n$r.RecurrenceType = {kind}\n$r.NoEndDate = $true\n")
}

fn moment(w: &When) -> String {
    let (y, m, d) = w.day.unwrap_or_default();
    let s = w.start.unwrap_or(0);
    format!("(Get-Date -Year {y} -Month {m} -Day {d} -Hour {} -Minute {} -Second 0 -Millisecond 0)", s / 3600, s / 60 % 60)
}

pub fn make(rest: &str) -> Option<String> {
    let (title, at) = rest.rsplit_once(" = ")?;
    let w = when(at).filter(|w| w.day.is_some() && !title.trim().is_empty())?;
    let long = if w.start.is_none() { "$e.AllDayEvent = $true\n".into() } else { format!("$e.Duration = {}\n", w.length().unwrap_or(3600) / 60) };
    let every = w.every.map_or(String::new(), repeats);
    Some(format!("{OPEN}$e = $o.CreateItem(1)\n$e.Subject = {}\n$e.Start = {}\n{long}{every}$e.Save()", quote(title.trim()), moment(&w)))
}

// Changes the one event with this title from today on, "Dentist @ 2026-12-31 15:00" when there are more. With none or several the AI hears so and when they are, and nothing was changed.
fn change(title: &str, how: &str) -> Option<String> {
    let one = title.rsplit_once(" @ ").and_then(|(t, at)| Some((t, when(at).filter(|w| w.day.is_some() && w.end.is_none() && w.every.is_none())?)));
    // Two at the same time are alike, so then any will do.
    let (title, pick) = one.map_or((title, String::new()), |(t, w)| (t, format!("$d = {}\n$found = @($found | Where-Object {{ $_.Start -ge $d.AddSeconds(-1) -and $_.Start -lt $d.AddMinutes({}) }} | Select-Object -First 1)\n", moment(&w), if w.start.is_some() { 1 } else { 1440 })));
    let title = title.trim();
    (!title.is_empty()).then(|| {
        format!(
            "{OPEN}$all = $o.GetNamespace('MAPI').GetDefaultFolder(9).Items\n$found = @($all.Restrict('[Subject] = \"' + {}.Replace('\"', '\"\"') + '\"') | Where-Object {{ $_.Start -ge (Get-Date).Date }})\n{pick}if ($found.Count -eq 0) {{ throw 'There is no event called that then, or from today on. Look for it in the calendar' }}\nif ($found.Count -gt 1) {{ throw \"There are $($found.Count) events called that, $(($found | ForEach-Object {{ $_.Start.ToString('yyyy-MM-dd HH:mm') }}) -join ', '). Write the same step again with the time of the right one behind its name: NAME @ 2026-12-31 15:00 = ...\" }}\n$e = $found[0]\n{how}$e.Save()",
            quote(title)
        )
    })
}

pub fn shift(rest: &str) -> Option<String> {
    let (title, at) = rest.rsplit_once(" = ")?;
    let w = when(at)?;
    let every = w.every.map_or(String::new(), repeats);
    if w.day.is_none() && w.start.is_none() {
        return change(title, &every);
    }
    let day = w.day.map_or(String::new(), |(y, m, d)| format!("$d = (Get-Date -Year $y -Month {m} -Day {d}).Date + $d.TimeOfDay\n").replace("$y", &y.to_string()));
    let time = w.start.map_or(String::new(), |s| format!("$d = $d.Date.AddSeconds({s})\n"));
    let long = w.length().map_or("$e.Duration".into(), |l| (l / 60).to_string());
    // A new start keeps the end where it was, so the length goes back after it.
    change(title, &format!("$d = $e.Start\n$n = {long}\n{day}{time}$e.Start = $d\n$e.Duration = $n\n{every}"))
}

pub fn rename(rest: &str) -> Option<String> {
    let (title, new) = rest.rsplit_once(" = ")?;
    let new = new.trim();
    if new.is_empty() { None } else { change(title, &format!("$e.Subject = {}\n", quote(new))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_script_for_an_event() {
        let at = |t: &str| make(t).unwrap();
        assert!(at("Dentist = 2026-12-31 15:00").contains("-Day 31 -Hour 15 -Minute 0") && at("Dentist = 2026-12-31 15:00").contains("Duration = 60\n"));
        assert!(at("a = b = 2026-12-31 09:30 to 11:00").contains("Subject = 'a = b'\n") && at("a = b = 2026-12-31 09:30 to 11:00").contains("Duration = 90\n"));
        assert!(at("Trip = 2026-12-31").contains("AllDayEvent = $true") && at("Water = 2026-12-27 17:00 every week").contains("RecurrenceType = 1\n"));
        assert!(at("'; calc; ' = 2026-12-31").contains("Subject = '''; calc; '''\n"));
        for no in ["Dentist", "Dentist = Thursday 15:00", "Dentist = 2027-02-31 15:00", " = 2026-12-31 15:00", "Dentist = 15:00"] {
            assert_eq!(make(no), None, "{no}");
        }
    }

    #[test]
    fn writes_the_script_that_changes_one() {
        let to = |t: &str| shift(t).unwrap();
        assert!(to("Dentist = 14:00").contains("$d = $e.Start\n$n = $e.Duration\n$d = $d.Date.AddSeconds(50400)\n$e.Start = $d\n") && !to("Dentist = 14:00").contains("Recurrence"));
        assert!(to("Dentist = 2027-01-02").contains("-Year 2027 -Month 1 -Day 2).Date + $d.TimeOfDay") && to("Dentist = 14:00 to 14:30").contains("$n = 30\n"));
        assert!(to("Dentist @ 2026-12-31 15:00 = 14:00").contains("AddMinutes(1)") && to("Dentist @ 2026-12-31 = 14:00").contains("AddMinutes(1440)"));
        assert!(to("Lunch @ Sam's = 14:00").contains("'Lunch @ Sam''s'") && rename("Dentist = Haircut").unwrap().contains("$e.Subject = 'Haircut'\n"));
        assert!([shift("Dentist = later"), shift("Dentist"), shift(" = 14:00"), rename("Dentist"), rename("Dentist = "), rename(" = Haircut")].iter().all(Option::is_none));
    }

    // PowerShell has to read them; Outlook itself is not needed for that.
    #[test]
    fn scripts_are_read() {
        for s in [make("A = 2026-12-31 15:00 every week"), make("A = 2026-12-31"), shift("A = 2027-01-02 14:00 to 15:00 every month"), shift("A = every day"), shift("A @ 2026-12-31 15:00 = 14:00"), rename("A @ 2026-12-31 = B"), rename("A's = \"B\"")] {
            let s = s.unwrap();
            let r = crate::mac::powershell(&format!("$e = $null; [void][Management.Automation.Language.Parser]::ParseInput({}, [ref]$null, [ref]$e); $e.Count", quote(&s)), 30);
            assert_eq!(r.as_deref(), Ok("0"), "{s}");
        }
    }
}
