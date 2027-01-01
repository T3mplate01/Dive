// Games against others: who is on the other side is worked out here, before the AI gets to see any of it. It is told that and nothing else: names and ratings stay on this Mac.
use crate::engine::{Shared, lock};
use crate::quick::{self, Thing, What};
use crate::{ax, mac, mcp, private};
use serde_json::json;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Foe {
    Bot,
    Person,
    Unsure,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Game {
    foe: Foe,
    over: bool,
}

impl Game {
    // Against a person the AI sees nothing of a game that is still going on, so it cannot help with it either.
    fn open(self) -> bool {
        self.foe == Foe::Bot || self.over
    }

    fn told(self) -> &'static str {
        match (self.foe, self.over) {
            (Foe::Bot, false) => " A game is on the screen, against: bot. You may help with it. The names and ratings are black on purpose.",
            (Foe::Bot, true) => " A finished game is on the screen, against: bot. The names and ratings are black on purpose.",
            (Foe::Person, false) => " A live game is on the screen, against: real player. It is black on purpose: no moves or other help with it.",
            (Foe::Unsure, false) => " A live game is on the screen, against: not sure, which counts as a real player. It is black on purpose: no moves or other help with it.",
            (Foe::Unsure, true) => " A finished game is on the screen, against: not sure. You may go through it. The names and ratings are black on purpose.",
            (Foe::Person, true) => " A finished game is on the screen, against: real player. You may go through it. The names and ratings are black on purpose.",
        }
    }
}

const HIDDEN: &str = "Not done: who the user plays against, their rating and a live game stay hidden from you. Go by the note about the game, and look for no other way";
// How long a reading counts while the window keeps its title and place.
const FRESH: Duration = Duration::from_millis(700);
const READS: Duration = Duration::from_millis(600);
const SITES: [&str; 2] = ["chess.com", "lichess.org"];
const SCORES: [&str; 4] = ["1-0", "0-1", "½-½", "1/2-1/2"];
const TITLES: [&str; 12] = ["GM", "IM", "FM", "CM", "NM", "LM", "WGM", "WIM", "WFM", "WCM", "WNM", "BOT"];
// Pages of Lichess with a name as long as the number of a game.
const NO_GAME: [&str; 7] = ["training", "analysis", "practice", "streamer", "features", "timeline", "insights"];

struct Page {
    pid: i32,
    title: String,
    at: [f64; 4],
    read: Instant,
    game: Option<Game>,
    // None: all of the window.
    hide: Option<Vec<Thing>>,
    // Where those were.
    places: Vec<[f64; 4]>,
}

static PAGES: Mutex<Vec<Page>> = Mutex::new(Vec::new());

fn of_a_site(title: &str) -> bool {
    let t = title.to_lowercase();
    t.contains("chess.com") || t.contains("lichess")
}

// Only what the site itself says counts, in the address or the title of the page: a player can call themselves anything, but cannot change those.
fn judge(url: &str, title: &str, all: &[Thing]) -> Option<Game> {
    let rest = url.split_once("://")?.1.split(['?', '#']).next()?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let on = |site: &str| host == site || host.strip_suffix(site).is_some_and(|h| h.ends_with('.'));
    let path: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if on(SITES[0]) {
        chess_com(&path, all)
    } else if on(SITES[1]) {
        lichess(&path, title, all)
    } else {
        None
    }
}

fn number(t: &str) -> bool {
    !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit())
}

fn chess_com(path: &[&str], all: &[Thing]) -> Option<Game> {
    // "/nl/play/online"
    let path = if path.first().is_some_and(|p| p.len() == 2) { &path[1..] } else { path };
    let foe = match path {
        ["play", "computer" | "coach", ..] | ["game", "computer", ..] | ["analysis", "game", "computer", ..] => Foe::Bot,
        ["game", "live" | "daily", ..] | ["analysis", "game", "live" | "daily", ..] => Foe::Person,
        ["play", _, ..] | ["game" | "live" | "variants", ..] | ["analysis", "game", ..] | ["puzzles", "battle", ..] => Foe::Unsure,
        _ => return None,
    };
    let review = || all.iter().any(|t| matches!(t.what, What::Link | What::Button) && t.names.iter().any(|n| n.starts_with("Game Review")));
    Some(Game { foe, over: scored(all) && (path[0] == "analysis" || review()) })
}

fn parts(title: &str) -> Vec<&str> {
    title.split(" • ").flat_map(|p| p.split(" - ")).flat_map(|p| p.split(" | ")).map(str::trim).collect()
}

fn lichess(path: &[&str], title: &str, all: &[Thing]) -> Option<Game> {
    let first = path.first()?;
    let id = matches!(first.len(), 8 | 12) && first.bytes().all(|b| b.is_ascii_alphanumeric()) && !NO_GAME.contains(first);
    if !id && !["game", "tv", "racer"].contains(first) {
        return None;
    }
    let parts = parts(title);
    // Names there have no spaces, so nobody can be called "Stockfish level 3" or "BOT maia1".
    let bot = |p: &&str| {
        let w: Vec<&str> = p.split_whitespace().collect();
        w.windows(3).any(|w| w[0] == "Stockfish" && w[1] == "level" && number(w[2])) || matches!(w[..], [_, "BOT", _])
    };
    let foe = if parts.iter().any(bot) {
        Foe::Bot
    } else if parts.iter().any(|p| p.starts_with("Play ")) {
        Foe::Person
    } else {
        Foe::Unsure
    };
    Some(Game { foe, over: parts[0] == "Game Over" || scored(all) })
}

fn row(a: &[f64; 4], b: &[f64; 4]) -> bool {
    (quick::middle(a).1 - quick::middle(b).1).abs() < 10.0
}

// The result of the game. In a chat somebody can write that too, but there it comes after a name.
fn scored(all: &[Thing]) -> bool {
    let said = |t: &Thing| all.iter().any(|o| matches!(o.what, What::Link | What::Button) && row(&o.at, &t.at) && o.at[0] < t.at[0] && t.at[0] - o.at[0] - o.at[2] < 60.0);
    all.iter().any(|t| t.what == What::Text && t.names.iter().any(|n| SCORES.contains(&n.as_str())) && !said(t))
}

fn rating(t: &str) -> bool {
    let t = t.trim().trim_start_matches('(').trim_end_matches(')').trim_end_matches('?');
    matches!(t.len(), 3 | 4) && number(t)
}

// Everything on the page that tells who plays or how good they are.
fn telling(title: &str, all: &[Thing]) -> Vec<Thing> {
    let mut names: Vec<String> = Vec::new();
    for p in parts(title) {
        let p = p.rsplit_once(": ").map_or(p, |p| p.1);
        let sides: Vec<&str> = match p.split_once(" vs ").or_else(|| p.split_once(" vs. ")) {
            Some((a, b)) => vec![a, b],
            None => p.strip_prefix("Play ").filter(|_| title.contains("lichess")).into_iter().collect(),
        };
        names.extend(sides.iter().filter(|s| !s.contains("Stockfish level")).filter_map(|s| s.split_whitespace().last()).map(str::to_lowercase));
    }
    for r in all.iter().filter(|t| t.names.iter().any(|n| rating(n))) {
        let gap = |t: &Thing| r.at[0] - t.at[0] - t.at[2];
        let left = all.iter().filter(|t| matches!(t.what, What::Text | What::Link | What::Button) && row(&t.at, &r.at) && (-4.0..60.0).contains(&gap(t)) && !t.names.iter().any(|n| rating(n)));
        names.extend(left.min_by(|a, b| gap(a).total_cmp(&gap(b))).map(|t| t.names[0].to_lowercase()));
    }
    names.retain(|n| n.chars().count() > 1);
    let named = |n: &str| {
        let n = n.to_lowercase();
        let edge = |c: Option<char>| !c.is_some_and(char::is_alphanumeric);
        names.iter().any(|p| n.match_indices(p.as_str()).any(|(i, _)| edge(n[..i].chars().next_back()) && edge(n[i + p.len()..].chars().next())))
    };
    let tells = |n: &String| rating(n) || TITLES.contains(&n.as_str()) || n.starts_with("Avatar") || n.contains("Stockfish level") || named(n);
    all.iter().filter(|t| t.what != What::Menu && t.names.iter().chain([&t.value]).any(tells)).cloned().collect()
}

// Chromium cuts the middle out of a long title: "Chess: Hikaru vs OhanyanEmin…s - 190705388326 - Chess.com".
fn shows(window: &str, title: &str) -> bool {
    let cut = |(start, end): (&str, &str)| {
        let tail = title.strip_prefix(start).and_then(|rest| rest.char_indices().skip(1).map(|(i, _)| &rest[i..]).find(|t| end.starts_with(t)));
        !start.is_empty() && tail.is_some_and(|t| t.chars().count() > 8)
    };
    !title.is_empty() && (window.contains(title) || window.split_once('…').is_some_and(cut))
}

// Of the pages in a window, the one that has a game, or None if there is none. An error when that cannot be told, or not which of them shows.
fn playing<'a>(window: &str, pages: &'a [(String, String)]) -> Result<Option<&'a (String, String)>, ()> {
    let games: Vec<_> = pages.iter().filter(|p| judge(&p.0, &p.1, &[]).is_some()).collect();
    match games[..] {
        [] if of_a_site(window) && !pages.iter().any(|p| shows(window, &p.1) && !p.0.is_empty()) => Err(()),
        [] => Ok(None),
        [one] if shows(window, &one.1) => Ok(Some(one)),
        _ => Err(()),
    }
}

// Whatever cannot be read for certain is a live game against somebody, and all of it stays hidden.
fn read(w: &mac::Named) -> Page {
    let page = |game, hide| Page { pid: w.pid, title: w.title.clone(), at: w.at, read: Instant::now(), game, hide, places: Vec::new() };
    let unknown = || page(Some(Game { foe: Foe::Unsure, over: false }), None);
    let front = |p: &ax::Pages| p.1.iter().zip(w.at).all(|(a, b)| (a - b).abs() < 2.0);
    let Some(pages) = ax::pages(w.pid).filter(front) else {
        // Any other window of a browser that does not answer is no game as far as anyone can see.
        return if of_a_site(&w.title) { unknown() } else { page(None, Some(Vec::new())) };
    };
    let (url, title) = match playing(&w.title, &pages.0) {
        Ok(Some(p)) => p,
        Ok(None) => return page(None, Some(Vec::new())),
        Err(()) => return unknown(),
    };
    let (all, whole) = ax::things(w.pid, READS);
    let (game, hide) = (judge(url, title, &all), telling(title, &all));
    // It may have become another page meanwhile.
    if ax::pages(w.pid).as_ref() != Some(&pages) {
        return unknown();
    }
    page(game, Some(hide).filter(|h| whole && !h.is_empty() && game.is_some_and(Game::open)))
}

// What of these windows must not get to the AI, in points.
pub fn areas(windows: &[mac::Named]) -> Vec<[f64; 4]> {
    if mcp::dry() {
        return pretended();
    }
    let mut pages = lock(&PAGES);
    let is = |p: &Page, w: &mac::Named| p.pid == w.pid && p.title == w.title && p.at == w.at;
    pages.retain(|p| windows.iter().any(|w| is(p, w)));
    let mut all = Vec::new();
    let may = |w: &&mac::Named| w.at[2] > 60.0 && w.at[3] > 60.0 && (of_a_site(&w.title) || quick::BROWSERS.contains(&w.app.to_lowercase().as_str()));
    for w in windows.iter().filter(may) {
        let places = |p: &Page| p.hide.as_ref()?.iter().map(ax::place).collect::<Option<Vec<_>>>();
        // Once anything moved, as when scrolling, something new may have come into view.
        let known = pages.iter().find(|p| is(p, w) && p.read.elapsed() < FRESH).filter(|p| p.hide.is_none() || places(p).is_some_and(|at| at == p.places));
        let hides = |p: &Page| p.hide.as_ref().map(|_| p.places.clone());
        let found = match known {
            Some(p) => hides(p),
            None => {
                let mut p = read(w);
                match places(&p) {
                    Some(at) => p.places = at,
                    None => p.hide = None,
                }
                let found = hides(&p);
                pages.retain(|p| !is(p, w));
                pages.push(p);
                found
            }
        };
        match found {
            Some(at) => all.extend(at.into_iter().map(|[x, y, w, h]| [x - 4.0, y - 4.0, w + 8.0, h + 8.0])),
            None => all.push(w.at),
        }
    }
    all
}

// For rehearsals: the address and the title of a page that would be on the screen.
fn pretended() -> Vec<[f64; 4]> {
    let Some((url, title)) = std::env::var("DIVE_GAME").ok().and_then(|g| g.split_once(' ').map(|(u, t)| (u.to_string(), t.to_string()))) else { return Vec::new() };
    let all = quick::pretended().unwrap_or_default();
    let game = judge(&url, &title, &all);
    *lock(&PAGES) = vec![Page { pid: 0, title: title.clone(), at: [0.0; 4], read: Instant::now(), game, hide: None, places: Vec::new() }];
    match game {
        Some(g) if !g.open() => vec![[0.0, 0.0, f64::MAX, f64::MAX]],
        Some(_) => telling(&title, &all).iter().map(|t| t.at).collect(),
        None => Vec::new(),
    }
}

// What the AI is told about the games that showed when the areas were last worked out.
pub fn told() -> String {
    let mut all: Vec<&str> = lock(&PAGES).iter().filter_map(|p| p.game).map(Game::told).collect();
    all.dedup();
    all.concat()
}

// The same for a request without a picture.
pub fn note() -> String {
    private::areas();
    let t = told();
    if t.is_empty() { t } else { format!("[{}] ", t.trim()) }
}

// Who is on the other side, for the user. With more than one game, the one that keeps the most hidden.
fn rival() -> &'static str {
    let foes: Vec<Foe> = lock(&PAGES).iter().filter_map(|p| p.game).map(|g| g.foe).collect();
    [(Foe::Person, "real player"), (Foe::Unsure, "not sure"), (Foe::Bot, "bot")].iter().find(|f| foes.contains(&f.0)).map_or("", |f| f.1)
}

// Shows the user what the AI is told, for as long as Dive's own window is there to show it.
pub fn serve(sh: &Shared) {
    let (me, mut last) = (std::process::id() as i32, "");
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if !mcp::dry() && !mac::named_windows().iter().any(|w| w.pid == me && w.title == "Dive") {
            continue;
        }
        private::areas();
        let now = rival();
        if now != last {
            last = now;
            sh.log(if now.is_empty() { "No game on the screen any more".into() } else { format!("Game on the screen, opponent: {now}") });
            sh.send(json!({ "t": "game", "v": now }));
        }
    }
}

pub fn covers((x, y): (f64, f64)) -> bool {
    !told().is_empty() && private::areas().iter().any(|([l, t, w, h], _)| x >= *l && y >= *t && x < l + w && y < t + h)
}

// A page of a game, read out of sight, would tell it all.
pub fn page(url: &str) -> Result<(), String> {
    judge(url, "", &[]).map_or(Ok(()), |_| Err(HIDDEN.into()))
}

pub fn guards(tool: &str, what: &str) -> Result<(), String> {
    if !["shell", "applescript", "press_keys"].contains(&tool) || !around(true, tool, what) {
        return Ok(());
    }
    private::areas();
    if around(!told().is_empty(), tool, what) { Err(HIDDEN.into()) } else { Ok(()) }
}

// Ways to a name or a board that do not go through a picture.
fn around(showing: bool, tool: &str, what: &str) -> bool {
    let t = what.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|w| t.contains(w));
    if tool == "press_keys" {
        let keys: Vec<&str> = t.split('+').map(str::trim).collect();
        if cfg!(windows) {
            return showing && (keys.iter().any(|k| ["printscreen", "prtsc", "prtscn"].contains(k)) || keys.contains(&"shift") && keys.contains(&"s") && ["win", "windows"].iter().any(|k| keys.contains(k)));
        }
        return showing && keys.contains(&"shift") && ["cmd", "command"].iter().any(|k| keys.contains(k)) && ["3", "4", "5"].iter().any(|k| keys.contains(k));
    }
    let fetches = has(&SITES) && has(&["curl", "wget", "python", "node ", "ruby", "perl", "javascript"])
        || cfg!(windows) && has(&SITES) && t.split(|c: char| !c.is_alphanumeric() && c != '-').any(|w| ["invoke-webrequest", "invoke-restmethod", "iwr", "irm", "webclient", "httpclient"].contains(&w));
    let asks = has(&["javascript", "url of", "title of", "name of", "text of", "source of", "contents", "ui element", "static text"]);
    fetches || showing && asks && (t.contains("system events") || quick::BROWSERS.iter().any(|b| t.contains(&format!("\"{b}"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(what: What, name: &str, at: [f64; 4]) -> Thing {
        Thing { names: vec![name.into()], what, at, path: Vec::new(), value: String::new(), el: None }
    }

    const NONE: &[Thing] = &[];

    #[test]
    fn a_bot_only_when_the_site_says_so() {
        let foe = |url: &str, title: &str| judge(url, title, NONE).map(|g| g.foe);
        for (url, title) in [
            ("https://www.chess.com/play/computer", "Play Chess Online Against the Computer - Chess.com"),
            ("https://www.chess.com/nl/play/computer?x=1", ""),
            ("https://www.chess.com/play/coach", "Play Chess with a Virtual Coach - Chess.com"),
            ("https://lichess.org/game/mTkEbJjR", "Your turn - Play Stockfish level 1 • lichess.org"),
            ("https://lichess.org/mTkEbJjR", "Jouw beurt - Speel Stockfish level 8 • lichess.org"),
            ("https://lichess.org/mTkEbJjRabcd", "Waiting for opponent - Play BOT maia1 • lichess.org"),
        ] {
            assert_eq!(foe(url, title), Some(Foe::Bot), "{url} {title}");
        }
        for (url, title) in [
            // Whatever a player calls themselves.
            ("https://lichess.org/game/mTkEbJjR", "Your turn - Play BOT • lichess.org"),
            ("https://lichess.org/game/mTkEbJjR", "Your turn - Play Stockfish • lichess.org"),
            ("https://lichess.org/game/mTkEbJjR", "Your turn - Play Stockfish_level_3 • lichess.org"),
            ("https://lichess.org/tv", "Top Rated TV: BOT one vs two • lichess.org"),
            ("https://www.chess.com/game/123456", "Chess: BOT vs computer - 123456 - Chess.com"),
            ("https://www.chess.com/game/live/123456", "Play Chess Online Against the Computer - Chess.com"),
            ("https://www.chess.com/play/online", "Play Chess Online for FREE - 2 Player Chess - Chess.com"),
            ("https://www.chess.com/play/online/computer", ""),
            ("https://www.chess.com/play/online?opponent=/play/computer", ""),
            ("https://www.chess.com/puzzles/battle", ""),
        ] {
            assert!(foe(url, title).is_some_and(|f| f != Foe::Bot), "{url} {title}");
        }
        for url in ["https://www.chess.com/", "https://www.chess.com/play", "https://www.chess.com/puzzles/rated", "https://lichess.org/training", "https://lichess.org/analysis", "https://lichess.org/@/someone", "https://notchess.com/play/computer", "https://chess.com.example.com/game/1", "https://example.com/?u=chess.com/play/computer", ""] {
            assert_eq!(foe(url, "Your turn - Play Stockfish level 1 • lichess.org"), None, "{url}");
        }
    }

    #[test]
    fn unsure_which_page_shows_is_hidden() {
        let p = |url: &str, title: &str| (url.to_string(), title.to_string());
        let (bot, live, panel) = (p("https://www.chess.com/play/computer", "Against the Computer - Chess.com"), p("https://www.chess.com/game/live/1", "Chess: a vs b - Chess.com"), p("chrome-extension://x", "Comet"));
        let window = "Against the Computer - Chess.com - Comet";
        assert_eq!(playing(window, &[panel.clone(), bot.clone()]), Ok(Some(&bot)));
        // Two games side by side, or one beside the page the window is named after.
        assert!(playing(window, &[bot.clone(), live.clone()]).is_err() && playing("News - Comet", &[p("https://a.nl", "News"), live]).is_err());
        assert!(playing(window, &[]).is_err() && playing(window, &[p("", "")]).is_err());
        assert_eq!(playing("How to win on Chess.com - YouTube - Comet", &[p("https://www.youtube.com/watch", "How to win on Chess.com - YouTube")]), Ok(None));
        assert_eq!(playing("New Tab - Comet", &[]), Ok(None));
        let long = p("https://www.chess.com/game/live/190705388326", "Chess: Hikaru vs OhanyanEminChess - 190705388326 - Chess.com");
        for window in ["Chess: Hikaru vs OhanyanEmin…s - 190705388326 - Chess.com", "Chess: Hikaru vs OhanyanEmin…s - 190705388326 - Chess.com - Google Chrome"] {
            assert_eq!(playing(window, std::slice::from_ref(&long)), Ok(Some(&long)));
        }
        for window in ["Chess: Hikaru vs OhanyanEmin…s - 190705388327 - Chess.com", "Chess: Hikaru vs Someone…s - 190705388326 - Chess.com", "Chess: Hikaru vs OhanyanEmin…", "… - Chess.com"] {
            assert!(playing(window, std::slice::from_ref(&long)).is_err());
        }
        let news = p("https://www.chess.com/news/view/a", "A very long headline about the World Championship match - Chess.com");
        assert_eq!(playing("A very long headline about…nship match - Chess.com", &[news]), Ok(None));
    }

    #[test]
    fn a_game_is_live_until_the_site_says_it_ended() {
        let over = |url: &str, title: &str, all: &[Thing]| judge(url, title, all).unwrap().over;
        let score = thing(What::Text, "1-0", [900.0, 300.0, 30.0, 16.0]);
        let review = thing(What::Link, "Game Review", [900.0, 400.0, 200.0, 40.0]);
        let (li, com) = ("https://lichess.org/game/mTkEbJjR", "https://www.chess.com/game/live/12");
        assert!(over(li, "Game Over - Play someone • lichess.org", NONE) && over(li, "one vs two • lichess.org", std::slice::from_ref(&score)));
        assert!(!over(li, "Your turn - Play someone • lichess.org", NONE));
        // Said in the chat, after a name.
        assert!(!over(li, "Your turn - Play someone • lichess.org", &[thing(What::Link, "someone", [820.0, 298.0, 70.0, 18.0]), score.clone()]));
        assert!(over(com, "", &[score.clone(), review.clone()]) && !over(com, "", std::slice::from_ref(&score)) && !over(com, "", &[review]));
        assert!(over("https://www.chess.com/analysis/game/live/12/review", "", &[score]) && !over("https://www.chess.com/analysis/game/daily/12", "", NONE));
        for (foe, ended, open) in [(Foe::Bot, false, true), (Foe::Person, false, false), (Foe::Unsure, false, false), (Foe::Person, true, true)] {
            assert_eq!(Game { foe, over: ended }.open(), open);
        }
    }

    #[test]
    fn finds_every_name_and_rating() {
        let hidden = |title: &str, all: &[Thing]| telling(title, all).into_iter().map(|t| t.names[0].clone()).collect::<Vec<_>>();
        let bots = [
            thing(What::Text, "Avatar", [60.0, 10.0, 40.0, 40.0]),
            thing(What::Text, "Grook", [105.0, 12.0, 45.0, 16.0]),
            thing(What::Text, "(300)", [154.0, 12.0, 34.0, 16.0]),
            thing(What::Text, "I am Grook.", [900.0, 90.0, 80.0, 16.0]),
            thing(What::Button, "Resign", [850.0, 700.0, 100.0, 40.0]),
            thing(What::Text, "Nf3", [850.0, 400.0, 30.0, 16.0]),
            thing(What::Text, "0:42", [600.0, 12.0, 40.0, 16.0]),
        ];
        assert_eq!(hidden("Play Chess Online Against the Computer - Chess.com", &bots), ["Avatar", "Grook", "(300)", "I am Grook."]);
        let people = [
            thing(What::Tab, "Your turn - Play Some_One • lichess.org", [80.0, 0.0, 200.0, 30.0]),
            thing(What::Link, "GM some_one", [800.0, 200.0, 90.0, 18.0]),
            thing(What::Text, "2739?", [900.0, 200.0, 40.0, 18.0]),
            thing(What::Link, "me-too (1500)", [20.0, 200.0, 120.0, 18.0]),
            thing(What::Link, "me-too", [800.0, 500.0, 60.0, 18.0]),
            thing(What::Text, "1500", [870.0, 500.0, 40.0, 18.0]),
            thing(What::Button, "Rematch", [800.0, 450.0, 200.0, 40.0]),
        ];
        assert_eq!(hidden("Game Over - Play some_one • lichess.org", &people).len(), 6);
        let vs = [thing(What::Button, "Hikaru", [100.0, 700.0, 50.0, 16.0]), thing(What::Text, "Good game, Other1!", [900.0, 600.0, 90.0, 16.0]), thing(What::Link, "GM", [80.0, 700.0, 18.0, 16.0]), thing(What::Text, "White Won", [400.0, 300.0, 90.0, 30.0])];
        assert_eq!(hidden("Chess: Hikaru vs Other1 - 1907 - Chess.com", &vs).len(), 3);
        assert_eq!(hidden("Hikaru vs. Other1 | Analysis - Chess.com", &vs).len(), 3);
        assert_eq!(hidden("Your turn - Play Stockfish level 1 • lichess.org", &[thing(What::Text, "Stockfish level 1", [0.0, 0.0, 90.0, 16.0])]).len(), 1);
    }

    #[test]
    fn no_way_around_it() {
        let title = "tell application \"Comet\" to get title of active tab of front window";
        assert!(around(true, "applescript", title) && !around(false, "applescript", title));
        assert!(around(true, "shell", "osascript -e 'tell application \"System Events\" to get name of windows of process 1'"));
        assert!(around(false, "shell", "curl -s https://lichess.org/api/user/someone") && !around(true, "shell", "open https://lichess.org") && !around(true, "shell", "ls ~/Desktop"));
        let shot = if cfg!(windows) { "win+shift+s" } else { "cmd+shift+4" };
        assert!(around(true, "press_keys", shot) && !around(false, "press_keys", shot) && !around(true, "press_keys", "cmd+shift+t") && !around(true, "press_keys", "3"));
        assert!(!around(true, "applescript", "tell application \"Spotify\" to get name of current track"));
        assert!(page("https://lichess.org/game/mTkEbJjR").is_err() && page("https://www.chess.com/game/live/12").is_err() && page("https://www.chess.com/news").is_ok());
    }
}
