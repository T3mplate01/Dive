// The tabs of the user's own browser.
use crate::engine::one_line;
use crate::mac;
#[cfg(target_os = "macos")]
use crate::mac::quote;
#[cfg(target_os = "macos")]
use crate::private;
use crate::{ax, game, quick};
use serde_json::{Value, json};

#[cfg(windows)]
#[path = "win/tabs.rs"]
mod system;
#[cfg(windows)]
use system::{close, close_site, go, known, tabs};

#[derive(Clone, Debug, PartialEq)]
struct Tab {
    window: usize,
    n: usize,
    front: bool,
    url: String,
    title: String,
}

const SHOWN: usize = 80;

pub fn act(a: &Value) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    if a["do"] == "go" && a["exact"] == true {
        let app = a["app"].as_str().filter(|name| supported(name)).ok_or("Which supported browser?")?;
        let title = a["to"].as_str().filter(|title| !title.trim().is_empty()).ok_or("Which tab title?")?;
        return switch(app, title, &crate::mcp::taken_back);
    }
    let app = browser(a)?;
    match a["do"].as_str().unwrap_or("") {
        "list" => {
            let all = tabs(&app)?;
            let said = all.iter().take(SHOWN).map(|t| format!("{}. {} {}{}", t.n, one_line(&t.title, 80), one_line(&t.url, 160), if t.front { " (in front)" } else { "" }));
            Ok(format!("{} tabs in {app}:\n{}", all.len(), said.collect::<Vec<_>>().join("\n")))
        }
        "go" => {
            let want = a["to"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or("To which tab? Give to: words of its title or address")?;
            let all = tabs(&app)?;
            let t = matching(&all, want).ok_or(format!("No tab in {app} is about \"{want}\""))?;
            go(&app, t)?;
            Ok(format!("In front now: {}", one_line(&t.title, 80)))
        }
        "close_same" => {
            let all = known(&app)?;
            let twice = same(&all);
            if twice.is_empty() {
                return Ok("No page is open twice".into());
            }
            for t in &twice {
                close(&app, t)?;
            }
            Ok(format!("Closed {} tabs that were open twice: {}", twice.len(), one_line(&twice.iter().map(|t| t.title.as_str()).collect::<Vec<_>>().join(", "), 300)))
        }
        #[cfg(windows)]
        "close_site" => close_site(&app, a["to"].as_str().unwrap_or("")),
        other => Err(format!("Unknown: {other}")),
    }
}

// Read in the app itself, which may look into other apps.
pub fn read(a: &Value) -> Result<String, String> {
    const PART: usize = 12_000;
    game::note();
    if !game::told().is_empty() {
        return Err("Not done: a game is on the screen, and who plays it and how it goes stay hidden from you".into());
    }
    let from = a["from"].as_u64().unwrap_or(0) as usize;
    let (title, text) = ax::edit::page(400_000)?;
    if let Some(f) = a["find"].as_str().map(|f| f.trim().to_lowercase()).filter(|f| !f.is_empty()) {
        let hits: Vec<&str> = text.lines().filter(|l| l.to_lowercase().contains(&f)).take(60).collect();
        return if hits.is_empty() { Err(format!("\"{f}\" is not on the page")) } else { Ok(format!("{title}, the lines with \"{f}\":\n{}", hits.join("\n"))) };
    }
    let long = text.chars().count();
    let part: String = text.chars().skip(from).take(PART).collect();
    let more = if from + PART < long { format!("\n[{} of {long} characters; go on with from {}]", from + PART, from + PART) } else { String::new() };
    Ok(format!("{title}:\n{part}{more}"))
}

fn browser(a: &Value) -> Result<String, String> {
    let known = |n: &str| quick::BROWSERS.contains(&n.to_lowercase().as_str()) && (cfg!(windows) || !["firefox"].contains(&n.to_lowercase().as_str()));
    if let Some(app) = a["app"].as_str().filter(|n| !n.trim().is_empty()) {
        let name = mac::find_app(app).map_or(app.to_string(), |f| f.0);
        return if known(&name) { Ok(name) } else { Err(format!("{name} does not tell about its tabs")) };
    }
    let open = mac::owners();
    let front = ax::front().and_then(|p| open.iter().find(|o| o.0 == p)).map(|o| o.1.clone()).filter(|n| known(n));
    front.or_else(|| mac::browser().map(|b| b.0).filter(|n| known(n) && open.iter().any(|o| o.1 == *n))).or_else(|| open.iter().map(|o| o.1.clone()).find(|n| known(n))).ok_or("No browser is open that tells about its tabs".into())
}

#[cfg(target_os = "macos")]
fn asking(app: &str) -> String {
    let safari = app.eq_ignore_ascii_case("safari");
    let (title, front, open) = if safari { ("name", "index of current tab of w", "true") } else { ("title", "active tab index of w", "(mode of w is not \"incognito\")") };
    format!(
        r#"set f to character id 31
set all to ""
tell application {}
repeat with i from 1 to count of windows
set w to window i
try
if {open} then
set a to {front}
set l to URL of every tab of w
set m to {title} of every tab of w
repeat with j from 1 to count of l
set all to all & i & f & j & f & (j is a) & f & (item j of l) & f & (item j of m) & linefeed
end repeat
end if
end try
end repeat
end tell
return all"#,
        quote(app)
    )
}

#[cfg(target_os = "macos")]
fn told(said: &str) -> Vec<Tab> {
    said.lines().filter_map(|l| {
        let mut p = l.splitn(5, '\u{1f}');
        let (window, n, front) = (p.next()?.trim().parse().ok()?, p.next()?.parse().ok()?, p.next()? == "true");
        Some(Tab { window, n, front, url: p.next()?.to_string(), title: p.next().unwrap_or("").to_string() })
    }).collect()
}

#[cfg(target_os = "macos")]
fn tabs(app: &str) -> Result<Vec<Tab>, String> {
    let mut c = crate::engine::cmd("osascript");
    c.arg("-e").arg(asking(app));
    let said = crate::engine::run(c, None, std::time::Duration::from_secs(20)).map_err(|e| format!("{app} did not tell about its tabs: {e}"))?;
    let mut all = told(&said);
    all.retain(|t| !private::is(app, &t.title) && game::page(&t.url).is_ok());
    if all.is_empty() { Err(format!("{app} has no tabs open that you may see")) } else { Ok(all) }
}

#[cfg(target_os = "macos")]
fn known(app: &str) -> Result<Vec<Tab>, String> {
    tabs(app)
}

#[cfg(target_os = "macos")]
fn go(app: &str, t: &Tab) -> Result<(), String> {
    mac::applescript(&show(app, t)).map(drop)
}

#[cfg(target_os = "macos")]
fn close(app: &str, t: &Tab) -> Result<(), String> {
    mac::applescript(&format!("tell application {} to close tab {} of window {}", quote(app), t.n, t.window)).map(drop)
}

#[cfg(target_os = "macos")]
pub fn supported(app: &str) -> bool {
    ["Comet", "Google Chrome", "Brave Browser", "Microsoft Edge", "Chromium"].iter().any(|name| name.eq_ignore_ascii_case(app))
}

#[cfg(target_os = "macos")]
fn unique<'a>(all: &'a [Tab], want: &str) -> Result<&'a Tab, String> {
    let mut hits = all.iter().filter(|t| t.title.trim().to_lowercase() == want.trim().to_lowercase());
    let t = hits.next().ok_or("Which tab? I couldn't find that exact title.")?;
    if hits.next().is_some() {
        return Err("Which window has the tab you mean? More than one has that title.".into());
    }
    Ok(t)
}

#[cfg(target_os = "macos")]
fn already(t: &Tab, active: bool) -> bool {
    active && t.window == 1 && t.front
}

#[cfg(target_os = "macos")]
fn checked_script(app: &str, t: &Tab, window_id: u64, tab_id: u64) -> String {
    // Check the stable IDs as well as the positions. A navigation can change the
    // page without changing either ID. Recheck after activation before reporting.
    let check = format!(r#"if mode of w is not "normal" or id of w is not {window_id} then return "changed"
set picked to tab {n} of w
if id of picked is not {tab_id} then return "changed"
considering case
if title of picked is not {title} or URL of picked is not {url} then return "changed"
end considering"#, n=t.n, title=quote(&t.title), url=quote(&t.url));
    format!(r#"tell application {app}
if not running then return "changed"
set w to window {window}
{check}
if active tab index of w is not {n} then set active tab index of w to {n}
if index of w is not 1 then set index of w to 1
if not frontmost then activate
repeat 10 times
if frontmost and id of front window is {window_id} then
set w to front window
{check}
if active tab index of w is {n} then return "verified"
end if
delay 0.02
end repeat
return "uncertain"
end tell"#, app=quote(app), window=t.window, n=t.n)
}

#[cfg(target_os = "macos")]
pub fn switch(app: &str, want: &str, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
    use crate::engine::{cmd, run_until};
    use std::time::Duration;
    if crate::mcp::dry() || cancelled() || !supported(app) { return Err("Stopped".into()); }
    let app = mac::apps().into_iter().filter(|(name, _)| name.eq_ignore_ascii_case(app)).collect::<Vec<_>>();
    let [(app, path)] = app.as_slice() else { return Err("Which browser installation do you mean?".into()) };
    if private::is(app, "") || !mac::owners().iter().any(|(_, name)| name == app) {
        return Err("The browser is private or unavailable.".into());
    }
    let script = format!(r#"set f to character id 31
set rows to ""
tell application {}
if not running then return ""
set rows to (frontmost as text) & linefeed
repeat with i from 1 to count of windows
set w to window i
if mode of w is "normal" then
set a to active tab index of w
set ids to id of every tab of w
set names to title of every tab of w
set links to URL of every tab of w
repeat with j from 1 to count of ids
set rows to rows & i & f & j & f & (j is a) & f & (id of w) & f & (item j of ids) & f & (item j of links) & f & (item j of names) & linefeed
end repeat
end if
end repeat
end tell
return rows"#, quote(&path.to_string_lossy()));
    let unavailable = "I couldn't verify the browser tabs.";
    let execute = |script: &str| {
        if cancelled() { return Err("Stopped"); }
        let mut command = cmd("osascript");
        command.arg("-");
        let (ok, output, _) = run_until(command, Some(script), Duration::from_secs(5), cancelled).map_err(|_| unavailable)?;
        if !ok || cancelled() { return Err(unavailable); }
        Ok(output)
    };
    let report = execute(&script)?;
    let mut lines = report.lines();
    let active = lines.next() == Some("true");
    let mut all = Vec::new();
    let mut ids = Vec::new();
    for row in lines.filter(|line| !line.is_empty()) {
        let parts = row.split('\u{1f}').collect::<Vec<_>>();
        let [window, n, front, wid, tid, url, title] = parts.as_slice() else { return Err(unavailable.into()) };
        if !matches!(*front, "true" | "false") || title.chars().any(char::is_control) || url.chars().any(char::is_control) {
            return Err(unavailable.into());
        }
        let t = Tab { window: window.parse().map_err(|_| unavailable)?, n: n.parse().map_err(|_| unavailable)?, front: *front == "true", title: title.to_string(), url: url.to_string() };
        ids.push((wid.parse().map_err(|_| unavailable)?, tid.parse().map_err(|_| unavailable)?));
        all.push(t);
    }
    let t = unique(&all, want)?;
    if private::is(app, &t.title) || game::page(&t.url).is_err() || t.url.is_empty() {
        return Err(unavailable.into());
    }
    if cancelled() {
        return Err("Stopped".into());
    }
    if !already(t, active) {
        let (wid, tid) = ids[all.iter().position(|tab| std::ptr::eq(tab, t)).unwrap()];
        let script = checked_script(&path.to_string_lossy(), t, wid, tid);
        let status = execute(&script)?;
        if status.trim() != "verified" {
            return Err("The tab changed or I couldn't verify the switch.".into());
        }
    }
    Ok(format!("In front now: {}", one_line(&t.title, 80)))
}

#[cfg(all(test, target_os = "macos"))]
pub fn fixture(a: &Value) -> Option<Result<String, String>> {
    let dir = crate::engine::rehearsal()?;
    let file = dir.join("browser.json");
    let mut state: Value = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
    let tabs = state["tabs"].as_array()?.iter().enumerate().map(|(i, title)| Tab {
        window: 1, n: i + 1, front: state["active"] == i + 1, title: title.as_str().unwrap_or("").into(), url: "https://example.test".into()
    }).collect::<Vec<_>>();
    Some((|| {
        if a["app"] != state["app"] || state["private"] == true {
            return Err("Browser unavailable".into());
        }
        let target = unique(&tabs, a["to"].as_str().unwrap_or(""))?;
        if !already(target, true) {
            state["active"] = json!(target.n);
            std::fs::write(&file, state.to_string()).map_err(|e| e.to_string())?;
        }
        let verified: Value = serde_json::from_slice(&std::fs::read(&file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        if verified["active"] != target.n || verified["tabs"][target.n - 1] != target.title {
            return Err("Tab changed".into());
        }
        Ok(format!("In front now: {}", target.title))
    })())
}

fn matching<'a>(all: &'a [Tab], want: &str) -> Option<&'a Tab> {
    let want = mac::words(want);
    let fits = |t: &str| {
        let has = mac::words(t);
        !want.is_empty() && want.iter().all(|w| has.contains(w))
    };
    let part = |t: &str| want.iter().all(|w| t.to_lowercase().contains(w.as_str()));
    all.iter().find(|t| fits(&t.title)).or_else(|| all.iter().find(|t| fits(&t.url.replace(['/', '.', '-', '_', '?', '=', '&'], " ")))).or_else(|| all.iter().find(|t| !want.is_empty() && part(&format!("{} {}", t.title, t.url))))
}

// The ones to close, from the back, so the numbers of the others stay right. The one in front stays.
fn same(all: &[Tab]) -> Vec<Tab> {
    let page = |t: &Tab| t.url.split('#').next().unwrap_or("").trim_end_matches('/').to_string();
    let mut order: Vec<&Tab> = all.iter().filter(|t| t.url.contains("://")).collect();
    order.sort_by_key(|t| (!t.front, t.window, t.n));
    let mut seen = std::collections::HashSet::new();
    let mut twice: Vec<Tab> = order.into_iter().filter(|t| !seen.insert(page(t)) && !t.front).cloned().collect();
    twice.sort_by_key(|t| std::cmp::Reverse((t.window, t.n)));
    twice
}

#[cfg(target_os = "macos")]
fn show(app: &str, t: &Tab) -> String {
    let pick = if app.eq_ignore_ascii_case("safari") { format!("set current tab of window {} to tab {} of window {}", t.window, t.n, t.window) } else { format!("set active tab index of window {} to {}", t.window, t.n) };
    format!("tell application {}\n{pick}\nset index of window {} to 1\nactivate\nend tell", quote(app), t.window)
}

// An address without what only follows the user around.
pub fn clean(url: &str) -> Option<String> {
    const TRACKS: [&str; 34] = [
        "fbclid", "gclid", "gclsrc", "dclid", "gbraid", "wbraid", "msclkid", "yclid", "twclid", "ttclid", "igshid", "igsh", "mc_cid", "mc_eid", "mkt_tok", "_hsenc", "_hsmi", "vero_id", "oly_enc_id", "oly_anon_id", "_ga", "_gl", "ref_src", "ref_url", "si", "feature", "spm", "scm", "cmpid",
        "ncid", "sr_share", "share_id", "trk", "trkcampaign",
    ];
    let url = url.trim();
    if !url.starts_with("http") || url.contains(char::is_whitespace) || !url.contains("://") {
        return None;
    }
    let (rest, hash) = url.split_once('#').map_or((url, None), |(r, h)| (r, Some(h)));
    let (page, query) = rest.split_once('?').unwrap_or((rest, ""));
    let host = page.split("://").nth(1)?.split('/').next()?.to_lowercase();
    let video = ["youtube.com", "youtu.be", "spotify.com"].iter().any(|h| host.ends_with(h));
    let junk = |p: &str| {
        let k = p.split('=').next().unwrap_or("").to_lowercase();
        // Elsewhere these two can be what the page is about.
        let vague = ["si", "feature"].contains(&k.as_str());
        k.starts_with("utm_") || k.starts_with("pk_") || TRACKS.contains(&k.as_str()) && (!vague || video)
    };
    let left: Vec<&str> = query.split('&').filter(|p| !p.is_empty() && !junk(p)).collect();
    // A shop puts the visit behind the number of the product.
    let page = match page.find("/ref=") {
        Some(i) if host.contains("amazon.") => &page[..i],
        _ => page,
    };
    let hash = hash.filter(|h| !h.starts_with(":~:") && !h.starts_with("utm_")).map(|h| format!("#{h}")).unwrap_or_default();
    Some(format!("{page}{}{}{hash}", if left.is_empty() { "" } else { "?" }, left.join("&")))
}

pub fn clean_copied() -> Result<String, String> {
    let was = mac::copied().unwrap_or_default();
    let now = clean(&was).ok_or("What was copied last is not a link")?;
    if now == was.trim() {
        return Ok("That link is clean already".into());
    }
    mac::copy(&now)?;
    Ok(format!("Copied the clean link: {}", one_line(&now, 200)))
}

pub fn tool() -> Value {
    json!({
        "do": { "type": "string", "enum": ["list", "go", "read", "close_same"], "description": "list: all open tabs with their addresses. go: bring one to the front. read: all the text of the page in front, also what is out of sight, so no scrolling is needed to read or collect from it. close_same: close pages that are open twice." },
        "to": { "type": "string", "description": "For go: words of its title or address." },
        "find": { "type": "string", "description": "For read: only the lines with this." },
        "from": { "type": "integer", "description": "For read: go on at this character." },
        "app": { "type": "string", "description": "Only when they name a browser." }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(window: usize, n: usize, front: bool, url: &str, title: &str) -> Tab {
        Tab { window, n, front, url: url.into(), title: title.into() }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn guarded_switch_requires_one_verified_tab() {
        let target = tab(2, 3, false, "https://example.test", "Project Atlas");
        let mut all = vec![tab(1, 1, true, "https://other.test", "Inbox"), target.clone()];
        assert_eq!(unique(&all, "project atlas").unwrap(), &target);
        assert!(unique(&all, "Atlas").is_err());
        all.push(tab(1, 2, false, "https://another.test", "Project Atlas"));
        assert!(unique(&all, "Project Atlas").is_err());
        let mut active = target.clone();
        active.window = 1;
        active.front = true;
        assert!(already(&active, true));
        assert!(!already(&active, false));
        assert!(!already(&target, true));
        let script = checked_script("Comet", &target, 41, 12);
        assert!(script.contains("id of w") && script.contains("id of picked"));
        assert!(script.contains("mode of w") && script.contains("active tab index"));
        assert!(script.contains("return \"verified\""));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reads_what_a_browser_tells() {
        let all = told("1\u{1f}1\u{1f}false\u{1f}https://a.nl/x\u{1f}A, B\n1\u{1f}2\u{1f}true\u{1f}https://b.nl\u{1f}\nbad line\n");
        assert_eq!(all, [tab(1, 1, false, "https://a.nl/x", "A, B"), tab(1, 2, true, "https://b.nl", "")]);
    }

    #[test]
    fn finds_a_tab_and_the_double_ones() {
        let all = [
            tab(1, 1, false, "https://mail.google.com/mail/u/0", "Inbox (3) - Gmail"),
            tab(1, 2, false, "https://a.nl/x", "Dragons"),
            tab(1, 3, true, "https://a.nl/x#part", "Dragons"),
            tab(2, 1, true, "https://a.nl/x/", "Dragons"),
            tab(2, 2, false, "https://mail.google.com/mail/u/0", "Inbox (3) - Gmail"),
            tab(2, 3, false, "comet://newtab", "New"), tab(2, 4, false, "comet://newtab", "New"),
        ];
        assert_eq!(matching(&all, "the gmail").map(|t| t.n), None);
        assert_eq!(matching(&all, "gmail").map(|t| (t.window, t.n)), Some((1, 1)));
        assert_eq!(matching(&all, "a.nl").map(|t| t.n), Some(2));
        let gone: Vec<_> = same(&all).iter().map(|t| (t.window, t.n)).collect();
        assert_eq!(gone, [(2, 4), (2, 2), (1, 2)]);
    }

    #[test]
    fn cleans_a_link() {
        for (from, to) in [
            ("https://www.youtube.com/watch?v=abc&si=xyz&t=30", "https://www.youtube.com/watch?v=abc&t=30"),
            ("https://youtu.be/abc?si=xyz", "https://youtu.be/abc"),
            ("https://shop.nl/p/1?utm_source=a&utm_medium=b&color=red#size", "https://shop.nl/p/1?color=red#size"),
            ("https://www.amazon.de/dp/B0ABC/ref=sr_1_1?fbclid=2", "https://www.amazon.de/dp/B0ABC"),
            ("https://a.nl/x?feature=dark&ref=home", "https://a.nl/x?feature=dark&ref=home"),
            ("https://a.nl/x#:~:text=hello", "https://a.nl/x"),
        ] {
            assert_eq!(clean(from).as_deref(), Some(to));
        }
        assert!(clean("hello https://a.nl").is_none() && clean("just text").is_none());
    }
}
