// What is clear enough to do at once, without the AI: opening things, searching the web, and finding something on the screen by its name.
use crate::ahead::Own;
use crate::engine::{Shared, home, lock, one_line};
use crate::ink::{self, Paint};
use crate::{ax, gate, hand, mac, mcp, web, words};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Quick {
    App(String),
    Quit(String),
    Folder(PathBuf),
    Settings(&'static str),
    Site { url: String, with: Option<String> },
    Search { what: String, on: &'static str, url: String, with: Option<String> },
    Press(Sought),
    Show(Sought),
    Tool(&'static str, Value),
    // Several steps, carried out like a plan of the AI.
    Plan(Vec<Value>),
    // "Go back to my calendar"
    Back(String),
    // "Move the haircut to ten a.m."
    Event { title: String, to: String },
}

impl Quick {
    pub fn opens(&self) -> bool {
        matches!(self, Quick::App(_) | Quick::Back(_) | Quick::Folder(_) | Quick::Settings(_) | Quick::Site { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Button,
    Tab,
    Link,
    Menu,
    Field,
    Check,
    Text,
    // One of a list, such as an email.
    Row,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sought {
    pub name: String,
    pub kind: Option<What>,
    // "Where's the exit?" may be about the world, so then only a control with exactly that name counts.
    strict: bool,
    right: bool,
    clicks: i64,
    place: Option<Spot>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    // Counted from the first one, or -1 for the last.
    Nth(i64),
    // On this side of something else: "the button below the title".
    By(Side, Box<Sought>),
    // "The one about the password": the only thing with these words in its name.
    Has(Vec<String>),
    // "Like the video": the only button that begins with one of these, and is about that if one of them is.
    Does(&'static [&'static str], String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Below,
    Above,
    Left,
    Right,
    Beside,
}

// Something with a name on the screen. `path` leads to it through closed menus, and `at` is then where the first one is.
#[derive(Clone, Debug)]
pub struct Thing {
    pub names: Vec<String>,
    pub what: What,
    pub at: [f64; 4],
    pub path: Vec<String>,
    // What is in a field, or whether something is on.
    pub value: String,
    // The app's own handle on it.
    pub el: Option<Arc<ax::El>>,
}

#[derive(Clone)]
pub struct World {
    apps: Vec<(String, PathBuf)>,
    folders: Vec<PathBuf>,
    // The user's own instructions and rules may say to do things on the web another way.
    own: String,
    // What their rules are about, such as "discord" in "always open Discord in full screen".
    ruled: Vec<String>,
    // The site that the browser in front shows, if it is one that can be searched.
    host: Option<String>,
    // The app in front, in small letters.
    front: String,
    // The browser their pages open in, in small letters.
    browser: Option<String>,
    // The browsers with a window on the screen, and the title of it.
    pages: Vec<(String, String)>,
    // "Next week" may be the answer to what Dive just asked.
    asked: bool,
    // The last thing it did was scrolling, and whether that was up.
    scrolled: Option<bool>,
}

impl World {
    pub fn of(sh: &Shared) -> Self {
        let folders = std::fs::read_dir(home()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
        let (front, title, pages) = front();
        let browser = mac::browser().map(|b| b.0.to_lowercase());
        let (asked, scrolled) = lock(&sh.history).last().filter(|(who, _)| who == "Dive").map_or((false, None), |(_, t)| (t.ends_with('?'), scrolled(t)));
        let ways: Vec<String> = lock(&sh.orders).ways().map(str::to_lowercase).collect();
        World { apps: mac::apps(), folders, own: format!("{} {}", lock(&sh.cfg).instructions.to_lowercase(), ways.join(" ")), ruled: ways.iter().flat_map(|r| about(r)).collect(), host: showing(&title).filter(|_| BROWSERS.contains(&front.as_str())), front, browser, pages, asked, scrolled }
    }

    pub fn front(&self) -> &str {
        &self.front
    }

    #[cfg(test)]
    pub fn facing(self, front: &str) -> Self {
        World { front: front.into(), ..self }
    }

    fn web_is_plain(&self, name: &str) -> bool {
        !["search", "browser", "website", "web page", "webpage", name].iter().any(|w| self.own.contains(w))
    }
}

// From "(Scrolled up 5)" or "(done: Scrolled down 20)", but not when something else came after it.
fn scrolled(did: &str) -> Option<bool> {
    let last = did.strip_prefix("(done: ").or(did.strip_prefix('('))?.rsplit("; ").next()?.strip_prefix("Scrolled ")?;
    if last.starts_with("up ") { Some(true) } else { last.starts_with("down ").then_some(false) }
}

// The words that tell what it is about. What must never happen is not looked at: ordered by name after all, it is wanted.
fn about(t: &str) -> Vec<String> {
    const COMMON: [&str; 22] = ["open", "go", "use", "show", "make", "put", "get", "want", "like", "always", "whenever", "every", "time", "from", "thing", "app", "mac", "screen", "window", "ask", "should", "must"];
    if t.contains("never") || crate::words::dont(t) { Vec::new() } else { crate::memory::stems(t).filter(|w| !COMMON.contains(&w.as_str())).collect() }
}

// The app in front, the title of its window, and the browsers that show something.
fn front() -> (String, String, Vec<(String, String)>) {
    if mcp::dry() {
        let pages = std::env::var("DIVE_PAGES").ok().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        return (mcp::front().to_lowercase(), String::new(), pages.lines().filter_map(|l| l.split_once('=')).map(|(b, t)| (b.into(), t.into())).collect());
    }
    let pid = ax::front();
    let all = mac::named_windows();
    let (app, title) = all.iter().find(|w| Some(w.pid) == pid && w.at[3] > 60.0).map(|w| (w.app.to_lowercase(), w.title.clone())).unwrap_or_default();
    (app, title, all.into_iter().filter(|w| BROWSERS.contains(&w.app.to_lowercase().as_str())).map(|w| (w.app, w.title)).collect())
}

// "cats - YouTube - Comet"
fn showing(title: &str) -> Option<String> {
    title.rsplit(['-', '|', '–', '—', '•', '·']).filter_map(|p| site(p.trim())).find(|s| !s.2.is_empty()).map(|s| host(s.1).to_string())
}

// Names, address, and what a search on it starts with. Shops with a site per country are left out: which one is meant is not clear.
const SITES: [(&str, &str, &str); 53] = [
    ("youtube|you tube", "https://www.youtube.com", "https://www.youtube.com/results?search_query="),
    ("google", "https://www.google.com", "https://www.google.com/search?q="),
    ("google images", "https://images.google.com", "https://www.google.com/search?tbm=isch&q="),
    ("google maps", "https://www.google.com/maps", "https://www.google.com/maps/search/"),
    ("google drive", "https://drive.google.com", "https://drive.google.com/drive/search?q="),
    ("google docs", "https://docs.google.com/document/", ""),
    ("google sheets", "https://docs.google.com/spreadsheets/", ""),
    ("google slides", "https://docs.google.com/presentation/", ""),
    ("google calendar", "https://calendar.google.com", ""),
    ("google translate", "https://translate.google.com", ""),
    ("google news", "https://news.google.com", "https://news.google.com/search?q="),
    ("gmail|g mail|google mail", "https://mail.google.com", ""),
    ("wikipedia", "https://en.wikipedia.org", "https://en.wikipedia.org/w/index.php?search="),
    ("reddit", "https://www.reddit.com", "https://www.reddit.com/search/?q="),
    ("github|git hub", "https://github.com", "https://github.com/search?q="),
    ("stack overflow", "https://stackoverflow.com", "https://stackoverflow.com/search?q="),
    ("twitter", "https://x.com", "https://x.com/search?q="),
    ("instagram", "https://www.instagram.com", ""),
    ("facebook", "https://www.facebook.com", "https://www.facebook.com/search/top?q="),
    ("tiktok|tik tok", "https://www.tiktok.com", "https://www.tiktok.com/search?q="),
    ("snapchat", "https://www.snapchat.com", ""),
    ("whatsapp|whatsapp web", "https://web.whatsapp.com", ""),
    ("discord", "https://discord.com/app", ""),
    ("twitch", "https://www.twitch.tv", "https://www.twitch.tv/search?term="),
    ("netflix", "https://www.netflix.com", "https://www.netflix.com/search?q="),
    ("disney plus", "https://www.disneyplus.com", ""),
    ("prime video", "https://www.primevideo.com", ""),
    ("spotify", "https://open.spotify.com", "https://open.spotify.com/search/"),
    ("soundcloud|sound cloud", "https://soundcloud.com", "https://soundcloud.com/search?q="),
    ("roblox", "https://www.roblox.com", "https://www.roblox.com/discover/?Keyword="),
    ("steam", "https://store.steampowered.com", "https://store.steampowered.com/search/?term="),
    ("linkedin|linked in", "https://www.linkedin.com", ""),
    ("pinterest", "https://www.pinterest.com", "https://www.pinterest.com/search/pins/?q="),
    ("chatgpt|chat gpt", "https://chatgpt.com", ""),
    ("claude", "https://claude.ai", ""),
    ("gemini", "https://gemini.google.com", ""),
    ("imdb", "https://www.imdb.com", "https://www.imdb.com/find/?q="),
    ("canva", "https://www.canva.com", ""),
    ("trello", "https://trello.com", ""),
    ("slack", "https://app.slack.com", ""),
    ("dropbox|drop box", "https://www.dropbox.com", ""),
    ("quizlet", "https://quizlet.com", ""),
    ("duolingo", "https://www.duolingo.com", ""),
    ("khan academy", "https://www.khanacademy.org", ""),
    ("figma", "https://www.figma.com", ""),
    ("notion", "https://www.notion.so", ""),
    ("duckduckgo|duck duck go", "https://duckduckgo.com", "https://duckduckgo.com/?q="),
    ("bing", "https://www.bing.com", "https://www.bing.com/search?q="),
    ("hacker news", "https://news.ycombinator.com", ""),
    ("speedtest|speed test", "https://www.speedtest.net", ""),
    ("bbc|bbc news", "https://www.bbc.com", ""),
    ("cnn", "https://edition.cnn.com", ""),
    ("w3schools|w3 schools", "https://www.w3schools.com", ""),
];

pub use crate::here::BROWSERS;
use crate::here::{CALENDARS, FOLDERS, MAILERS, NOTES, TERMINALS, WRITERS};
const THE_WEB: [&str; 5] = ["the web", "the internet", "web", "internet", "online"];

type Place = &'static (&'static str, &'static str, &'static str);

fn site(name: &str) -> Option<Place> {
    let n = mac::norm(name);
    SITES.iter().find(|s| s.0.split('|').any(|x| mac::norm(x) == n))
}

fn title(s: Place) -> &'static str {
    s.0.split('|').next().unwrap_or("")
}

fn host(url: &str) -> &str {
    let h = url.split("://").nth(1).unwrap_or(url).split(['/', '?', '#']).next().unwrap_or("");
    h.strip_prefix("www.").unwrap_or(h)
}

fn cut<'a>(t: &'a str, p: &str) -> Option<&'a str> {
    t.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| t[p.len()..].trim_start())
}

fn cut_end<'a>(t: &'a str, p: &str) -> Option<&'a str> {
    let i = t.len().checked_sub(p.len())?;
    t.get(i..).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| t[..i].trim_end())
}

fn first<'a>(t: &'a str, all: &[&str]) -> Option<&'a str> {
    all.iter().find_map(|p| cut(t, p))
}

fn without<'a>(mut t: &'a str, lead: &[&str], tail: &[&str]) -> &'a str {
    while let Some(r) = first(t, lead) {
        t = r;
    }
    while let Some(r) = tail.iter().find_map(|p| cut_end(t, p)) {
        t = r;
    }
    t
}

fn split_last<'a>(t: &'a str, by: &str) -> Option<(&'a str, &'a str)> {
    let i = t.to_ascii_lowercase().rfind(by)?;
    Some((t[..i].trim(), t[i + by.len()..].trim()))
}

pub fn polite(t: &str) -> &str {
    without(
        t,
        &["hey dive ", "dive ", "okay ", "ok ", "now ", "and ", "also ", "then ", "please ", "can you ", "could you ", "would you ", "will you ", "just ", "quickly ", "yeah ", "alright ", "so ", "whatever ", "anyway ", "okay. ", "ok. ", "whatever. ", "i want you to ", "i need you to ", "go ahead and ", "quick ", "hey dive, ", "dive, ", "okay, ", "ok, ", "yeah, ", "alright, ", "now, ", "please, ", "quick, "],
        &[" please", " for me", " real quick", " really quick", " as fast as you can", " as quick as you can", " as quickly as you can", " thanks", " thank you"],
    )
}

// "No, close that tab": what is said before the order, and changes nothing about it.
fn opened(said: &str) -> &str {
    const LEADS: [&str; 11] = ["do whatever", "whatever", "actually", "nope", "well", "okay", "yeah", "ok", "no", "oh", "uh"];
    let mut t = said.trim();
    while let Some(r) = LEADS.iter().find_map(|l| cut(t, l)?.strip_prefix([',', '.', '!'])).map(str::trim_start).filter(|r| !r.is_empty()) {
        t = r;
    }
    t
}

fn tidy(said: &str) -> String {
    let t = said.trim().trim_end_matches(['.', '!', '?', ',', ';']).replace(',', "");
    let t = polite(&t);
    cut(t, "open up ").map_or_else(|| t.to_string(), |r| format!("open {r}"))
}

// Only said because they are in a hurry, unless it is part of what they search for.
const HURRY: [&str; 9] = [" right now", " right away", " immediately", " quickly", " real fast", " really fast", " fast", " asap", " now"];

// Everything that was asked, if all of it is this clear.
pub fn steps(w: &World, said: &str) -> Option<Vec<Quick>> {
    if about(said).iter().any(|s| w.ruled.contains(s)) {
        return None;
    }
    let said = opened(said);
    let t = tidy(said);
    #[cfg(target_os = "macos")]
    if !w.asked && !said.trim_end().ends_with('?')
        && let Some((head, app)) = split_last(&t, " in ")
        && crate::tabs::supported(app)
        && w.apps.iter().filter(|(name, _)| name.eq_ignore_ascii_case(app)).count() == 1
        && let Some(name) = first(head, &["switch to the ", "go to the "]).and_then(|r| cut_end(r, " tab"))
        && !name.is_empty() && !name.contains([';', '?', '\n'])
        && !name.split_whitespace().any(|word| ["next", "previous", "new", "last", "first", "this", "that", "other", "current", "and", "then", "or", "second", "third", "it", "a", "any", "one"].contains(&word.to_lowercase().as_str()))
    {
        return Some(vec![Quick::Tool("tabs", json!({"app": app.to_lowercase(), "do": "go", "to": name, "exact": true}))]);
    }
    #[cfg(target_os = "macos")]
    if !w.asked && !said.trim_end().ends_with('?')
        && let Some((request, browser)) = main_words(&t).rsplit_once(" in ")
        && matches!(request, "open new tab" | "new tab" | "create new tab" | "make new tab")
        && let Some((app, _)) = w.apps.iter().find(|(name, _)| name.eq_ignore_ascii_case(browser))
        && w.apps.iter().filter(|(name, _)| name.eq_ignore_ascii_case(browser)).count() == 1
        && BROWSERS.contains(&browser)
    {
        return Some(vec![Quick::Plan(vec![step("open", json!({"app":app})), step("press_keys", json!({"keys":"cmd+t"}))])]);
    }
    let calm = || one(w, polite(without(&t, &[], &HURRY))).filter(|q| !matches!(q, Quick::Search { .. }));
    // It gets a tab of its own anyway.
    let tab = || one(w, cut_end(&t, " in a new tab")?).filter(|q| matches!(q, Quick::Site { .. } | Quick::Search { .. }));
    if let Some(q) = tab().or_else(|| one(w, &t)).or_else(calm) {
        return Some(vec![q]);
    }
    let mut parts = vec![t];
    for by in [". ", "; ", " and then ", " and also ", " then ", " and "] {
        parts = parts.iter().flat_map(|p| parted(p, by)).collect();
    }
    if let [t] = parts.as_slice()
        && let Some(q) = go(t).or_else(|| new_one(t)).or_else(|| after_this(t)).or_else(|| if w.asked { None } else { turns(t).map(named_so).or_else(|| the_one(t)).or_else(|| deed(w, t)).or_else(|| moved(w, t)) })
    {
        return Some(vec![q]);
    }
    // "Play. Play." is said again because nothing happened yet.
    if !w.asked
        && let [t, more @ ..] = parts.as_slice()
        && more.iter().all(|p| p.eq_ignore_ascii_case(t))
        && let Some(q) = deed(w, t)
    {
        return Some(vec![q]);
    }
    let all = if (2..=4).contains(&parts.len()) { apiece(w, parts) } else { None };
    all.or_else(|| plan(w, said).map(|p| vec![Quick::Plan(p)]))
}

fn apiece(w: &World, parts: Vec<String>) -> Option<Vec<Quick>> {
    let mut w = w.clone();
    let mut all = Vec::new();
    for p in parts {
        // Only what does not depend on what is in front, which the step before it may change.
        let mut q = one(&w, &tidy(&p)).filter(|q| !matches!(q, Quick::Press(_) | Quick::Show(_) | Quick::Quit(_)) && !matches!(q, Quick::Tool(t, a) if !["volume", "filter", "clear_marks", "applescript", "open", "layout"].contains(t) && !(cfg!(windows) && ["close_site", "dark", "taskbar"].contains(&a["do"].as_str().unwrap_or("")))))?;
        if let Quick::Back(n) = &q
            && !all.is_empty()
        {
            q = Quick::App(n.clone());
        }
        w.host = match &q {
            Quick::Site { url, with: None } => Some(host(url).to_string()),
            _ => None,
        };
        // "Open Safari and go to…" means in Safari.
        if let (Some(Quick::App(b)), Quick::Site { with: x @ None, .. } | Quick::Search { with: x @ None, .. }) = (all.last(), &mut q)
            && BROWSERS.contains(&b.as_str())
        {
            *x = Some(b.clone());
            all.pop();
        }
        // The search opens that site by itself.
        if let (Some(Quick::Site { url: a, with: x }), Quick::Search { url: b, with: y, .. }) = (all.last(), &q)
            && host(a) == host(b)
            && x == y
        {
            all.pop();
        }
        all.push(q);
    }
    Some(all)
}

fn step(tool: &str, args: Value) -> Value {
    json!({ "tool": tool, "args": args })
}

// Something new in the app in front.
fn fresh(w: &World, said: &str) -> Option<Value> {
    let r = said.strip_prefix("open new ").or_else(|| first(said, &["make ", "create ", "start "]).map(|r| without(r, &["new ", "empty ", "blank "], &[]))).or_else(|| said.strip_prefix("new "))?;
    let front = w.front.as_str();
    let keys = match r {
        "note" if NOTES.contains(&front) => "cmd+n",
        "document" | "file" if WRITERS.contains(&front) => "cmd+n",
        "mail" | "email" | "message" if MAILERS.contains(&front) => "cmd+n",
        "tab" if BROWSERS.contains(&front) => "cmd+t",
        _ => return None,
    };
    Some(step("press_keys", json!({ "keys": keys })))
}

// One part of a plan. What it opens is in front from then on.
fn part(w: &mut World, t: &str) -> Option<Value> {
    let said = main_words(t);
    if let Some(s) = fresh(w, &said).or_else(|| window(w, &said).map(|a| step("window", a))) {
        return Some(s);
    }
    let q = one(w, t).or_else(|| go(t))?;
    // An inbox may be in another part of the app than the one that shows.
    if matches!(&q, Quick::Press(s) if s.name == "inbox") {
        return None;
    }
    Some(match q {
        Quick::App(n) => {
            w.front = mac::find_app_in(&w.apps, &n).map_or(n.clone(), |a| a.0.to_lowercase());
            w.host = None;
            step("open", json!({ "app": n }))
        }
        Quick::Quit(n) => step("quit_app", json!({ "app": n })),
        Quick::Folder(p) => {
            w.front = FOLDERS.into();
            step("open", json!({ "path": p }))
        }
        Quick::Site { url, with } | Quick::Search { url, with, .. } => {
            w.host = with.is_none().then(|| host(&url).to_string());
            step("open", json!({ "url": url, "with": with }))
        }
        Quick::Tool(tool @ ("volume" | "press_keys" | "scroll"), a) => step(tool, a),
        Quick::Press(s) if !s.right && s.clicks == 1 && s.place.is_none() => {
            let kind = s.kind.map_or(String::new(), |k| format!(" {k:?}").to_lowercase());
            step("click", json!({ "on": s.name + &kind }))
        }
        _ => return None,
    })
}

// Several things in one sentence, when every one of them is as clear as an order by itself. Text to type never is: "write by milk and eggs" is what the listeners made of "buy".
fn plan(w: &World, said: &str) -> Option<Vec<Value>> {
    const BY: [&str; 13] = [", and then ", ", but ", ", then ", ", and ", " and then ", " and also ", " but ", " then ", " and ", ". ", "; ", ", ", "! "];
    let mut w = w.clone();
    let (mut all, mut verb, mut parts): (Vec<Value>, &str, usize) = (Vec::new(), "", 0);
    // Whether what is opened next belongs in the browser that was opened before it.
    let mut within = false;
    let mut rest = said.trim().trim_end_matches(['.', '!', ',', ';']);
    while !rest.is_empty() {
        let low = rest.to_ascii_lowercase();
        let next = BY.iter().filter_map(|b| low.find(b).map(|i| (i, b.len()))).min_by_key(|(i, n)| (*i, std::cmp::Reverse(*n)));
        let (p, after) = next.map_or((rest, ""), |(i, n)| (&rest[..i], &rest[i + n..]));
        let t = polite(p);
        (rest, parts) = (after, parts + 1);
        // "Close Discord and Spotify"
        let again = |w: &mut World| (!verb.is_empty()).then(|| part(w, &format!("{verb}{t}"))).flatten().filter(|s| s["args"]["app"].is_string());
        let mut s = part(&mut w, t).or_else(|| again(&mut w))?;
        let is = |v: Option<&Value>, k: &str| v.is_some_and(|v| v["tool"] == "open" && v["args"][k].is_string());
        let browser = BROWSERS.contains(&w.front.as_str());
        if is(Some(&s), "url") {
            // A site opens in a tab of its own, and its browser along with it.
            let tab = all.pop_if(|l| l["args"]["keys"] == "cmd+t").is_some();
            if s["args"]["with"].is_null() && browser && (within || tab) {
                s["args"]["with"] = json!(w.front);
            }
            let site = |v: &Value| v["args"]["url"].as_str().map(|u| host(u).to_string());
            all.pop_if(|l| browser && is(Some(l), "app") || site(l).is_some() && site(l) == site(&s));
        }
        within = browser && (is(Some(&s), "app") || within);
        verb = if is(Some(&s), "app") { "open " } else if s["tool"] == "quit_app" { "close " } else { "" };
        all.push(s);
    }
    (parts > 1 && all.len() <= 12).then_some(all)
}

// What is left of a plan after what was done while they were still talking, or None when that is not clear.
pub fn left(mut plan: Vec<Value>, early: &[(Quick, String)]) -> Option<Vec<Value>> {
    for (q, r) in early {
        let next = plan.first().cloned().unwrap_or_default();
        let is = |k: &str, v: &str| next["args"][k].as_str().is_some_and(|x| x.eq_ignore_ascii_case(v));
        match q {
            Quick::App(n) if is("app", n) => drop(plan.remove(0)),
            Quick::App(n) if is("with", n) => {}
            Quick::Plan(p) if plan.starts_with(p) => drop(plan.drain(..p.len())),
            Quick::Press(_) if r.ends_with(EMPTY) && is("keys", "cmd+n") => drop(plan.remove(0)),
            Quick::Press(s) if next["tool"] == "click" && (is("on", &s.name) || s.name.split(" | ").any(|n| is("on", n))) => drop(plan.remove(0)),
            _ => return None,
        }
    }
    Some(plan)
}

fn parted(t: &str, by: &str) -> Vec<String> {
    let low = t.to_ascii_lowercase();
    let (mut from, mut all) = (0, Vec::new());
    while let Some(i) = low[from..].find(by) {
        all.push(t[from..from + i].to_string());
        from += i + by.len();
    }
    all.push(t[from..].to_string());
    all.retain(|p| !p.trim().is_empty());
    all
}

fn one(w: &World, t: &str) -> Option<Quick> {
    if let Some((tool, args)) = by_hand(w, t) {
        return Some(Quick::Tool(tool, args));
    }
    if let Some(r) = first(t, &["close ", "quit ", "exit "]) {
        return app(w, bare(r)).map(Quick::Quit).or_else(|| tabs(w, t));
    }
    if let Some(r) = first(t, &["go back to ", "get back to ", "return to ", "back to "]) {
        return target(w, r).and_then(|q| if let Quick::App(n) = q { Some(Quick::Back(n)) } else { None });
    }
    search(w, t).or_else(|| pictures(w, t)).or_else(|| press(t)).or_else(|| seek(t)).or_else(|| first(t, &["open ", "launch ", "start ", "switch to ", "go to ", "go on ", "pull up ", "bring up ", "take me to ", "head to ", "visit "]).and_then(|r| target(w, r)))
}

// "Close YouTube", when no app is called that and a browser shows it: every tab of that site.
fn tabs(w: &World, t: &str) -> Option<Quick> {
    let r = without(cut(t, "close ")?, &["all ", "both ", "of ", "the ", "my "], &[" tabs", " tab", " website", " site", " pages", " page"]).to_lowercase();
    let shows = |n: &str| w.pages.iter().find(|(_, title)| mac::words(title).iter().any(|x| x == n)).map(|(b, _)| (b.clone(), n.to_string()));
    let (browser, name) = Some(r.as_str()).filter(|n| n.len() > 3 && n.chars().all(char::is_alphanumeric)).and_then(|n| shows(n).or_else(|| shows(n.strip_suffix('s')?)))?;
    if cfg!(windows) {
        return Some(Quick::Tool("tabs", json!({ "do": "close_site", "app": browser, "to": name })));
    }
    // Asked of the address, so a page that only speaks of it stays open.
    let script = format!(
        r#"set n to 0
set AppleScript's text item delimiters to "/"
tell application "{browser}"
repeat with i from (count of windows) to 1 by -1
set l to URL of every tab of window i
repeat with j from (count of l) to 1 by -1
set u to (item j of l) as text
if u contains "://" and ("." & (text item 3 of u)) contains ".{name}." then
close tab j of window i
set n to n + 1
end if
end repeat
end repeat
end tell
if n is 0 then error "No tab of {name}"
return "Closed the tabs of {name}: " & n"#
    );
    Some(Quick::Tool("applescript", json!({ "script": script })))
}

// A calendar mostly has one button for "next week", and it just says Next.
fn turns(name: &str) -> Option<&'static str> {
    let (way, what) = name.split_once(' ')?;
    let way = ["next", "previous"].into_iter().find(|w| way.eq_ignore_ascii_case(w))?;
    ["day", "week", "month", "year"].contains(&what).then_some(way)
}

// "The week after this one."
fn after_this(t: &str) -> Option<Quick> {
    let t = without(t, &["go to ", "show me ", "show ", "the "], &[]).to_lowercase();
    let (what, way) = [(" after this one", "next"), (" after this", "next"), (" before this one", "previous"), (" before this", "previous")].iter().find_map(|(end, way)| Some((t.strip_suffix(end)?, *way)))?;
    let name = format!("{way} {what}");
    turns(&name).map(|_| named_so(&name))
}

// "Click on the one from the library", or "No, it was the one about the password".
fn the_one(t: &str) -> Option<Quick> {
    const PLAIN: [&str; 15] = ["the", "a", "an", "my", "me", "our", "your", "one", "uh", "um", "of", "in", "to", "for", "please"];
    const UNCLEAR: [&str; 24] = [
        "and", "or", "then", "not", "no", "but", "without", "except", "other", "another", "same", "first", "second", "third", "last", "this", "that", "these", "those", "it", "them", "him", "her", "is",
    ];
    let t = first(without(t, &["no ", "actually "], &[]), &["click on ", "click ", "press on ", "press ", "tap on ", "tap ", "open ", "go to ", "select ", "it was ", "it's ", "i mean ", "i meant "])?;
    let about = first(t, &["the one about ", "the one from ", "the one with ", "the one called ", "the one named ", "the one that says "])?;
    let all = mac::words(about);
    let has: Vec<String> = all.iter().filter(|w| !PLAIN.contains(&w.as_str())).cloned().collect();
    let clear = (1..=5).contains(&has.len()) && has.iter().any(|w| w.chars().count() > 2) && !has.iter().any(|w| UNCLEAR.contains(&w.as_str()));
    clear.then(|| Quick::Press(Sought { name: has.join(" "), kind: None, strict: false, right: false, clicks: 1, place: Some(Spot::Has(has)) }))
}

// "Pause", "like this video", "flag it": the button that does it, whatever else its name says.
fn deed(w: &World, t: &str) -> Option<Quick> {
    const ON: [&str; 12] = ["video", "song", "track", "post", "photo", "comment", "playlist", "episode", "short", "mail", "email", "message"];
    const DOES: [&[&str]; 15] = [
        &["dislike"], &["like"], &["unlike"], &["flag"], &["unflag"], &["archive"], &["pin"], &["unpin"], &["bookmark"], &["loop"], &["shuffle"], &["subscribe"], &["skip ad", "skip ads"], &["play", "resume"], &["pause", "stop playback"],
    ];
    const SYNC: &[&str] = &["sync", "get mail", "get new mail", "check mail", "check for new mail", "send and receive", "send receive"];
    let said = main_words(t);
    if MAILERS.contains(&w.front.as_str()) && ["refresh", "refresh inbox", "refresh mail", "refresh this", "sync", "sync mail", "check mail", "check for new mail", "check for new emails", "get new mail"].contains(&said.as_str()) {
        return Some(does(SYNC, ""));
    }
    let (verb, rest) = said.split_once(' ').unwrap_or((&said, ""));
    let what = rest.strip_prefix("this").or_else(|| rest.strip_prefix("that")).map_or(rest, str::trim_start);
    let (thing, it) = (ON.contains(&what), what == "it" || what.is_empty() && !rest.is_empty());
    let watching = BROWSERS.contains(&w.front.as_str()) && (rest.is_empty() || ["video", "it", "song"].contains(&what) || it);
    let verb = match verb {
        "pause" | "stop" if watching && (verb == "pause" || thing) => "pause",
        "play" | "resume" | "unpause" if watching && !it => "play",
        "skip" if ["ad", "ads"].contains(&what) => "skip ad",
        // "Like" and "like this" are mostly not about a button.
        "dislike" if rest.is_empty() || thing || it => verb,
        "like" | "unlike" if thing => verb,
        "subscribe" if ["to channel", "to this channel", "to them"].contains(&rest) => verb,
        "flag" | "unflag" | "archive" | "pin" | "unpin" | "bookmark" | "loop" | "shuffle" if thing || it => verb,
        _ => return None,
    };
    DOES.iter().find(|d| d[0] == verb).map(|d| does(d, if thing { what } else { "" }))
}

fn does(all: &'static [&'static str], what: &str) -> Quick {
    Quick::Press(Sought { name: all[0].into(), kind: None, strict: false, right: false, clicks: 1, place: Some(Spot::Does(all, what.into())) })
}

// "Change haircut to ten a.m.", when the calendar shows one event of that name.
fn moved(w: &World, t: &str) -> Option<Quick> {
    const NOT: [&str; 14] = ["it", "this", "that", "one", "ones", "event", "events", "them", "color", "view", "calendar", "name", "title", "everything"];
    if !CALENDARS.contains(&w.front.as_str()) {
        return None;
    }
    let (title, to) = split_last(first(t, &["move ", "change ", "reschedule ", "shift ", "put "])?, " to ")?;
    let title = without(title, &["the ", "my "], &[" event"]);
    let clear = (1..=5).contains(&mac::words(title).len()) && !mac::words(title).iter().any(|x| NOT.contains(&x.as_str()));
    Some(Quick::Event { title: title.into(), to: crate::later::point(to, crate::later::now()).filter(|_| clear)? })
}

// "Create a new event", and nothing more about it yet.
fn new_one(t: &str) -> Option<Quick> {
    if t.eq_ignore_ascii_case("new") {
        return Some(named_so("New | New chat"));
    }
    let r = without(first(t, &["make ", "create ", "add ", "start "])?, &["a ", "an ", "new "], &[]);
    NEW.iter().find(|(w, _)| w.trim_end().eq_ignore_ascii_case(r)).map(|(_, k)| empty(k))
}

// "Go to Timers" is a tab in the window in front when it is nothing that opens.
fn go(t: &str) -> Option<Quick> {
    let s = named(first(t, &["go to ", "switch to "])?, None)?;
    (s.name != "sleep" && site(&s.name).is_none()).then_some(Quick::Press(s))
}

// What an empty one is not yet sent, shared or bought by.
const NEW: [(&str, &str); 8] = [("mail ", "mail"), ("email ", "mail"), ("e-mail ", "mail"), ("card ", "card"), ("note ", "note"), ("task ", "task"), ("event ", "event"), ("document ", "document")];

fn empty(k: &str) -> Quick {
    named_so(&if k == "mail" { "New Mail | New Email | New Message | Compose".into() } else { format!("New {k} | Add a {k} | Add {k} | Create {k}") })
}

// Whether what it names is there, for an order that says it in other words.
pub fn there(steps: &[Quick]) -> bool {
    !matches!(steps, [Quick::Event { title, .. }] if !crate::list::once(title)) && !matches!(steps, [Quick::Press(s)] if s.name.contains(" | ") && crate::list::leads(&s.name).is_none() || matches!(s.place, Some(Spot::Has(_) | Spot::Does(..))) && !crate::list::has(s))
}

// A part of an order that only leads somewhere, in what the part before it opened, and what is said after it: "go to inbox", once more words follow, or "write a mail to…", which begins with an empty one.
pub fn leads<'a>(rest: &'a str, part: Option<&str>) -> Option<(Quick, &'a str)> {
    if let Some(r) = first(rest, &["write ", "compose ", "draft ", "make ", "start ", "create ", "add "]).map(|r| without(r, &["a ", "an ", "new "], &[]))
        && let Some((to, k)) = NEW.iter().find_map(|(w, k)| Some((first(r, &[w])?, *k)))
        // The AI puts that in the calendar in one step, and an empty one in front only made it fill that in.
        && k != "event"
    {
        return Some((empty(k), to));
    }
    let name = titled(without(first(part?, &["go to ", "switch to ", "open "])?, &["my ", "the "], &[]), None)?.name;
    // "A new tab" is no place to go to.
    if name == "new" {
        return None;
    }
    // "The school board" is mostly just called School there.
    let name = ["board", "page", "folder", "section", "channel", "list", "project"].iter().find_map(|k| name.strip_suffix(k)?.strip_suffix(' ')).map_or(name.clone(), |short| format!("{name} | {short}"));
    Some((named_so(&name), &rest[part?.len()..]))
}

fn named_so(name: &str) -> Quick {
    Quick::Press(Sought { name: name.into(), kind: None, strict: true, right: false, clicks: 1, place: None })
}

// What they said word for word for a field of that empty one. Anything less plain is for the AI.
pub fn address(t: &str) -> bool {
    !t.contains(char::is_whitespace) && t.ends_with(char::is_alphanumeric) && t.split_once('@').is_some_and(|(who, at)| !who.is_empty() && at.contains('.') && !at.contains('@'))
}

pub fn says(t: &str) -> Own {
    const NOT: [&str; 34] = [
        "and", "then", "that", "if", "but", "or", "because", "saying", "telling", "asking", "ask", "tell", "say", "when", "whether", "how", "why", "what", "who", "where", "please", "send", "it", "this", "these", "those", "them", "him", "her", "me", "us", "you", "not", "no",
    ];
    const TIMES: [&str; 10] = ["today", "tonight", "tomorrow", "on", "at", "by", "in", "to", "for", "with"];
    let t = t.trim().trim_end_matches(['.', '!']);
    let low = t.to_ascii_lowercase();
    let plain = |s: &str| {
        let w = words::list(s);
        (1..=5).contains(&w.len()) && !s.contains([',', '.', ';', ':', '?', '=', '|', '"']) && !w.iter().any(|w| NOT.contains(&w.as_str()) || w.contains("n't"))
    };
    let title = |s: &str| words::sentence_case(without(s, &["the ", "a ", "an "], &[]));
    if let Some(i) = low.rfind("mail to ") {
        let rest = &t[i + 8..];
        let (to, about) = low[i + 8..].find(" about ").map_or((rest, ""), |j| (&rest[..j], &rest[j + 7..]));
        let (one, next) = to.split_once(' ').unwrap_or((to, ""));
        let alone = next.is_empty() || first(next, &["that ", "saying ", "telling ", "asking "]).is_some();
        let to_one = address(one) && alone;
        let named = to_one && next.is_empty() || !to.contains('@') && plain(to);
        return [to_one.then(|| ("To", one.into())), (named && plain(about)).then(|| ("Subject", title(about)))].into_iter().flatten().collect();
    }
    let name = [" called ", " named ", " titled "].iter().find_map(|k| low.rfind(k).map(|i| (&low[..i], &t[i + k.len()..])));
    let card = name.filter(|(kind, name)| [" card", " task"].iter().any(|k| kind.ends_with(k)) && plain(name) && !words::list(name).iter().any(|w| TIMES.contains(&w.as_str())));
    card.map(|(_, name)| ("Title", title(name))).into_iter().collect()
}

pub fn via(q: &Quick) -> Option<Quick> {
    (*q == named_so("inbox") || matches!(q, Quick::Press(s) if s.name.starts_with("New Mail"))).then(|| named_so("mail"))
}

pub const EMPTY: &str = ", which opens an empty one";

pub fn lead(sh: &Shared, q: &Quick) -> Option<String> {
    let Quick::Press(s) = q else { return None };
    let (at, name) = crate::list::leads(&s.name)?;
    let name = one_line(&name, 60);
    let harmless = matches!(gate::action("click", &json!({ "on": name }), std::slice::from_ref(&name), &gate::Focus::default()), Ok(None));
    if !harmless {
        return None;
    }
    let r = if mcp::dry() { format!("Clicked \"{name}\"") } else { hand::press(sh, at, &name, false, 1).ok()? };
    lock(&sh.led).push((name, Instant::now()));
    Some(if s.name.starts_with("New ") { r + EMPTY } else { r })
}

// Scrolling, sound, music, a few keys and windows: only whole sentences that can mean one thing.
// The words that matter: "my address" and "the address" are one.
pub fn main_words(t: &str) -> String {
    mac::words(t).into_iter().filter(|x| !["the", "my", "a", "an"].contains(&x.as_str())).collect::<Vec<_>>().join(" ")
}

fn by_hand(w: &World, t: &str) -> Option<(&'static str, Value)> {
    let said = main_words(t);
    // At the end or before the last word: "up a bit", "a bit brighter".
    let share = |(word, n): &(&str, usize)| said.rsplit_once(word).filter(|(_, r)| r.is_empty() || r.starts_with(' ') && r.matches(' ').count() == 1).map(|(l, r)| (format!("{l}{r}"), *n));
    let (some, much) = [(" little bit", 0), (" bit", 0), (" little", 0), (" lot", 2)].iter().find_map(share).unwrap_or_else(|| (said.clone(), 1));
    let some = some.as_str();
    if let Some(a) = scroll_to(t) {
        return Some(("scroll", a));
    }
    let on = match some {
        "scroll" => Some(false),
        "down" | "further down" | "more down" => w.scrolled.map(|_| false),
        "up" | "further up" | "more up" => w.scrolled.map(|_| true),
        "more" | "some more" | "further" => w.scrolled,
        _ => None,
    };
    if let Some(up) = on.filter(|_| !w.asked) {
        let n = [2, 5, 15][much];
        return Some(("scroll", json!({ "down": if up { -n } else { n } })));
    }
    if let Some(r) = some.strip_prefix("scroll ") {
        let way: Vec<&str> = r.split(' ').filter(|x| !["more", "further", "some", "again", "this", "page"].contains(x)).collect();
        let n = [2, 5, 15][much];
        let to = match way[..] {
            ["down"] => json!({ "down": n }),
            ["up"] => json!({ "down": -n }),
            ["right"] => json!({ "right": n }),
            ["left"] => json!({ "right": -n }),
            _ => return keys(w, &said).map(|k| ("press_keys", json!({ "keys": k }))),
        };
        return Some(("scroll", to));
    }
    if let Some(x) = crate::extra::said(&said, |n| app(w, n)) {
        return Some(x);
    }
    let press = |k: String| ("press_keys", json!({ "keys": k }));
    if let Some(k) = sizes(some).filter(|_| BROWSERS.contains(&w.front.as_str())) {
        return Some(("press_keys", json!({ "keys": k, "times": much + 1 })));
    }
    sound(some, much)
        .map(|a| ("volume", a))
        .or_else(|| music(w, &said).map(|a| ("media", json!({ "action": a }))))
        .or_else(|| keys(w, &said).map(String::from).or_else(|| combo(t)).map(press))
        .or_else(|| holding(t))
        .or_else(|| window(w, &said).map(|a| ("window", a)))
        .or_else(|| screen(w, some, much))
        .or_else(|| crate::prefs::said(&said).map(|a| ("setting", a)))
        .or_else(|| own_card(&said))
        .or_else(|| lettering(t))
        .or_else(|| spotlit(&said))
        .or_else(|| layout(&said))
        .or_else(|| written(&said))
        .or_else(|| latest(&said).and_then(|(copies, what)| {
            let path = newest(what)?;
            Some(if copies { ("clipboard", json!({ "do": "copy_file", "path": path })) } else { ("open", json!({ "path": path })) })
        }))
}

// "Open my last download", "copy the newest screenshot": whether to copy it, and which of the two it is.
fn latest(said: &str) -> Option<(bool, &'static str)> {
    let (copies, r) = first(said, &["copy "]).map(|r| (true, r)).or_else(|| first(said, &["open ", "show me ", "show "]).map(|r| (false, r)))?;
    let new = ["last ", "latest ", "newest ", "most recent "].iter().find_map(|p| r.strip_prefix(p));
    Some((copies, match new.unwrap_or(r) {
        "download" | "downloaded file" | "file i downloaded" | "thing i downloaded" if new.is_some() => "download",
        "screenshot" | "screenshot i took" | "screenshot i made" if new.is_some() => "screenshot",
        "file i just downloaded" | "what i just downloaded" | "thing i just downloaded" => "download",
        "screenshot i just took" | "screenshot i just made" => "screenshot",
        _ => return None,
    }))
}

fn newest(what: &str) -> Option<PathBuf> {
    let (dir, shots) = if what == "screenshot" { (mac::screenshots(), true) } else { (mac::expand("~/Downloads"), false) };
    newest_in(&dir, shots && dir == home().join("Desktop"))
}

// On the desktop only what macOS names a screenshot is one.
fn newest_in(dir: &std::path::Path, named: bool) -> Option<PathBuf> {
    const HALF: [&str; 5] = ["crdownload", "download", "part", "partial", "opdownload"];
    let fits = |n: &str| !n.starts_with('.') && !n.rsplit_once('.').is_some_and(|(_, x)| HALF.contains(&x)) && (!named || n.starts_with("Screen"));
    let all = std::fs::read_dir(dir).ok()?.flatten().filter(|e| fits(&e.file_name().to_string_lossy()));
    all.filter_map(|e| Some((e.metadata().ok()?.created().ok()?, e.path()))).max().map(|x| x.1)
}

// Dims all but the window in front. "Focus mode" is macOS's own.
fn spotlit(said: &str) -> Option<(&'static str, Value)> {
    let on = match said {
        "focus on this window" | "focus on window" | "spotlight this window" | "dim everything except this window" | "dim everything but this window" | "dim everything around this window" | "dim everything else" | "dim background" | "dim other windows" => true,
        "stop focusing" | "stop focusing on this window" | "stop focusing on window" | "undim everything" | "undim background" | "stop dimming" | "stop dimming background" => false,
        _ => return None,
    };
    Some(("filter", json!({ "kind": "focus", "amount": if on { 62 } else { 0 } })))
}

// Where all windows are, under a name of the user's own. Without one it is the last that was used.
fn layout(said: &str) -> Option<(&'static str, Value)> {
    let called = |name: &str| ["window", "windows", "last", "this", "old", "saved"].contains(&name).then(String::new).unwrap_or_else(|| name.to_string());
    let a = |what: &str, name: &str| Some(("layout", json!({ "do": what, "name": called(name) })));
    match said {
        "remember where windows are" | "remember window positions" | "remember windows" | "save windows" | "save layout" | "save this layout" | "save window layout" | "save window positions" | "remember this layout" => return a("save", "last"),
        "put windows back" | "put all windows back" | "put windows back how they were" | "put windows back where they were" | "put all windows back where they were" | "restore windows" | "restore all windows" | "restore layout" | "bring back layout" | "restore window positions" => return a("restore", "last"),
        "what layouts do i have" | "show layouts" | "list layouts" => return Some(("layout", json!({ "do": "list" }))),
        _ => {}
    }
    let fits = |n: &&str| !n.is_empty() && n.split(' ').count() <= 4;
    if let Some(name) = first(said, &["save this layout as ", "save layout as ", "save window layout as ", "save windows as ", "remember this layout as ", "remember windows as ", "save this window layout as ", "save this as layout "]) {
        return Some(name.strip_suffix(" layout").unwrap_or(name)).filter(fits).and_then(|n| a("save", n));
    }
    if let Some(name) = first(said, &["forget ", "delete ", "remove "]).and_then(|r| cut_end(r, " layout")).filter(fits).filter(|n| *n != "this") {
        return a("forget", name);
    }
    // "Open the page layout" is a tab in many apps.
    let name = first(said, &["bring back ", "restore ", "switch to ", "go back to ", "load ", "use "]).and_then(|r| cut_end(r, " layout")).filter(fits)?;
    (name != "page").then(|| a("restore", name))?
}

// Text that Dive types, copies or keeps by itself.
fn written(said: &str) -> Option<(&'static str, Value)> {
    let clip = |a: Value| Some(("clipboard", a));
    match said {
        "start dictating" | "start dictation" | "take dictation" | "dictation mode" | "turn on dictation" | "turn dictation on" | "dictate" | "let me dictate" | "type what i say" | "type everything i say" | "type exactly what i say" | "write what i say" | "write everything i say" | "write down what i say" | "write down everything i say" => return Some(("dictate", json!({ "on": true }))),
        "stop dictating" | "stop dictation" | "turn off dictation" | "turn dictation off" => return Some(("dictate", json!({ "on": false }))),
        "what did i copy" | "what have i copied" | "what have i copied today" | "show me what i copied" | "show what i copied" | "show clipboard" | "show clipboard history" | "show me clipboard" | "show me clipboard history" | "open clipboard history" | "what s on clipboard" | "what is on clipboard" | "clipboard history" => return clip(json!({ "do": "list" })),
        "remember what i copy" | "remember everything i copy" | "keep what i copy" => return clip(json!({ "do": "remember", "on": true })),
        "stop remembering what i copy" | "forget what i copied" | "forget everything i copied" | "clear clipboard history" => return clip(json!({ "do": "remember", "on": false })),
        "copy text on screen" | "copy all text on screen" | "copy text from screen" | "copy text off screen" | "copy text in this window" | "copy all text in this window" | "copy text from this window" | "copy text in window" | "copy text in this picture" | "copy text from this picture" | "copy text in this image" | "copy text from this image" | "copy text in this video" | "copy text from this video" => return clip(json!({ "do": "copy_screen" })),
        _ => {}
    }
    if ["what do you know about me", "what do you remember about me", "show me what you know about me", "show what you know about me", "show me what you remember about me"].contains(&said) {
        return Some(("remember", json!({ "list": true })));
    }
    if let Some(name) = first(said, &["save this text as ", "remember this text as ", "save selected text as ", "save selection as "]) {
        return clip(json!({ "do": "save", "name": name }));
    }
    if let Some(name) = first(said, &["save what i copied as ", "remember what i copied as "]) {
        return clip(json!({ "do": "save", "name": name, "copied": true }));
    }
    if ["what texts did i save", "show saved texts", "show texts i saved", "list saved texts"].contains(&said) {
        return clip(json!({ "do": "saved" }));
    }
    if let Some(name) = first(said, &["paste ", "insert ", "type ", "put in "]).filter(|n| crate::scribe::saved(n).is_some()) {
        return clip(json!({ "do": "paste", "name": name }));
    }
    // "Paste the second to last thing I copied", "paste number three".
    let r = said.strip_prefix("paste ")?;
    let nth = |x: &str| [("last", 1), ("previous", 2), ("second last", 2), ("second to last", 2), ("one before", 2), ("third last", 3), ("third to last", 3)].iter().find(|n| n.0 == x).map(|n| n.1);
    let thing = [" thing i copied", " one i copied", " text i copied", " thing", " item", " copy"].iter().find_map(|e| r.strip_suffix(e)).and_then(nth);
    let n = match r {
        "last thing copied" => Some(1),
        "what i copied before that" | "what i copied before" | "what i copied earlier" | "thing i copied before that" | "one before that" | "thing before that" | "one before" => Some(2),
        _ => thing.or_else(|| r.strip_prefix("number ").and_then(words::number).filter(|n| (1..=30).contains(n)).map(|n| n as i64)),
    }?;
    clip(json!({ "do": "paste", "n": n }))
}

fn sound(said: &str, much: usize) -> Option<Value> {
    let v = said.replace("sound", "volume");
    // "For my MacBook": it is the only one there is.
    let own = |m: &str| {
        let r = v.strip_suffix(m)?.trim_end();
        let r = r.strip_suffix(" this").unwrap_or(r);
        [" on", " for", " of", " from", " in"].iter().find_map(|p| r.strip_suffix(p)).map(String::from)
    };
    let v = ["mac", "macbook", "mac book", "laptop", "computer", crate::here::PC.to_lowercase().as_str()].into_iter().find_map(own).unwrap_or(v);
    for (word, on) in [("unmute", false), ("mute", true)] {
        if v.strip_prefix(word).is_some_and(|r| ["", " volume", " mac", " computer"].contains(&r) || cfg!(windows) && r == " pc") {
            return Some(json!({ "mute": on }));
        }
    }
    let n = [5, 10, 25][much];
    match v.as_str() {
        "volume up" | "turn volume up" | "turn up volume" | "raise volume" | "increase volume" | "louder" | "make it louder" => return Some(json!({ "by": n })),
        "volume down" | "turn volume down" | "turn down volume" | "lower volume" | "decrease volume" | "quieter" | "make it quieter" => return Some(json!({ "by": -n })),
        _ => {}
    }
    let r = v.strip_suffix(" percent").unwrap_or(&v);
    let r = ["set ", "turn ", "put ", "change "].iter().find_map(|p| r.strip_prefix(p)).unwrap_or(r).strip_prefix("volume ")?;
    let (way, n) = r.rsplit_once(' ').unwrap_or(("to", r));
    let n = n.parse::<i64>().ok().filter(|n| (0..=100).contains(n))?;
    Some(match way {
        "to" | "at" | "up to" | "down to" => json!({ "level": n }),
        "up by" => json!({ "by": n }),
        "down by" => json!({ "by": -n }),
        _ => return None,
    })
}

fn music(w: &World, said: &str) -> Option<&'static str> {
    let watching = BROWSERS.contains(&w.front.as_str());
    Some(match said.strip_suffix(" track").map(|s| format!("{s} song")).as_deref().unwrap_or(said) {
        "next song" | "play next song" | "skip song" | "skip this song" | "skip to next song" => "next",
        "previous song" | "play previous song" => "previous",
        "play music" | "resume music" | "unpause music" => "play",
        "pause music" | "stop music" | "pause song" | "pause this song" | "stop this song" => "pause",
        // On a page these are more likely about a video.
        "play" if !watching => "play",
        "pause" if !watching => "pause",
        _ => return None,
    })
}

fn keys(w: &World, said: &str) -> Option<&'static str> {
    let browses = BROWSERS.contains(&w.front.as_str());
    let turns = browses || w.front == FOLDERS;
    let tabs = turns || TERMINALS.contains(&w.front.as_str());
    let (keys, here) = match said {
        "new tab" | "open new tab" => ("cmd+t", tabs),
        "close tab" | "close this tab" | "close new tab" | "close current tab" => ("cmd+w", tabs),
        "close page" | "close this page" | "close website" | "close this website" | "close this site" => ("cmd+w", browses),
        "next tab" | "go to next tab" | "switch to next tab" => ("ctrl+tab", tabs),
        "previous tab" | "go to previous tab" | "switch to previous tab" => ("ctrl+shift+tab", tabs),
        "new window" | "open new window" => ("cmd+n", tabs),
        "reopen tab" | "reopen closed tab" | "reopen last tab" | "reopen last closed tab" | "open last closed tab" => ("cmd+shift+t", browses),
        "back" | "go back" | "go back page" | "go back one page" | "go back to previous page" | "previous page" => ("cmd+[", turns),
        "forward" | "go forward" | "go forward page" | "go forward one page" => ("cmd+]", turns),
        "reload" | "refresh" | "reload page" | "refresh page" | "reload this page" | "refresh this page" => ("cmd+r", browses),
        "scroll to top" | "scroll to top of page" | "go to top" | "go to top of page" | "back to top" | "scroll up all way" | "scroll all way up" | "scroll all way to top" | "scroll up to top" | "go up all way" | "go all way up" | "go all way to top" | "all way up" | "all way to top" => ("cmd+up", browses),
        "scroll to bottom" | "scroll to bottom of page" | "go to bottom" | "go to bottom of page" | "scroll down all way" | "scroll all way down" | "scroll all way to bottom" | "scroll down to bottom" | "go down all way" | "go all way down" | "go all way to bottom" | "all way down" | "all way to bottom" => ("cmd+down", browses),
        "zoom in" => ("cmd+=", browses),
        "zoom out" => ("cmd+-", browses),
        "reset zoom" | "actual size" => ("cmd+0", browses),
        // "Copy that" may be about what Dive just said, and "undo that" about what it just did.
        "copy" | "copy this" | "copy this text" | "copy selection" | "copy selected text" => ("cmd+c", true),
        "cut this" | "cut this text" | "cut selection" | "cut selected text" => ("cmd+x", true),
        "paste" | "paste it" | "paste here" | "paste it here" => ("cmd+v", true),
        "select all" | "select everything" | "select all text" => ("cmd+a", true),
        "undo" => ("cmd+z", true),
        "redo" => ("cmd+shift+z", true),
        // A browser would save the page as a file.
        "save" | "save file" | "save this file" | "save document" | "save this document" => ("cmd+s", !browses),
        "take screenshot" | "take screenshot of screen" => ("cmd+shift+3", true),
        "lock screen" | "lock mac" | "lock computer" => ("ctrl+cmd+q", true),
        "lock pc" if cfg!(windows) => ("ctrl+cmd+q", true),
        _ => return None,
    };
    // There the plain ones belong to what runs in it.
    let keys = match keys {
        "cmd+t" | "cmd+w" | "cmd+n" if cfg!(windows) && TERMINALS.contains(&w.front.as_str()) => ["ctrl+shift+t", "ctrl+shift+w", "ctrl+shift+n"][["cmd+t", "cmd+w", "cmd+n"].iter().position(|k| *k == keys)?],
        _ => keys,
    };
    here.then_some(keys)
}

// "Press enter" or "hit command shift T". "Press delete" may as well be about a button.
fn combo(t: &str) -> Option<String> {
    const ALONE: [&str; 8] = ["return", "escape", "space", "tab", "up", "down", "left", "right"];
    let all: Vec<String> = mac::words(first(t, &["press ", "hit "])?).into_iter().filter(|w| !["the", "key", "keys", "arrow"].contains(&w.as_str())).collect();
    let (last, held) = all.split_last()?;
    let held: Vec<&str> = held
        .iter()
        .map(|m| match m.as_str() {
            "command" | "cmd" => Some("cmd"),
            "control" | "ctrl" => Some("ctrl"),
            "option" | "alt" => Some("opt"),
            "shift" => Some("shift"),
            "windows" | "win" if cfg!(windows) => Some("win"),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let key = match last.as_str() {
        "enter" => "return",
        "esc" => "escape",
        "spacebar" => "space",
        k => k,
    };
    let keys = held.iter().chain([&key]).copied().collect::<Vec<_>>().join("+");
    mac::key_combo(&keys).ok().filter(|_| !held.is_empty() || ALONE.contains(&key)).map(|_| keys)
}

// "Hold W for three seconds", as in a game.
fn holding(t: &str) -> Option<(&'static str, Value)> {
    let (keys, long) = split_last(first(t, &["hold down ", "press and hold ", "hold "])?, " for ")?;
    let long = mac::words(long);
    let [n, unit] = long.as_slice() else { return None };
    let secs = words::number(n).filter(|n| (1..=30).contains(n) && unit.starts_with("second"))?;
    let keys: Vec<String> = mac::words(keys).into_iter().filter(|w| !["the", "key", "keys", "arrow", "bar", "and", "down"].contains(&w.as_str())).collect();
    let fits = (1..=3).contains(&keys.len()) && keys.iter().all(|k| mac::key_combo(k).is_ok() || ["shift", "option", "control", "command"].contains(&k.as_str()));
    fits.then(|| ("press_keys", json!({ "keys": keys.join("+"), "seconds": secs })))
}

// "Scroll down until you see the word comments". What is only described, like a red car, the AI has to look for.
fn scroll_to(t: &str) -> Option<Value> {
    let (r, down) = first(t, &["scroll down ", "scroll "]).map(|r| (r, 1)).filter(|(r, _)| !r.starts_with("up ")).or_else(|| cut(t, "scroll up ").map(|r| (r, -1)))?;
    let what = first(r, &["until you see the word ", "until you see the words ", "until it says ", "until you see \"", "to where it says ", "to the word ", "to the words ", "till you see the word ", "till it says "])?;
    let what = what.trim_matches(['"', '“', '”', '\'', ' ']);
    (!what.is_empty() && what.split(' ').count() <= 6).then(|| json!({ "to": what, "down": down }))
}

// Which way something goes, if that is all that is said: "turn on dark mode", "dark mode off".
fn switched(said: &str, what: &str) -> Option<bool> {
    let (before, after) = said.split_once(what)?;
    match format!("{} {}", before.trim(), after.trim()).trim() {
        "" | "on" | "turn on" | "switch on" | "switch to" | "go to" | "enable" | "use" => Some(true),
        "off" | "turn off" | "switch off" | "disable" => Some(false),
        _ => None,
    }
}

// How the whole screen looks. Nothing in it is really changed.
fn screen(w: &World, said: &str, much: usize) -> Option<(&'static str, Value)> {
    let system = |what: String| Some(("applescript", json!({ "script": format!("tell application \"System Events\" to tell {what}") })));
    let desk = |what: &str, on: bool| Some(("desk", json!({ "do": what, "on": on })));
    if let Some(dark) = switched(said, "dark mode").or_else(|| switched(said, "light mode").map(|on| !on)) {
        if cfg!(windows) {
            return desk("dark", dark);
        }
        return system(format!("appearance preferences to set dark mode to {dark}"));
    }
    let filter = |kind: &str| Some(("filter", json!({ "kind": kind, "amount": ([30, 50, 75][much]) })));
    match said {
        "invert screen" | "invert colors" | "invert screen colors" | "invert colors of screen" | "invert colors on screen" => Some(("filter", json!({ "kind": "invert" }))),
        "dim screen" | "darken screen" | "make screen darker" | "make screen dimmer" => filter("dim"),
        "brighten screen" | "make screen brighter" | "make screen lighter" => filter("brighten"),
        "make screen warmer" => Some(("filter", json!({ "kind": "tint", "color": "orange", "amount": ([15, 30, 50][much]) }))),
        // In a terminal that is about its text.
        "clear screen" if TERMINALS.contains(&w.front.as_str()) => None,
        "clear screen" | "clear drawings" | "clear all drawings" | "remove drawings" | "remove all drawings" | "reset screen" | "reset colors" | "make screen normal" | "make screen normal again" | "make colors normal again" | "put screen back to normal" | "screen back to normal" => Some(("clear_marks", json!({}))),
        "hide dock" | "hide taskbar" if cfg!(windows) => desk("taskbar", false),
        "show dock" | "show taskbar" | "unhide taskbar" | "bring back taskbar" | "bring taskbar back" if cfg!(windows) => desk("taskbar", true),
        "hide dock" => system("dock preferences to set autohide to true".into()),
        "show dock" | "unhide dock" | "bring back dock" | "bring dock back" => system("dock preferences to set autohide to false".into()),
        _ => {
            let color = ["make ", "turn ", "tint ", "color "].iter().find_map(|p| said.strip_prefix(p))?.strip_prefix("screen ")?;
            let Some(Paint::One(c)) = ink::color(color) else { return None };
            // Black, white and gray are no tint.
            let strong = c.iter().fold(0.0f64, |m, v| m.max(*v)) - c.iter().fold(255.0f64, |m, v| m.min(*v)) > 60.0;
            strong.then(|| ("filter", json!({ "kind": "tint", "color": color })))
        }
    }
}

// "Make the text on this page bigger".
fn sizes(said: &str) -> Option<&'static str> {
    let r = first(said, &["make "])?;
    let (what, keys) = cut_end(r, " bigger").or_else(|| cut_end(r, " larger")).map(|x| (x, "cmd+=")).or_else(|| cut_end(r, " smaller").map(|x| (x, "cmd+-")))?;
    ["text on page", "text on this page", "page", "this page", "website", "this website", "letters on page", "letters on this page"].contains(&what).then_some(keys)
}

// "Turn your little bubble green": Dive's own card, with letters that can be read on it.
fn own_card(said: &str) -> Option<(&'static str, Value)> {
    let r = first(said, &["make your ", "turn your ", "color your ", "change your ", "set your ", "paint your "])?;
    let all: Vec<&str> = r.split(' ').collect();
    let at = all.iter().position(|x| ["card", "bubble"].contains(x)).filter(|i| *i <= 2)?;
    let mut rest = &all[at + 1..];
    while let [x, r @ ..] = rest
        && ["thing", "thingy", "case", "color", "to", "into", "back", "all"].contains(x)
    {
        rest = r;
    }
    let to = rest.join(" ");
    if ["normal", "normal again", "white again", "default"].contains(&to.as_str()) {
        return Some(("style", json!({ "background": "default", "text": "default" })));
    }
    let text = match ink::color(&to)? {
        ink::Paint::One([r, g, b]) if 0.299 * r + 0.587 * g + 0.114 * b < 140.0 => "white",
        _ => "black",
    };
    Some(("style", json!({ "background": to.replace(' ', ""), "text": text })))
}

// Words on the screen that get another color, go away or say something else, and words put on it.
fn lettering(t: &str) -> Option<(&'static str, Value)> {
    let bare = |x: &str| Some(x.trim_matches(['"', '“', '”', '\'', ' ']).to_string()).filter(|x| !x.is_empty() && x.split(' ').count() <= 6);
    let named = |verbs: &[&str]| first(t, verbs).and_then(|r| first(r, &["the word ", "the words "]));
    let recolor = |find: &str, how: &str, color: &str| Some(("recolor", json!({ "changes": [{ "find": bare(find)?, how: color.to_lowercase() }] })));
    let remove = |find: &str| Some(("remove", json!({ "things": [{ "find": bare(find)? }] })));
    let replace = |find: &str, with: &str| Some(("replace_text", json!({ "changes": [{ "find": bare(find)?, "with": bare(with)? }] })));
    let is_color = |c: &str| ink::color(c).is_some();
    if let Some(r) = named(&["remove ", "hide ", "take away ", "get rid of "]) {
        return remove(r);
    }
    if let Some(r) = named(&["highlight "]) {
        let (what, color) = split_last(r, " in ").filter(|(_, c)| is_color(c)).unwrap_or((r, "yellow"));
        return recolor(what, "background", color);
    }
    if let Some(r) = named(&["change ", "replace "]) {
        let (what, to) = split_last(r, " to ").or_else(|| split_last(r, " with "))?;
        return if is_color(to) { recolor(what, "color", to) } else { replace(what, to) };
    }
    if let Some(r) = named(&["make ", "turn ", "color ", "paint "]) {
        if let Some((what, with)) = split_last(r, " say ") {
            return replace(what, with);
        }
        if let Some(what) = [" disappear", " go away", " invisible"].iter().find_map(|e| cut_end(r, e)) {
            return remove(what);
        }
        // "Dark blue" before "blue".
        return r.match_indices(' ').rev().take(2).collect::<Vec<_>>().into_iter().rev().find(|(i, _)| is_color(&r[*i..])).and_then(|(i, _)| recolor(&r[..i], "color", r[i..].trim()));
    }
    // "Write a poem on my screen" asks for more than those words.
    const MORE: [&str; 20] = ["a", "an", "the", "my", "your", "his", "her", "our", "some", "something", "this", "that", "it", "down", "me", "what", "how", "about", "in", "out"];
    let what = [" on my screen", " on the screen"].iter().find_map(|e| cut_end(t, e)).and_then(|r| cut(r, "write ")).and_then(bare)?;
    let plain = mac::words(&what).first().is_some_and(|f| !MORE.contains(&f.as_str())) && what.split(' ').count() <= 4;
    plain.then(|| ("draw", json!({ "name": "words", "svg": banner(&what) })))
}

// Big and in the middle, with an outline so it shows on anything.
fn banner(text: &str) -> String {
    let (w, h) = mac::shot();
    let size = (f64::from(w) * 1.3 / text.chars().count() as f64).min(150.0);
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    format!("<text x='{}' y='{}' font-size='{size:.0}' font-weight='700' text-anchor='middle' fill='black' stroke='white' stroke-width='{:.0}' paint-order='stroke'>{text}</text>", w / 2, h / 2, size / 10.0)
}

fn window(w: &World, said: &str) -> Option<Value> {
    let whose = |what: &str| match what {
        "window" | "this window" => Some(json!({})),
        what => app(w, what.strip_suffix(" window").unwrap_or(what)).map(|n| json!({ "app": n })),
    };
    let doing = |what: &str, to: &str| {
        let mut a = whose(what)?;
        a["do"] = json!(to);
        Some(a)
    };
    let everything = |to: &str| Some(json!({ "app": "*", "do": to }));
    match said {
        "hide everything" | "hide all windows" | "hide all apps" | "show desktop" | "show me desktop" => return everything("hide"),
        "unhide everything" | "show all windows" | "bring everything back" | "bring back everything" | "bring all windows back" | "bring back all windows" => return everything("show"),
        "minimize everything" | "minimize all windows" => return everything("minimize"),
        _ => {}
    }
    if let Some(what) = said.strip_prefix("hide ") {
        return doing(what, "hide");
    }
    if let Some(what) = said.strip_prefix("close ").filter(|x| *x == "window" || x.ends_with(" window")) {
        return doing(what, "close");
    }
    if ["fill screen", "maximize"].contains(&said) {
        return doing("window", "fill");
    }
    // In a browser it may be about the video.
    if ["full screen", "fullscreen", "go full screen", "make it full screen", "make this full screen"].contains(&said) && !BROWSERS.contains(&w.front.as_str()) {
        return doing("window", "fullscreen");
    }
    if let Some(what) = said.strip_prefix("maximize ") {
        return doing(what, "fill");
    }
    if let Some(what) = ["minimize ", "minimise "].iter().find_map(|p| said.strip_prefix(p)) {
        return doing(what, "minimize");
    }
    if let Some(what) = said.strip_prefix("center ") {
        return doing(what, "center");
    }
    if let Some(r) = said.strip_prefix("make ") {
        let (what, to) = [(" fill screen", "fill"), (" fill whole screen", "fill"), (" full screen", "fullscreen"), (" fullscreen", "fullscreen")].iter().find_map(|(end, to)| r.strip_suffix(end).map(|w| (w, *to)))?;
        return doing(what, to);
    }
    let r = ["put ", "move ", "snap ", "place "].iter().find_map(|p| said.strip_prefix(p))?;
    let r = r.strip_suffix(" of screen").unwrap_or(r);
    let r = r.strip_suffix(" corner").unwrap_or(r);
    for (end, to) in [("top left", "top_left"), ("top right", "top_right"), ("bottom left", "bottom_left"), ("bottom right", "bottom_right")] {
        if let Some(what) = r.strip_suffix(end).and_then(|r| [" to ", " in ", " on ", " at "].iter().find_map(|by| r.strip_suffix(by))) {
            return doing(what, to);
        }
    }
    let half = r.strip_suffix(" half");
    let r = half.or_else(|| r.strip_suffix(" side")).unwrap_or(r);
    let (what, to) = [" to ", " on ", " in ", " at "].iter().find_map(|by| r.rsplit_once(by))?;
    match to {
        "left" | "right" => doing(what, to),
        "top" | "bottom" if half.is_some() => doing(what, to),
        "center" | "middle" if half.is_none() => doing(what, "center"),
        _ => None,
    }
}

fn bare(t: &str) -> &str {
    without(t, &["up ", "the ", "my "], &[" app"])
}

pub fn app(w: &World, name: &str) -> Option<String> {
    if name.is_empty() || name.split_whitespace().count() > 4 {
        return None;
    }
    let exact = w.apps.iter().any(|(n, _)| mac::norm(n) == mac::norm(name)) || mac::find_app_in(&w.apps, name).is_some_and(|(n, _)| {
        let there = mac::words(&n);
        mac::words(name).iter().all(|x| there.contains(x))
    });
    exact.then(|| name.to_lowercase())
}

// "… in Safari": the browser that was named, and the rest.
fn with_browser<'a>(w: &World, t: &'a str) -> (&'a str, Option<String>) {
    let hit = [" in ", " on ", " with ", " using "].iter().find_map(|by| {
        let (head, name) = split_last(t, by)?;
        let name = bare(name);
        if name == "browser" {
            return w.browser.clone().map(|b| (head, Some(b)));
        }
        (BROWSERS.contains(&name.to_lowercase().as_str()) && app(w, name).is_some()).then(|| (head, Some(name.to_lowercase())))
    });
    hit.unwrap_or((t, None))
}

fn target(w: &World, t: &str) -> Option<Quick> {
    if let Some(name) = cut_end(t, " menu") {
        return named(name, Some(What::Menu)).map(Quick::Press);
    }
    let (t, with) = with_browser(w, t);
    let spoken = bare(t).to_lowercase();
    let name = without(&spoken, &[], &[" website", " site", " homepage", " home page"]);
    let page = name.len() < spoken.len();
    let name = name.replace(" dot ", ".");
    if name.is_empty() || name.split_whitespace().count() > 5 {
        return None;
    }
    let known = w.apps.iter().any(|(n, _)| mac::norm(n) == mac::norm(&name));
    if known && !page && with.is_none() {
        return Some(Quick::App(name));
    }
    if ["browser", "web browser"].contains(&name.as_str()) && with.is_none() {
        return w.browser.clone().map(Quick::App);
    }
    if !name.contains(' ') && name.contains('.') {
        return web::address(&name).map(|url| Quick::Site { url, with });
    }
    if let Some(s) = site(&name).filter(|s| w.web_is_plain(title(s))) {
        return Some(Quick::Site { url: s.1.to_string(), with });
    }
    if with.is_some() || page {
        return None;
    }
    let pane = [" settings", " setting", " preferences"].iter().find_map(|e| cut_end(&name, e)).or_else(|| first(&name, &["settings for ", "preferences for "]).map(bare));
    if let Some(p) = pane.and_then(mac::pane) {
        return Some(Quick::Settings(p));
    }
    // "The desktop" is not the first app with that word in its name.
    let app = || if name == "desktop" { None } else { app(w, &name) };
    folder(w, &name).map(Quick::Folder).or_else(|| app().or_else(|| sounds_like(w, &name)).map(Quick::App))
}

// One word that is a whole order, and does no harm if more follows: "up", "mute", "refresh", "pause". "Play" often goes on with what to play.
pub fn brief(w: &World, said: &str) -> bool {
    match steps(w, said).as_deref() {
        Some([Quick::Tool("scroll" | "volume", _)]) => true,
        Some([Quick::Tool("press_keys", a)]) => a["keys"] == "cmd+r",
        Some([Quick::Press(s)]) => matches!(s.place, Some(Spot::Does(..))) && s.name != "play" && crate::list::has(s),
        _ => false,
    }
}

// "Play" may go on with what to play, but not when there is something to play and they stay silent.
pub fn complete(w: &World, said: &str) -> bool {
    matches!(steps(w, said).as_deref(), Some([Quick::Press(s)]) if matches!(s.place, Some(Spot::Does(..))) && crate::list::has(s))
}

// "Open Disc…" opens Disk Utility by a part of its name, while Discord begins the same.
pub fn half(w: &World, said: &str) -> bool {
    let other = |last: &str| {
        let begin: String = last.chars().take(3).collect();
        w.apps.iter().flat_map(|(a, _)| mac::words(a)).any(|x| x != last && x.starts_with(&begin))
    };
    let whole = |n: &str| w.apps.iter().any(|(a, _)| mac::norm(a) == mac::norm(n));
    let cut = |n: &str| !whole(n) && mac::words(n).last().is_some_and(|l| other(l));
    steps(w, said).is_some_and(|all| {
        all.iter().any(|q| match q {
            Quick::App(n) | Quick::Back(n) => cut(n),
            Quick::Plan(p) => p.iter().any(|s| s["args"]["app"].as_str().is_some_and(cut)),
            _ => false,
        })
    })
}

// "Open comment" is the app Comet, when that is the only one it sounds like.
fn sounds_like(w: &World, name: &str) -> Option<String> {
    let said: Vec<char> = name.chars().collect();
    if said.len() < 4 || !said.iter().all(|c| c.is_alphabetic()) {
        return None;
    }
    let near = |n: &str| {
        let n: Vec<char> = n.to_lowercase().chars().collect();
        let d = words::apart_by(&said, &n);
        (n.first() == said.first() && d <= 2 && d * 3 <= said.len()).then_some(d)
    };
    let mut all: Vec<(usize, &str)> = w.apps.iter().filter_map(|(n, _)| Some((near(n)?, n.as_str()))).collect();
    all.sort_unstable();
    all.dedup();
    let best = all.first()?;
    (all.iter().filter(|a| a.0 == best.0).count() == 1).then(|| best.1.to_lowercase())
}

fn folder(w: &World, name: &str) -> Option<PathBuf> {
    let (n, said) = match cut_end(name, " folder").or_else(|| cut_end(name, " directory")) {
        Some(n) => (n, true),
        None => (name, false),
    };
    let known = match n {
        "trash" | "bin" | "trash can" | "recycle bin" if cfg!(windows) => return Some("shell:RecycleBinFolder".into()),
        "applications" | "apps" if said && cfg!(windows) => return Some("shell:AppsFolder".into()),
        "videos" if cfg!(windows) => "Videos",
        "downloads" | "download" => "Downloads",
        "documents" => "Documents",
        "pictures" => "Pictures",
        "movies" => "Movies",
        "trash" | "bin" | "trash can" => ".Trash",
        // Without "folder" these mean something else as well.
        "desktop" if said => "Desktop",
        "music" if said => "Music",
        "home" | "user" if said => "",
        "applications" | "apps" if said => return Some("/Applications".into()),
        _ => {
            let mut hits = w.folders.iter().filter(|p| said && p.file_name().is_some_and(|f| mac::norm(&f.to_string_lossy()) == mac::norm(n)));
            return hits.next().filter(|_| hits.next().is_none()).cloned();
        }
    };
    Some(if cfg!(windows) { mac::expand(&format!("~/{known}")) } else { home().join(known) })
}

fn search(w: &World, t: &str) -> Option<Quick> {
    let (t, with) = with_browser(w, t);
    let plain = |x: &str| THE_WEB.contains(&x.to_lowercase().as_str());
    // "Search YouTube for cats".
    let inside = first(t, &["search on ", "search in ", "search ", "look on "]).and_then(|r| {
        let i = r.to_ascii_lowercase().find(" for ")?;
        let on = bare(&r[..i]);
        (site(on).is_some() || plain(on) || plain(&r[..i])).then(|| (r[i + 5..].trim(), site(on), true))
    });
    let asked = |rest: &'static [&'static str], must: bool| {
        let r = first(t, rest)?;
        let tail = split_last(r, " on ").filter(|(_, on)| site(bare(on)).is_some() || plain(on) || plain(bare(on)));
        match tail {
            Some((what, on)) => Some((what, site(bare(on)), true)),
            None => match cut_end(r, " online") {
                Some(what) => Some((what, None, true)),
                None => (!must).then_some((r, None, false)),
            },
        }
    };
    let (what, on, named) = inside
        .or_else(|| cut(t, "google ").filter(|r| site(t).is_none() && !r.is_empty()).map(|r| (cut(r, "for ").unwrap_or(r), site("google"), true)))
        .or_else(|| asked(&["search for ", "search up ", "do a search for ", "do a web search for "], false))
        .or_else(|| asked(&["look for ", "look up ", "find me ", "find "], true))?;
    if vague(what, named) {
        return None;
    }
    let on = match (on, &w.host) {
        (Some(s), _) if !s.2.is_empty() => s,
        (Some(_), _) => return None,
        // On a page of a site, a search is most likely meant for that site.
        (None, Some(h)) if !named && with.is_none() && h != "duckduckgo.com" => SITES.iter().find(|s| host(s.1) == h && !s.2.is_empty())?,
        (None, _) => site("duckduckgo")?,
    };
    if !w.web_is_plain(title(on)) {
        return None;
    }
    let mut q = web::enc(what);
    if on.2.ends_with('/') {
        q = q.replace('+', "%20");
    }
    let on_name = if title(on) == "duckduckgo" { "the web" } else { title(on) };
    Some(Quick::Search { what: what.to_string(), on: on_name, url: format!("{}{q}", on.2), with })
}

// "Show me a picture of a hamburger".
fn pictures(w: &World, t: &str) -> Option<Quick> {
    const WHICH: [&str; 8] = ["first", "second", "third", "last", "next", "one", "ones", "other"];
    let (t, with) = with_browser(w, t);
    let r = first(t, &["show me ", "find me ", "find ", "look up ", "search for "])?;
    let r = first(r, &["some ", "a ", "an "]).unwrap_or(r);
    let what = first(r, &["picture of ", "pictures of ", "photo of ", "photos of ", "image of ", "images of "])?;
    let thing = first(what, &["a ", "an ", "some "]).unwrap_or(what);
    let known = !vague(thing, true) && !mac::words(thing).iter().any(|x| WHICH.contains(&x.as_str()) || ["you", "your", "me", "screen", "our", "his"].contains(&x.as_str()));
    (known && w.web_is_plain("duckduckgo")).then(|| Quick::Search { what: format!("pictures of {thing}"), on: "the web", url: format!("https://duckduckgo.com/?q={}&iax=images&ia=images", web::enc(thing)), with })
}

// What is searched for may lie on this Mac, stand for something said before, or be followed by another order.
fn vague(what: &str, named: bool) -> bool {
    const POINTS: [&str; 12] = ["my", "this", "that", "these", "those", "them", "here", "him", "her", "something", "someone", "mine"];
    const MINE: [&str; 15] = ["file", "files", "folder", "folders", "email", "emails", "mail", "message", "messages", "contact", "contacts", "note", "notes", "photo", "photos"];
    let all = mac::words(what);
    let low = what.to_lowercase();
    let goes_on = [" and then ", " and ", " then "].iter().filter_map(|by| low.split_once(by)).any(|(_, r)| words::order(r));
    all.is_empty() || all.len() > 14 || all[0] == "it" || all.iter().any(|x| POINTS.contains(&x.as_str()) || (!named && MINE.contains(&x.as_str()))) || goes_on
}

fn kind(word: &str) -> Option<Option<What>> {
    Some(match word {
        "button" => Some(What::Button),
        "tab" => Some(What::Tab),
        "link" => Some(What::Link),
        "menu" => Some(What::Menu),
        "field" | "box" | "bar" | "input" => Some(What::Field),
        "checkbox" | "toggle" | "switch" => Some(What::Check),
        "row" => Some(What::Row),
        "icon" | "tool" | "option" | "item" | "folder" | "section" | "word" | "text" => None,
        _ => return None,
    })
}

// A name to look for, or None if the words do not name one thing.
fn named(t: &str, known: Option<What>) -> Option<Sought> {
    const POINTS: [&str; 27] = [
        "this", "that", "it", "here", "there", "these", "those", "them", "one", "ones", "first", "second", "third", "fourth", "last", "other", "another", "same", "somewhere", "anywhere", "again", "times", "twice", "once", "until", "every", "my",
    ];
    let s = titled(t, known)?;
    // "Friends and then click add friend" is two things.
    let more = s.name.split(" and ").skip(1).any(words::order) || s.name.contains(" then ");
    let clear = s.name.split(' ').count() <= 6 && !more && !s.name.split(' ').any(|x| POINTS.contains(&x));
    clear.then_some(s)
}

// The AI gives names as they are written, so they may be long and have words like "my" or "here" in them.
fn titled(t: &str, known: Option<What>) -> Option<Sought> {
    let mut w: Vec<String> = without(t, &["on ", "the ", "a "], &[" again", " now", " right now"]).to_lowercase().split_whitespace().map(|x| x.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).filter(|x| !x.is_empty()).collect();
    let (mut of, mut said) = (known, known.is_some());
    while w.len() > 1
        && let Some(k) = w.last().and_then(|l| kind(l))
    {
        of = of.or(k);
        said = true;
        w.pop();
    }
    let alone = w.len() == 1 && kind(&w[0]).is_some() && !said;
    (!w.is_empty() && !alone).then(|| Sought { name: w.join(" "), kind: of, strict: !said, right: false, clicks: 1, place: None })
}

const MAILS: [&str; 4] = ["email", "e-mail", "mail", "message"];

// "The second tab", or "the checkbox next to Bold": found by where it is instead of by its own name.
fn by_place(t: &str) -> Option<Sought> {
    const NTH: [(&str, i64); 9] = [("first", 1), ("1st", 1), ("second", 2), ("2nd", 2), ("third", 3), ("3rd", 3), ("fourth", 4), ("4th", 4), ("last", -1)];
    const SIDES: [(&str, Side); 13] = [
        (" to the left of ", Side::Left), (" left of ", Side::Left), (" to the right of ", Side::Right), (" right of ", Side::Right), (" next to ", Side::Beside), (" beside ", Side::Beside), (" right below ", Side::Below), (" right above ", Side::Above), (" below ", Side::Below), (" underneath ", Side::Below),
        (" under ", Side::Below), (" beneath ", Side::Below), (" above ", Side::Above),
    ];
    let t = without(t, &["on ", "the "], &[]).to_lowercase();
    let sought = |what, place| Some(Sought { name: t.clone(), kind: Some(what), strict: false, right: false, clicks: 1, place: Some(place) });
    if let Some((n, k)) = t.split_once(' ')
        && let Some(what) = kind(k).flatten().or(MAILS.contains(&k).then_some(What::Row))
    {
        // The list goes on below what shows of it.
        return sought(what, Spot::Nth(NTH.iter().find(|x| x.0 == n && (what != What::Row || x.1 > 0))?.1));
    }
    let (k, side, of) = SIDES.iter().find_map(|(by, side)| t.split_once(by).map(|(k, of)| (k, *side, of)))?;
    sought(kind(k)??, Spot::By(side, Box::new(Sought { strict: false, ..named(of, None)? })))
}

fn press(t: &str) -> Option<Quick> {
    const KEYS: [&str; 24] = [
        "enter", "return", "space", "spacebar", "escape", "esc", "tab", "delete", "backspace", "command", "cmd", "control", "ctrl", "option", "alt", "shift", "up", "down", "left", "right", "arrow", "any", "caps", "fn",
    ];
    let hits: [(&str, bool, i64, bool); 14] = [
        ("double click on ", false, 2, false),
        ("double click ", false, 2, false),
        ("double-click on ", false, 2, false),
        ("double-click ", false, 2, false),
        ("right click on ", true, 1, false),
        ("right click ", true, 1, false),
        ("right-click on ", true, 1, false),
        ("right-click ", true, 1, false),
        ("click ", false, 1, false),
        ("press on ", false, 1, false),
        ("press ", false, 1, true),
        ("tap ", false, 1, false),
        ("hit ", false, 1, true),
        ("push ", false, 1, true),
    ];
    if let Some(s) = cut(t, "open ").and_then(by_place).filter(|s| s.kind == Some(What::Row)) {
        return Some(Quick::Press(s));
    }
    let (rest, right, clicks, keys) = hits.iter().find_map(|(p, r, n, k)| cut(t, p).map(|x| (x, *r, *n, *k)))?;
    let s = by_place(rest).or_else(|| named(rest, None))?;
    let key = s.strict && (s.name.split(' ').next().is_some_and(|x| KEYS.contains(&x) || x.len() == 1) || s.name.ends_with(" key") || s.name.ends_with(" keys"));
    (!keys || !key).then_some(Quick::Press(Sought { strict: false, right, clicks, ..s }))
}

fn seek(t: &str) -> Option<Quick> {
    const HERE: [&str; 9] = [" on my screen", " on the screen", " on this page", " on the page", " on this site", " in this app", " in this window", " in here", " here"];
    let (rest, sure) = first(t, &["point to ", "point at ", "point me to ", "show me where "]).map(|r| (r, true)).or_else(|| first(t, &["where is ", "where's ", "wheres ", "where are ", "where can i find ", "where do i find ", "show me "]).map(|r| (r, false)))?;
    let shows = cut(t, "show me ").is_some() && !sure;
    let rest = without(rest, &[], &[" is", " are", " at"]);
    let cleaned = without(rest, &[], &HERE);
    let here = sure || cleaned.len() < rest.len();
    let the = cut(cleaned, "the ").is_some();
    let s = named(cleaned, None)?;
    // "Show me the news" and "Where is Paris?" are no questions about the screen.
    let clear = !s.strict || here || (the && !shows);
    clear.then_some(Quick::Show(Sought { strict: s.strict && !here, ..s }))
}

// The name of what an order wants pressed or gone to.
pub fn aimed(text: &str) -> Option<String> {
    let t = tidy(text);
    match press(&t).or_else(|| go(&t))? {
        Quick::Press(s) if s.place.is_none() => Some(s.name),
        _ => None,
    }
}

// What a question asks to be shown, if that is all it asks.
pub fn asked(text: &str) -> Option<Sought> {
    match seek(&tidy(text))? {
        Quick::Show(s) => Some(s),
        _ => None,
    }
}

// "The assignment" may be called Assignments there.
fn singular(t: &str) -> Vec<String> {
    mac::words(t).iter().map(|w| w.strip_suffix('s').filter(|w| w.len() > 2).unwrap_or(w).to_string()).collect()
}

pub fn shares(a: &str, b: &str) -> bool {
    let a = singular(a);
    singular(b).iter().any(|w| a.contains(w))
}

// How well a name fits: 0 is that name, 1 has the words in it.
fn fits(want: &str, name: &str) -> Option<u8> {
    let w = mac::words(want);
    let mut n = mac::words(name);
    if w.is_empty() || n.is_empty() || n.len() > w.len() + 6 {
        return None;
    }
    if n == w || n.concat() == w.concat() {
        return Some(0);
    }
    while n.len() > 1 && n.last().is_some_and(|l| kind(l).is_some()) {
        n.pop();
    }
    if n == w || n.concat() == w.concat() {
        return Some(0);
    }
    (n.len() <= w.len() + 4 && n.windows(w.len()).any(|x| x == w)).then_some(1)
}

// Counting only makes sense along one row or one column, and not when the app gives something twice.
fn nth(mut these: Vec<&Thing>, n: i64) -> Option<&Thing> {
    let one = these.first()?.at;
    let row = these.iter().all(|t| (middle(&t.at).1 - middle(&one).1).abs() < 6.0);
    let column = these.iter().all(|t| (t.at[0] - one[0]).abs() < 6.0);
    if row == column {
        return None;
    }
    let along = usize::from(column);
    these.sort_by(|a, b| a.at[along].total_cmp(&b.at[along]));
    let twice = these.windows(2).any(|w| w[1].at[along] - w[0].at[along] < 4.0);
    these.get(if n < 0 { these.len() - 1 } else { n as usize - 1 }).copied().filter(|_| !twice)
}

// The emails among the rows: what is read out for one is long, unlike the name of a folder.
fn mails(rows: Vec<&Thing>) -> Vec<&Thing> {
    let long: Vec<&Thing> = rows.into_iter().filter(|t| t.names[0].chars().count() >= 40).collect();
    let mut tall: Vec<f64> = long.iter().map(|t| t.at[3]).collect();
    tall.sort_by(f64::total_cmp);
    // One that is almost scrolled away is not the first to them.
    long.into_iter().filter(|t| t.at[3] >= tall[tall.len() / 2] * 0.6).collect()
}

// The closest one on that side, unless another is about as close.
fn beside<'a>(these: Vec<&'a Thing>, side: Side, of: &Thing) -> Option<&'a Thing> {
    let (a, along) = (of.at, |t: &Thing, i: usize| t.at[i].max(of.at[i]) < (t.at[i] + t.at[i + 2]).min(of.at[i] + of.at[i + 2]));
    let gap = |t: &Thing| {
        let b = t.at;
        let (left, right, above, below) = (a[0] - b[0] - b[2], b[0] - a[0] - a[2], a[1] - b[1] - b[3], b[1] - a[1] - a[3]);
        let (far, level) = match side {
            Side::Left => (left, 1),
            Side::Right => (right, 1),
            Side::Beside => (left.max(right), 1),
            Side::Above => (above, 0),
            Side::Below => (below, 0),
        };
        (far > -4.0 && along(t, level)).then_some(far)
    };
    let mut hits: Vec<(f64, &Thing)> = these.into_iter().filter_map(|t| Some((gap(t)?, t))).collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    match hits.as_slice() {
        [one] => Some(one.1),
        [a, b, ..] if b.0 - a.0 > 12.0 => Some(a.1),
        _ => None,
    }
}

// The one thing that is meant, or None if nothing or more than one fits.
pub fn pick<'a>(all: &'a [Thing], s: &Sought) -> Option<&'a Thing> {
    let these = || all.iter().filter(|t| Some(t.what) == s.kind && t.path.is_empty()).collect();
    match &s.place {
        Some(Spot::Nth(n)) if s.kind == Some(What::Row) && !s.name.ends_with("row") => return nth(mails(these()), *n),
        Some(Spot::Nth(n)) => return nth(these(), *n),
        Some(Spot::By(side, of)) => return pick(all, of).and_then(|of| beside(these(), *side, of)),
        Some(Spot::Has(_) | Spot::Does(..)) | None => {}
    }
    let has = |n: &str, want: &[String]| {
        let n = singular(n);
        want.iter().all(|w| singular(w).iter().all(|w| n.contains(w))).then_some(0)
    };
    // One about something else, like the comments under a video, only counts when nothing else does it.
    let begins = |n: &str, verbs: &[&str], what: &str| {
        let n = mac::words(n);
        let about = if what.is_empty() { "video" } else { what };
        verbs.iter().any(|v| n.starts_with(&mac::words(v))).then(|| u8::from(!n.iter().any(|w| w == about)))
    };
    let fit = |n: &str| match &s.place {
        Some(Spot::Has(want)) => has(n, want),
        Some(Spot::Does(verbs, what)) => begins(n, verbs, what),
        _ => fits(&s.name, n),
    };
    let mut hits: Vec<(u8, &Thing)> = all.iter().filter_map(|t| t.names.iter().filter_map(|n| fit(n)).min().map(|f| (f, t))).collect();
    if matches!(s.place, Some(Spot::Does(..))) {
        hits.retain(|(_, t)| matches!(t.what, What::Button | What::Check | What::Link) && t.path.is_empty());
    }
    hits.retain(|(f, t)| if t.what == What::Text { *f == 0 && s.kind.is_none() && !s.strict } else { *f == 0 || !s.strict });
    if hits.iter().any(|(f, _)| *f == 0) {
        hits.retain(|(f, _)| *f == 0);
    }
    if let Some(k) = s.kind
        && hits.iter().any(|(_, t)| t.what == k)
    {
        hits.retain(|(_, t)| t.what == k);
    }
    let holds = |a: &Thing, b: &Thing| {
        let (x, y) = middle(&b.at);
        x >= a.at[0] && y >= a.at[1] && x <= a.at[0] + a.at[2] && y <= a.at[1] + a.at[3]
    };
    // A button and the text on it are one thing.
    let mut kept: Vec<&Thing> = Vec::new();
    for (_, t) in &hits {
        match kept.iter_mut().find(|k| t.path.is_empty() && k.path.is_empty() && (holds(k, t) || holds(t, k))) {
            Some(k) if k.what == What::Text && t.what != What::Text => *k = t,
            Some(_) => {}
            None => kept.push(t),
        }
    }
    match kept.as_slice() {
        [one] => Some(one),
        _ => None,
    }
}

pub fn middle(a: &[f64; 4]) -> (f64, f64) {
    (a[0] + a[2] / 2.0, a[1] + a[3] / 2.0)
}

fn exactly(t: &Thing, s: &Sought) -> bool {
    t.names.iter().any(|n| fits(&s.name, n) == Some(0))
}

// The one thing with exactly the name the AI gives, or of the kind it says, like "Subject field". Of "Description field | Add a description" the first that is there.
pub fn surely<'a>(all: &'a [Thing], name: &str) -> Option<&'a Thing> {
    name.split('|').find_map(|n| {
        let s = titled(n, None)?;
        pick(all, &s).filter(|t| s.kind.map_or_else(|| exactly(t, &s), |k| k == t.what))
    })
}

// It often names what it has not seen yet, so "To" is also "To recipients", and a folder may be plain text. But what is typed must not go to "To do" when it said "To field".
pub fn called<'a>(all: &'a [Thing], name: &str) -> Option<&'a Thing> {
    let near = |n| {
        let s = titled(n, None)?;
        let loose = Sought { strict: false, ..s };
        if loose.kind != Some(What::Field) {
            return pick(all, &loose);
        }
        // A menu or button with exactly that name must not hide the field, or be typed in.
        let fields: Vec<Thing> = all.iter().filter(|t| t.what == What::Field).cloned().collect();
        let hit = pick(&fields, &loose)?;
        all.iter().find(|t| t.what == What::Field && t.at == hit.at && t.names == hit.names)
    };
    surely(all, name).or_else(|| name.split('|').find_map(near))
}

// Longer than this and the AI, which looks at a picture, is as quick.
const LOOKS: Duration = Duration::from_millis(350);

// For rehearsals: a list of what would be on the screen.
pub fn pretended() -> Option<Vec<Thing>> {
    let file = std::env::var("DIVE_THINGS").ok().filter(|_| mcp::dry())?;
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    Some(
        v.as_array()?
            .iter()
            .map(|t| Thing {
                names: vec![t["name"].as_str().unwrap_or("").into()],
                what: t["kind"].as_str().and_then(kind).flatten().unwrap_or(What::Text),
                at: std::array::from_fn(|i| t["at"][i].as_f64().unwrap_or(0.0)),
                path: t["path"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect(),
                value: t["value"].as_str().unwrap_or("").into(),
                el: None,
            })
            .collect(),
    )
}

// For checking what can be found by name in an app, by its process number, without starting Dive.
pub fn list(pid: i32) {
    for what in ["window", "menus"] {
        let t = Instant::now();
        let (all, whole) = if what == "window" { ax::things(pid, LOOKS) } else { ax::menus(pid, LOOKS) };
        let took = t.elapsed();
        println!("{what}: {} names in {} ms, all of it: {whole}", all.len(), took.as_millis());
        for t in all.iter().take(400) {
            println!("  {:?} {:?} {:.0?} {}", t.what, t.names, t.at, t.path.join(" › "));
        }
    }
}

fn turned<'a>(all: &'a [Thing], s: &Sought) -> Option<&'a Thing> {
    let name = turns(&s.name)?;
    pick(all, &Sought { name: name.into(), strict: true, ..s.clone() }).filter(|t| matches!(t.what, What::Button | What::Link))
}

pub fn find(sh: &Shared, s: &Sought, menus: bool) -> Option<Thing> {
    let t0 = Instant::now();
    if mcp::dry() {
        let all: Vec<Thing> = pretended()?.into_iter().filter(|t| menus || t.path.is_empty()).collect();
        return pick(&all, s).or_else(|| turned(&all, s)).cloned();
    }
    let front = ax::front()?;
    let (all, whole) = ax::things(front, LOOKS);
    let mut hit = pick(&all, s).or_else(|| turned(&all, s)).filter(|_| whole).cloned();
    if hit.is_none() && whole && menus && !all.iter().any(|t| t.names.iter().any(|n| fits(&s.name, n) == Some(0))) {
        let (all, whole) = ax::menus(front, LOOKS);
        hit = pick(&all, s).filter(|_| whole).cloned();
    }
    let (left, top, w, h) = mac::screen();
    let hit = hit.filter(|t| {
        let (x, y) = middle(&t.at);
        // Something else may lie over it.
        x > left && y > top && x < left + w && y < top + h && (!t.path.is_empty() || ax::at(x, y).0.iter().any(|n| t.names.contains(n)) || t.what == What::Row && ax::reaches(t, (x, y)))
    });
    sh.log(match &hit {
        Some(t) => format!("Found \"{}\" by its name in {} ms", one_line(&t.names[0], 60), t0.elapsed().as_millis()),
        None => format!("No single thing called \"{}\" among {} names ({} ms{}), so the AI looks", s.name, all.len(), t0.elapsed().as_millis(), if whole { "" } else { ", not all read" }),
    });
    hit
}

pub fn show(sh: &Shared, t: &Thing) -> String {
    let ([x, y, w, h], pad) = (t.at, 6.0);
    let note = if t.path.is_empty() { String::new() } else { t.path.join(" › ") };
    let kind = if w > h * 2.5 { "box" } else { "circle" };
    if !mcp::dry() {
        hand::show(sh, &json!({ "kind": kind, "x": x - pad, "y": y - pad, "w": w + 2.0 * pad, "h": h + 2.0 * pad, "text": note }));
    }
    let name = one_line(&t.names[0], 60);
    if note.is_empty() { format!("Showed where \"{name}\" is on the screen") } else { format!("Showed that it is in the menu {note}") }
}

// The middle of the window in front, in the pixels of a screenshot, if the mouse is not over something in it that scrolls: scrolling goes to what is under the mouse.
fn off_window() -> Option<(i64, i64)> {
    let w = mac::windows().into_iter().next()?.at;
    let (x, y) = mac::pointer();
    let over = x >= w[0] && y >= w[1] && x < w[0] + w[2] && y < w[1] + w[3];
    (!over || !ax::scrolls((x, y))).then(|| mac::to_picture(middle(&w)))
}

// Does it, and says what was done. None if it is not so clear after all, so the AI should do it.
pub fn run(sh: &Shared, q: &Quick) -> Option<Result<String, String>> {
    let dry = mcp::dry();
    let page = |url: &str, with: &Option<String>, done: String| {
        if dry { Ok(done) } else { mac::open_in(url, with.as_deref()).map(|_| done) }
    };
    if !matches!(q, Quick::Press(_) | Quick::Show(_) | Quick::Tool(..)) {
        crate::trip::hands();
    }
    let place = |with: &Option<String>| with.clone().or_else(|| mac::browser().map(|b| b.0)).unwrap_or_else(|| "their browser".into());
    Some(match q {
        Quick::App(n) if dry => Ok(format!("Opened {n}")),
        Quick::App(n) => mac::open_app(n),
        Quick::Back(n) => {
            // "Back to messages" may be about the page in front.
            let there = if dry { pretended().unwrap_or_default() } else { ax::front().map(|f| ax::things(f, LOOKS).0).unwrap_or_default() };
            if there.iter().any(|t| t.path.is_empty() && t.names.iter().any(|x| fits(n, x) == Some(0))) {
                return None;
            }
            run(sh, &Quick::App(n.clone()))?
        }
        Quick::Quit(n) if dry => Ok(format!("Quit {n}")),
        Quick::Quit(n) => mac::quit_app(n),
        Quick::Folder(p) if dry => Ok(format!("Opened the folder {}", p.display())),
        Quick::Folder(p) => mac::open_path(&p.to_string_lossy(), None).map(|_| format!("Opened the folder {}", p.display())),
        Quick::Settings(p) if dry => Ok(format!("Opened {p} settings")),
        Quick::Settings(p) => mac::settings(p),
        Quick::Site { url, with } => page(url, with, format!("Opened {url} in {}", place(with))),
        Quick::Search { what, on, url, with } => page(url, with, format!("Searched {on} for \"{what}\" in {}; the results are on the screen there", place(with))),
        Quick::Tool(name, args) => {
            // With the text cursor in something they write, the words are more likely about the text itself.
            if ["recolor", "remove", "replace_text"].contains(name) && !dry && ax::typing() {
                return None;
            }
            let mut args = args.clone();
            if let Some((x, y)) = off_window().filter(|_| *name == "scroll" && !dry) {
                (args["x"], args["y"]) = (json!(x), json!(y));
            }
            #[cfg(target_os = "macos")]
            if *name == "tabs" && args["exact"] == true && !dry {
                let epoch = sh.epoch.load(std::sync::atomic::Ordering::SeqCst);
                let stopped = || sh.cut.load(std::sync::atomic::Ordering::SeqCst) || sh.epoch.load(std::sync::atomic::Ordering::SeqCst) != epoch;
                return Some(mcp::switch_tab(&args, &stopped));
            }
            match mcp::step(name, &args) {
                Ok(r) => Ok(r),
                // Without a music app, "pause" is about the one button of that name in front, like that of a timer.
                Err(e) if *name == "tabs" && args["do"] == "go" => return Some(Err(e)),
                Err(_) if matches!(args["action"].as_str(), Some("play" | "pause")) => run(sh, &Quick::Press(named(args["action"].as_str()?, None)?))?,
                Err(e) => {
                    sh.log(format!("Left {name} to the AI: {}", one_line(&e, 90)));
                    return None;
                }
            }
        }
        Quick::Show(s) => Ok(show(sh, &find(sh, s, true)?)),
        Quick::Event { title, to } => {
            if !crate::list::once(title) {
                return None;
            }
            let script = crate::events::shift(&format!("{title} = {to}"))?;
            let r = mcp::step(crate::events::BY[0], &json!({ crate::events::BY[1]: script }));
            r.inspect_err(|e| sh.log(format!("Left the event to the AI: {}", one_line(e, 90)))).ok()?;
            Ok(format!("Moved {title} to {to}"))
        }
        Quick::Plan(steps) => match crate::plan::alone(sh, steps.clone()) {
            Ok(r) => Ok(r),
            Err(r) if sh.called_off() || r.contains(mcp::ELSE) => return Some(Err(r)),
            Err(r) => {
                sh.log("Left the rest of it to the AI");
                lock(&sh.notes).push(format!("[Dive began on this by itself, before you were asked: {r}\nGo on from there] "));
                return None;
            }
        },
        Quick::Press(s) if s.name.contains(" | ") => Ok(lead(sh, q)?),
        Quick::Press(s) => {
            let t = find(sh, s, false)?;
            let name = one_line(&t.names[0], 60);
            let r = if dry { hand::ordered(sh, gate::action("click", &json!({ "on": name }), &t.names, &gate::Focus::default()), false).map(|()| format!("Clicked \"{name}\"")) } else { hand::press(sh, middle(&t.at), &name, s.right, s.clicks) };
            // What was not ordered, or did not work, the AI sorts out.
            r.inspect_err(|e| sh.log(format!("Left \"{name}\" to the AI: {}", one_line(e, 90)))).ok().map(Ok)?
        }
    })
}

#[cfg(test)]
pub fn world() -> World {
    let apps = ["Safari", "Google Chrome", "Comet", "Discord", "Spotify", "System Settings", "Notes", "Music", "Bluetooth File Exchange", "GitHub Desktop", "Microsoft Outlook"].iter().map(|n| (n.to_string(), PathBuf::from(format!("/Applications/{n}.app")))).collect();
    World { apps, folders: ["Temp01", "Crew Projects", "Movies"].iter().map(|f| home().join(f)).collect(), own: String::new(), ruled: Vec::new(), host: None, front: String::new(), browser: Some("comet".into()), pages: Vec::new(), asked: false, scrolled: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(host: Option<&str>, own: &str) -> World {
        World { own: own.to_lowercase(), host: host.map(String::from), ..super::world() }
    }

    // The same order on this computer: other apps do it, and in another way.
    #[cfg(target_os = "macos")]
    fn here(t: &str) -> String {
        t.into()
    }

    #[cfg(windows)]
    fn here(t: &str) -> String {
        const DARK: &str = r#"applescript {"script":"tell application \"System Events\" to tell appearance preferences to set dark mode to "#;
        let t = t.replace(&format!("{DARK}true\"}}"), r#"desk {"do":"dark","on":true}"#).replace(&format!("{DARK}false\"}}"), r#"desk {"do":"dark","on":false}"#);
        let t = t.replace(r#"applescript {"script":"tell application \"System Events\" to tell dock preferences to set autohide to true"}"#, r#"desk {"do":"taskbar","on":false}"#);
        [("Notes", "Notepad"), ("notes", "notepad"), ("finder", "file explorer"), ("terminal", "windows terminal"), ("calendar", "outlook")].iter().fold(t, |t, (a, b)| t.replace(a, b))
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn explicit_browser_tab_is_not_a_page_click() {
        let w = super::world();
        let order = "Switch to the Project Atlas tab in Comet";
        assert!(matches!(steps(&w, "Open a new tab in Comet").as_deref(), Some([Quick::Plan(p)]) if p.len() == 2 && p[1]["args"]["keys"] == "cmd+t"));
        assert!(matches!(steps(&w, order).as_deref(), Some([Quick::Tool("tabs", a)]) if a["do"] == "go" && a["app"] == "comet" && a["to"] == "Project Atlas"));
        assert!(!matches!(steps(&w, "Click the Project Atlas button in Comet").as_deref(), Some([Quick::Tool("tabs", _)])));
        assert!(!matches!(steps(&w, "Switch to the next tab in Comet").as_deref(), Some([Quick::Tool("tabs", _)])));
        assert!(!matches!(steps(&w, "Switch to the Project Atlas tab in Firefox").as_deref(), Some([Quick::Tool("tabs", _)])));
        assert!(!matches!(steps(&w, "Switch to the Project Atlas tab in Comet?").as_deref(), Some([Quick::Tool("tabs", _)])));
    }

    #[test]
    fn finds_the_newest_file() {
        for (said, want) in [("open last download", Some((false, "download"))), ("show me latest screenshot", Some((false, "screenshot"))), ("copy screenshot i just took", Some((true, "screenshot"))), ("open file i just downloaded", Some((false, "download"))), ("open screenshot", None), ("open download", None), ("open last tab", None), ("copy last message", None)] {
            assert_eq!(latest(said), want, "{said}");
        }
        let d = std::env::temp_dir().join(format!("dive-newest-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for f in ["Screenshot 1.png", "b.pdf", "c.pdf.crdownload", ".hidden"] {
            std::fs::write(d.join(f), "x").unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        let got = (newest_in(&d, false), newest_in(&d, true), newest_in(&d.join("no"), false));
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(got, (Some(d.join("b.pdf")), Some(d.join("Screenshot 1.png")), None));
    }

    #[test]
    fn layouts_and_text_need_no_ai() {
        for (said, want) in [
            ("Focus on this window", r#"filter {"amount":62,"kind":"focus"}"#),
            ("Dim everything except this window.", r#"filter {"amount":62,"kind":"focus"}"#),
            ("Stop focusing", r#"filter {"amount":0,"kind":"focus"}"#),
            ("Remember where my windows are", r#"layout {"do":"save","name":""}"#),
            ("Save this layout as work", r#"layout {"do":"save","name":"work"}"#),
            ("Save my windows as movie night", r#"layout {"do":"save","name":"movie night"}"#),
            ("Bring back my work layout", r#"layout {"do":"restore","name":"work"}"#),
            ("Put my windows back how they were", r#"layout {"do":"restore","name":""}"#),
            ("Forget the work layout", r#"layout {"do":"forget","name":"work"}"#),
            ("Start dictating", r#"dictate {"on":true}"#),
            ("Type everything I say", r#"dictate {"on":true}"#),
            ("What did I copy?", r#"clipboard {"do":"list"}"#),
            ("Show my clipboard history", r#"clipboard {"do":"list"}"#),
            ("Paste the previous thing I copied", r#"clipboard {"do":"paste","n":2}"#),
            ("Paste the second to last thing I copied", r#"clipboard {"do":"paste","n":2}"#),
            ("Paste what I copied before that", r#"clipboard {"do":"paste","n":2}"#),
            ("Paste number three", r#"clipboard {"do":"paste","n":3}"#),
            ("Remember what I copy", r#"clipboard {"do":"remember","on":true}"#),
            ("What do you know about me?", r#"remember {"list":true}"#),
            ("Save this text as my address", r#"clipboard {"do":"save","name":"address"}"#),
            ("Save what I copied as bug prompt", r#"clipboard {"copied":true,"do":"save","name":"bug prompt"}"#),
            ("Copy the text on my screen", r#"clipboard {"do":"copy_screen"}"#),
            ("Copy the text in this picture", r#"clipboard {"do":"copy_screen"}"#),
        ] {
            assert_eq!(told(&world(None, ""), said), want, "{said}");
        }
        for said in [
            "Turn on focus mode", "Focus", "Focus on the second paragraph", "Dim the lights", "Zoom in on the map", "Paste the link", "Paste my home address", "Save this as a PDF", "Delete this layout", "Change the page layout", "Type hello", "Type what it says", "Write what you see",
            "Copy the text in the subject", "Save this", "Restore the file", "Don't start dictating", "Remember my name", "Turn off the light",
        ] {
            assert_eq!(told(&world(None, ""), said), "AI", "{said}");
        }
    }

    #[test]
    fn clear_orders_with_several_steps_need_no_ai() {
        let w = World { front: "comet".into(), ..world(None, "") };
        for (said, want) in [
            ("Open Discord, Spotify and Notes", "open discord > open spotify > open notes"),
            ("Close Discord, Spotify and Notes", "quit_app discord > quit_app spotify > quit_app notes"),
            ("Close Discord and open Spotify", "quit_app discord > open spotify"),
            ("Click friends and then click add friend", "click friends > click add friend"),
            ("Open Discord, go to friends and click add friend", "open discord > click friends > click add friend"),
            ("Open Safari, open a new tab and go to bandlab.com", "open https://bandlab.com safari"),
            ("Open Safari and go to bandlab.com", "site bandlab.com in safari"),
            ("Open Comet, go to YouTube and search for lofi beats", "open https://www.youtube.com/results?search_query=lofi+beats comet"),
            ("Open YouTube in a new tab", "site youtube.com"),
            ("Select all and copy", "press_keys cmd+a > press_keys cmd+c"),
            ("Open Notes and put the window on the left", "open notes > window left"),
            ("Go to Timers and click Add", "click timers > click add"),
            ("Open Safari and scroll down", "open safari > scroll "),
            ("Open a new tab and go to youtube.com", "open https://youtube.com comet"),
        ] {
            assert_eq!(told(&w, said), want, "{said}");
        }
        assert_eq!(told(&World { front: here("notes"), ..world(None, "") }, "Make a new note and put the window on the left"), "press_keys cmd+n > window left");
        for said in [
            "Open Notes, make a new note and write buy milk", "Put hello in the subject", "Type hello and press enter", "Open Outlook and go to inbox", "Open Discord and tell Leah I'm late", "Open Discord and Skydive", "Click friends and then do what it says", "Delete this and open Notes", "Don't open Discord and Spotify", "Open Discord but not Spotify",
            "Open Discord and close it again", "Close Discord and the door", "Open Spotify and play something nice", "Open Discord and click the first one",
        ] {
            assert_eq!(told(&w, said), "AI", "{said}");
        }
    }

    #[test]
    fn what_was_done_while_they_talked_is_not_done_again() {
        let mut w = world(None, "");
        w.apps.iter_mut().for_each(|a| a.0 = here(&a.0));
        let plan = |said: &str| super::plan(&w, &here(said)).unwrap();
        let tools = |p: Option<Vec<Value>>| p.map(|p| p.iter().map(|s| s["tool"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(" "));
        let note = "Open Notes, make a new note and put the window on the left";
        let app = |n: &str| (Quick::App(here(n)), String::new());
        let empty = (named_so("New note | Add a note"), format!("Clicked \"New Note\"{EMPTY}"));
        assert_eq!(tools(left(plan(note), &[])).as_deref(), Some("open press_keys window"));
        assert_eq!(tools(left(plan(note), &[app("notes")])).as_deref(), Some("press_keys window"));
        assert_eq!(tools(left(plan(note), &[app("notes"), empty])).as_deref(), Some("window"));
        let begun = (Quick::Plan(plan("Open Notes and make a new note")), String::new());
        assert_eq!(tools(left(plan(note), std::slice::from_ref(&begun))).as_deref(), Some("window"));
        assert_eq!(tools(left(plan(note), &[app("discord")])), None);
        assert_eq!(tools(left(plan(note), &[app("notes"), (named_so("mail"), "Clicked \"Mail\"".into())])), None);
        assert_eq!(tools(left(plan("Open Safari, open a new tab and go to bandlab.com"), &[app("safari")])).as_deref(), Some("open"));
        assert_eq!(tools(left(plan("Open Discord, go to friends and click add friend"), &[app("discord"), (named_so("friends"), String::new())])).as_deref(), Some("click"));
    }

    #[test]
    fn a_hurry_changes_nothing() {
        let w = World { front: "safari".into(), ..world(None, "") };
        for (said, want) in [
            ("Open Safari right now!", "app safari"),
            ("Quick, open up Safari as fast as you can.", "app safari"),
            ("Go ahead and turn the volume up quickly", r#"volume {"by":10}"#),
            ("Zoom in now", r#"press_keys {"keys":"cmd+="}"#),
            ("Search for Apocalypse Now", "the web: Apocalypse Now"),
            ("Search for how to type fast", "the web: how to type fast"),
            ("Can you show me an image of a hamburger?", "the web: pictures of hamburger"),
            ("Show me some pictures of the Eiffel Tower in Safari", "the web: pictures of the Eiffel Tower in safari"),
            ("Show me a picture of my dog", "AI"),
            ("Show me a picture of the second one", "AI"),
            ("Show me a picture of cats and send it to Mia", "AI"),
            ("Show me a photo of you", "AI"),
            ("Make the text on this page bigger.", r#"press_keys {"keys":"cmd+=","times":2}"#),
            ("Make the page a little smaller", r#"press_keys {"keys":"cmd+-","times":1}"#),
            ("Make the title bigger", "AI"),
            ("Make the text bigger", "AI"),
            ("Make it bigger", "AI"),
            ("Make your card dark green.", r#"style {"background":"darkgreen","text":"white"}"#),
            ("Turn your little bubble case thingy green.", r#"style {"background":"green","text":"white"}"#),
            ("Turn your bubble yellow", r#"style {"background":"yellow","text":"black"}"#),
            ("Make your text a bit bigger.", r#"setting {"size":"x1.25"}"#),
            ("Can you put your logo in the right corner?", r#"setting {"place":"right"}"#),
            ("Make your card rainbow", r#"style {"background":"rainbow","text":"black"}"#),
            ("Turn your card back to normal", r#"style {"background":"default","text":"default"}"#),
            ("Make your card text blue", "AI"),
            ("Make your card bigger", r#"setting {"size":"x1.25"}"#),
            ("Make my card green", "AI"),
            ("Make your card green and the text yellow", "AI"),
        ] {
            assert_eq!(told(&w, said), want, "{said}");
        }
        assert_eq!(told(&World { front: "notes".into(), ..world(None, "") }, "Make this page bigger"), "AI");
    }

    fn told(w: &World, said: &str) -> String {
        let one = |q: &Quick| match q {
            Quick::App(n) => format!("app {n}"),
            Quick::Back(n) => format!("back {n}"),
            Quick::Quit(n) => format!("quit {n}"),
            Quick::Folder(p) => format!("folder {}", p.strip_prefix(home()).unwrap_or(p).display()),
            Quick::Settings(p) => format!("settings {p}"),
            Quick::Site { url, with } => format!("site {}{}", host(url), with.as_ref().map_or(String::new(), |b| format!(" in {b}"))),
            Quick::Search { what, on, with, .. } => format!("{on}: {what}{}", with.as_ref().map_or(String::new(), |b| format!(" in {b}"))),
            Quick::Press(s) => format!("press {}{}{}{}", s.name, s.kind.map_or(String::new(), |k| format!(" {k:?}")), if s.right { " right" } else { "" }, if s.clicks > 1 { " twice" } else { "" }),
            Quick::Show(s) => format!("show {}{}", s.name, if s.strict { " strict" } else { "" }),
            Quick::Tool("applescript", a) if a["script"].as_str().unwrap().contains("No tab of ") => format!("tabs {}", a["script"].as_str().unwrap().split_once("No tab of ").unwrap().1.split('"').next().unwrap()),
            Quick::Tool("tabs", a) if a["do"] == "close_site" => format!("tabs {}", a["to"].as_str().unwrap()),
            Quick::Tool(name, args) => format!("{name} {args}"),
            Quick::Event { title, to } => format!("event {title} = {to}"),
            Quick::Plan(p) => p.iter().map(|s| format!("{} {}", s["tool"].as_str().unwrap_or(""), s["args"].as_object().unwrap().values().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>().join(" > "),
        };
        steps(w, said).map_or("AI".into(), |all| all.iter().map(one).collect::<Vec<_>>().join(" + "))
    }

    #[test]
    fn goes_back_and_closes_sites() {
        let w = World { front: "comet".into(), pages: vec![("Comet".into(), "Messages - Schoolnet - Comet".into()), ("Safari".into(), "Cats - YouTube".into())], ..world(None, "") };
        for (said, want) in [
            ("Close Schoolnet.", "tabs schoolnet"),
            ("Okay, whatever, okay. close both schoolnets", "tabs schoolnet"),
            ("Close all YouTube tabs", "tabs youtube"),
            ("Close the YouTube website", "tabs youtube"),
            ("Close Schoolnet and go back to Discord", "tabs schoolnet + app discord"),
            ("Close Discord", "quit discord"),
            ("Close the messages", "tabs messages"),
            ("Close this", "AI"),
            ("Close the tab", r#"press_keys {"keys":"cmd+w"}"#),
            ("Close the second tab", "AI"),
            ("Close the popup", "AI"),
            ("Close Reddit", "AI"),
            ("Quit YouTube", "AI"),
            ("Go back to my notes.", "back notes"),
            ("Okay, back to Discord", "back discord"),
            ("Go back to the previous page", r#"press_keys {"keys":"cmd+["}"#),
            ("Go back to YouTube", "AI"),
            ("Go back to the start of the video", "AI"),
            ("Can you go to my browser?", "app comet"),
            ("Open Spotify on my browser", "site open.spotify.com in comet"),
            ("Go to Schoolnet on my browser", "AI"),
            ("Full screen.", "AI"),
            ("Make it full screen", "AI"),
        ] {
            assert_eq!(told(&w, said), want, "{said}");
        }
        let notes = World { front: "notes".into(), ..world(None, "") };
        for (said, want) in [
            ("Next week.", "press next"),
            ("Go to next week", "press next week"),
            ("Go to the previous month.", "press previous month"),
            ("Next week I'm on holiday", "AI"),
            ("Create a new event.", "press New event | Add a event | Add event | Create event"),
            ("Create a new event tomorrow at five", "AI"),
            ("Put Discord and Safari side by side.", r#"window {"app":"discord","do":"beside","with":"safari"}"#),
            ("Put Discord next to Safari", r#"window {"app":"discord","do":"beside","with":"safari"}"#),
            ("Put the pictures side by side", "AI"),
            ("Put the title next to the logo", "AI"),
            ("Move this window to the top left corner", r#"window {"do":"top_left"}"#),
            ("Put Discord in the bottom right", r#"window {"app":"discord","do":"bottom_right"}"#),
            ("Open mission control", r#"press_keys {"keys":"mission control"}"#),
            ("Go to the next desktop", r#"press_keys {"keys":"next desktop"}"#),
            ("Record my screen", r#"record {"do":"start"}"#),
            ("Start recording", "AI"),
            ("Stop recording", "AI"),
            ("Sort my downloads folder", r#"files {"do":"sort","folder":"~/Downloads"}"#),
            ("Sort my mail", "AI"),
            ("Put those files back", r#"files {"do":"undo"}"#),
            ("Clean up this link", r#"edit {"do":"clean_link"}"#),
            ("Turn the Wi-Fi back on", r#"desk {"do":"wifi","on":true}"#),
            ("Close the duplicate tabs", r#"tabs {"do":"close_same"}"#),
            ("Go faster", r#"setting {"speed":"faster"}"#),
            ("Make a new song", "AI"),
        ] {
            assert_eq!(told(&notes, said), want, "{said}");
        }
        assert_eq!(told(&World { asked: true, ..notes.clone() }, "Next week."), "AI");
        for (said, want) in [
            ("Go to the week after this one.", "press next week"),
            ("Okay, go to the month before this one", "press previous month"),
            ("Go to the week after this holiday", "AI"),
            ("New.", "press New | New chat"),
            ("Click on the one from the library.", "press library"),
            ("No, it was the one about the password.", "press password"),
            ("Go to the one about my bike, the repair one.", "press bike repair"),
            ("Open the one about the timetable and print it", "AI"),
            ("Click on the first one about the timetable", "AI"),
            ("Click on the one with no name", "AI"),
            ("The one about the password was funny", "AI"),
            ("I liked the one about the password", "AI"),
        ] {
            assert_eq!(told(&notes, said), want, "{said}");
        }
        assert_eq!(told(&World { asked: true, ..notes.clone() }, "It was the one about the password."), "AI");
        let page = |names: &[&str]| names.iter().enumerate().map(|(i, n)| thing(n, What::Button, [i as f64 * 90.0, 0.0, 80.0, 20.0])).collect::<Vec<_>>();
        let week = |all: &[Thing]| turned(all, &named("next week", None).unwrap()).map(|t| t.names[0].clone());
        let one = |t: &str, all: &[Thing]| match the_one(t) {
            Some(Quick::Press(s)) => pick(all, &s).map(|t| t.names[0].clone()),
            _ => None,
        };
        assert!(shares("[12] Assignments", "continue with assignment") && !shares("[12] Chat [13] New", "coworker"));
        let mails = page(&["Library", "Change your password", "Bike repair", "Test moved", "Test results", "Libraries"]);
        assert_eq!(one("click on the one from the library", &mails), Some("Library".into()));
        assert_eq!(one("it was the one about my passwords", &mails), Some("Change your password".into()));
        assert_eq!(one("go to the one about my bike the repair one", &mails), Some("Bike repair".into()));
        assert_eq!((one("open the one about the test", &mails), one("open the one about the trip", &mails)), (None, None));
        assert_eq!((week(&page(&["Previous", "Next"])), week(&page(&["Next", "Next"])), week(&page(&["Next lesson"]))), (Some("Next".into()), None, None));
        assert_eq!((told(&notes, "Full screen."), told(&notes, "Close Schoolnet")), (r#"window {"do":"fullscreen"}"#.into(), "AI".into()));
    }

    #[test]
    fn opens_what_is_clear_and_leaves_the_rest() {
        let mut w = world(None, "Use outlook for email. and when i say: open comment, open \"Comet\"");
        w.apps.iter_mut().for_each(|a| a.0 = here(&a.0));
        for (said, want) in [
            ("Open Discord.", "app discord"),
            ("Hey Dive, please launch Google Chrome", "app google chrome"),
            ("close Safari please", "quit safari"),
            ("Open Outlook.", "app outlook"),
            ("Go to YouTube.", "site youtube.com"),
            ("Can you open youtube.com?", "site youtube.com"),
            ("Open nos dot nl", "site nos.nl"),
            ("Now open Reddit for me", "site reddit.com"),
            ("Go to GitHub", "site github.com"),
            ("Open the Spotify website", "site open.spotify.com"),
            ("Open YouTube in Safari", "site youtube.com in safari"),
            ("Open Spotify", "app spotify"),
            ("Open my downloads folder.", "folder Downloads"),
            ("Open downloads", "folder Downloads"),
            ("Open the crew projects folder", "folder Crew Projects"),
            ("Open the Temp01 folder", "folder Temp01"),
            ("Open Wi-Fi settings", "settings wifi"),
            ("Go to the display settings", "settings displays"),
            ("Open settings", "app settings"),
            ("Search for cats.", "the web: cats"),
            ("Search for the best pizza in Amsterdam", "the web: the best pizza in Amsterdam"),
            ("Search the web for rock and roll", "the web: rock and roll"),
            ("Google how to tie a tie", "google: how to tie a tie"),
            ("Search YouTube for lofi beats", "youtube: lofi beats"),
            ("Look up minecraft houses on YouTube", "youtube: minecraft houses"),
            ("Search for flights in Comet", "the web: flights in comet"),
            ("Go to YouTube and search for cats", "youtube: cats"),
            ("Open YouTube in Safari and search for cats", "site youtube.com in safari + the web: cats"),
            ("Go to YouTube and open Notes", "site youtube.com + app notes"),
            ("Open Discord and turn on dark mode", r#"app discord + applescript {"script":"tell application \"System Events\" to tell appearance preferences to set dark mode to true"}"#),
            ("Turn the volume up and invert the colors", r#"volume {"by":10} + filter {"kind":"invert"}"#),
            ("Open Notes and then open Discord", "app notes + app discord"),
            ("Click Downloads.", "press downloads"),
            ("Click on the crop tool", "press crop"),
            ("Press the delete button", "press delete Button"),
            ("Double click Temp01", "press temp01 twice"),
            ("Right-click the photo tab", "press photo Tab right"),
            ("Open the file menu", "press file Menu"),
            ("Click the search bar", "press search Field"),
            ("Click next", "press next"),
            ("Where's the export button?", "show export"),
            ("Where is the crop tool?", "show crop"),
            ("Where is the exit?", "show exit strict"),
            ("Open comment", "app comet"),
            ("Go to Timers.", "press timers"),
            ("Switch to the inbox tab", "press inbox Tab"),
            ("Go to Amazon", "press amazon"),
            ("Click the second tab", "press second tab Tab"),
            ("Press the last link.", "press last link Link"),
            ("Click on the checkbox next to Bold", "press checkbox next to bold Check"),
            ("Click the button to the right of the search bar", "press button to the right of the search bar Button"),
            ("Open discard.", "app discord"),
            ("Where's downloads on my screen?", "show downloads"),
            ("Show me the export button", "show export"),
        ] {
            assert_eq!(told(&w, &here(said)), here(want), "{said}");
        }
        for said in [
            "open the door", "start a timer for five minutes", "what is Discord", "Open my email", "Open the comments", "Open cat", "Search for it", "Search for my report", "Search for the email from Leah", "Search for cats and open the first one", "Look up who won the game",
            "Look it up", "Find my keys", "Open it", "Click it", "Click here", "Click the first one", "Click the button", "Press delete", "Press X", "Press command", "Press enter twice", "Press command S and then enter", "Click ten times", "Where is Amsterdam?", "Where is my phone?", "Where are you?", "Show me the news",
            "Where can I find a good pizza?", "Go to sleep", "Go to sleep now", "Go to my Spotify playlist", "Click the second one", "Click the second result", "Click the button below it", "Click the first name field", "Open a new tab", "Open the newest file in my downloads", "Open Discord and write hello to Tom", "Open Safari and click the first link", "Search my browser for cats", "Open the desktop",
            "Send it", "Don't open Safari", "Search this page for cats", "Open Spotify and play music",
        ] {
            assert_eq!(told(&w, said), "AI", "{said}");
        }
    }

    #[test]
    fn does_what_a_button_says_without_the_ai() {
        let at = |front: &str| World { front: front.into(), ..world(None, "") };
        let named = |w: &World, said: &str| match steps(w, said).as_deref() {
            Some([Quick::Press(s)]) if matches!(s.place, Some(Spot::Does(..))) => s.name.clone(),
            Some([Quick::Event { title, .. }]) => title.clone(),
            Some(_) => "other".into(),
            None => "AI".into(),
        };
        for (front, said, want) in [
            ("comet", "Pause.", "pause"), ("comet", "Play. Play.", "play"), ("safari", "Okay, pause the video", "pause"), ("comet", "Stop this video", "pause"), ("comet", "Play the video.", "play"), ("comet", "Pause it", "pause"), ("comet", "Play it", "AI"),
            ("spotify", "Pause.", "other"), ("spotify", "Pause the video", "AI"), ("comet", "Play something calm", "AI"), ("comet", "Play this song on Spotify", "AI"),
            ("comet", "Like the video.", "like"), ("comet", "Like this", "AI"), ("comet", "Like.", "AI"), ("comet", "Like I said", "AI"), ("comet", "Dislike.", "dislike"), ("comet", "No, dislike this video", "dislike"), ("comet", "Unlike that post", "unlike"),
            ("comet", "Subscribe to this channel", "subscribe"), ("comet", "Subscribe", "AI"), ("comet", "Skip the ad", "skip ad"), ("comet", "Skip it", "AI"),
            ("microsoft outlook", "Flag it.", "flag"), ("microsoft outlook", "Archive this email", "archive"), ("microsoft outlook", "Archive", "AI"), ("microsoft outlook", "Refresh.", "sync"), ("mail", "Check for new mail", "sync"), ("discord", "Refresh", "AI"),
            ("calendar", "Change haircut to 10 a.m.", "haircut"), ("calendar", "Move the dentist to Monday at 3 pm", "dentist"), ("calendar", "Change it to ten a.m.", "AI"), ("calendar", "Move the dentist to three", "AI"), ("notes", "Change haircut to ten a.m.", "AI"), ("calendar", "Change the color to red", "AI"),
            ("comet", "Don't pause the video", "AI"), ("comet", "No, don't like the video", "AI"), ("comet", "Pause the video and open Notes", "AI"),
        ] {
            assert_eq!(named(&at(&here(front)), said), want, "{front}: {said}");
        }
        assert_eq!(named(&World { asked: true, ..at("comet") }, "Pause."), "AI");
        assert_eq!(["No, close a new tab and go to YouTube.", "Do whatever, close this tab.", "Turn up the sound for my, MacBook", "Well, turn the volume down on this Mac"].map(|t| told(&at("comet"), t)), [
            "press_keys cmd+w > open https://www.youtube.com",
            r#"press_keys {"keys":"cmd+w"}"#,
            r#"volume {"by":10}"#,
            r#"volume {"by":-10}"#,
        ]);
        assert!(["Up.", "Down.", "Refresh."].iter().all(|t| brief(&World { scrolled: Some(true), ..at("comet") }, t)) && brief(&at("notes"), "Mute.") && !["Play.", "Pause.", "Back.", "Comet"].iter().any(|t| brief(&at("comet"), t)));
    }

    #[test]
    fn finds_the_button_that_does_it() {
        let b = |n: &str, y: f64| thing(n, What::Button, [10.0, y, 60.0, 20.0]);
        let page = vec![b("like this video along with 66,113 other people", 10.0), b("Dislike this video", 40.0), b("Pause keyboard shortcut k", 70.0), b("Autoplay is on", 100.0), b("like this comment along with 3 other people", 130.0), b("Dislike this comment", 160.0), b("like this comment along with 9 other people", 190.0), thing("Pause and think", What::Text, [10.0, 220.0, 60.0, 20.0])];
        let hit = |all: &[Thing], front: &str, t: &str| match steps(&World { front: front.into(), ..world(None, "") }, t).unwrap().pop() {
            Some(Quick::Press(s)) => pick(all, &s).map(|t| t.names[0].clone()),
            _ => panic!("{t}"),
        };
        assert_eq!(["Like the video", "Dislike", "Pause", "Like this comment", "Play", "Dislike that comment"].map(|t| hit(&page, "comet", t).unwrap_or_default()), ["like this video along with 66,113 other people", "Dislike this video", "Pause keyboard shortcut k", "", "", "Dislike this comment"]);
        let shop = [b("Play all", 10.0), b("Play Night Bus", 40.0), b("Stop playback", 70.0)];
        assert_eq!((hit(&shop, "comet", "Play"), hit(&shop, "comet", "Pause").as_deref()), (None, Some("Stop playback")));
        let mail = [b("Send and receive all items", 10.0), b("Send", 40.0), b("Flag this message", 70.0), b("Flag", 100.0)];
        assert_eq!((hit(&mail, "microsoft outlook", "Refresh").as_deref(), hit(&mail, "microsoft outlook", "Flag it")), (Some("Send and receive all items"), None));
    }

    #[test]
    fn opens_an_email_by_its_place() {
        let row = |name: &str, at| thing(name, What::Row, at);
        let long = |who: &str| format!("Unread, Sender: {who}, Subject: What we said about the trip on Thursday, Hi, here is");
        let mut all: Vec<Thing> = (0..8).map(|i| row(&format!("Folder {i}"), [64.0, 137.0 + f64::from(i) * 28.0, 258.0, 28.0])).collect();
        all.push(row("Today", [328.0, 238.0, 250.0, 29.0]));
        let mail = |who: &str, y: f64, h: f64| row(&long(who), [336.0, y, 233.0, h]);
        all.extend([mail("Gone", 188.0, 12.0), mail("Leah", 267.0, 68.0), mail("Tom", 335.0, 68.0), mail("Support", 403.0, 68.0)]);
        let gets = |t: &str, all: &[Thing]| match press(&tidy(t)) {
            Some(Quick::Press(s)) => pick(all, &s).map(|t| t.names[0].clone()),
            _ => None,
        };
        for (said, who) in [("Press on the first email.", "Leah"), ("Open the second message", "Tom"), ("Click on the third mail", "Support")] {
            assert_eq!(gets(said, &all), Some(long(who)), "{said}");
        }
        // The last one is further down, and an app without such rows is for the AI.
        assert!(["Open the last email", "Open the first file", "Open the ninth email"].iter().all(|t| gets(t, &all).is_none()));
        assert!(gets("Open the first email", &all[..9]).is_none() && gets("Click the first row", &all[..8]).as_deref() == Some("Folder 0"));
        assert!(gets("Click new email", &all).is_none() && matches!(press("click new email"), Some(Quick::Press(s)) if s.name == "new email" && s.kind.is_none()));
    }

    #[test]
    fn goes_on_scrolling_without_the_ai() {
        assert_eq!(["(Scrolled up 5)", "(done: Opened Comet; Scrolled down 20)", "(done: Scrolled down 5; Clicked at 3,4)", "Scrolled up.", "(quiet)"].map(scrolled), [Some(true), Some(false), None, None, None]);
        let after = |up| World { front: "comet".into(), scrolled: Some(up), ..world(None, "") };
        for (up, said, want) in [(true, "Down.", 5), (false, "Up a bit", -2), (true, "More.", -5), (false, "Further", 5), (true, "Up a lot", -15)] {
            assert_eq!(told(&after(up), said), format!(r#"scroll {{"down":{want}}}"#), "{said}");
        }
        assert_eq!((told(&World { asked: true, ..after(true) }, "More."), told(&after(true), "Turn it up"), told(&after(true), "More apples")), ("AI".into(), "AI".into(), "AI".into()));
    }

    #[test]
    fn plain_orders_for_the_hands_need_no_ai() {
        let in_app = |front: &str| World { front: front.into(), ..world(None, "") };
        for (said, want) in [
            ("Scroll down.", r#"scroll {"down":5}"#),
            ("Can you scroll down a little bit, please?", r#"scroll {"down":2}"#),
            ("Scroll up a lot", r#"scroll {"down":-15}"#),
            ("Scroll further down the page", r#"scroll {"down":5}"#),
            ("Scroll to the right", "AI"),
            ("Scroll right", r#"scroll {"right":5}"#),
            ("Turn the volume up.", r#"volume {"by":10}"#),
            ("Volume down a bit", r#"volume {"by":-5}"#),
            ("Turn up the sound a lot", r#"volume {"by":25}"#),
            ("Set the volume to 30%.", r#"volume {"level":30}"#),
            ("Turn the volume down to 20 percent", r#"volume {"level":20}"#),
            ("Turn the volume up by 15", r#"volume {"by":15}"#),
            ("Mute.", r#"volume {"mute":true}"#),
            ("Unmute my Mac", r#"volume {"mute":false}"#),
            ("Next song.", r#"media {"action":"next"}"#),
            ("Skip this track", r#"media {"action":"next"}"#),
            ("Pause the music", r#"media {"action":"pause"}"#),
            ("Play.", r#"media {"action":"play"}"#),
            ("Copy this", r#"press_keys {"keys":"cmd+c"}"#),
            ("Paste it here", r#"press_keys {"keys":"cmd+v"}"#),
            ("Undo.", r#"press_keys {"keys":"cmd+z"}"#),
            ("Put the window on the left half of the screen", r#"window {"do":"left"}"#),
            ("Move Safari to the right", r#"window {"app":"safari","do":"right"}"#),
            ("Put the Notes window in the bottom half", r#"window {"app":"notes","do":"bottom"}"#),
            ("Maximize this window", r#"window {"do":"fill"}"#),
            ("Make the window fill the screen", r#"window {"do":"fill"}"#),
            ("Make Discord full screen", r#"window {"app":"discord","do":"fullscreen"}"#),
            ("Minimise Outlook", r#"window {"app":"outlook","do":"minimize"}"#),
            ("Minimize this window", r#"window {"do":"minimize"}"#),
            ("Minimize the risk", "AI"),
            ("Close the window", r#"window {"do":"close"}"#),
            ("Close the Notes window", r#"window {"app":"notes","do":"close"}"#),
            ("Hide Discord", r#"window {"app":"discord","do":"hide"}"#),
            ("Hide everything", r#"window {"app":"*","do":"hide"}"#),
            ("Bring all my windows back", r#"window {"app":"*","do":"show"}"#),
            ("Press Enter.", r#"press_keys {"keys":"return"}"#),
            ("Press the space key", r#"press_keys {"keys":"space"}"#),
            ("Press Command S", r#"press_keys {"keys":"cmd+s"}"#),
            ("Hit command shift T", r#"press_keys {"keys":"cmd+shift+t"}"#),
            ("Press the down arrow", r#"press_keys {"keys":"down"}"#),
            ("Select all", r#"press_keys {"keys":"cmd+a"}"#),
            ("Save this file", r#"press_keys {"keys":"cmd+s"}"#),
            ("Take a screenshot", r#"press_keys {"keys":"cmd+shift+3"}"#),
            ("Lock my Mac", r#"press_keys {"keys":"ctrl+cmd+q"}"#),
            ("Hold W for three seconds", r#"press_keys {"keys":"w","seconds":3}"#),
            ("Hold down the space bar for 2 seconds", r#"press_keys {"keys":"space","seconds":2}"#),
            ("Hold shift and W for five seconds", r#"press_keys {"keys":"shift+w","seconds":5}"#),
            ("Hold on for a second", "AI"),
            ("Scroll down until you see the word Comments", r#"scroll {"down":1,"to":"Comments"}"#),
            ("Scroll up to where it says Top stories", r#"scroll {"down":-1,"to":"Top stories"}"#),
            ("Scroll until you see a red car", "AI"),
        ] {
            assert_eq!(told(&in_app("microsoft outlook"), said), want, "{said}");
        }
        for (front, said, want) in [
            ("safari", "Open a new tab.", r#"press_keys {"keys":"cmd+t"}"#),
            ("comet", "Close this tab", r#"press_keys {"keys":"cmd+w"}"#),
            ("google chrome", "Go back", r#"press_keys {"keys":"cmd+["}"#),
            ("finder", "Go forward", r#"press_keys {"keys":"cmd+]"}"#),
            ("terminal", "New tab", if cfg!(windows) { r#"press_keys {"keys":"ctrl+shift+t"}"# } else { r#"press_keys {"keys":"cmd+t"}"# }),
            ("terminal", "Go back", "AI"),
            ("microsoft outlook", "Open a new tab", "AI"),
            ("microsoft outlook", "Go back", "AI"),
            ("comet", "Next tab", r#"press_keys {"keys":"ctrl+tab"}"#),
            ("comet", "Refresh the page", r#"press_keys {"keys":"cmd+r"}"#),
            ("comet", "Scroll to the top", r#"press_keys {"keys":"cmd+up"}"#),
            ("comet", "Scroll up all the way.", r#"press_keys {"keys":"cmd+up"}"#),
            ("comet", "Go all the way down", r#"press_keys {"keys":"cmd+down"}"#),
            ("finder", "Scroll up all the way", "AI"),
            ("comet", "Scroll.", r#"scroll {"down":5}"#),
            ("comet", "Down.", "AI"),
            ("comet", "Zoom in", r#"press_keys {"keys":"cmd+="}"#),
            ("comet", "Save", "AI"),
            ("finder", "Reload", "AI"),
            ("finder", "Scroll to the top", "AI"),
            ("terminal", "Clear the screen", "AI"),
            // The one button of that name; with none or several of them it is still for the AI.
            ("safari", "Pause", "press pause"),
            ("safari", "Pause the video", "press pause"),
        ] {
            assert_eq!(told(&in_app(&here(front)), said), want, "{front}: {said}");
        }
        for said in [
            "Don't scroll down", "Keep scrolling down", "Scroll down until you see the price", "Scroll down and click the first link", "Turn it up", "Turn up the heat", "Turn the brightness up", "Set the volume to 300", "Set a volume limit of 30", "Mute the microphone",
            "Mute this chat", "Play some jazz", "Play the next episode", "Stop the timer", "Next", "Next page", "Copy that", "Copy the link", "Copy this to my notes", "Undo that", "Undo the last three changes", "Paste it in the subject", "Move the window to the other screen", "Move it to the left", "Move the window to the top",
            "Move the file to the left folder", "Put a blue circle in the middle", "Fill the screen with red", "Close all tabs", "Close all windows", "Hide this", "Hide the comments", "Make the text bigger", "Go full screen",
        ] {
            assert_eq!(told(&in_app("safari"), said), "AI", "{said}");
        }
    }

    #[test]
    fn changes_what_is_on_the_screen_without_the_ai() {
        let color = |find: &str, how: &str, color: &str| format!(r#"recolor {{"changes":[{{"{how}":"{color}","find":"{find}"}}]}}"#);
        for (said, want) in [
            ("Make my screen darker.", r#"filter {"amount":50,"kind":"dim"}"#.to_string()),
            ("Make the screen a bit brighter", r#"filter {"amount":30,"kind":"brighten"}"#.into()),
            ("Make the screen a lot darker", r#"filter {"amount":75,"kind":"dim"}"#.into()),
            ("Turn my screen pink", r#"filter {"color":"pink","kind":"tint"}"#.into()),
            ("Make the screen dark blue", r#"filter {"color":"dark blue","kind":"tint"}"#.into()),
            ("Make the screen normal again", "clear_marks {}".into()),
            ("Clear the screen", "clear_marks {}".into()),
            ("Hide the dock", r#"applescript {"script":"tell application \"System Events\" to tell dock preferences to set autohide to true"}"#.into()),
            ("Switch to light mode", r#"applescript {"script":"tell application \"System Events\" to tell appearance preferences to set dark mode to false"}"#.into()),
            ("Turn dark mode off", r#"applescript {"script":"tell application \"System Events\" to tell appearance preferences to set dark mode to false"}"#.into()),
            ("Make the word Total blue", color("Total", "color", "blue")),
            ("Color the words Sign in light green", color("Sign in", "color", "light green")),
            ("Highlight the word invoice", color("invoice", "background", "yellow")),
            ("Highlight the word invoice in pink", color("invoice", "background", "pink")),
            ("Change the word sale to red", color("sale", "color", "red")),
            ("Change the word sale to free", r#"replace_text {"changes":[{"find":"sale","with":"free"}]}"#.into()),
            ("Make the word sale say sold out", r#"replace_text {"changes":[{"find":"sale","with":"sold out"}]}"#.into()),
            ("Remove the word sale", r#"remove {"things":[{"find":"sale"}]}"#.into()),
            ("Make the word sale disappear", r#"remove {"things":[{"find":"sale"}]}"#.into()),
        ] {
            assert_eq!(told(&world(None, ""), said), here(&want), "{said}");
        }
        let hello = told(&world(None, ""), "Write Hello & welcome on my screen");
        assert!(hello.starts_with("draw ") && hello.contains(">Hello &amp; welcome<"), "{hello}");
        crate::paint::drawing(&banner("a < b & c")).unwrap();
        for said in [
            "What is dark mode", "Don't invert the colors", "Is dark mode on", "Make the screen black", "Turn off the screen", "Turn the screen", "Make the word bigger", "Make the word blue", "Make the title red", "Make the text green", "Write a poem on my screen", "Write this on my screen", "Write hello", "Remove the last word", "Hide the button",
        ] {
            assert_eq!(told(&world(None, ""), said), "AI", "{said}");
        }
    }

    #[test]
    fn knows_the_site_by_the_title_of_the_window() {
        for (title, want) in [
            ("cats - YouTube - Comet", Some("youtube.com")), ("(3) lofi beats – YouTube", Some("youtube.com")), ("reddit | the front page", Some("reddit.com")), ("How YouTube works - BBC News", None), ("Claude", None), ("New Tab", None), ("", None),
        ] {
            assert_eq!(showing(title).as_deref(), want, "{title}");
        }
    }

    #[test]
    fn a_search_belongs_to_the_site_that_is_open() {
        assert_eq!(told(&world(Some("youtube.com"), ""), "Search for cats"), "youtube: cats");
        assert_eq!(told(&world(Some("youtube.com"), ""), "Search the web for cats"), "the web: cats");
        assert_eq!(told(&world(Some("duckduckgo.com"), ""), "Search for cats"), "the web: cats");
        assert_eq!(told(&world(Some("some-shop.nl"), ""), "Search for shoes"), "AI");
        // The user's own rules about the web are for the AI to follow.
        assert_eq!(told(&world(None, "Always search in Comet"), "Search for cats"), "AI");
        assert_eq!(told(&world(None, "Open YouTube in Safari"), "Go to YouTube"), "AI");
        assert_eq!(told(&world(None, "Open YouTube in Safari"), "Go to Reddit"), "site reddit.com");
        let ruled = |r: &str| World { ruled: about(&r.to_lowercase()), ..world(None, "") };
        assert_eq!(told(&ruled("Always open Discord in full screen"), "Open Discord"), "AI");
        assert_ne!(told(&ruled("Always open Discord in full screen"), "Open Spotify"), "AI");
        assert_ne!(told(&ruled("Never use Safari"), "Open Safari"), "AI");
    }

    #[test]
    fn every_address_is_one() {
        for (names, url, find) in SITES {
            assert!(web::address(url).is_some() && url.starts_with("https://") && (find.is_empty() || find.starts_with("https://")), "{names}");
        }
        let Some(Quick::Search { url, .. }) = steps(&world(None, ""), "Search Spotify for lofi & chill").unwrap().pop() else { panic!() };
        assert_eq!(url, "https://open.spotify.com/search/lofi%20%26%20chill");
    }

    fn thing(name: &str, what: What, at: [f64; 4]) -> Thing {
        Thing { names: vec![name.into()], what, at, path: Vec::new(), value: String::new(), el: None }
    }

    #[test]
    fn only_a_single_match_counts() {
        let sought = |t: &str| match steps(&world(None, ""), t).unwrap().pop() {
            Some(Quick::Press(s) | Quick::Show(s)) => s,
            _ => panic!("{t}"),
        };
        let all = vec![
            thing("Export…", What::Button, [10.0, 10.0, 60.0, 20.0]),
            thing("Export", What::Text, [20.0, 12.0, 40.0, 16.0]),
            thing("Save", What::Button, [100.0, 10.0, 60.0, 20.0]),
            thing("Save", What::Button, [100.0, 300.0, 60.0, 20.0]),
            thing("New mail", What::Button, [200.0, 10.0, 60.0, 20.0]),
            thing("Settings", What::Tab, [300.0, 10.0, 60.0, 20.0]),
            thing("Settings", What::Link, [300.0, 200.0, 60.0, 20.0]),
            thing("Your downloads are ready", What::Text, [300.0, 400.0, 160.0, 20.0]),
            thing("Exit", What::Text, [300.0, 500.0, 60.0, 20.0]),
            thing("Add a subject", What::Field, [10.0, 600.0, 600.0, 20.0]),
        ];
        let hit = |t: &str| pick(&all, &sought(t)).map(|t| (t.names[0].clone(), t.what));
        assert_eq!(hit("Click export"), Some(("Export…".into(), What::Button)));
        assert_eq!(hit("Where is the export button?"), Some(("Export…".into(), What::Button)));
        assert_eq!(hit("Click save"), None);
        assert_eq!(hit("Click mail"), Some(("New mail".into(), What::Button)));
        assert_eq!(hit("Click settings"), None);
        assert_eq!(hit("Click the settings tab"), Some(("Settings".into(), What::Tab)));
        assert_eq!(hit("Click downloads"), None);
        assert_eq!(hit("Where is the exit?"), None);
        assert_eq!(hit("Click exit"), Some(("Exit".into(), What::Text)));
        assert_eq!(hit("Click the subject field"), Some(("Add a subject".into(), What::Field)));
        assert_eq!(hit("Click cancel"), None);
    }

    #[test]
    fn tells_half_a_name_from_a_whole_one() {
        let mut w = world(None, "");
        w.apps.push(("Disk Utility".into(), PathBuf::from("/Disk Utility.app")));
        assert!(half(&w, "Open Disk."));
        for t in ["Open Discord.", "Open Disk Utility", "Open Chrome", "Open Outlook", "Open YouTube", "What time is it?"] {
            assert!(!half(&w, t), "{t}");
        }
    }

    #[test]
    fn knows_what_only_leads_somewhere() {
        let to = |rest: &str, part: Option<&str>| match leads(rest, part) {
            Some((Quick::Press(s), _)) => Some(s.name),
            _ => None,
        };
        assert_eq!(to("go to inbox and write", Some("go to inbox")).as_deref(), Some("inbox"));
        assert_eq!(to("go to my inbox and write", Some("go to my inbox")).as_deref(), Some("inbox"));
        assert_eq!(to("add a card called Essay", None).as_deref(), Some("New card | Add a card | Add card | Create card"));
        assert_eq!(to("open the School board, add", Some("open the School board")).as_deref(), Some("school board | school"));
        // "Go to in" may still become another word.
        assert_eq!(to("go to in", None), None);
        for t in ["write a mail to Sam", "Write an email about", "compose a new mail for Leah", "make a new e-mail to"] {
            assert!(to(t, None).is_some_and(|n| n.starts_with("New Mail")), "{t}");
        }
        for (t, part) in [("write a mailbox rule", None), ("write a message to Sam", None), ("send a mail to Sam", None), ("delete the first mail and", Some("delete the first mail")), ("click send and", Some("click send")), ("write mail", None), ("add a friend and", Some("add a friend")), ("add a cardboard box", None)] {
            assert_eq!(to(t, part), None, "{t}");
        }
    }

    #[test]
    fn takes_only_what_was_said_word_for_word() {
        let of = |t: &str| says(t).into_iter().map(|(f, t)| format!("{f}={t}")).collect::<Vec<_>>().join("; ");
        for (t, is) in [
            ("Open Outlook and go to inbox and write a mail to sam@example.com about dragons.", "To=sam@example.com; Subject=Dragons"),
            ("Write an email to Robert about the trip to Norway", "Subject=Trip to Norway"),
            ("Write a mail to my teacher about my new bike.", "Subject=My new bike"),
            ("Write a mail to sam@example.com that dinner is at 8", "To=sam@example.com"),
            ("Write a mail to sam@example.com about dragons and ask if he likes them", "To=sam@example.com"),
            ("Write a mail to sam@example.com and leah@example.com about dragons", ""),
            ("Write a mail to sam@example.com", "To=sam@example.com"),
            ("Write a mail to Sam at example.com about dragons", ""),
            ("Write a mail to sam@example.com. about dragons", ""),
            ("Write a mail to Leah about it", ""),
            ("Write a mail to Leah about dragons, but don't send it", ""),
            ("Write a mail to Leah about how dragons fly", ""),
            ("Write a mail to Leah saying hello and ask about dragons", ""),
            ("Add a card called math homework.", "Title=Math homework"),
            ("Add a card called history essay, write in the description that it is about Rome", ""),
            ("Add a task called buy milk tomorrow", ""),
            ("Create an event called dinner", ""),
            ("Tell me about dragons", ""),
        ] {
            assert_eq!(of(t), is, "{t}");
        }
    }

    #[test]
    fn finds_what_the_ai_has_not_seen_yet() {
        let at = |y: f64| [100.0, y, 200.0, 20.0];
        let before = vec![thing("To Do", What::Button, at(10.0)), thing("Subject", What::Button, at(40.0)), thing("Inbox", What::Text, at(70.0)), thing("Archive 12 unread", What::Button, at(100.0))];
        let mut after = before.clone();
        after.extend([thing("To Recipients", What::Field, at(200.0)), thing("Subject", What::Field, at(230.0)), thing("Type your message here", What::Field, at(260.0)), thing("You can add friends with their Discord username.", What::Field, at(290.0))]);
        let sure = |all: &[Thing], n: &str| surely(all, n).map(|t| t.at[1]);
        let near = |all: &[Thing], n: &str| called(all, n).map(|t| t.at[1]);
        assert_eq!((sure(&before, "To field"), sure(&before, "Subject field"), near(&before, "To field")), (None, None, None));
        assert_eq!((sure(&after, "To field"), sure(&after, "Subject field"), near(&after, "Inbox")), (Some(200.0), Some(230.0), Some(70.0)));
        assert_eq!((sure(&after, "Archive"), near(&after, "Archive")), (None, Some(100.0)));
        assert_eq!(sure(&after, "Message body | Type your message here"), Some(260.0));
        assert_eq!(sure(&after, "You can add friends with their Discord username. field"), Some(290.0));
        // What is typed must not go to the Message menu, or to the column that is called Subject.
        let menus = [thing("Message", What::Menu, at(5.0)), thing("Subject", What::Button, at(40.0)), thing("Type your message here", What::Field, at(260.0))];
        assert_eq!((near(&menus, "Message field | iMessage field"), near(&menus, "Subject field"), near(&menus[..2], "Message field")), (Some(260.0), None, None));
        assert_eq!((near(&after, "Sent | Outbox"), near(&after, "")), (None, None));
    }

    #[test]
    fn finds_by_place_only_what_is_clear() {
        let hit = |all: &[Thing], t: &str| {
            let Some(Quick::Press(s)) = steps(&world(None, ""), t).unwrap().pop() else { panic!("{t}") };
            pick(all, &s).map(|t| t.names[0].clone())
        };
        let mut all = vec![
            thing("Alarms", What::Tab, [300.0, 10.0, 60.0, 20.0]),
            thing("World", What::Tab, [200.0, 10.0, 60.0, 20.0]),
            thing("Timers", What::Tab, [400.0, 10.0, 60.0, 20.0]),
            thing("Name", What::Text, [100.0, 100.0, 60.0, 20.0]),
            thing("Your name", What::Field, [200.0, 100.0, 200.0, 20.0]),
            thing("Address", What::Text, [100.0, 140.0, 60.0, 20.0]),
            thing("Your address", What::Field, [200.0, 140.0, 200.0, 20.0]),
            thing("Save", What::Button, [200.0, 200.0, 60.0, 20.0]),
            thing("Cancel", What::Button, [100.0, 200.0, 60.0, 20.0]),
            thing("Help", What::Button, [200.0, 400.0, 60.0, 20.0]),
        ];
        assert_eq!((hit(&all, "Click the first tab").as_deref(), hit(&all, "Click the second tab").as_deref(), hit(&all, "Click the last tab").as_deref()), (Some("World"), Some("Alarms"), Some("Timers")));
        assert_eq!((hit(&all, "Click the fourth tab"), hit(&all, "Click the second button"), hit(&all, "Click the first link")), (None, None, None));
        assert_eq!(hit(&all, "Click the second field").as_deref(), Some("Your address"));
        assert_eq!(hit(&all, "Click the field next to address").as_deref(), Some("Your address"));
        assert_eq!(hit(&all, "Click the button below your address").as_deref(), Some("Save"));
        assert_eq!(hit(&all, "Press the button left of save").as_deref(), Some("Cancel"));
        assert_eq!((hit(&all, "Press the button right of save"), hit(&all, "Click the button below nothing")), (None, None));
        // Two on that side, about as close: which one is a guess.
        all.push(thing("Reset", What::Button, [270.0, 200.0, 60.0, 20.0]));
        assert_eq!(hit(&all, "Click the button below your address"), None);
        all.push(thing("World", What::Tab, [201.0, 10.0, 58.0, 20.0]));
        assert_eq!(hit(&all, "Click the first tab"), None);
    }
}
