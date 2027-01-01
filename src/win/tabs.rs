// The tabs of a browser the way its window shows them, as no browser on Windows tells about them by itself. Only the page in front has an address.
use super::Tab;
use crate::{ax, game, mac, os, private};
use std::collections::HashMap;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;

const NOT_SEEN: [&str; 6] = ["incognito", "inprivate", "private browsing", "privénavigatie", "privévenster", "private window"];

// Its windows, the front one first.
fn windows(app: &str) -> Vec<HWND> {
    let Some((_, path)) = mac::find_app(app) else { return Vec::new() };
    let of: Vec<u32> = os::app_at(&path).iter().flat_map(os::windows_of).map(os::number).collect();
    os::shown().into_iter().map(|t| t.hwnd).filter(|h| of.contains(&os::number(*h)) && os::proper(*h)).filter(|h| {
        let t = os::title(*h).to_lowercase();
        !NOT_SEEN.iter().any(|n| t.contains(n))
    }).collect()
}

fn address(h: HWND) -> String {
    ax::pages_in(h).and_then(|p| p.into_iter().map(|p| p.0).find(|u| u.contains("://"))).unwrap_or_default()
}

fn told(title: &str) -> String {
    [" - Memory usage", " - Geheugengebruik", " - Part of group", " - Audio playing", " - Sleeping"].iter().fold(title, |t, end| t.split(end).next().unwrap_or(t)).trim().to_string()
}

fn all(app: &str) -> Result<Vec<(HWND, Tab, ax::El)>, String> {
    let mut found = Vec::new();
    for (w, h) in windows(app).into_iter().enumerate() {
        let page = address(h);
        for (n, (title, front, e)) in ax::tabs(h).into_iter().enumerate() {
            let t = Tab { window: w + 1, n: n + 1, front, url: if front { page.clone() } else { String::new() }, title: told(&title) };
            if !private::is(app, &t.title) && game::page(&t.url).is_ok() {
                found.push((h, t, e));
            }
        }
    }
    if found.is_empty() { Err(format!("{app} has no tabs open that you may see")) } else { Ok(found) }
}

pub fn tabs(app: &str) -> Result<Vec<Tab>, String> {
    Ok(all(app)?.into_iter().map(|t| t.1).collect())
}

fn find(app: &str, t: &Tab) -> Result<(HWND, ax::El), String> {
    all(app)?.into_iter().find(|x| (x.1.window, x.1.n) == (t.window, t.n) && x.1.title == t.title).map(|x| (x.0, x.2)).ok_or("The tabs changed meanwhile. List them again".into())
}

pub fn go(app: &str, t: &Tab) -> Result<(), String> {
    let (h, e) = find(app, t)?;
    if !ax::choose_tab(&e) {
        return Err(format!("{app} did not show that tab"));
    }
    os::raise(h);
    Ok(())
}

pub fn close(app: &str, t: &Tab) -> Result<(), String> {
    let (h, e) = find(app, t)?;
    if ax::close_tab(&e) {
        // The numbers of the others move only once it is gone.
        let start = Instant::now();
        let n = ax::tabs(h).len();
        while start.elapsed() < Duration::from_millis(600) && ax::tabs(h).len() >= n {
            sleep(Duration::from_millis(40));
        }
        return Ok(());
    }
    os::raise(h);
    if !ax::choose_tab(&e) {
        return Err(format!("{app} did not close that tab"));
    }
    sleep(Duration::from_millis(80));
    mac::press_keys("ctrl+w", 1).map(drop)
}

// With the addresses of those that are called the same, for which each has to be shown for a moment.
pub fn known(app: &str) -> Result<Vec<Tab>, String> {
    let found = all(app)?;
    let mut called: HashMap<String, usize> = HashMap::new();
    found.iter().for_each(|t| *called.entry(t.1.title.clone()).or_default() += 1);
    Ok(visited(found, |t| called[&t.title] > 1))
}

fn visited(mut found: Vec<(HWND, Tab, ax::El)>, which: impl Fn(&Tab) -> bool) -> Vec<Tab> {
    let fronts: Vec<usize> = found.iter().enumerate().filter(|t| t.1.1.front).map(|t| t.0).collect();
    for (h, t, e) in &mut found {
        if t.front || !which(t) || !ax::choose_tab(e) {
            continue;
        }
        let start = Instant::now();
        while ax::tabs(*h).get(t.n - 1).is_none_or(|n| !n.1) && start.elapsed() < Duration::from_secs(1) {
            sleep(Duration::from_millis(30));
        }
        sleep(Duration::from_millis(60));
        t.url = address(*h);
    }
    for i in fronts {
        ax::choose_tab(&found[i].2);
    }
    found.into_iter().map(|t| t.1).collect()
}

fn of_site(url: &str, name: &str) -> bool {
    let host = url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or("");
    format!(".{host}").contains(&format!(".{name}."))
}

// Every tab of a site. Asked of the address, so a page that only speaks of it stays open.
pub fn close_site(app: &str, name: &str) -> Result<String, String> {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return Err("Of which site?".into());
    }
    let mut all: Vec<Tab> = visited(all(app)?, |t| t.title.to_lowercase().contains(&name)).into_iter().filter(|t| of_site(&t.url, &name)).collect();
    if all.is_empty() {
        return Err(format!("No tab of {name}"));
    }
    all.sort_by_key(|t| std::cmp::Reverse((t.window, t.n)));
    for t in &all {
        close(app, t)?;
    }
    Ok(format!("Closed the tabs of {name}: {}", all.len()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_site_by_its_address() {
        let is = super::of_site;
        assert!(is("https://www.youtube.com/watch?v=1", "youtube") && is("https://youtube.com", "youtube") && !is("https://a.nl/youtube.com", "youtube") && !is("https://notyoutube.com/", "youtube") && !is("", "youtube"));
    }
}
