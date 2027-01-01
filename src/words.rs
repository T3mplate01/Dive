// What kind of thing the user said, worked out here so nothing has to wait for the AI to decide it.
use crate::watch::Kind;

pub fn plain(t: &str) -> String {
    let s: String = t.replace('\u{2019}', "'").to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn list(t: &str) -> Vec<String> {
    plain(t).split(' ').filter(|w| !w.is_empty()).map(String::from).collect()
}

pub fn sentences(t: &str) -> Vec<String> {
    let (mut all, mut one) = (Vec::new(), String::new());
    let mut cs = t.chars().peekable();
    while let Some(c) = cs.next() {
        one.push(c);
        if matches!(c, '.' | '?' | '!' | '…') && cs.peek().is_none_or(|n| n.is_whitespace()) {
            all.push(std::mem::take(&mut one));
        }
    }
    all.push(one);
    all.iter().map(|s| s.trim().to_string()).filter(|s| s.chars().any(char::is_alphanumeric)).collect()
}

const LEAD: &[&str] = &["hey", "dive", "ok", "okay", "now", "and", "then", "please", "also", "so", "well", "um", "uh", "yes", "yeah", "no", "but", "alright", "oh", "just"];
const DO: &[&str] = &[
    "add", "answer", "archive", "ask", "book", "bring", "build", "buy", "call", "cancel", "change", "check", "circle", "clean", "clear", "click", "close", "color", "colour", "connect", "copy", "count", "cover", "create", "cut",
    "delete", "disable", "disconnect", "download", "drag", "draw", "edit", "email", "empty", "enable", "erase", "fill", "find", "finish", "fix", "flip", "forward", "get", "give", "go", "help", "hide", "highlight", "install", "keep",
    "launch", "leave", "let", "log", "look", "lower", "mail", "make", "mark", "maximize", "message", "minimize", "move", "mute", "open", "order", "paint", "pause", "pay", "pick", "place", "play", "point", "post", "press", "print",
    "proofread", "publish", "pull", "push", "put", "quit", "raise", "read", "record", "refresh", "reload", "remove", "rename", "repeat", "rephrase", "replace", "reply", "resize", "restart", "resume", "rewrite", "rotate", "run", "save", "scroll", "search", "select",
    "send", "set", "share", "shorten", "show", "shut", "skip", "sort", "start", "stop", "summarize", "switch", "take", "text", "throw", "translate", "turn", "type", "underline", "undo", "unmute", "use", "write",
];
const ASK: &[&str] = &[
    "what", "what's", "whats", "who", "who's", "whos", "whose", "when", "when's", "where", "where's", "why", "how", "how's", "which", "is", "are", "was", "were", "does", "did", "do", "will", "should", "has", "have", "had",
    "isn't", "aren't", "doesn't", "didn't", "don't", "am", "may", "shall",
];

fn core(s: &str) -> Vec<String> {
    list(s).into_iter().skip_while(|w| LEAD.contains(&w.as_str())).collect()
}

// "Can you make it white?" and "I want you to call him" are orders.
pub fn order(s: &str) -> bool {
    let w = core(s);
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    let rest = match w.as_slice() {
        ["can" | "could" | "will" | "would", "you", r @ ..] => r,
        ["i", "want" | "need" | "said", "you", "to", r @ ..] | ["i'd", "like", "you", "to", r @ ..] | ["you", "can" | "should" | "must", r @ ..] => r,
        ["try", "to", r @ ..] | ["make", "sure", "to", r @ ..] => r,
        r => r,
    };
    let mut said = rest.iter().filter(|w| !LEAD.contains(w) && !["quickly", "immediately", "actually"].contains(w));
    said.next().is_some_and(|f| DO.contains(f) && (*f != "go" || said.next().is_some()))
}

// "Now tell him to make it shorter": what they say goes to somebody else as it is.
pub fn passes_on(s: &str) -> bool {
    const WHO: [&str; 9] = ["him", "her", "it", "them", "claude", "chatgpt", "codex", "gemini", "cursor"];
    let w = core(s);
    matches!(w.as_slice(), [v, who, _, ..] if ["tell", "ask"].contains(&v.as_str()) && WHO.contains(&who.as_str())) && !w.iter().any(|w| ["write", "essay", "email", "mail", "letter", "politely", "nicely", "convince"].contains(&w.as_str()))
}

// "Write the price of the ball in the message": an answer alone is not enough.
pub fn to_write(t: &str) -> bool {
    const PUT: [&str; 6] = ["write", "type", "put", "enter", "fill", "add"];
    const WHERE: [&str; 5] = ["the", "my", "this", "that", "it"];
    sentences(t).iter().any(|s| {
        let w = core(s);
        let there = w.windows(2).any(|p| ["in", "into", "under", "below"].contains(&p[0].as_str()) && WHERE.contains(&p[1].as_str()));
        order(s) && there && w.iter().find(|w| DO.contains(&w.as_str())).is_some_and(|w| PUT.contains(&w.as_str()))
    })
}

pub fn question(s: &str) -> bool {
    if order(s) {
        return false;
    }
    let w = core(s);
    let Some(first) = w.first() else { return false };
    if w == ["why"] {
        return true;
    }
    // "When it says done, …" is no question; "when is", "when does" and "when will" are.
    const HELPS: [&str; 18] = ["is", "are", "was", "were", "do", "does", "did", "will", "would", "can", "could", "should", "has", "have", "had", "am", "may", "shall"];
    if first == "when" && w.get(1).is_some_and(|n| !HELPS.contains(&n.as_str())) && !s.trim_end().ends_with('?') {
        return false;
    }
    // "Don't send it" and "do not touch that" are orders not to.
    if first == "don't" || (first == "do" && w.get(1).is_some_and(|n| n == "not" || n == "it" || n == "that" || n == "whatever")) {
        return s.trim_end().ends_with('?') && first != "don't";
    }
    w.len() >= 2 && (s.trim_end().ends_with('?') || (ASK.contains(&first.as_str()) && w.len() >= 3))
}

// Questions whose answer takes more than knowing or looking at the screen, or that are about what Dive did, which only its acting part knows.
pub fn hands(s: &str) -> bool {
    const THINGS: &[&str] = &[
        "file", "files", "folder", "folders", "download", "downloads", "desktop", "calendar", "reminder", "reminders", "battery", "storage", "disk",
        "wifi", "volume", "email", "emails", "mail", "inbox", "unread", "wearing", "holding", "camera", "face", "hair", "outfit", "shirt", "rate", "attractive", "ugly", "ugliest", "handsome", "pretty", "cute", "room",
    ];
    let w = list(s);
    let said = w.join(" ");
    w.iter().any(|w| THINGS.contains(&w.as_str())) || ["do i look", "am i ", "look at me", "on my face", "behind me", "see me", "did you", "have you", "did it", "was it", "are you done", "is it done", "why didn't you", "i copy", "i copied", "my clipboard", "you know about me", "you remember about me"].iter().any(|p| said.contains(p))
}

// The questions in what was said, and the rest of it, when the two can be told apart. None if it should stay whole.
pub fn apart(t: &str) -> Option<(Vec<String>, String)> {
    let all = sentences(t);
    let kinds: Vec<(bool, bool)> = all.iter().map(|s| (question(s) && !hands(s), order(s) || (question(s) && hands(s)))).collect();
    if !kinds.iter().any(|k| k.0) {
        return None;
    }
    if kinds.iter().all(|k| k.0) {
        return Some((all, String::new()));
    }
    // "What about my grades? Go there.": on its own, the order does not say where.
    let back = |s: &str| list(s).len() <= 4 && list(s).iter().any(|w| ["there", "it", "that", "this", "them", "those", "these", "one"].contains(&w.as_str()));
    if all.iter().zip(&kinds).zip(kinds.iter().skip(1).zip(&all[1..])).any(|((_, a), (b, s))| a.0 && b.1 && back(s)) {
        return None;
    }
    if !kinds.iter().any(|k| k.1) {
        // "Don't …" beside a question is for the one who acts.
        return if all.iter().any(|s| crate::gate::forbids(s)) { None } else { Some((vec![t.trim().to_string()], String::new())) };
    }
    let pick = |q: bool| all.iter().zip(&kinds).filter(move |(_, k)| k.0 == q).map(|(s, _)| s.clone());
    Some((pick(true).collect(), pick(false).collect::<Vec<_>>().join(" ")))
}

// "What's" and "what is" are the same to one who only listens.
fn heard(t: &str) -> Vec<String> {
    let whole = |w: String| match w.strip_suffix("'s").filter(|x| ["what", "who", "where", "how", "when", "that", "it"].contains(x)) {
        Some(x) => vec![x.to_string(), "is".into()],
        // "10am" and "ten a.m." are the same time.
        None => match ["a.m", "p.m", "am", "pm"].iter().find_map(|m| Some((w.strip_suffix(m)?, &m[..1]))) {
            Some((n, half)) if n.is_empty() || n.starts_with(|c: char| c.is_ascii_digit()) => [n.to_string(), format!("{half}m")].into_iter().filter(|x| !x.is_empty()).collect(),
            _ => vec![w],
        },
    };
    core(t).into_iter().flat_map(whole).collect()
}

// The same sentence, heard twice a little differently. One other word can make it another question: "the capital of Safari" and "of Spain".
pub fn alike(a: &str, b: &str) -> bool {
    const LIGHT: [&str; 5] = ["the", "a", "an", "please", "dive"];
    let bare = |t: &str| {
        let mut w = heard(t);
        w.retain(|w| !LIGHT.contains(&w.as_str()));
        while w.last().is_some_and(|w| LEAD.contains(&w.as_str())) {
            w.pop();
        }
        w
    };
    let (a, b) = (bare(a), bare(b));
    !a.is_empty() && a == b
}

// The words two recognizers can be compared by: no "uhm", numbers as digits, and without the name, which one of them does not know.
fn compared(t: &str) -> (Vec<String>, usize) {
    let all: Vec<String> = list(&t.replace('%', " percent ")).into_iter().filter(|w| !filler(w)).map(|w| if w == "ok" { "okay".into() } else { number(&w).map_or(w, |n| n.to_string()) }).collect();
    let hi = usize::from(all.first().is_some_and(|w| ["hey", "hi", "hello", "okay", "yo"].contains(&w.as_str())));
    let name = if all.get(hi).is_some_and(|w| w == "dive") { hi + 1 } else { 0 };
    (all, name)
}

pub fn apart_by<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut new = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            new.push((row[j] + usize::from(x != y)).min(row[j + 1] + 1).min(new[j] + 1));
        }
        row = new;
    }
    row[b.len()]
}

// Whether two recognizers heard the same: at most one word in ten differs. `a` comes from the one that knows the name.
pub fn agree(a: &str, b: &str) -> bool {
    let ((a, name), (b, _)) = (compared(a), compared(b));
    let rest = &a[name..];
    if rest.is_empty() {
        return !a.is_empty() && !b.is_empty() && b.len() <= name + 1;
    }
    (0..=(name + usize::from(name > 0)).min(b.len())).any(|n| apart_by(rest, &b[n..]) * 10 <= rest.len())
}

// `b` with the name in front of it, when only `a` heard it there. A misheard name ("Hey guy, …") makes room for it, a "no" or "don't" never does.
pub fn named(a: &str, b: &str) -> String {
    const WEIGHS: [&str; 10] = ["yes", "yeah", "no", "not", "don't", "dont", "never", "stop", "wait", "cancel"];
    let (said, name) = compared(a);
    let all: Vec<&str> = b.split_whitespace().collect();
    if name == 0 || compared(b).1 > 0 || all.is_empty() {
        return b.into();
    }
    if said.len() == name && all.len() <= name + 1 {
        // A "Dive." by itself can as well be a "Stop." heard wrong.
        return if order(b) { b } else { a }.into();
    }
    let apart = |n: &usize| apart_by(&said[name..], &compared(&all[*n..].join(" ")).0);
    let n = (0..=all.len().min(name + 1)).take_while(|n| all[..*n].iter().all(|w| !WEIGHS.contains(&plain(w).as_str()))).min_by_key(apart);
    let n = n.filter(|n| apart(n) < said.len() - name).unwrap_or(0);
    let hi: Vec<&str> = a.split_whitespace().take_while(|w| plain(w) != "dive").collect();
    [&hi[..], &["Dive,"], &all[n..]].concat().join(" ")
}

// Whether `b` is `a` with one word misheard, and not another order: "Opus Safari" for "Open Safari", but not "Close Safari".
pub fn slip(a: &str, b: &str) -> bool {
    let ((a, name), (b, _)) = (compared(a), compared(b));
    let rest = &a[name..];
    (0..=name + 1).filter_map(|n| b.get(n..)).any(|b| b.len() == rest.len() && b.len() > 1 && apart_by(rest, b) == 1 && !order(&b.join(" ")))
}

// Whether `long` starts with what `short` says, give or take a word, and does not run far ahead of it.
pub fn opens(long: &str, short: &str) -> bool {
    const AHEAD: usize = 2;
    let ((a, name), (b, _)) = (compared(long), compared(short));
    let rest = &a[name..];
    let b = &b[name.min(b.len())..];
    !b.is_empty() && (rest.len().saturating_sub(AHEAD)..=rest.len()).any(|n| apart_by(&rest[..n], b) * 5 <= b.len().max(n))
}

// What `short` has for all of `long` but `after`, by its letters: "open up look" is "open outlook". What it says further on does not matter.
pub fn heard_as(short: &str, long: &str, after: &str) -> Option<String> {
    let ((a, name), (b, other), (c, _)) = (compared(long), compared(short), compared(after));
    let part = a.get(name..a.len().saturating_sub(c.len())).unwrap_or(&[]).concat().into_bytes();
    let b = &b[other..];
    let (apart, n) = (1..=b.len()).map(|n| (apart_by(&part, &b[..n].concat().into_bytes()), n)).min()?;
    (!part.is_empty() && apart * 5 <= part.len()).then(|| b[..n].join(" "))
}

// Whether a sound held at the end was an "uhhh": the last word written is one, or it ended well before the sound did.
pub fn trails_off(t: &str, gap: f64) -> bool {
    t.split_whitespace().last().is_none_or(|w| filler(w) || dangles(w)) || gap > 0.2
}

// "To fly to New York?", "and of Spain?": goes on from what was said just before.
pub fn continues(t: &str) -> bool {
    const LINKS: [&str; 24] = ["to", "in", "on", "at", "for", "with", "from", "of", "and", "or", "than", "by", "about", "between", "into", "without", "because", "if", "while", "during", "near", "compared", "that", "per"];
    let w = list(t);
    w.first().is_some_and(|f| LINKS.contains(&f.as_str())) && !order(t) && !w.get(1).is_some_and(|n| ASK.contains(&n.as_str()))
}

// "Write a note that says": what it says is still to come.
pub fn introduces(t: &str) -> bool {
    let (w, said) = (list(t), list(t).join(" "));
    if let [.., link, verb] = &w[..]
        && matches!(link.as_str(), "and" | "then")
        && matches!(verb.as_str(), "write" | "say" | "type" | "tell" | "ask" | "add" | "put" | "reply")
    {
        return true;
    }
    order(t) && [" that says", " which says", " that reads", " saying", " titled", " named", " called"].iter().any(|e| said.ends_with(e))
}

// After a pause in the middle, "Who wrote the book? Dracula?" is one question.
pub fn mended(t: &str) -> String {
    let mut all: Vec<String> = Vec::new();
    for s in sentences(t) {
        let bits = s.split_whitespace().filter(|w| !filler(w)).collect::<Vec<_>>().join(" ");
        let goes_on = continues(&bits);
        let bits = if goes_on {
            let mut c = bits.trim_start_matches(|c: char| !c.is_alphanumeric()).chars();
            c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect())
        } else {
            bits
        };
        let loose = goes_on || !bits.is_empty() && list(&bits).len() <= 4 && !question(&bits) && !order(&bits) && !nothing(&bits) && !forbids_or_stops(&bits) && list(&bits) != ["dive"];
        match all.last_mut().filter(|l| loose && question(l)) {
            Some(l) => *l = format!("{} {}?", l.trim_end_matches(['.', '?', '!', '…', ',']), bits.trim_end_matches(['.', '?', '!', '…', ','])),
            None if bits.is_empty() => {}
            None => all.push(s),
        }
    }
    if all.is_empty() { t.trim().to_string() } else { all.join(" ") }
}

pub fn same(a: &str, b: &str) -> bool {
    heard(a) == heard(b)
}

// Two that hear "write" and "right" heard the same. Not for words that change what an order does, like "buy", "no" or "two".
pub fn sounding(t: &str) -> String {
    const ALIKE: [(&str, &str); 6] = [("right", "write"), ("their", "there"), ("they're", "there"), ("hear", "here"), ("whether", "weather"), ("sea", "see")];
    let one = |w: &str| {
        let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
        ALIKE.iter().find(|(a, _)| bare.eq_ignore_ascii_case(a)).map_or(w.to_string(), |(_, b)| w.replace(bare, b))
    };
    // "Sam at example.com" is "sam@example.com".
    let site = |w: &str| w.trim_end_matches(['.', ',', '?', '!']).rsplit_once('.').is_some_and(|(a, b)| !a.is_empty() && b.len() > 1 && b.chars().all(char::is_alphabetic));
    let all: Vec<&str> = t.split_whitespace().collect();
    let glued = |i: usize, w: &str| w == "at" && i > 0 && all.get(i + 1).is_some_and(|n| site(n));
    all.iter().enumerate().fold(String::new(), |t, (i, w)| match () {
        () if glued(i, w) => t + "@",
        () if i == 0 || t.ends_with('@') => t + &one(w),
        () => t + " " + &one(w),
    })
}

// "Write a mail to samatexample.com": an address, heard as one word. Not when it has more than one "at".
pub fn addresses(t: &str) -> String {
    let all: Vec<&str> = t.split(' ').collect();
    let mail = list(t).iter().any(|w| ["mail", "email", "address"].contains(&w.as_str()));
    let one = |i: usize| {
        let (w, l) = (all[i], all[i].to_ascii_lowercase());
        let before = i.checked_sub(1).map(|j| all[j].to_ascii_lowercase());
        let ats: Vec<usize> = l.match_indices("at").map(|(k, _)| k).filter(|k| *k > 0 && l[k + 2..].starts_with(|c: char| c.is_alphanumeric())).collect();
        let site = l.trim_end_matches(['.', ',', '?', '!']).rsplit_once('.').is_some_and(|(_, end)| end.len() > 1 && end.chars().all(char::is_alphabetic));
        match (ats[..].first(), ats.len()) {
            (Some(k), 1) if mail && site && !l.contains(['@', '/']) && before.is_some_and(|b| ["to", "mail", "email", "address", "is"].contains(&b.as_str())) && l[*k..].contains('.') => format!("{}@{}", &w[..*k], &w[k + 2..]),
            _ => w.to_string(),
        }
    };
    (0..all.len()).map(one).collect::<Vec<_>>().join(" ")
}

pub fn endless(t: &str) -> bool {
    let s = plain(t);
    let until = ["until i say", "until i tell", "till i say", "till i tell", "until i stop you", "don't stop", "dont stop", "without stopping", "nonstop", "non stop", "over and over", "again and again", "forever", "keep doing", "keep going"];
    until.iter().any(|p| s.contains(p)) || core(t).first().is_some_and(|w| w == "keep") && list(t).iter().any(|w| w.len() > 4 && w.ends_with("ing"))
}

pub fn number(w: &str) -> Option<usize> {
    const N: [&str; 21] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty"];
    w.parse().ok().or_else(|| N.iter().position(|n| *n == w)).or(match w {
        "thirty" => Some(30),
        "forty" => Some(40),
        "fifty" => Some(50),
        "sixty" => Some(60),
        "hundred" => Some(100),
        _ => None,
    })
}

#[derive(Debug, PartialEq)]
pub struct Look {
    // Nothing when they only said "live".
    pub what: Option<Kind>,
    // Until they say stop.
    pub live: bool,
    pub secs: u64,
    // What else they said.
    pub rest: String,
}

const POLITE: &[&[&str]] = &[
    &["can", "you"], &["could", "you"], &["will", "you"], &["would", "you"], &["i", "want", "you", "to"], &["i", "need", "you", "to"], &["i'd", "like", "you", "to"], &["i'm", "telling", "you", "to"], &["i", "told", "you", "to"],
    &["you", "can"], &["you", "should"], &["you", "have", "to"], &["you", "need", "to"], &["try", "to"], &["like"], &["actually"], &["go"], &["start"], &["to"], &["keep"], &["stay"],
];
const LOOKS: &[&[&str]] = &[
    &["take", "a", "look"], &["take", "a", "good", "look"], &["take", "another", "look"], &["have", "a", "look"], &["an", "eye"], &["your", "eye"], &["your", "eyes"], &["look"], &["looking"], &["watch"], &["watching"], &["monitor"], &["check"],
];

// "Look at my screen", with anything around it: "Dive, can you look at my screen live and tell me when it's done?"
pub fn look(t: &str) -> Option<Look> {
    let toks: Vec<&str> = t.split_whitespace().collect();
    let w: Vec<String> = toks.iter().map(|x| plain(x)).collect();
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    (0..w.len()).filter(|&i| i == 0 || ends(toks[i - 1]) || ["and", "then", "so", "but"].contains(&w[i - 1])).find_map(|i| look_from(&toks, &w, i))
}

fn ends(tok: &str) -> bool {
    tok.ends_with(['.', ',', '?', '!', ';', ':', '…'])
}

fn look_from(toks: &[&str], w: &[&str], begin: usize) -> Option<Look> {
    const NEXT: &[&str] = &["and", "then", "so", "but", "tell", "say", "explain", "describe", "what", "what's", "who", "who's", "where", "where's", "why", "how", "which", "is", "are", "can", "could", "do", "does"];
    // Of these, what follows is still what to look at: "look at what I'm doing".
    const AT: &[&str] = &["at", "on", "to", "over", "look", "looking", "watch", "watching"];
    const SMALL: &[&str] = &["at", "on", "over", "to", "in", "into", "through", "my", "the", "our", "whole", "entire", "computer", "mac", "laptop", "closely", "carefully", "live", "again", "back", "now", "please", "dive", "for", "just", "really", "good"];
    let starts = |i: usize, p: &[&str]| w[i.min(w.len())..].starts_with(p);
    let (mut i, mut keeps) = (begin, false);
    loop {
        if let Some(p) = POLITE.iter().find(|p| starts(i, p)) {
            keeps |= ["keep", "stay"].contains(&p[0]);
            i += p.len();
        } else if w.get(i).is_some_and(|x| LEAD.contains(x)) {
            i += 1;
        } else {
            break;
        }
    }
    let last = (i..w.len()).find(|&k| ends(toks[k]) || k + 1 == w.len())?;
    // "Until I say stop."
    let until = (i..last).find(|&k| ["until", "till"].contains(&w[k]) && w[k + 1] == "i");
    let end = match until {
        Some(u) => (u..last).find(|&k| w[k] == "stop").unwrap_or(last),
        None => (i..last).find(|&k| NEXT.contains(&w[k + 1]) && !AT.contains(&w[k])).unwrap_or(last),
    };
    let said = &w[i..=end];
    let live_at = |k: usize| said[k] == "live" && said.get(k + 1).is_none_or(|n| SMALL.contains(n) || ["until", "till", "while", "with", "mode", "from", "this", "what"].contains(n));
    let mut live = (0..said.len()).any(live_at);
    let mut what = None;
    if !live || !said.iter().all(|x| SMALL.contains(x) || ["mode", "looking", "watching", "turn", "be"].contains(x)) {
        let verb = LOOKS.iter().find(|v| said.starts_with(v) && (keeps || !["an", "your"].contains(&v[0])))?;
        let at = said[verb.len()..].iter().position(|x| !SMALL.contains(x)).map(|k| &said[verb.len() + k..]);
        what = match at {
            None => None,
            Some(["screen" | "screens" | "display" | "monitor" | "desktop", ..]) => Some(Kind::Screen),
            Some(["what" | "how", "i" | "i'm" | "is" | "happens", ..] | ["what's", "happening" | "going" | "on", ..]) => Some(Kind::Screen),
            // "Watch me play" is about the game.
            Some(["me", "play" | "playing" | "code" | "coding" | "type" | "typing", ..]) => Some(Kind::Screen),
            Some(["me" | "camera" | "webcam" | "face" | "hair" | "skin" | "eyes" | "teeth" | "outfit" | "clothes" | "shirt" | "hands" | "hand" | "room", ..] | ["behind" | "around", "me", ..]) => Some(Kind::Camera),
            Some(["this" | "that" | "these" | "those" | "here", next @ ..]) if verb[0] != "check" && !next.first().is_some_and(|n| ["morning", "morning's", "week", "week's", "month", "year", "weekend", "way", "guy"].contains(n)) => Some(Kind::Screen),
            Some(_) => return None,
        };
        let has = |all: &[&str]| said[verb.len()..].iter().any(|x| all.contains(x));
        // "Look at this on my camera", "look at the face on my screen".
        if what.is_some() && has(&["camera", "webcam"]) {
            what = Some(Kind::Camera);
        } else if what.is_some() && has(&["screen", "display", "monitor"]) {
            what = Some(Kind::Screen);
        }
        // "Look live" is enough, just "look" is not.
        if what.is_none() && !live {
            return None;
        }
        live |= keeps || until.is_some() || verb[0] == "monitor";
    }
    let secs = said.windows(2).find_map(|p| {
        let unit = match p[1] {
            "second" | "seconds" | "secs" => 1,
            "minute" | "minutes" => 60,
            "hour" | "hours" => 3600,
            _ => return None,
        };
        Some(if ["a", "an"].contains(&p[0]) { unit } else { number(p[0])? as u64 * unit })
    });
    let before = if core(&toks[..begin].join(" ")).is_empty() { &[] } else { &toks[..begin - usize::from(!ends(toks[begin - 1]))] };
    let after = toks[end + 1..].iter().zip(&w[end + 1..]).skip_while(|(_, x)| ["and", "then", "so", "also", "please", "dive", "but"].contains(x)).map(|(t, _)| *t).collect::<Vec<_>>().join(" ");
    let on = ["don't stop", "dont stop", "keep looking", "keep watching", "keep going"].contains(&plain(&after).as_str());
    let mut after = after.chars();
    let after = if on { String::new() } else { after.next().map_or(String::new(), |f| f.to_uppercase().chain(after).collect()) };
    Some(Look { what, live: live || on, secs: secs.unwrap_or(0), rest: format!("{} {after}", before.join(" ")).trim().to_string() })
}

// "Keep looking", said while it does.
pub fn looks_on(t: &str) -> bool {
    let s = core(t).join(" ");
    ["keep looking", "keep watching", "don't stop", "don't stop looking", "don't stop watching", "stay live", "look longer", "keep doing that"].contains(&s.trim_end_matches(" please"))
}

// "What am I wearing?", "how do I look?": to be seen through the camera.
pub fn about_them(t: &str) -> bool {
    let s = plain(t);
    list(t).iter().any(|w| ["wearing", "holding", "camera", "face", "hair", "outfit", "shirt", "rate", "attractive", "ugly", "ugliest", "handsome", "pretty", "cute", "room"].contains(&w.as_str())) || ["do i look", "am i ", "look at me", "behind me", "see me"].iter().any(|p| s.contains(p))
}

// Whether the camera can be what they meant. The AI asks for it, but it never opens on something like "open Safari".
pub fn may_film(t: &str) -> bool {
    const THEM: [&str; 24] = ["me", "my", "i", "i'm", "am", "myself", "us", "we", "our", "camera", "webcam", "here", "this", "these", "room", "behind", "look", "looking", "see", "watch", "face", "wearing", "holding", "hand"];
    about_them(t) || list(t).iter().any(|w| THEM.contains(&w.as_str()))
}

// "Stop looking", "you can stop watching my screen now". Gives which of the two, or both.
pub fn look_away(t: &str) -> Option<Option<Kind>> {
    let w = list(t);
    let s = w.join(" ");
    let away = w.len() <= 12
        && !s.contains("don't stop")
        && !s.contains("until")
        && (w.iter().position(|x| ["stop", "quit", "end", "exit"].contains(&x.as_str())).is_some_and(|i| w[i + 1..].iter().take(3).any(|x| ["looking", "watching", "monitoring", "live", "life", "viewing"].contains(&x.as_str())))
            || ["don't look", "do not look", "don't watch", "look away", "close your eyes", "live off", "turn off live", "turn live off", "no more live", "no need to look", "don't have to look", "don't need to look", "you can stop", "camera off", "turn off the camera", "turn off my camera", "close the camera", "stop the camera"].iter().any(|p| s.contains(p)));
    let has = |all: &[&str]| w.iter().any(|x| all.contains(&x.as_str()));
    away.then(|| if has(&["camera", "webcam", "me"]) { Some(Kind::Camera) } else if has(&["screen"]) { Some(Kind::Screen) } else { None })
}

// Asks for no more words, not for an end to what Dive is doing.
pub fn silence(t: &str) -> bool {
    let s = plain(t);
    ["stop talking", "be quiet", "quiet", "shut up", "hush"].iter().any(|p| s.contains(p))
}

// How many words an answer may have when the user asks for more than a line.
pub fn room(t: &str) -> Option<usize> {
    let w = list(t);
    let counted = w.windows(2).filter_map(|p| Some((number(&p[0])?, p[1].as_str()))).filter(|(n, _)| *n > 0);
    let asked = counted.filter_map(|(n, what)| match what {
        "words" | "word" => Some(n + n / 5 + 2),
        "sentence" | "sentences" => Some(n * 16),
        "lines" | "line" | "steps" | "tips" | "ways" | "ideas" | "reasons" | "things" | "names" | "examples" | "facts" => Some(n * 12),
        "paragraphs" | "paragraph" => Some(n * 60),
        _ => None,
    });
    let long = ["story", "poem", "essay", "paragraph", "detail", "details", "detailed", "longer", "long", "explain", "list", "lyrics", "speech", "joke", "recipe", "summary", "summarize", "summarise", "everything"];
    asked.max().or_else(|| w.iter().any(|w| long.contains(&w.as_str())).then_some(60)).map(|n| n.clamp(12, 120))
}

pub fn sentence_case(t: &str) -> String {
    let mut c = t.trim_start_matches(|c: char| !c.is_alphanumeric()).chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

// "Hold up, wait, stop real quick, and open Mail": told to stop, wherever in a sentence. Gives what was said after it.
// "Stop the music", "the bus stop" and "until I say stop" are something else.
pub fn after_stop(t: &str) -> Option<String> {
    const BEFORE: [&str; 27] = [
        "wait", "no", "nope", "stop", "dive", "hey", "ok", "okay", "please", "just", "now", "up", "on", "oh", "yo", "dude", "bro", "man", "yeah", "yes", "uh", "um", "actually", "alright", "right", "enough", "it",
    ];
    const ASKED: [&str; 14] = [
        "can you", "could you", "would you", "will you", "you can", "you should", "you need to", "you have to", "you gotta", "you must", "i said", "want you to", "told you to", "said to",
    ];
    // The longest first. After those marked true a noun can follow, as in "stop that song".
    const MORE: [(&str, bool); 44] = [
        ("what you are doing", false), ("what you're doing", false), ("what your doing", false), ("doing anything", false), ("doing that", false), ("doing this", false), ("doing it", false), ("for a second", false), ("for a minute", false), ("for a moment", false),
        ("for a sec", false), ("all of that", false), ("all of it", false), ("right there", false), ("right now", false), ("real quick", false), ("a second", false), ("a minute", false), ("a sec", false), ("thank you", false), ("i said", false), ("everything", false),
        ("immediately", false), ("already", false), ("please", false), ("thanks", false), ("there", false), ("here", false), ("dive", false), ("dude", false), ("stop", false), ("wait", false), ("okay", false), ("bro", false), ("man", false), ("now", false),
        ("it", false), ("that", true), ("this", true), ("moving", true), ("clicking", true), ("typing", true), ("scrolling", true), ("drawing", true),
    ];
    const ON: [&str; 27] = [
        "and", "but", "because", "so", "then", "i", "i'm", "we", "you", "no", "don't", "dont", "just", "actually", "instead", "let's", "let", "go", "open", "for", "what", "ok", "yeah", "yo", "hey", "or", "before",
    ];
    let toks: Vec<&str> = t.split_whitespace().collect();
    let low: Vec<String> = toks.iter().map(|w| bare(&w.replace('\u{2019}', "'"))).collect();
    let ends = |i: usize| toks[i].ends_with(|c: char| !c.is_alphanumeric() && c != '\'');
    let mut found = None;
    for i in 0..toks.len() {
        if low[i] != "stop" && drawn(toks[i]).as_deref() != Some("stop") {
            continue;
        }
        let said = low[..i].join(" ");
        if !(i == 0 || ends(i - 1) || BEFORE.contains(&low[i - 1].as_str()) || ASKED.iter().any(|a| said == *a || said.ends_with(&format!(" {a}")))) {
            continue;
        }
        let (mut j, mut noun) = (i + 1, false);
        while j < toks.len() {
            let Some((n, open)) = MORE.iter().find_map(|(m, open)| {
                let n = m.split(' ').count();
                (j + n <= toks.len() && low[j..j + n].join(" ") == *m).then_some((n, *open))
            }) else {
                break;
            };
            (j, noun) = (j + n, open);
        }
        if j == toks.len() || ends(j - 1) || ON.contains(&low[j].as_str()) || (j > i + 1 && !noun) {
            found = Some(j);
        }
    }
    found.map(|j| {
        let mut rest = &toks[j..];
        while rest.first().is_some_and(|w| ["and", "but", "then", "so", ""].contains(&bare(w).as_str())) {
            rest = &rest[1..];
        }
        sentence_case(&rest.join(" "))
    })
}

// "Dive, mute" and "Hey Dive, unmute", and nothing else: whether it mutes, and what was said before it.
pub fn mutes(t: &str) -> Option<(String, bool)> {
    let all = sentences(t);
    (0..all.len()).find_map(|i| {
        let said = plain(&all[i..].join(" "));
        let on = match said.strip_prefix("hey ").unwrap_or(&said).strip_prefix("dive ")? {
            // The others are only how "mute" was heard.
            "mute" | "mutes" | "muse" | "nude" | "mude" | "moot" | "muds" => true,
            "unmute" | "un mute" => false,
            _ => return None,
        };
        Some((all[..i].join(" "), on))
    })
}

// The parts of what is being said that stand on their own: its sentences, and what "and then" joins.
fn steps(t: &str) -> Vec<String> {
    let mut all = Vec::new();
    for s in sentences(t) {
        let mut rest = s.as_str();
        loop {
            let low = rest.to_ascii_lowercase();
            let cut = [", and then ", " and then ", ", then "].iter().filter_map(|p| low.find(p).map(|i| (i, i + 1))).min();
            let Some((i, from)) = cut.filter(|(i, _)| order(&rest[..*i])) else { break };
            all.push(rest[..i].trim().to_string());
            rest = rest[from..].trim();
        }
        all.push(rest.to_string());
    }
    all
}

// What Dive can start on while the user is still talking: everything up to the last order that is whole, which it is once they are well into something else.
pub fn whole_orders(t: &str) -> Option<String> {
    let all = steps(t);
    let done = (1..all.len()).rev().find(|i| list(&all[*i..].join(" ")).iter().filter(|w| !filler(w)).count() >= 3)?;
    let last = (0..done).rev().find(|i| {
        let s = &all[*i];
        let end = s.split_whitespace().last().unwrap_or("");
        (order(s) || crate::gate::forbids(s)) && !s.ends_with(['…', ',', '-']) && !s.ends_with("...") && !filler(end) && !dangles(end)
    })?;
    Some(all[..=last].join(" "))
}

// What is left of everything the user said once the part Dive already started on is taken off, although it was heard a little differently then.
pub fn rest_of(all: &str, begun: &str) -> String {
    let begun: Vec<String> = begun.split_whitespace().filter(|w| !filler(w)).map(bare).filter(|w| !w.is_empty()).collect();
    if begun.is_empty() {
        return all.to_string();
    }
    let toks: Vec<&str> = all.split_whitespace().collect();
    let said: Vec<(String, usize)> = toks.iter().enumerate().filter(|(_, w)| !filler(w)).map(|(i, w)| (bare(w), i + 1)).filter(|(w, _)| !w.is_empty()).collect();
    // Row by row: how far each start of what was said is from the part begun.
    let mut row: Vec<usize> = (0..=said.len()).collect();
    for (i, b) in begun.iter().enumerate() {
        let mut new = vec![i + 1];
        for (j, (w, _)) in said.iter().enumerate() {
            new.push((row[j] + usize::from(w != b)).min(row[j + 1] + 1).min(new[j] + 1));
        }
        row = new;
    }
    let end = |n: usize| if n == 0 { 0 } else { said[n - 1].1 };
    let full = |n: usize| n > 0 && toks[end(n) - 1].ends_with(['.', '?', '!']);
    let cut = (0..=said.len()).min_by_key(|n| (row[*n], !full(*n), said.len() - n)).map_or(0, end);
    let mut rest = &toks[cut..];
    while rest.first().is_some_and(|w| filler(w) || ["and", "then", ""].contains(&bare(w).as_str())) {
        rest = &rest[1..];
    }
    sentence_case(&rest.join(" "))
}

// Asking whether to do what was already ordered.
pub fn asks_leave(reply: &str) -> bool {
    let s = plain(reply);
    let ask = ["want me to", "do you want", "should i", "shall i", "would you like me", "can i", "may i", "ready to", "ready for me", "continue", "keep going", "go on", "carry on", "proceed", "is it ok", "is it okay", "okay to", "ok to", "are you sure", "sure"];
    reply.trim_end().ends_with('?') && ask.iter().any(|p| s.starts_with(p))
}

pub fn forbids_or_stops(t: &str) -> bool {
    list(t).first().is_some_and(|w| ["stop", "wait", "no", "yes", "don't", "dont", "never", "pause", "continue", "respond", "listen"].contains(&w.as_str()))
}

// "Don't open that", but not "They don't have it".
const ALSO: &[&str] = &[
    "do", "touch", "say", "tell", "talk", "show", "respond", "bother", "submit", "tweet", "purchase", "spend", "try", "speak", "listen", "forget", "sign", "schedule", "swap", "drop", "bring", "react", "interrupt", "mention",
];

// Something Dive can be told to do, or how to be.
pub fn verb(w: &str) -> bool {
    DO.contains(&w) || ALSO.contains(&w) || ["be", "explain", "apologize", "swear", "assume", "guess", "wait", "work", "greet", "thank"].contains(&w)
}

pub fn dont(t: &str) -> bool {
    let w = list(t);
    let next = |v: &str| DO.contains(&v) || ALSO.contains(&v) || ["ever", "even", "you", "any", "just"].contains(&v);
    w.windows(2).any(|p| ["don't", "dont", "never"].contains(&p[0].as_str()) && next(&p[1])) || w.windows(3).any(|p| p[0] == "do" && p[1] == "not" && next(&p[2])) || w.join(" ").contains("don't want you to")
}

// Something Dive should hear before its next step instead of after it.
pub fn objects(t: &str) -> bool {
    let w = list(t);
    let w: Vec<&str> = w.iter().map(String::as_str).skip_while(|w| ["hey", "dive", "oh", "okay", "ok"].contains(w)).collect();
    w.first().is_some_and(|f| ["no", "nope", "not", "wait", "stop", "wrong", "actually", "instead", "hold"].contains(f)) || crate::gate::forbids(t)
}

pub fn waits(t: &str) -> bool {
    let s = plain(t);
    let s = s.trim_start_matches("hey ").trim_start_matches("dive ").trim_end_matches(" dive");
    !s.is_empty() && s.split(' ').all(|w| ["wait", "hold", "on", "up", "pause", "a", "one", "second", "sec", "minute", "moment", "it", "no", "okay", "ok"].contains(&w)) && ["wait", "hold on", "hold up", "pause", "hold it"].iter().any(|p| s.contains(p))
}

const FILLERS: &[&str] = &["uh", "um", "uhm", "umm", "uhh", "hmm", "hm", "er", "erm", "ah", "eh", "mm", "euh", "ehm"];
const DANGLING: &[&str] = &[
    "and", "or", "but", "so", "because", "the", "a", "an", "to", "of", "for", "with", "from", "into", "my", "your", "his", "her", "their", "our", "if", "like", "about", "than",
    "at", "by", "between", "through", "during", "without", "against", "toward", "towards", "versus",
];

fn bare(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

// "theeee" gives "the"; None for a word that is not drawn out.
fn drawn(w: &str) -> Option<String> {
    let w = bare(w);
    let c: Vec<char> = w.chars().collect();
    let long = c.windows(3).any(|t| t[0] == t[1] && t[1] == t[2] && t[0].is_alphabetic() && t[0] != 'w');
    long.then(|| {
        let mut short = String::new();
        c.iter().for_each(|x| if !short.ends_with(*x) { short.push(*x) });
        short
    })
}

// "um", "uhhhh", "mmmm".
pub fn filler(w: &str) -> bool {
    FILLERS.contains(&bare(w).as_str()) || drawn(w).is_some_and(|d| d == "m" || FILLERS.contains(&d.as_str()))
}

pub fn dangles(w: &str) -> bool {
    DANGLING.contains(&bare(w).as_str()) || drawn(w).is_some_and(|d| DANGLING.contains(&d.as_str()))
}

// The speech model writes "What does the capital of?" at a pause, while "What is it made of?" is a whole question.
pub fn cut_off(t: &str) -> bool {
    const NEVER: [&str; 13] = ["and", "or", "but", "because", "the", "a", "an", "my", "your", "our", "their", "if", "than"];
    const OF: [&str; 20] = ["made", "think", "thinking", "thought", "heard", "hear", "dream", "kind", "sort", "type", "full", "out", "afraid", "scared", "proud", "die", "died", "consist", "capable", "tired"];
    let w = list(t);
    let last = w.last().map_or("", |l| l.as_str());
    NEVER.contains(&last) || last == "of" && w.len() > 3 && !OF.contains(&w[w.len() - 2].as_str())
}

// "Open theeee door" is "Open the door".
pub fn undrawn(w: &str) -> String {
    match drawn(w).filter(|d| DANGLING.contains(&d.as_str())) {
        Some(d) if w.starts_with(char::is_uppercase) => d[..1].to_uppercase() + &d[1..],
        Some(d) => d,
        None => w.to_string(),
    }
}

// "Can you open the… wait, hold on": the user is thinking. Gives what came before it, which may be nothing.
pub fn thinking(t: &str) -> Option<String> {
    const SAID: &[&str] = &[
        "wait", "wait up", "hold on", "hold up", "hang on", "one second", "one sec", "one moment", "one minute", "a second", "a sec", "a moment", "a minute", "just a second", "just a sec", "just a moment", "just a minute", "give me a second",
        "give me a sec", "give me a moment", "give me a minute", "let me think", "let me think about it", "let me think about that", "let me see", "i'm thinking", "i'm still thinking", "i need to think", "what was it", "what was it again",
        "what's it called", "what's it called again", "what's the word", "how do i say this", "how do i say it",
    ];
    let toks: Vec<&str> = t.split_whitespace().collect();
    let mut end = toks.len();
    let skip = |end: &mut usize| {
        while *end > 0 && (filler(toks[*end - 1]) || bare(toks[*end - 1]).is_empty()) {
            *end -= 1;
        }
    };
    skip(&mut end);
    let mut any = false;
    if end > 1 && ["dive", "please", "okay", "ok"].contains(&bare(toks[end - 1]).as_str()) {
        end -= 1;
    }
    loop {
        let found = (1..=end.min(7)).rev().find(|n| {
            let said = plain(&toks[end - n..end].join(" "));
            let before = end.checked_sub(n + 1).map(|i| toks[i]);
            // "Tell him to hold on" is something else.
            let apart = before.is_none_or(|b| b.ends_with(|c: char| !c.is_alphanumeric()) || filler(b) || dangles(b) && bare(b) != "to" || ["no", "oh", "okay", "ok", "actually", "wait", "dive", "hey", "on"].contains(&bare(b).as_str()));
            SAID.contains(&said.as_str()) && apart
        });
        let Some(n) = found else { break };
        any = true;
        end -= n;
        skip(&mut end);
    }
    // "Wait" and the like alone, or after only a "no" or the name.
    any.then(|| {
        let rest = toks[..end].join(" ");
        let only = list(&rest).iter().all(|w| ["hey", "dive", "no", "oh", "okay", "ok", "actually", "and", "so", "but"].contains(&w.as_str()));
        if only { String::new() } else { rest.trim_end_matches([',', '-', '—', '…']).trim_end_matches("...").trim().to_string() }
    })
}

// "Let me finish", "don't start until I say go": gives what else was said, with nothing to be done until the user says so.
pub fn until_go(t: &str) -> Option<String> {
    const SAID: [&str; 5] = ["let me finish talking", "let me finish first", "let me finish", "let me talk", "let me explain"];
    const NOT_YET: [&str; 9] = ["don't start", "don't do anything", "don't do anything yet", "don't start yet", "don't start anything", "do nothing", "wait", "hold on", "just listen"];
    let toks: Vec<&str> = t.split_whitespace().collect();
    let low: Vec<String> = toks.iter().map(|w| bare(&w.replace('\u{2019}', "'"))).collect();
    let at = |i: usize, p: &str| {
        let n = p.split(' ').count();
        (i + n <= low.len() && low[i..i + n].join(" ") == p).then_some(i + n)
    };
    let go = |i: usize| ["until", "till"].iter().find_map(|u| ["go", "so", "you can go", "you can start", "i'm done"].iter().find_map(|g| at(i, &format!("{u} i say {g}")).or_else(|| at(i, &format!("{u} {g}")).filter(|_| *g == "i'm done"))));
    let (from, to) = (0..low.len()).find_map(|i| {
        let whole = SAID.iter().find_map(|p| at(i, p)).map(|j| go(j).unwrap_or(j));
        whole.or_else(|| NOT_YET.iter().rev().find_map(|p| at(i, p).and_then(go))).map(|j| (i, j))
    })?;
    let loose = |w: &&str| ["no", "wait", "hey", "dive", "okay", "ok", "please", "and", "but", "so", "just", "hold", "on"].contains(&bare(w).as_str());
    let before = toks[..from].iter().rev().skip_while(|w| loose(w)).collect::<Vec<_>>().into_iter().rev().copied().collect::<Vec<_>>().join(" ");
    let after = toks[to..].iter().skip_while(|w| loose(w)).copied().collect::<Vec<_>>().join(" ");
    Some(format!("{before} {after}").trim().to_string())
}

// "…, okay, go": the end of that. Gives what came before it.
pub fn says_go(t: &str) -> Option<String> {
    const GO: [&str; 16] = ["go", "go ahead", "go now", "go for it", "do it", "do it now", "that's it", "that's all", "that's everything", "i'm done", "i'm finished", "i am done", "you can go", "you can start", "you can start now", "start now"];
    let toks: Vec<&str> = t.split_whitespace().collect();
    let low: Vec<String> = toks.iter().map(|w| bare(&w.replace('\u{2019}', "'"))).collect();
    let polite = |w: &String| ["dive", "please", "now", ""].contains(&w.as_str());
    let mut end = low.len();
    while end > 0 && polite(&low[end - 1]) && !(end > 1 && low[end - 2] == "go") {
        end -= 1;
    }
    let n = (1..=end.min(4)).rev().find(|n| {
        let from = end - n;
        // "Tell them that's it" goes on being told.
        GO.contains(&low[from..end].join(" ").as_str()) && (from == 0 || toks[from - 1].ends_with(['.', ',', '!', '?', '…']) || ["okay", "ok", "alright", "dive"].contains(&low[from - 1].as_str()))
    })?;
    let mut rest = &toks[..end - n];
    while rest.last().is_some_and(|w| ["okay", "ok", "alright", "and", "dive", "so"].contains(&bare(w).as_str())) {
        rest = &rest[..rest.len() - 1];
    }
    Some(rest.join(" "))
}

// "Rain ([KNMI](https://knmi.nl))" without its sources: "Rain".
pub fn unlinked(t: &str) -> String {
    let (mut out, mut rest) = (String::new(), t);
    while let Some(mid) = rest.find("](http") {
        let (Some(a), Some(b)) = (rest[..mid].rfind('['), rest[mid..].find(')')) else { break };
        let (name, before, after) = (&rest[a + 1..mid], &rest[..a], &rest[mid + b + 1..]);
        match before.strip_suffix('(').filter(|_| after.starts_with(')')) {
            Some(b) => {
                out += b.trim_end();
                rest = &after[1..];
            }
            None => {
                out += before;
                out += name;
                rest = after;
            }
        }
    }
    out + rest
}

// "I don't know", in any of the ways an AI says so.
pub fn clueless(reply: &str) -> bool {
    let s = plain(reply);
    [
        "i don't know", "i do not know", "don't know that", "i'm not sure", "i am not sure", "not sure who", "not sure what", "not sure when", "not sure which", "no idea", "i can't look", "i can't check", "i cannot check", "i can't tell", "i can't access", "i can't browse",
        "i don't have access", "i don't have information", "i don't have live", "i don't have real", "i don't have current", "i don't have that", "i'm not aware", "i'm not familiar", "i haven't heard", "my knowledge", "my training", "as of my", "real time", "couldn't find",
        "could not find", "can't find", "unable to find", "no information", "i have no way", "i wouldn't know", "don't recognize", "not familiar with",
    ]
    .iter()
    .any(|p| s.contains(p))
}

// An order with more than one part, as far as that can be told from the words.
pub fn several(t: &str) -> bool {
    let w = list(t);
    w.len() > 5 && (t.trim_end_matches(['.', '!', '?', ' ']).contains([',', '.', ';']) || w.iter().any(|w| matches!(w.as_str(), "and" | "then" | "both" | "all" | "every" | "ones" | "two" | "three")))
}

// Whether a sentence that is still being written may turn out to be one of those.
pub fn may_give_up(start: &str) -> bool {
    let w = list(start);
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    matches!(w.first(), Some(&("i" | "i'm" | "i've" | "sorry" | "unfortunately" | "my" | "as" | "not" | "don't" | "couldn't" | "can't" | "cannot" | "could" | "unable" | "looks"))) || matches!(w[..], ["no"] | ["no", "idea" | "information" | "way", ..])
}

// Whether this points at something to be found on the screen, like a button to press. A shortcut is pressed without looking.
pub fn aims(t: &str) -> bool {
    const SEEN: [&str; 18] = ["click", "press", "tap", "button", "buttons", "sidebar", "link", "icon", "checkbox", "toggle", "select", "popup", "banner", "field", "cursor", "hover", "dropdown", "menu"];
    const KEYS: [&str; 14] = ["command", "cmd", "control", "ctrl", "shift", "option", "alt", "enter", "return", "escape", "key", "keys", "space", "all"];
    let w = list(t);
    let has = |all: &[&str]| w.iter().any(|w| all.contains(&w.as_str()));
    let said = w.join(" ");
    has(&SEEN) && !has(&KEYS) || ["where is ", "where's ", "where are ", "where do i ", "where can i "].iter().any(|p| said.contains(p)) && !has(&["born", "country", "city", "live"]) || ["send it", "submit it", "post it"].iter().any(|p| said.ends_with(p))
}

// Whether an order does something in the window in front, so it helps to know what is there. Rather once too often: a look takes a round.
pub fn on_screen(t: &str) -> bool {
    const THERE: [&str; 26] = ["page", "window", "field", "fields", "box", "boxes", "form", "tab", "tabs", "here", "this", "that", "these", "those", "it", "them", "subject", "message", "title", "document", "row", "column", "cell", "text", "screen", "option"];
    const DOES: [&str; 28] = ["put", "type", "write", "fill", "enter", "choose", "pick", "check", "uncheck", "tick", "untick", "clear", "replace", "rename", "reply", "answer", "add", "drag", "highlight", "log", "sign", "submit", "send", "post", "attach", "save", "close", "scroll"];
    aims(t) || order(t) && list(t).iter().any(|w| THERE.contains(&w.as_str()) || DOES.contains(&w.as_str()))
}

// "What's that?" is about what they see.
pub fn points(t: &str) -> bool {
    let w = list(t);
    w.len() <= 7 && w.iter().any(|w| ["this", "that", "that's", "these", "those", "here", "screen"].contains(&w.as_str()))
}

// Whether it may be about the text they selected.
pub fn on_selection(t: &str) -> bool {
    list(t).iter().any(|w| ["this", "that", "it", "selected", "selection", "highlighted", "text", "sentence", "paragraph"].contains(&w.as_str()))
}

// Whether it is about how something looks, which names and places do not tell.
pub fn visual(t: &str) -> bool {
    const LOOKS: [&str; 41] = [
        "look", "looks", "looking", "see", "color", "colour", "colors", "picture", "pictures", "photo", "photos", "image", "images", "icon", "logo", "face", "video", "map", "drawing", "draw", "design", "circle", "arrow", "red", "blue", "green", "yellow", "orange", "purple", "pink", "black", "white", "gray", "grey", "big", "bigger",
        "small", "smaller", "ugly", "crop", "describe",
    ];
    list(t).iter().any(|w| LOOKS.contains(&w.as_str()))
}

// "Okay.", "hm, nice": heard, and nothing to do about it.
pub fn nothing(t: &str) -> bool {
    let w = list(t);
    w.len() <= 4 && w.iter().all(|w| ["ok", "okay", "hmm", "hm", "mm", "mhm", "alright", "right", "cool", "nice", "good", "great", "perfect", "yeah", "yes", "thanks", "thank", "you", "dive", "wow", "oh", "ah", "well", "awesome", "fine"].contains(&w.as_str()))
}

pub fn goes_on(t: &str) -> bool {
    let s = plain(t);
    let s = s.trim_start_matches("okay ").trim_start_matches("ok ").trim_start_matches("yes ").trim_end_matches(" dive").trim_end_matches(" please").trim_end_matches(" now");
    ["continue", "go on", "carry on", "keep going", "resume", "go ahead", "go", "proceed", "you can continue", "you can go on"].contains(&s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_words_are_for_somebody_else() {
        assert!(["Okay, now tell him to make it twice as short with the whole plan.", "Now tell Claude why the sky is blue, and also how I can make my own telescope.", "Ask it if it can also do this in Rust, and then go to the one with the recipes."].iter().all(|s| passes_on(s)));
        assert!(!["Tell me a joke.", "Write a mail to Sam that I'm late.", "Tell him nicely why I can't come.", "Ask my teacher for more time."].iter().any(|s| passes_on(s)));
    }

    #[test]
    fn knows_when_a_question_points_at_the_screen() {
        assert!(["What's that?", "What is this?", "Who are these people?", "How do I do that here?"].iter().all(|t| points(t)));
        assert!(["What's the capital of Peru?", "How are you doing?", "Did you know that he said on Friday he is coming?"].iter().all(|t| !points(t)));
    }

    #[test]
    fn knows_what_is_done_in_the_window_in_front() {
        for t in ["Click on the box where I can type my message.", "Put hello in the subject and type see you tomorrow in the message, but don't send it.", "Close this.", "Fill in the form.", "Reply that I'm late.", "Make the text on this page bigger.", "Rename it to Holiday."] {
            assert!(on_screen(t), "{t}");
        }
        for t in ["Open Notes.", "Turn on dark mode.", "What's the capital of France?", "Play some jazz.", "Make a reminder to water the plants tomorrow at ten."] {
            assert!(!on_screen(t), "{t}");
        }
        assert!(visual("Click the red button") && visual("Make the text on this page bigger.") && !visual("Click the Save button") && !visual("Put hello in the subject"));
    }

    #[test]
    fn a_wrong_guess_is_another_question() {
        for (a, b) in [("What is the capital of Safari?", "What is the capital of Spain?"), ("Is France bigger than Texas?", "Is Texas bigger than France?"), ("How many leads does a spider have?", "How many legs does a spider have?"), ("Is there no milk?", "Is there milk?")] {
            assert!(!alike(a, b), "{a} / {b}");
        }
        for (a, b) in [("Who painted Mona Lisa?", "Hey Dive, who painted the Mona Lisa?"), ("What's the time now?", "What is the time, please?")] {
            assert!(alike(a, b), "{a} / {b}");
        }
    }

    #[test]
    fn knows_when_an_answer_is_not_enough() {
        for t in ["Write the price of the ball in the message.", "A bat costs a dollar. Write the price of the ball in the message.", "Type the result in it", "Can you put hello in the subject?"] {
            assert!(to_write(t), "{t}");
        }
        for t in ["Write me a poem", "What is in the message?", "Tell me what to write in the message", "Write a poem in Dutch", "Don't write in the message", "Open the calendar"] {
            assert!(!to_write(t), "{t}");
        }
    }

    #[test]
    fn one_word_misheard() {
        assert!(slip("Open Safari.", "Opus Safari.") && slip("Hey Dive, open Notes.", "He died, over notes"));
        for (a, b) in [("Open Safari.", "Close Safari."), ("Open Safari.", "Don't open Safari."), ("Open Word.", "Open Mail."), ("Open Mail.", ""), ("Open Mail.", "Mail"), ("Open Notes.", "He opened the notes")] {
            assert!(!slip(a, b), "{a} / {b}");
        }
    }

    #[test]
    fn a_question_that_goes_on() {
        for t in ["To fly to New York?", "And of Spain?", "in the summer", "Than Texas?"] {
            assert!(continues(t), "{t}");
        }
        for t in ["And open Safari.", "And what about Spain?", "But don't send it.", "Open it.", "Why?", ""] {
            assert!(!continues(t), "{t}");
        }
        assert_eq!(mended("How long does it take? To fly to New York?"), "How long does it take to fly to New York?");
        for lead in ["— ", "“", "‘", "…", "– ", "\u{a0}", "- ", "\""] {
            assert_eq!(mended(&format!("How far is it? {lead}and by car?")), "How far is it and by car?", "{lead}");
        }
        for t in ["Channel and write.", "Open Notes, then type", "Write a note that says.", "Make a folder called", "Send a message to Tom saying"] {
            assert!(introduces(t), "{t}");
        }
        for t in ["What is it called", "Write a note.", "Open the file he named yesterday."] {
            assert!(!introduces(t), "{t}");
        }
    }

    #[test]
    fn two_recognizers_agree() {
        for (a, b) in [("Hey Dive, open Safari.", "He died, open Safari."), ("Hey Dive, open Safari.", "Hey, dive, open Safari."), ("Dive, turn it down to 30%.", "Drive, turn it down to thirty percent"), ("Hey Dive.", "Hey, dive."), ("What's the capital of Norway?", "What's the capital of Norway"), ("Okay, um, open it.", "OK open it")] {
            assert!(agree(a, b), "{a} / {b}");
        }
        for (a, b) in [("I'm good.", "Escort doing these things, which are from the store."), ("Hey Dive, open U2.", "Hey, dive, open YouTube."), ("Open Safari.", ""), ("Send it.", "Don't send it."), ("Wanneer gaan we?", "When are con we"), ("Hey Dive.", "Hey, dive, what is that thing?")] {
            assert!(!agree(a, b), "{a} / {b}");
        }
        assert!(opens("What's the capital of Australia?", "What's the capital of") && opens("Hey Dive, what's the weather", "He died what's the"));
        let has_it = |short: &str, after: &str| heard_as(short, "Open Outlook and write an email to Sam", after).is_some();
        assert_eq!(heard_as("Open Outlook go to my inbox and", "Open up Look, go to my", "go to my").as_deref(), Some("open outlook"));
        assert!(has_it("Open Outlook and", "and write an email to Sam") && has_it("Open up look and", "and write an email to Sam") && has_it("Hey Dive, open Outlook and write an email to", "to Sam"));
        assert!(!has_it("Open", "and write an email to Sam") && !has_it("Open Outlook and", "to Sam") && !has_it("Open Notes and write", "and write an email to Sam") && !has_it("", "to Sam"));
        assert_eq!(addresses("Write a mail to samatexample.com about dragons."), "Write a mail to sam@example.com about dragons.");
        for t in ["Go to datacamp.com", "Write a mail to Matt about chatgpt.com", "Write a mail to katatexample.com", "Write a mail to sam@matrix.com", "Mail to Kate."] {
            assert_eq!(addresses(t), t);
        }
        assert!(!opens("What's that?", "") && !opens("Which planet is this planet?", "Which planet") && !opens("Open Safari", "What's the capital"));
        assert!(trails_off("Um...", 0.0) && trails_off("Open Safari.", 0.6) && trails_off("Open the", 0.0) && trails_off("", 0.0) && !trails_off("What did I say?", 0.05));
    }

    #[test]
    fn points_at_something_on_the_screen() {
        for t in ["Click the blue button.", "Can you press on the sidebar?", "Where's the export button?", "Okay, sure, send it.", "Where do I turn on dark mode?", "Select the first one"] {
            assert!(aims(t), "{t}");
        }
        for t in ["Press command S.", "Select all", "Open Safari.", "Where was Mozart born?", "What's the capital of Norway?", "Turn the volume down.", "Put a blue circle in the middle of my screen."] {
            assert!(!aims(t), "{t}");
        }
    }

    #[test]
    fn the_name_is_not_lost() {
        for (small, big, whole) in [
            ("Hey Dive, open Safari.", "Hey guy, open Safari.", "Hey Dive, open Safari."),
            ("Dive, what's the weather in Rome?", "Guy, what's the weather in Rome?", "Dive, what's the weather in Rome?"),
            ("Hi Dive, how are you?", "How are you?", "Hi Dive, How are you?"),
            ("Dive, send it.", "Die. Send it.", "Dive, Send it."),
            ("Okay Dive, open the doors.", "Okay Dave, open Discord.", "Okay Dive, open Discord."),
            ("Hey Dive.", "Hey guys.", "Hey Dive."),
            ("Hey Dive.", "Here you go.", "Hey Dive."),
            // Cohere has it itself, or nobody heard it.
            ("Hey Dive, open Safari.", "Hey Dive, open Safari!", "Hey Dive, open Safari!"),
            ("Open Safari.", "Open Safari!", "Open Safari!"),
            ("Dive.", "Stop.", "Stop."),
            ("Hey Dive.", "", ""),
            // Nothing else in common: still said to Dive.
            ("Dive, open Safari.", "Eddie, write an email to Sarah.", "Dive, Eddie, write an email to Sarah."),
            ("Hey Dive.", "Edive, turn the volume down.", "Hey Dive, Edive, turn the volume down."),
            // A "no" or "don't" is never taken for a misheard name.
            ("Dive, open Safari.", "No, open Safari.", "Dive, No, open Safari."),
            ("Dive, send it.", "Don't send it.", "Dive, Don't send it."),
            ("Hey Dive, send it now.", "Don't send it now.", "Hey Dive, Don't send it now."),
        ] {
            assert_eq!(named(small, big), whole, "{small} | {big}");
        }
    }

    // Lines of "small<tab>second" in DIVE_PAIRS: which of them agree.
    #[test]
    #[ignore]
    fn agree_bench() {
        for l in std::fs::read_to_string(std::env::var("DIVE_PAIRS").unwrap()).unwrap().lines() {
            let (a, b) = l.split_once('\t').unwrap();
            println!("PAIR {} {} {}", agree(a, b), crate::gate::weighs(a) || crate::gate::weighs(b), crate::gate::waits(a));
        }
    }

    #[test]
    fn hears_stop_anywhere() {
        let none = |t: &str| assert_eq!(after_stop(t), None, "{t}");
        let gives = |t: &str, rest: &str| assert_eq!(after_stop(t).as_deref(), Some(rest), "{t}");
        for t in [
            "Stop.", "Stop", "stop it", "Dive, stop.", "Hey Dive stop", "Stop! Stop!", "Stooop!", "No no no stop", "Wait, stop.", "Hold up, wait, stop real quick", "Okay stop now please", "Can you stop?", "Could you stop doing that, please?",
            "Dive, I said stop.", "Stop what you're doing.", "I was at the store yesterday and, stop.", "Open Safari. Stop.", "Stop right there", "Stop for a second", "Stop that.", "Please stop typing.", "I want you to stop.", "Stop everything", "Just stop",
        ] {
            gives(t, "");
        }
        gives("Might hold up, wait, stop real quick, what up?", "What up?");
        gives("My garden wait stop for quick lunch.", "For quick lunch.");
        gives("Stop. Open Safari instead.", "Open Safari instead.");
        gives("Stop and open the calendar", "Open the calendar");
        gives("Wait stop, no, I meant the blue one.", "No, I meant the blue one.");
        gives("Stop now open Mail", "Open Mail");
        for t in [
            "Stop the music.", "Can you scroll down until I say stop?", "Keep going and don't stop.", "Where is the bus stop?", "The next stop is Paris.", "Never stop learning", "Stop playing that song", "Tell him to stop.", "I can't stop laughing", "It won't stop raining",
            "Stop that song", "Stop by the store", "Open Safari.", "He told me the stop sign was red", "Stop using Safari", "Click the stop button",
        ] {
            none(t);
        }
    }

    #[test]
    fn mutes_only_by_name() {
        let is = |t: &str, before: &str, on: bool| assert_eq!(mutes(t), Some((before.into(), on)), "{t}");
        for t in ["Dive, mute.", "Hey Dive, mute.", "dive mute", "Hey, Dive! Mute!", "Dive. Mute.", "Hey Dive, Muse."] {
            is(t, "", true);
        }
        for t in ["Dive, unmute.", "Hey Dive, unmute.", "Hey Dive. Unmute.", "Dive, un-mute."] {
            is(t, "", false);
        }
        is("Open Safari. Dive, mute.", "Open Safari.", true);
        is("That was all. Hey Dive. Unmute.", "That was all.", false);
        for t in [
            "Mute.", "Unmute.", "Hey, mute.", "Mute, Dive.", "Dive.", "Hey Dive.", "Dive, mute the music.", "Dive, unmute my Mac.", "Dive, mute. The music.", "Hey Dave, unmute.", "Drive, unmute.", "Hey guys, unmute.", "Okay Dive, mute.",
            "You have to say hey Dive, unmute.", "Dive, on mute.", "Dive, don't mute.", "",
        ] {
            assert_eq!(mutes(t), None, "{t}");
        }
    }

    // DIVE_STOPS=<file of kind, clip, end, length, quiet and words, by tabs>: how often "stop" is found in what a model heard.
    #[test]
    #[ignore]
    fn stop_bench() {
        let text = std::fs::read_to_string(std::env::var("DIVE_STOPS").unwrap()).unwrap();
        let (mut last, mut once, mut done) = (String::new(), false, false);
        let (mut clips, mut hits, mut wrong) = ([0, 0], [0, 0], Vec::new());
        for l in text.lines() {
            let f: Vec<&str> = l.split('\t').collect();
            let k = usize::from(f[0] == "N");
            if last != f[1] {
                if !last.is_empty() && !done && !last.contains("NEG") {
                    wrong.push(format!("missed {last}"));
                }
                (last, once, done) = (if k == 1 { format!("{} NEG", f[1]) } else { f[1].into() }, false, false);
                if k == 1 {
                    last = f[1].into();
                    done = true;
                }
                clips[k] += 1;
            }
            let rest = after_stop(f[5]);
            let sure = rest.is_some() && (f[4] == "1" || once);
            once = rest.is_some();
            if sure && (k == 1 || !done) {
                hits[k] += 1;
                if k == 1 {
                    wrong.push(format!("false {l}"));
                }
                done = true;
            }
        }
        println!("found in {} of {}; false alarms in {} windows of {} clips\n{}", hits[0], clips[0], hits[1], clips[1], wrong.join("\n"));
    }

    #[test]
    fn starts_on_what_is_whole() {
        let some = |t: &str, w: &str| assert_eq!(whole_orders(t).as_deref(), Some(w), "{t}");
        some("Open Notes and write a poem about the sea. So yesterday I went", "Open Notes and write a poem about the sea.");
        some("I'm tired today. Can you go to Paint and draw a cat? No, actually, can you", "I'm tired today. Can you go to Paint and draw a cat?");
        some("Open the calendar and then make a new event for tomorrow", "Open the calendar");
        some("Write an email to Leah. Don't send it yet. I was thinking about", "Write an email to Leah. Don't send it yet.");
        for t in ["Open Notes and write a poem about the sea.", "Open Notes. So I", "Open the... I mean the other one", "What's the capital of France? I was there once", "So yesterday I went to the store. And then it rained all day"] {
            assert_eq!(whole_orders(t), None, "{t}");
        }
    }

    #[test]
    fn keeps_what_is_left() {
        let left = |all: &str, begun: &str, rest: &str| assert_eq!(rest_of(all, begun), rest, "{all}");
        left("Open Safari.", "", "Open Safari.");
        left("Open Safari.", "Open Safari.", "");
        left("Hey Dive, open Safari. So I was at the store.", "Hey Dive, open Safari.", "So I was at the store.");
        left("Hey, dive, open safari, um, and then search for cats.", "Hey Dive, open Safari", "Search for cats.");
        left("Open Paint and draw a hat. Then make it red.", "Open Paint and draw a cat.", "Make it red.");
        left("Open paint, draw a cat. Make it red.", "Open Paint and draw a cat.", "Make it red.");
        left("Go to the settings. No, wait, the calendar.", "Go to the settings.", "No, wait, the calendar.");
    }

    #[test]
    fn hears_when_to_look() {
        let (s, c) = (Some(Kind::Screen), Some(Kind::Camera));
        let l = |what, live, secs, rest: &str| Some(Look { what, live, secs, rest: rest.into() });
        for (t, want) in [
            ("Look at my screen.", l(s, false, 0, "")),
            ("Hey Dive, can you look at my screen?", l(s, false, 0, "")),
            ("Okay, take a look at the screen please.", l(s, false, 0, "")),
            ("Look at my screen and tell me what's wrong.", l(s, false, 0, "Tell me what's wrong.")),
            ("Look at my screen. What's this error?", l(s, false, 0, "What's this error?")),
            ("Look at my screen what does this say", l(s, false, 0, "What does this say")),
            ("Watch my screen for 30 seconds.", l(s, false, 30, "")),
            ("Look at my screen and then open Discord.", l(s, false, 0, "Open Discord.")),
            ("Look at my screen until I say stop and tell me when Leah writes.", l(s, true, 0, "Tell me when Leah writes.")),
            ("Look at my screen for two minutes and then tell me who wrote the most.", l(s, false, 120, "Tell me who wrote the most.")),
            ("Look at this error and explain it.", l(s, false, 0, "Explain it.")),
            ("Look at what I'm doing.", l(s, false, 0, "")),
            ("Open Discord. Look at my screen.", l(s, false, 0, "Open Discord.")),
            ("Look at my screen live.", l(s, true, 0, "")),
            ("Look live at my screen.", l(s, true, 0, "")),
            ("No, I'm telling you to like look live.", l(None, true, 0, "")),
            ("Go live.", l(None, true, 0, "")),
            ("Live.", l(None, true, 0, "")),
            ("Live mode, please", l(None, true, 0, "")),
            ("Keep looking at my screen.", l(s, true, 0, "")),
            ("Keep an eye on my screen and tell me when the download is done.", l(s, true, 0, "Tell me when the download is done.")),
            ("Watch my screen live and help me with this level.", l(s, true, 0, "Help me with this level.")),
            ("Look at my screen until I say stop.", l(s, true, 0, "")),
            ("Look at my screen and don't stop.", l(s, true, 0, "")),
            ("Look at me.", l(c, false, 0, "")),
            ("Okay, hey Dive, can you look at my camera?", l(c, false, 0, "")),
            ("Okay, look at my face again, just scan it.", l(c, false, 0, "Just scan it.")),
            ("Look in the camera and tell me what you see.", l(c, false, 0, "Tell me what you see.")),
            ("Watch me live through the camera.", l(c, true, 0, "")),
            ("Look at me live and tell me when I slouch.", l(c, true, 0, "Tell me when I slouch.")),
            ("Keep an eye on my room.", l(c, true, 0, "")),
            ("Look at this on my camera.", l(c, false, 0, "")),
            ("Look at the face on my screen.", l(s, false, 0, "")),
            ("Watch me play this level.", l(s, false, 0, "")),
        ] {
            assert_eq!(look(t), want, "{t}");
        }
        for t in [
            "Look up a genome.", "Look it up.", "Look.", "Look again.", "Can you look for my keys?", "What does it look like?", "Where do I live?", "Is the show live?", "Look at the live score.",
            "Watch the live stream.", "Don't look at my screen.", "Draw a circle on my screen.", "What's on my screen?", "Rate the person on my screen.", "Look at the weather.", "Check my email.", "Tell him to look at my screen.",
            "Keep scrolling.", "Keep it like that.", "Look at this morning's news.", "I live in Rotterdam.", "How long do cats live?", "Make it look like this.", "Are you looking at my screen?", "Stop looking at my screen.",
        ] {
            assert_eq!(look(t), None, "{t}");
        }
        assert!(["Stop looking.", "Okay, you can stop watching my screen now.", "Stop live.", "Dive, don't look anymore.", "Stop the live thing"].iter().all(|t| look_away(t).is_some()));
        assert_eq!((look_away("Stop looking at my screen."), look_away("Turn off the camera."), look_away("Stop looking.")), (Some(s), Some(c), Some(None)));
        assert!(!["Don't stop looking.", "Stop the music.", "Look at my screen until I say stop.", "Stop scrolling"].iter().any(|t| look_away(t).is_some()));
        assert!(may_film("How do I look?") && may_film("What am I holding?") && may_film("Who's behind me?") && !may_film("Open Safari.") && !may_film("What's the weather in Paris?"));
        assert!(silence("Be quiet, Dive") && silence("Shut up") && !silence("Stop"));
    }

    #[test]
    fn waits_until_the_user_says_go() {
        for (t, rest) in [
            ("Let me finish.", ""), ("Hey Dive, let me finish first.", ""), ("No wait, let me finish talking.", ""), ("Don't do anything until I say go.", ""), ("Wait until I say go.", ""), ("Don’t start yet until I say go", ""),
            ("Make a folder called trips. Let me finish.", "Make a folder called trips."), ("Let me finish, okay, open Notes", "open Notes"),
        ] {
            assert_eq!(until_go(t).as_deref(), Some(rest), "{t}");
        }
        for t in ["Wait until the page has loaded", "Do it over and over until I say stop", "Don't send it until I say so please", "Open Safari.", "Let me know when it's done"] {
            assert_eq!(until_go(t), None, "{t}");
        }
        for (t, rest) in [("Go.", ""), ("Okay, go.", ""), ("Go ahead, Dive.", ""), ("And put my screenshots in it. Okay, go.", "And put my screenshots in it."), ("That's it.", ""), ("Okay go now", "")] {
            assert_eq!(says_go(t).as_deref(), Some(rest), "{t}");
        }
        for t in ["Then go to YouTube", "Tell them that's it", "Where did it go", "Make the logo go", "Open Notes."] {
            assert_eq!(says_go(t), None, "{t}");
        }
    }

    #[test]
    fn knows_when_the_user_is_thinking() {
        for (t, rest) in [
            ("Wait, hold on.", ""), ("Hold on.", ""), ("Hey Dive, wait.", ""), ("No wait, hold on a second.", ""), ("Um, let me think.", ""), ("Give me a second, Dive.", ""),
            ("Can you open the... wait, hold on.", "Can you open the"), ("Write an email to, uh, what's it called?", "Write an email to"), ("What's the capital of France? Wait, hold on.", "What's the capital of France?"),
        ] {
            assert_eq!(thinking(t).as_deref(), Some(rest), "{t}");
        }
        for t in ["Tell him to hold on", "Wait until the page has loaded", "Open Safari.", "Hold on to that thought", "How long is a minute", "Wait, open Discord instead"] {
            assert_eq!(thinking(t), None, "{t}");
        }
    }

    #[test]
    fn mends_a_question_with_a_pause_in_it() {
        for (a, b) in [
            ("Hey Dive, who wrote the book? Dracula?", "Hey Dive, who wrote the book Dracula?"), ("What's the capital of? Um, France.", "What's the capital of France?"), ("Who wrote the book? Um. Dracula?", "Who wrote the book Dracula?"),
            ("What time is it? Open Safari.", "What time is it? Open Safari."), ("What time is it? Thanks.", "What time is it? Thanks."), ("Open the Downloads folder.", "Open the Downloads folder."),
        ] {
            assert_eq!(mended(a), b);
        }
        assert!(!alike("Who wrote the book Dracula?", "Who wrote the book?") && alike("What's the capital of France, please?", "What's the capital of France?") && alike("What is the capital of France", "What's the capital of France"));
    }

    #[test]
    fn hears_drawn_out_words() {
        assert!(["ummmmm", "Uhhhh,", "hmmmm", "mmmm", "um", "Errrr"].iter().all(|w| filler(w)) && !["umbrella", "her", "mom", "www"].iter().any(|w| filler(w)));
        assert!(["theeee", "sooo", "annnnd...", "the"].iter().all(|w| dangles(w)) && !["nooo", "yesss", "door"].iter().any(|w| dangles(w)));
        assert_eq!((undrawn("theeee"), undrawn("Sooo"), undrawn("goooood"), undrawn("all")), ("the".into(), "So".into(), "goooood".into(), "all".into()));
    }

    #[test]
    fn leaves_out_links() {
        for (a, b) in [("Rain ([KNMI](https://knmi.nl/a)).", "Rain."), ("See [the site](https://a.nl) now.", "See the site now."), ("Plain [text] (here).", "Plain [text] (here)."), ("Cut [off](https://a", "Cut [off](https://a")] {
            assert_eq!(unlinked(a), b);
        }
    }

    #[test]
    fn notices_that_it_does_not_know() {
        assert!(["I don't know who won.", "I\u{2019}m not sure.", "I can't check live scores.", "As of my last update, it was Biden.", "Couldn't find that."].iter().all(|t| clueless(t)));
        assert!(!["Canberra.", "About 330 meters.", "Nobody knows for sure how many stars there are.", "I don't see that here."].iter().any(|t| clueless(t)));
    }

    #[test]
    fn a_dont_is_about_doing_something() {
        for t in ["Don't open that.", "No, don't do that", "Do not send it", "Never delete my files", "I don't want you to use Safari"] {
            assert!(dont(t) && objects(t), "{t}");
        }
        for t in ["Don't have a fast mode.", "They don't like it", "I don't know", "It never works"] {
            assert!(!dont(t) && !objects(t), "{t}");
        }
    }

    #[test]
    fn asks_the_part_that_did_it() {
        assert!(hands("Did you send the email?") && hands("Have you finished that?") && !hands("What are you doing?") && !hands("Who did the Mona Lisa?"));
    }

    #[test]
    fn standalone_why_goes_to_the_question_handler() {
        for q in ["why", "Why?", "WHY.", "Hey Dive, why?"] {
            assert_eq!(apart(q), Some((vec![q.to_owned()], String::new())));
        }
        assert_eq!(apart("Open."), None);
    }

    #[test]
    fn tells_questions_from_orders() {
        for q in ["What's the capital of France?", "Will that remove it from his inbox?", "how do I delete it from his inbox", "Is it raining?", "Why though?", "And who wrote Dracula?", "Does it go away from his inbox?", "Can I replace the email?"] {
            assert!(question(q) && !order(q), "{q}");
        }
        for o in ["Can you turn your card green?", "Open Safari.", "Okay, now make me a three sentence story with 20 words.", "Could you please go to my Outlook and then write an email?", "Go check now.", "I want you to call him", "Hey Dive, please send it", "Draw a circle", "Would you move that up?"] {
            assert!(order(o) && !question(o), "{o}");
        }
        for n in ["Don't send it yet.", "Do not touch that", "Okay.", "I'm somewhere.", "It's for there to be like a book club."] {
            assert!(!question(n) && !order(n), "{n}");
        }
    }

    #[test]
    fn takes_questions_apart_from_the_rest() {
        assert_eq!(apart("What's the capital of France? Who wrote Dracula?").unwrap(), (vec!["What's the capital of France?".into(), "Who wrote Dracula?".into()], String::new()));
        assert_eq!(apart("Open Safari. What's the capital of France? Turn the volume up.").unwrap(), (vec!["What's the capital of France?".into()], "Open Safari. Turn the volume up.".into()));
        assert_eq!(apart("I have this friend. What does Leah mean?").unwrap().0.len(), 1);
        assert!(apart("What about my grades? Go there.").is_none() && apart("What's the capital of France? Open Safari.").is_some() && apart("What is that? Turn the volume up.").is_some());
        assert!(apart("Open Safari.").is_none() && apart("Is the wifi on?").is_none() && apart("What's the weather?").is_some() && apart("Don't send it. Is it done?").is_none());
        assert!(alike("What's the capital of France?", "what's the capital of France") && !alike("What's the capital?", "What's the capital of France?"));
    }

    #[test]
    fn hears_how_much_and_how_long() {
        assert!(endless("Keep scrolling until I say stop") && endless("Keep clicking that button") && endless("refresh it over and over") && !endless("Keep it") && !endless("Open Safari"));
        assert_eq!(room("Okay, now make me a three sentence story with 20 words."), Some(48));
        assert_eq!(room("Write me a poem"), Some(60));
        assert_eq!(room("What's the capital of France?"), None);
        assert!(asks_leave("Want me to continue?") && asks_leave("Should I send it?") && !asks_leave("Which Leah?") && !asks_leave("Canberra."));
        assert!(waits("Wait, wait, wait.") && waits("Hold on.") && !waits("Wait for me at the door") && goes_on("Okay, go on") && !goes_on("Go to YouTube"));
        assert!(nothing("Okay.") && nothing("Thank you, Dive") && !nothing("Okay, open Safari") && !nothing("No"));
        assert!(objects("No, no.") && objects("Actually make it blue") && objects("Oh and don't send it") && !objects("It's about a book club"));
    }
}
