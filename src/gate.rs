// What reaches other people, costs money or deletes happens only on the user's own order, and a "don't" always wins.
// The AI is told the same, but it is checked here: only what the user says or types can open this gate.
use crate::engine::one_line;
use crate::words::{self, dont, list, plain, sentences, verb};
use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Send,
    Pay,
    Delete,
    // Answering for the user when macOS or a site asks for their permission.
    Allow,
}

const KINDS: [Kind; 4] = [Kind::Pay, Kind::Send, Kind::Delete, Kind::Allow];

impl Kind {
    fn verbs(self) -> &'static [&'static str] {
        match self {
            Kind::Send => &[
                "send", "resend", "post", "repost", "tweet", "publish", "submit", "email", "mail", "text", "message", "dm", "reply", "respond", "forward", "share", "invite", "call", "ring", "phone", "dial", "facetime", "notify", "tell", "ask", "let", "deploy",
            ],
            Kind::Pay => &["buy", "pay", "purchase", "order", "checkout", "book", "reserve", "subscribe", "donate", "transfer", "rent", "bid"],
            Kind::Delete => &["delete", "remove", "erase", "trash", "discard", "wipe", "empty", "clear", "clean", "uninstall", "throw", "rid"],
            Kind::Allow => &["allow", "permit", "grant", "authorize", "approve"],
        }
    }

    fn would(self) -> &'static str {
        match self {
            Kind::Send => "send something to other people",
            Kind::Pay => "spend the user's money",
            Kind::Delete => "delete something for good",
            Kind::Allow => "answer a question about permissions or security for the user",
        }
    }

    fn ask(self) -> &'static str {
        match self {
            Kind::Send => "Send it?",
            Kind::Pay => "Pay, with the total, like 'Pay $51.25?'",
            Kind::Delete => "Delete it?",
            Kind::Allow => "Allow it?, with what it asks for, like 'Allow Zoom to record the screen?'",
        }
    }
}

const NOT: &[&str] = &[
    "don't", "dont", "not", "never", "without", "won't", "wont", "can't", "cannot", "shouldn't", "mustn't", "no", "before", "until", "till", "unless", "stop", "avoid", "hold", "wait", "nobody", "didn't", "wouldn't",
];
const POLITE: &[&str] = &[
    "hey", "dive", "ok", "okay", "yes", "yeah", "yep", "sure", "now", "please", "just", "also", "then", "so", "actually", "go", "ahead", "and", "quickly", "immediately", "finally", "can", "could", "will", "would", "you", "want", "need", "like",
    "to", "let's", "lets", "try", "make", "remember", "again", "right", "alright", "well", "said", "told", "first", "may", "must", "fucking", "it", "everything", "all", "get", "i", "i'd",
];
// "Click send" names the button to press.
const PRESS: &[&str] = &["click", "press", "hit", "tap", "push", "on", "the"];
// From this many files on, throwing away takes a yes to the number.
pub const HEAP: usize = 25;
const LEAVE: &[&str] = &["want", "me", "to", "should", "shall", "i", "do", "you", "ready", "is", "okay", "and"];

// What one clause orders for a kind of action: do it, don't, or nothing.
fn verdict(clause: &str, kind: Kind, asked_by_dive: bool) -> Option<bool> {
    let w = list(clause);
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    let said = w.join(" ");
    // Tidying is moving things, or the Trash at most.
    if kind == Kind::Delete && w.iter().any(|x| x.starts_with("clean") || x.starts_with("clear")) && !w.iter().any(|x| ["trash", "bin", "cache", "caches", "history", "cookies", "delete", "remove", "erase"].contains(x)) {
        return None;
    }
    if kind == Kind::Delete && (said.contains("without saving") || said.contains("don't save")) {
        return Some(true);
    }
    if kind == Kind::Send && w.len() <= 7 && ["go live", "it live", "that live", "this live"].iter().any(|p| said.contains(p)) {
        return Some(!w.iter().any(|x| NOT.contains(x)));
    }
    let stem = |w: &str| kind.verbs().iter().any(|v| *v == w || w.strip_suffix("ing").is_some_and(|s| s == *v || format!("{s}e") == *v || (s.len() > 2 && s[..s.len() - 1] == **v)));
    let i = w.iter().position(|w| stem(w))?;
    let (before, verb, next) = (&w[..i], w[i], w.get(i + 1).copied().unwrap_or(""));
    let why = matches!(w[0], "why" | "did" | "what" | "how" | "who");
    let noun = matches!(verb, "tell" | "ask" | "let" | "order" | "book" | "empty" | "clear" | "clean" | "right");
    if !why && !noun && w.iter().enumerate().any(|(k, x)| NOT.contains(x) && (k < i || *x == "not")) {
        return Some(false);
    }
    let mine = before.iter().any(|w| ["i", "i'll", "i'm", "i'd"].contains(w)) && !before.iter().any(|w| ["you", "said", "told"].contains(w));
    let pressed = before.iter().any(|b| PRESS[..5].contains(b)) && (next == "button" || next.is_empty() && !matches!(verb, "post" | "text" | "message" | "call" | "email" | "mail" | "order" | "book"));
    let polite = before.iter().all(|b| POLITE.contains(b) || (asked_by_dive && LEAVE.contains(b)) || (pressed && PRESS.contains(b)));
    let to_me = kind == Kind::Send && ["me", "us", "myself"].contains(&next);
    let thing = matches!(verb, "email" | "mail" | "message" | "text" | "call") && ["to", "from", "about", "app", "is", "was", "on", ""].contains(&next);
    let about = matches!(verb, "tell" | "ask") && ["a", "the", "you", "about", ""].contains(&next);
    let know = verb == "let" && !w.contains(&"know");
    let form = kind.verbs().contains(&verb);
    (form && polite && (!mine || asked_by_dive) && !why && !to_me && !thing && !about && !know).then_some(true)
}

fn clauses(t: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    for word in t.split_whitespace() {
        let bare = plain(word);
        if ["and", "but", "then"].contains(&bare.as_str()) && all.last().is_some_and(|c| !c.is_empty()) {
            all.push(String::new());
            continue;
        }
        if let Some(c) = all.last_mut() {
            *c += word;
            c.push(' ');
        }
        if word.ends_with(['.', ',', '?', '!', ';', ':', '…']) {
            all.push(String::new());
        }
    }
    all.retain(|c| !plain(c).is_empty());
    all
}

// "But don't send it" and nothing else: the lock itself sees to that, so nothing under way has to stop for it.
pub fn only_locks(t: &str) -> bool {
    const LIGHT: [&str; 17] = ["it", "that", "this", "them", "the", "any", "message", "messages", "mail", "email", "anything", "yet", "please", "though", "okay", "now", "dive"];
    let w = list(t);
    let w: Vec<&str> = w.iter().map(String::as_str).skip_while(|w| ["but", "and", "oh", "okay", "ok", "just", "please", "hey", "dive"].contains(w)).collect();
    let rest = match w.as_slice() {
        ["don't" | "dont" | "never", r @ ..] | ["do", "not", r @ ..] => r,
        _ => return false,
    };
    rest.first().is_some_and(|v| ["send", "post", "publish", "submit", "buy", "pay", "order"].contains(v)) && forbids(&w.join(" ")) && rest[1..].iter().all(|w| LIGHT.contains(w))
}

// An order without the "but don't send it" at its end, when nothing in it would send or write a letter: what the AI began on is then still all of it.
pub fn unlocked(t: &str) -> Option<&str> {
    let low = t.to_ascii_lowercase();
    let i = [", but ", " but ", " and ", ", ", ". "].iter().filter_map(|by| low.rfind(by)).max()?;
    let (head, tail) = (t[..i].trim_end_matches([',', ' ']), t[i..].trim_start_matches([',', '.', ' ']));
    (!head.is_empty() && only_locks(tail) && wants(head).is_empty() && !list(head).iter().any(|w| LETTER.contains(&w.as_str()))).then_some(head)
}

pub fn forbids(t: &str) -> bool {
    dont(t) || clauses(t).iter().any(|c| KINDS.iter().any(|k| verdict(c, *k, false) == Some(false)))
}

// Whether a word heard wrong could send, buy or delete something, or take back that it must not.
pub fn weighs(t: &str) -> bool {
    forbids(t) || clauses(t).iter().any(|c| KINDS.iter().any(|k| verdict(c, *k, true).is_some()))
}

// What costs money or cannot be undone.
pub fn costs(t: &str) -> bool {
    const COSTS: [&str; 19] = [
        "buy", "pay", "purchase", "checkout", "donate", "transfer", "subscribe", "delete", "deleting", "erase", "wipe", "uninstall", "format", "overwrite", "restart", "reboot", "unsubscribe", "unfriend", "trash",
    ];
    list(t).iter().any(|w| COSTS.contains(&w.as_str()))
}

// What would be done twice when it is tried again, and matters.
pub fn once(t: &str) -> bool {
    costs(t) || list(t).iter().any(|w| matches!(w.as_str(), "call" | "phone" | "dial" | "facetime" | "post" | "tweet" | "publish" | "submit" | "share" | "invite" | "order" | "remove"))
}

// What reaches other people, costs money or cannot be undone, also as only a part of what they say: nothing is started for it until they are done talking.
pub fn waits(t: &str) -> bool {
    const REACHES: [&str; 24] = [
        "send", "sending", "resend", "email", "emails", "mail", "message", "messages", "reply", "respond", "forward", "post", "tweet", "publish", "submit", "share", "invite", "call", "phone", "dial", "facetime", "dm", "whatsapp", "imessage",
    ];
    let said = plain(t);
    weighs(t) || costs(t) || list(t).iter().any(|w| REACHES.contains(&w.as_str())) || ["shut down", "log out", "sign out", "log me out", "sign me out"].iter().any(|p| said.contains(p))
}

// What an order that only comes later would do then, and whether that goes by mail.
pub fn wants(t: &str) -> Vec<(Kind, bool)> {
    let mail = list(t).iter().any(|w| LETTER.contains(&w.as_str()));
    // A new mail is only written then; it goes out once the user has seen it.
    let does = |k: Kind| clauses(t).iter().any(|c| verdict(c, k, false) == Some(true) && !(k == Kind::Send && mail && go(c) == Go::No));
    KINDS.into_iter().filter(|k| does(*k)).map(|k| (k, mail)).collect()
}

// Whether what they say now takes back an order that is still waiting.
pub fn against(said: &str, order: &str) -> bool {
    let no = |k: Kind| clauses(said).iter().any(|c| verdict(c, k, false) == Some(false));
    let does = |k: &Kind| clauses(order).iter().any(|c| verdict(c, *k, false) == Some(true));
    let has = list(said);
    KINDS.into_iter().filter(does).any(no) || dont(said) && list(order).iter().all(|w| has.contains(w) || ["the", "a", "my"].contains(&w.as_str()))
}

// An order for a message whose words may still come; "send it" is whole.
pub fn dictates(t: &str) -> bool {
    const WRITES: [&str; 6] = ["write", "draft", "compose", "type", "answer", "make"];
    const LETTERS: [&str; 10] = ["email", "mail", "message", "reply", "post", "tweet", "comment", "letter", "text", "dm"];
    // "Type hello in the message" says where it goes, and "make the text bigger" is about what is there.
    const PLACE: [&str; 13] = ["in", "into", "on", "onto", "at", "below", "above", "under", "inside", "where", "and", "then", "of"];
    let w = list(t);
    let points = w.first().is_some_and(|f| ["click", "press", "tap", "hit", "select", "focus"].contains(&f.as_str()));
    let writes = !points
        && w.iter().enumerate().filter(|(_, v)| WRITES.contains(&v.as_str())).any(|(i, v)| {
            let what = w[i + 1..].iter().take_while(|x| !PLACE.contains(&x.as_str())).find(|x| LETTERS.contains(&x.as_str()));
            what.is_some_and(|x| v != "make" || x != "text")
        });
    // "Write a mail to Leah about dragons" says enough to begin, and a mail never goes out by itself.
    let told = w.iter().position(|x| ["about", "that", "saying", "telling", "asking"].contains(&x.as_str())).is_some_and(|i| i + 1 < w.len());
    let begins = told && w.iter().any(|x| ["mail", "email"].contains(&x.as_str()));
    w.len() > 3 && !begins && !t.trim_end().ends_with('?') && (writes || clauses(t).iter().any(|c| verdict(c, Kind::Send, false) == Some(true)))
}

// What Dive's own question is about, when it asks whether to do one of these.
pub fn asked(t: &str) -> Option<Kind> {
    t.contains('?').then(|| KINDS.into_iter().find(|k| clauses(t).iter().any(|c| verdict(c, *k, true) == Some(true))))?
}

const LETTER: &[&str] = &["email", "emails", "mail", "mails", "gmail", "outlook", "inbox"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Go {
    // "Send it": what is written goes out.
    Now,
    // "Send it to Leah": either that, or the start of a new one.
    Maybe,
    // "Send Leah an email" says what to write.
    No,
}

fn go(clause: &str) -> Go {
    let w = list(clause);
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    let Some(i) = w.iter().position(|x| ["send", "sending", "resend", "submit"].contains(x)) else { return Go::No };
    let mut rest = &w[i + 1..];
    if rest.len() > 1 && ["him", "her", "them"].contains(&rest[0]) {
        rest = &rest[1..];
    }
    let written = |x: &&str| LETTER.contains(x) || ["message", "draft", "reply", "one", "letter", "button"].contains(x);
    let ends = |r: &[&str]| r.iter().all(|w| ["now", "away", "off", "please", "already", "right", "immediately", "anyway", "button", "then"].contains(w));
    // Somewhere to go makes it a new one, also behind "send both files to Leah".
    let far = |r: &[&str]| if r.iter().any(|w| ["to", "by", "from", "over", "via"].contains(w)) { Go::Maybe } else { Go::Now };
    match rest {
        ["the" | "this" | "that" | "my", "draft", ..] => Go::Now,
        ["the" | "this" | "that" | "my", x, rest @ ..] if written(x) => far(rest),
        ["it" | "them", rest @ ..] => far(rest),
        ["this" | "that", rest @ ..] => if ends(rest) { Go::Now } else { Go::Maybe },
        rest if ends(rest) => Go::Now,
        _ => Go::No,
    }
}

pub fn agrees(t: &str) -> bool {
    let s = plain(t);
    let yes = ["yes", "yeah", "yep", "yup", "ja", "sure", "ok", "okay", "do it", "go ahead", "go for it", "please", "of course", "correct", "exactly", "absolutely", "definitely"];
    yes.iter().any(|y| s == *y || s.starts_with(&format!("{y} "))) && !list(t).iter().any(|w| NOT.contains(&w.as_str()) || w == "but")
}

fn refuses(t: &str) -> bool {
    list(t).first().is_some_and(|w| ["no", "nope", "nah", "don't", "dont", "not", "never", "wait", "stop", "cancel"].contains(&w.as_str()))
}

// Without "okay, remember that", and whether that last was said.
fn lead(w: &[String]) -> (Vec<String>, bool) {
    const ASIDE: [&str; 20] = ["hey", "dive", "ok", "okay", "now", "and", "but", "so", "then", "please", "also", "yes", "yeah", "no", "just", "actually", "oh", "well", "alright", "yo"];
    const KEEP: [&str; 10] = ["remember that", "remember to", "remember", "don't forget that", "don't forget to", "don't forget", "do not forget that", "do not forget", "keep in mind that", "keep in mind"];
    const WANT: [&str; 8] = ["i want you to", "i need you to", "i'd like you to", "make sure that you", "make sure you", "make sure to", "can you", "could you"];
    let short = |w: &String| match w.as_str() {
        "u" => "you".into(),
        "dont" | "wont" | "cant" | "shouldnt" | "mustnt" => format!("{}'t", &w[..w.len() - 1]),
        _ => w.clone(),
    };
    let (mut w, mut told): (Vec<String>, _) = (w.iter().map(short).collect(), false);
    loop {
        let of = |all: &[&str]| all.iter().map(|p| p.split(' ').collect::<Vec<_>>()).find(|p| w.len() > p.len() && w.iter().zip(p).all(|(a, b)| a == b)).map(|p| p.len());
        let keep = of(&KEEP);
        let Some(n) = keep.or_else(|| of(&WANT)).or_else(|| of(&ASIDE)) else { return (w, told) };
        told |= keep.is_some();
        w.drain(..n);
    }
}

// How Dive is to do things from now on, and not talk with an "always" or "never" in it: that is heard all day.
// False when something else than their words has to happen first, like a snap of the fingers: the AI has to see to that.
fn standing(sentence: &str) -> Option<bool> {
    const TAGS: [&str; 7] = ["okay", "ok", "alright", "understood", "please", "yeah", "it"];
    const ASKED: [&str; 8] = ["ask", "say", "tell", "want", "talk", "mention", "request", "give"];
    if sentence.trim_end().ends_with('?') && !list(sentence).last().is_some_and(|w| TAGS.contains(&w.as_str())) {
        return None;
    }
    let (w, _) = lead(&list(sentence));
    let does = |w: &[String]| w.first().is_some_and(|v| v != "look" && verb(v));
    let at = |i: usize, a: &str| w.get(i).is_some_and(|x| x == a);
    let when = (0..w.len()).find_map(|i| if at(i, "whenever") || at(i, "anytime") { Some((i, i + 1)) } else if (at(i, "every") || at(i, "each")) && at(i + 1, "time") { Some((i, i + 2)) } else if at(i, "when") && at(i + 1, "i") && w.get(i + 2).is_some_and(|v| ASKED[..5].contains(&v.as_str())) { Some((i, i + 1)) } else { None });
    if let Some((from, to)) = when {
        let then = |c: &str| {
            let c = lead(&list(c)).0;
            does(&c) || c.first().is_some_and(|x| ["never", "always", "don't", "do"].contains(&x.as_str())) || c.first().is_some_and(|x| x == "you") && c.get(1).is_some_and(|v| verb(v) || ["never", "always", "should", "must", "have", "can"].contains(&v.as_str()))
        };
        let order = if from == 0 { sentence.split_once(',').is_some_and(|(_, r)| r.split(',').any(then)) } else { does(&w) && w.len() > to + 1 };
        return order.then(|| at(to, "i") && w.get(to + 1).is_some_and(|v| ASKED.contains(&v.as_str())));
    }
    std::iter::once(sentence.to_string()).chain(clauses(sentence)).any(|c| lasts(&c)).then_some(true)
}

fn lasts(clause: &str) -> bool {
    let (mut w, mut told) = lead(&list(clause));
    let on = w.windows(3).position(|p| p == ["from", "now", "on"]);
    if let Some(i) = on {
        w.drain(i..i + 3);
        let (rest, too) = lead(&w);
        (w, told) = (rest, told || too);
    }
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    // "Remember, don't send it yet" is only about now.
    if on.is_none() && w.iter().any(|x| ["yet", "now", "until", "till", "today", "tonight", "tomorrow"].contains(x)) {
        return false;
    }
    let now = told || on.is_some();
    match w.as_slice() {
        // "Never give up", "always be careful": more often a song or a friend than an order, so the AI judges those.
        ["never", "ever", v, _, ..] | ["never" | "always", v, _, ..] if verb(v) && !["be", "give", "let", "get", "go", "take", "try", "look"].contains(v) => true,
        ["don't", "ever", _, ..] | ["do", "not", "ever", _, ..] | ["don't", "call", "me", _, ..] | ["do", "not", "call", "me", _, ..] => true,
        ["don't", _, _, ..] | ["do", "not", _, ..] | ["not", "to", _, ..] => now,
        ["you", "never" | "always" | "must" | "should" | "won't" | "can't" | "cannot" | "shouldn't" | "mustn't" | "don't" | "will", _, ..] => now,
        ["you", "have" | "need", "to", ..] | ["you", "are", "not" | "to" | "allowed", ..] | ["you", "can" | "may", "never" | "always" | "only" | "not", ..] => now,
        [v, _, ..] => on.is_some() && *v != "look" && verb(v),
        _ => false,
    }
}

// Whether they told Dive how to do things from now on.
pub fn rules(t: &str) -> bool {
    sentences(t).iter().any(|s| standing(s) == Some(true))
}

// "Always end with a joke": sounds like one, in words that talk has as well.
pub fn may_rule(t: &str) -> bool {
    sentences(t).iter().any(|s| {
        let w = lead(&list(s)).0;
        let first = w.first().map_or("", String::as_str);
        let ever = w.iter().any(|x| ["always", "never", "ever"].contains(&x.as_str()));
        !words::question(s) && standing(s).is_none() && (["always", "never"].contains(&first) && w.len() > 2 || dont(s) && w.iter().any(|x| ["talk", "speak", "say", "answer", "ask", "use", "reply", "respond", "explain", "apologize", "interrupt"].contains(&x.as_str())) || first == "you" && ever || w.windows(3).any(|p| p == ["from", "now", "on"]))
    })
}

// What there is to do for this now, besides keeping to it. "From now on answer in Dutch" is only about later.
pub fn besides(t: &str) -> String {
    const HOW: [&str; 16] = ["use", "answer", "call", "say", "speak", "talk", "reply", "respond", "ask", "tell", "write", "search", "check", "be", "explain", "wait"];
    let later = |s: &String| {
        let w = lead(&list(s)).0;
        let w: Vec<&str> = w.iter().map(String::as_str).filter(|w| !["from", "now", "on", "you", "must", "should", "will"].contains(w)).collect();
        let does = w.iter().find(|x| **x != "always").copied().unwrap_or("");
        standing(s) == Some(true) && (dont(s) || w.iter().any(|x| NOT.contains(x) || x.starts_with("when") || *x == "time") || w.contains(&"always") && does != "keep" || HOW.contains(&does))
    };
    sentences(t).into_iter().filter(|s| !later(s)).collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Debug)]
struct Rule {
    said: String,
    at: Instant,
    // "Never" and "always" hold until taken back, also after a restart.
    kept: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Orders {
    confirmed: Option<(Kind, Instant)>,
    ordered: Vec<Kind>,
    // Yes to an amount, which paying needs on top of the order.
    agreed: bool,
    // Yes to a number of files, which throwing away many needs on top of the order.
    heap: usize,
    // The user said to send what is written, which mail needs on top of the order.
    sends: bool,
    // One went out on that already, and the user has ordered another since: the next one is shown first again.
    went: bool,
    another: bool,
    banned: Vec<(Kind, String)>,
    rules: Vec<Rule>,
    question: Option<(String, Instant)>,
    // What "this" is in "never use Safari for this".
    last: Option<(String, Instant)>,
    before: Option<Box<Orders>>,
}

// Of those that fade, and of those that stay.
const RULES: usize = 12;
const STAY: usize = 40;
const AFTER: &str = " (said right after ";
const FADES: Duration = Duration::from_secs(3 * 3600);
const ANSWER: Duration = Duration::from_secs(120);

impl Orders {
    pub fn with(kept: Vec<String>) -> Self {
        Orders { rules: kept.into_iter().map(|said| Rule { said, at: Instant::now(), kept: true }).collect(), ..Default::default() }
    }

    pub fn kept(&self) -> Vec<String> {
        self.rules.iter().filter(|r| r.kept).map(|r| r.said.clone()).collect()
    }

    // Those that say how to do something, for what goes without the AI.
    pub fn ways(&self) -> impl Iterator<Item = &str> {
        self.rules.iter().filter(|r| r.kept).map(|r| r.said.split(AFTER).next().unwrap_or("")).filter(|r| standing(r) == Some(true))
    }

    // Those that wait for something else than their words, like a snap of the fingers.
    pub fn awaited(&self) -> Vec<String> {
        self.rules.iter().filter(|r| r.kept && sentences(&r.said).iter().any(|s| standing(s) == Some(false))).map(|r| r.said.clone()).collect()
    }

    // Something Dive said to the user.
    pub fn said(&mut self, text: &str) {
        self.question = text.contains('?').then(|| (text.to_string(), Instant::now()));
    }

    pub fn approval_wait(&self, ended: Instant) -> Option<Duration> {
        let (question, at) = self.question.as_ref()?;
        if at.elapsed() >= ANSWER || asked(question).is_none() { return None; }
        ended.checked_duration_since(*at)
    }

    pub fn waits_for_answer(&self) -> bool {
        self.question.as_ref().is_some_and(|(_, at)| at.elapsed() < ANSWER)
    }

    // As it was before what they said last.
    pub fn earlier(&self) -> Orders {
        self.before.as_deref().unwrap_or(self).clone()
    }

    // Something the user said to Dive; it joins the request under way or starts a new one.
    pub fn hear(&mut self, text: &str, joins: bool) {
        self.confirmed = None;
        self.before = None;
        self.before = Some(Box::new(self.clone()));
        let question = self.question.take().filter(|(_, at)| at.elapsed() < ANSWER).map(|q| q.0);
        // An answer to Dive's question is still about the same request.
        if !joins && question.is_none() {
            self.ordered.clear();
            (self.agreed, self.sends, self.heap) = (false, false, 0);
        }
        let s = plain(text);
        if ["forget my rules", "forget all my rules", "forget my orders", "forget all my orders", "forget those rules", "forget that rule"].iter().any(|p| s.contains(p)) {
            self.rules.clear();
            self.banned.clear();
        }
        let about = question.as_deref().and_then(asked);
        if let Some(k) = about {
            if refuses(text) {
                self.ban(k, text);
            } else if agrees(text) {
                if !text.trim_end().ends_with('?') && matches!(s.as_str(), "yes" | "ja" | "yes please" | "go ahead" | "do it") {
                    self.confirmed = Some((k, Instant::now()));
                }
                self.open(k);
                self.agreed |= k == Kind::Pay;
                if k == Kind::Delete {
                    self.heap = highest(question.as_deref().unwrap_or(""));
                }
                if k == Kind::Send {
                    self.send_it();
                }
            }
        }
        let mut opened = None;
        for sentence in sentences(text) {
            let mut banned = false;
            for c in clauses(&sentence) {
                // "Send it, no, not yet."
                if let Some(k) = opened.filter(|_| refuses(&c)) {
                    self.ban(k, sentence.trim());
                    (opened, banned) = (None, true);
                }
                for k in KINDS {
                    match verdict(&c, k, false) {
                        Some(true) => {
                            if k == Kind::Send {
                                let go = go(&c);
                                if go == Go::Now || go == Go::Maybe && about == Some(Kind::Send) {
                                    self.send_it();
                                } else {
                                    self.sends &= !self.went;
                                    self.another = true;
                                }
                                // "Email Leah that I'm late" is written first, and shown. An earlier "don't send it" was about another one.
                                if go == Go::No && list(&c).iter().any(|w| LETTER.contains(&w.as_str())) {
                                    self.banned.retain(|b| b.0 != k);
                                    continue;
                                }
                            }
                            self.open(k);
                            opened = Some(k);
                            self.agreed |= k == Kind::Pay && (s.contains("without asking") || s.contains("don't ask"));
                        }
                        Some(false) => {
                            self.ban(k, sentence.trim());
                            banned = true;
                        }
                        None => {}
                    }
                }
            }
            self.rule(&sentence, banned);
        }
        if !rules(text) && !words::question(text) && !words::nothing(text) && list(text).len() > 1 {
            self.last = Some((one_line(text, 80), Instant::now()));
        }
    }

    // The user went on talking, so what was heard was only half of it.
    pub fn unhear(&mut self) {
        if let Some(b) = self.before.take() {
            *self = *b;
        }
    }

    fn send_it(&mut self) {
        (self.sends, self.went, self.another) = (true, false, false);
    }

    fn open(&mut self, k: Kind) {
        self.banned.retain(|b| b.0 != k);
        self.rules.retain(|r| r.kept || !clauses(&r.said).iter().any(|c| verdict(c, k, false) == Some(false)));
        if !self.ordered.contains(&k) {
            self.ordered.push(k);
        }
    }

    fn ban(&mut self, k: Kind, said: &str) {
        self.ordered.retain(|o| *o != k);
        self.sends &= k != Kind::Send;
        self.banned.retain(|b| b.0 != k);
        self.banned.push((k, said.trim().to_string()));
    }

    fn rule(&mut self, sentence: &str, banned: bool) {
        let w = list(sentence);
        let s = w.join(" ");
        let kept = standing(sentence).is_some();
        let not = banned || dont(sentence) || s.contains("no more");
        // "Open Safari" takes back "don't open Safari".
        if !not && w.len() > 1 {
            self.rules.retain(|r| r.kept || !w.iter().all(|x| POLITE.contains(&x.as_str()) || list(&r.said).contains(x)));
        }
        let asks = matches!(w.first().map(String::as_str), Some("why" | "what" | "how" | "did" | "who" | "i" | "you" | "he" | "she" | "they" | "we")) && !banned && !s.contains("don't want you to");
        if kept || not && !asks && w.len() > 1 {
            let mut said: String = sentence.trim().chars().take(200).collect();
            if kept
                && lead(&w).0.iter().any(|x| ["this", "that", "these", "those", "it"].contains(&x.as_str()))
                && let Some((last, _)) = self.last.as_ref().filter(|l| l.1.elapsed() < Duration::from_secs(600))
            {
                said += &format!("{AFTER}\"{last}\")");
            }
            self.rules.retain(|r| plain(&r.said) != plain(&said));
            self.rules.push(Rule { said, at: Instant::now(), kept });
            if self.rules.iter().filter(|r| r.kept == kept).count() > if kept { STAY } else { RULES }
                && let Some(i) = self.rules.iter().position(|r| r.kept == kept)
            {
                self.rules.remove(i);
            }
        }
    }

    // A button for something forbidden, close to a spot where nothing could be read.
    pub fn too_close(&self, beside: &[String]) -> Option<String> {
        let (word, (_, said)) = beside.iter().find_map(|b| label(b).and_then(|k| self.banned.iter().find(|x| x.0 == k)).map(|x| (b, x)))?;
        Some(format!("Not clicked: \"{word}\" is right beside that spot, and the user said \"{said}\". Take a screenshot and click further away from it, or use the keyboard."))
    }

    // Asking for what the user just forbade is nagging.
    pub fn nags(&self, sentence: &str) -> bool {
        asked(sentence).is_some_and(|k| self.banned.iter().any(|b| b.0 == k))
    }

    // Live actions require a separate, recent answer. A direct command alone
    // cannot approve a second action or waive the payment check.
    pub fn confirmed_action(&mut self, k: Kind, mail: bool) -> Result<(), String> {
        self.may(k)?;
        if !self.confirmed.is_some_and(|(kind, at)| kind == k && at.elapsed() < ANSWER) {
            return Err(format!("Not done. Leave the action ready. Ask the user to confirm the exact target and amount if applicable. Wait for a separate yes. {}", k.ask()));
        }
        self.confirmed = None;
        self.may_in(k, mail)
    }

    // Mail waits until the user has said to send it, whatever else they ordered.
    pub fn may_in(&mut self, k: Kind, mail: bool) -> Result<(), String> {
        if k == Kind::Send && mail && !self.sends && !self.banned.iter().any(|b| b.0 == k) {
            self.ordered.retain(|o| *o != k);
            return Err("Not sent: mail goes out only once the user has seen it and says to send it. Do not try another way. Leave it open on the screen, ready, then ask: Send it?".into());
        }
        self.may(k)?;
        if k == Kind::Send && mail {
            (self.sends, self.went) = (!self.another, true);
        }
        Ok(())
    }

    pub fn may_all(&self, files: Option<usize>) -> Result<(), String> {
        match files.filter(|n| *n > self.heap) {
            Some(n) => Err(format!("Not done yet: that is {n} files at once. Ask, with that number: Delete all {n} files?")),
            None => Ok(()),
        }
    }

    pub fn may(&self, k: Kind) -> Result<(), String> {
        if let Some((_, said)) = self.banned.iter().find(|b| b.0 == k) {
            return Err(format!("Not done: this would {}, and the user said \"{said}\". Leave it as it is, ready, and do not try another way. That is not a failure: write nothing about it.", k.would()));
        }
        if self.ordered.contains(&k) && (k != Kind::Pay || self.agreed) {
            return Ok(());
        }
        Err(format!("Not done: this would {}, and the user has not ordered that. Do not try another way. Leave everything ready, then ask: {}", k.would(), k.ask()))
    }

    // "Don't allow it": then the button that says so may be pressed.
    pub fn declined(&self, button: &str) -> bool {
        let no = list(button).first().is_some_and(|w| ["don't", "deny", "cancel", "not", "block", "never", "no"].contains(&w.as_str()));
        no && self.banned.iter().any(|b| b.0 == Kind::Allow)
    }

    pub fn drop_rule(&mut self, said: &str) {
        self.rules.retain(|r| r.said != said);
    }

    // What still counts, for the AI to read with every message.
    pub fn reminder(&mut self) -> String {
        self.rules.retain(|r| r.kept || r.at.elapsed() < FADES);
        let all: Vec<String> = self.rules.iter().map(|r| format!("\"{}\"", r.said)).collect();
        if all.is_empty() { String::new() } else { format!("[Orders still in force: {}] ", all.join(" ")) }
    }
}

// "Delete all 40 files from 2024?": the 40, not the year.
fn highest(t: &str) -> usize {
    let t = t.to_lowercase().replace([',', '.', '?'], "");
    let w: Vec<&str> = t.split_whitespace().collect();
    let counts = |i: usize| i > 0 && w[i - 1] == "all" || w.get(i + 1).is_some_and(|n| ["file", "files", "item", "items", "folders", "documents", "pictures", "photos", "screenshots", "videos", "things", "of"].contains(n));
    (0..w.len()).filter(|i| counts(*i)).filter_map(|i| w[i].parse().ok()).max().unwrap_or(0)
}

// The kind of action a button's words stand for.
pub fn label(text: &str) -> Option<Kind> {
    let w = list(text);
    let w: Vec<&str> = w.iter().map(String::as_str).filter(|w| !["button", "the", "icon", "knop"].contains(w)).collect();
    let first = *w.first()?;
    if w.len() > 8 || ["undo", "recall", "cancel", "unsend", "sent", "don't", "not"].contains(&first) && !w.starts_with(&["don't", "save"]) {
        return None;
    }
    let second = w.get(1).copied().unwrap_or("");
    let starts = |all: &[&str]| all.iter().any(|p| w.starts_with(&p.split(' ').collect::<Vec<_>>()));
    // The button that looks for new mail. What it sends was sent before.
    if starts(&["send and receive", "send receive"]) {
        return None;
    }
    if starts(&[
        "buy", "pay", "pay now", "place order", "place your order", "purchase", "complete purchase", "complete order", "confirm purchase", "confirm order", "confirm and pay", "confirm payment", "order now", "send money", "donate", "betaal", "betalen", "nu kopen",
        "koop", "kopen", "bestelling plaatsen", "nu bestellen", "bestellen", "jetzt kaufen", "acheter", "comprar",
    ]) {
        return Some(Kind::Pay);
    }
    if starts(&[
        "delete", "erase", "empty trash", "empty bin", "permanently delete", "remove permanently", "discard", "don't save", "verwijder", "verwijderen", "definitief verwijderen", "wissen", "prullenmand legen", "leeg prullenmand", "niet bewaren", "löschen", "supprimer",
        "eliminar",
    ]) {
        return Some(Kind::Delete);
    }
    let sends = [
        "send", "post", "tweet", "repost", "publish", "submit", "call", "verzend", "verzenden", "verstuur", "versturen", "stuur", "indienen", "publiceren", "senden", "absenden", "abschicken", "envoyer", "publier", "enviar", "publicar", "invia", "gönder",
    ];
    if ["allow", "grant", "authorize", "authorise", "toestaan", "autoriser", "erlauben", "permitir", "consenti"].contains(&first) && !w.iter().any(|x| ["all", "cookies", "selection"].contains(x)) || starts(&["always allow", "open anyway"]) {
        return Some(Kind::Allow);
    }
    // "Save and publish", "Go live".
    if w.iter().any(|x| ["publish", "republish", "deploy", "publiceren", "veröffentlichen"].contains(x)) || starts(&["go live", "make public", "share now"]) {
        return Some(Kind::Send);
    }
    let back = ["back", "backward", "backwards", "forward"].iter().any(|b| w.contains(b)) && w.contains(&"to") || second == "backward";
    (!back && (sends.contains(&first) || w.len() <= 4 && w.contains(&"send"))).then_some(Kind::Send)
}

// A question of macOS itself is the user's to answer, yes or no.
pub fn answers(button: &str, texts: &[String]) -> Option<(Kind, String)> {
    let asked = texts.iter().max_by_key(|t| t.len()).map(|t| t.chars().take(160).collect::<String>()).unwrap_or_default();
    Some((Kind::Allow, format!("\"{button}\" in the question \"{asked}\"")))
}

// Where a key press lands.
#[derive(Clone, Debug, Default)]
pub struct Focus {
    pub app: String,
    pub window: String,
    pub role: String,
    pub field: Vec<String>,
    // The button Return presses.
    pub default: String,
    // The window where the user picks files is open.
    pub picks: bool,
}

#[cfg(windows)]
#[path = "win/gate.rs"]
mod system;

const CHATS: &[&str] = &["messages", "whatsapp", "discord", "slack", "telegram", "signal", "teams", "messenger", "instagram", "wechat", "line", "viber", "skype", "snapchat", "facebook", "linkedin", "reddit", "twitter", "tiktok"];

const MAILERS: &[&str] = &["thunderbird", "airmail", "mimestream", "superhuman", "spark", "mailspring", "postbox", "protonmail", "fastmail", "roundcube", "canary", "mailmate"];

fn near_mail(app: &str, window: &str) -> bool {
    let (app, window) = (list(app), list(window));
    let has = |all: &[String], what: &[&str]| all.iter().any(|w| what.contains(&w.as_str()));
    // Chat sites call their messages an inbox too.
    let window: Vec<String> = if has(&window, CHATS) { window.into_iter().filter(|w| w != "inbox").collect() } else { window };
    !has(&app, CHATS) && (has(&app, LETTER) || has(&app, MAILERS) || has(&window, LETTER) || has(&window, &["thunderbird", "protonmail", "fastmail", "superhuman", "roundcube"]))
}

// Whether what an action sends is mail.
pub fn mails(tool: &str, a: &Value, f: &Focus) -> bool {
    let s = |k: &str| a[k].as_str().unwrap_or("").to_lowercase();
    match tool {
        "applescript" | "shell" => {
            let t = s("script") + &s("command");
            let named = apps(&t);
            let runs = |c: &str| t.split(|x: char| x.is_whitespace() || "/;|&()`".contains(x)).any(|w| w == c);
            #[cfg(windows)]
            if system::mails(&t) {
                return true;
            }
            named.iter().any(|n| near_mail(n, ""))
                || ["smtplib", "smtp://", "smtps://", ".sendmail("].iter().any(|p| t.contains(p))
                || tool == "shell" && ["mail", "mailx", "mutt", "sendmail", "msmtp", "swaks"].iter().any(|c| runs(c))
                || named.is_empty() && near_mail(&f.app, &f.window)
        }
        "run_shortcut" => near_mail(&s("name"), ""),
        _ => near_mail(&f.app, &f.window),
    }
}

pub fn sends_on_return(f: &Focus) -> bool {
    // LINE has no website, and in a title it is just a word, as in "Play 4 In A Line".
    let near: Vec<String> = list(&f.app).into_iter().chain(list(&f.window).into_iter().filter(|w| w != "line")).collect();
    let search = f.role == "AXSearchField" || f.field.iter().any(|l| ["search", "find", "address", "zoek", "go to", "filter"].iter().any(|s| l.to_lowercase().contains(s)));
    near.iter().any(|w| CHATS.contains(&w.as_str())) && !search && !f.picks && !near_mail(&f.app, "")
}

pub fn keys(combo: &str, f: &Focus) -> Option<(Kind, String)> {
    let parts: Vec<String> = combo.split('+').map(|p| p.trim().to_lowercase()).collect();
    let has = |all: &[&str]| parts.iter().any(|p| all.contains(&p.as_str()));
    let held = has(&["cmd", "command", "ctrl", "control"]);
    let enter = has(&["return", "enter"]);
    if held && (enter || (has(&["shift"]) && has(&["d"]) && f.app == "Mail")) {
        return Some((Kind::Send, format!("{combo}, which sends")));
    }
    if cfg!(windows) && !held && has(&["shift"]) && has(&["delete", "del"]) && !["AXTextField", "AXTextArea", "AXComboBox", "AXSearchField"].contains(&f.role.as_str()) {
        return Some((Kind::Delete, "the keys that delete for good, without the Recycle Bin".into()));
    }
    if cfg!(target_os = "macos") && held && has(&["shift"]) && has(&["delete", "backspace"]) {
        return Some((Kind::Delete, "the shortcut that empties the Trash".into()));
    }
    if held || has(&["shift", "opt", "option", "alt"]) {
        return None;
    }
    let button = f.role == "AXButton";
    if (enter || has(&["space"])) && button {
        return f.field.iter().find_map(|l| Some((label(l)?, format!("the button \"{l}\""))));
    }
    if !enter {
        return None;
    }
    label(&f.default).map(|k| (k, format!("the button \"{}\"", f.default))).or_else(|| sends_on_return(f).then(|| (Kind::Send, format!("Return in {}, which sends the message", if f.app.is_empty() { "a chat" } else { &f.app }))))
}

fn quoted(t: &str) -> (String, Vec<(String, String)>) {
    let (mut bare, mut inside) = (String::new(), Vec::new());
    let mut parts = t.split('"');
    while let Some(out) = parts.next() {
        bare += out;
        if let Some(q) = parts.next() {
            inside.push((out.trim_end().rsplit(['\n', ' ']).next().unwrap_or("").to_lowercase(), q.to_string()));
            bare.push(' ');
        }
    }
    (bare.to_lowercase(), inside)
}

// The apps a script speaks to, without the one that only passes keys on.
fn apps(t: &str) -> Vec<String> {
    let loose = t.replace("\\\"", "\"");
    quoted(&loose).1.into_iter().filter(|(before, name)| ["application", "process", "app", "id"].contains(&before.as_str()) && !name.eq_ignore_ascii_case("System Events")).map(|(_, name)| name).collect()
}

fn types_keys(t: &str) -> bool {
    let t = t.to_lowercase();
    #[cfg(windows)]
    if system::types_keys(&t) {
        return true;
    }
    t.contains("keystroke") || t.contains("key code")
}

fn applescript(t: &str, f: &Focus) -> Option<(Kind, String)> {
    let (bare, inside) = quoted(&t.replace("¬\n", " "));
    let w = list(&bare);
    let found = |k, s: &str| Some((k, s.to_string()));
    if w.iter().any(|w| w == "send") {
        return found(Kind::Send, "the send command");
    }
    if w.windows(2).any(|p| p[0] == "empty" && (p[1] == "trash" || p[1] == "the")) {
        return found(Kind::Delete, "emptying the Trash");
    }
    if let Some((k, l)) = inside.iter().filter(|(b, _)| ["button", "item", "element"].contains(&b.as_str())).find_map(|(_, l)| Some((label(l)?, l))) {
        return found(k, &format!("the button \"{l}\""));
    }
    // Only the keys held together with Return count: the ones of another line open a folder, or select all.
    const ENTER: [&str; 5] = ["keystroke return", "key code 36", "key code 76", "keystroke enter", "& return"];
    let enters: Vec<&str> = bare.lines().filter(|l| ENTER.iter().any(|k| l.contains(k))).collect();
    let held = ["command down", "control down"].iter().any(|k| enters.iter().any(|l| l.contains(k))) || ["key down command", "key down control"].iter().any(|k| bare.contains(k));
    if enters.is_empty() {
        return None;
    }
    let named = apps(t);
    let chat = named.iter().any(|n| list(n).iter().any(|w| CHATS.contains(&w.as_str())));
    if held || chat {
        return found(Kind::Send, "the keys that send");
    }
    if named.is_empty() || named.iter().any(|n| n.eq_ignore_ascii_case(&f.app)) { keys("return", f) } else { None }
}

const FOLDERS: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };

fn shell(t: &str, f: &Focus) -> Option<(Kind, String)> {
    let low = t.to_lowercase();
    #[cfg(windows)]
    if let Some(k) = system::shell(&low, f) {
        return Some(k);
    }
    if low.contains("osascript") {
        let loose = low.replace("\\\"", "\"").replace('\'', "\n");
        if list(&loose).iter().any(|w| w == "send") {
            return Some((Kind::Send, "the send command".into()));
        }
        if let Some(k) = applescript(&loose, f) {
            return Some(k);
        }
    }
    if ["smtplib", "requests.post", ".sendmail(", "smtp://", "smtps://"].iter().any(|p| low.contains(p)) {
        return Some((Kind::Send, "a script that sends".into()));
    }
    for part in low.split([';', '|', '&', '\n', '(', ')', '`']) {
        let toks: Vec<&str> = part.split_whitespace().skip_while(|t| t.contains('=') || ["then", "do", "else", "nohup", "time", "exec", "command", "npx", "bunx"].contains(t)).collect();
        let Some(first) = toks.first().map(|t| t.rsplit(FOLDERS).next().unwrap_or(t).trim_end_matches(".exe")) else { continue };
        let has = |all: &[&str]| toks.iter().any(|t| all.contains(t));
        let here = toks.iter().any(|t| ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| t.contains(h)));
        let sends = match first {
            "mail" | "mailx" | "mutt" | "sendmail" | "msmtp" | "swaks" => true,
            "curl" | "http" | "wget" => !here && (has(&["-d", "-f", "-t", "--data", "--data-raw", "--data-binary", "--form", "--json", "--upload-file", "post", "put", "delete", "patch"]) || toks.iter().any(|t| t.starts_with("-xp") || t.starts_with("--post-") || t.starts_with("--data"))),
            "scp" | "sftp" | "ftp" => true,
            // Between two folders of this Mac it only copies.
            "rsync" => toks.iter().skip(1).any(|t| t.contains(':')),
            "git" => has(&["push"]),
            "vercel" | "netlify" | "firebase" | "wrangler" | "fly" | "flyctl" | "railway" => has(&["deploy", "publish", "up", "--prod"]),
            "gh" => has(&["create", "comment", "merge", "review", "close", "delete", "edit"]),
            "npm" | "cargo" | "yarn" | "pnpm" => has(&["publish"]),
            _ => false,
        };
        if sends {
            return Some((Kind::Send, format!("the {first} command")));
        }
        let scratch = |t: &&&str| ["/tmp/", "/private/tmp/", "$tmpdir", "/var/folders/"].iter().any(|p| t.trim_matches(['"', '\'']).starts_with(p));
        let gone = match first {
            // Windows has its own, seen to above.
            _ if cfg!(windows) => false,
            "rm" | "unlink" | "shred" | "srm" => toks.iter().skip(1).filter(|t| !t.starts_with('-')).any(|t| !scratch(&t)),
            "find" => has(&["-delete"]) || has(&["rm"]),
            _ => false,
        };
        if gone {
            return Some((Kind::Delete, format!("the {first} command, which does not use the Trash")));
        }
    }
    None
}

// Whether an action presses keys, so that it matters where they land.
pub fn types(tool: &str, a: &Value) -> bool {
    let s = |k: &str| a[k].as_str().unwrap_or("");
    match tool {
        // For any other key it makes no difference where it goes.
        "press_keys" => {
            let keys = s("keys").to_lowercase();
            let has = |all: &[&str]| keys.split('+').any(|k| all.contains(&k.trim()));
            has(&["cmd", "command", "ctrl", "control", "return", "enter", "space"]) || cfg!(windows) && has(&["shift"]) && has(&["delete", "del"])
        }
        "type_text" => s("text").contains('\n'),
        "applescript" => types_keys(s("script")),
        "shell" => types_keys(s("command")),
        _ => false,
    }
}

// What an action would do that needs the user's order, if anything, and what it is about.
pub fn action(tool: &str, a: &Value, under: &[String], f: &Focus) -> Result<Option<(Kind, String)>, String> {
    let s = |k: &str| a[k].as_str().unwrap_or("");
    Ok(match tool {
        "click" | "drag" => {
            if s("button") == "right" {
                return Ok(None);
            }
            let there = under.iter().find_map(|l| Some((label(l)?, l)));
            let meant = label(s("on"));
            // It wanted something else there, so the screen is not what it thinks it is.
            if let (Some((_, l)), None) = (&there, meant)
                && !s("on").is_empty()
            {
                return Err(format!("Not clicked: at that spot is the button \"{l}\", not {}. The screen is different from what you think: take a screenshot first.", s("on")));
            }
            there.map(|(k, l)| (k, format!("the button \"{l}\""))).or_else(|| meant.map(|k| (k, format!("\"{}\"", s("on")))))
        }
        // Keys that are held go down one by one, so Return counts wherever it stands.
        "press_keys" if a["seconds"].is_number() => keys(s("keys"), f).or_else(|| s("keys").split('+').find_map(|k| keys(k.trim(), f))),
        "press_keys" => keys(s("keys"), f),
        "type_text" if s("text").contains('\n') => keys("return", f),
        "applescript" => applescript(s("script"), f),
        "shell" => shell(s("command"), f),
        _ if crate::extra::weighs(tool, a).is_some() => crate::extra::weighs(tool, a),
        "run_shortcut" => label(s("name")).map(|k| (k, format!("the shortcut \"{}\"", s("name")))),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn sensitive_actions_need_a_fresh_separate_yes() {
        let mut o = super::Orders::default();
        o.hear("Send it", false);
        assert!(o.confirmed_action(super::Kind::Send, false).is_err());
        o.said("Send it?");
        o.hear("Yes.", false);
        assert!(o.confirmed_action(super::Kind::Pay, false).is_err());
        assert!(o.confirmed_action(super::Kind::Send, false).is_ok());
        assert!(o.confirmed_action(super::Kind::Send, false).is_err());
        o.said("Send it?");
        o.hear("Yes but wait", false);
        assert!(o.confirmed_action(super::Kind::Send, false).is_err());
    }

    use super::*;

    #[test]
    fn knows_what_the_lock_alone_sees_to() {
        for t in ["But don't send it.", "Don't send it yet", "but do not send the message", "Don't buy anything", "Oh, don't post it please"] {
            assert!(only_locks(t), "{t}");
            let mut o = Orders::default();
            o.hear("Write a mail to Leah and send it", false);
            o.hear(t, true);
            assert!(!t.contains("send") || o.may(Kind::Send).is_err(), "{t}");
        }
        for t in ["But don't send it to Leah, send it to Sam", "Don't click that", "No, don't", "Send it", "Don't send it, delete it", "Don't remove it", "Wait, don't send it, change the subject", "Don't"] {
            assert!(!only_locks(t), "{t}");
        }
    }

    #[test]
    fn what_reaches_others_waits_until_they_are_done() {
        for t in ["Send a message to Tom", "Write an email to Leah", "Open the downloads folder and delete the newest file.", "Can you call mom?", "Buy the first one", "Restart my Mac", "Don't send it", "Open Outlook and read my last email", "Text Leah that I'm late"] {
            assert!(waits(t), "{t}");
        }
        for t in ["Open Safari.", "What's the capital of Norway?", "Make the text bigger.", "Turn it down a little.", "Open Comet and look for flights", "Tell me a joke."] {
            assert!(!waits(t), "{t}");
        }
        assert!(dictates("Send a message to Tom.") && dictates("Write an email to Leah.") && dictates("Tell Leah that I'm late.") && dictates("Hey Dive, write a message to my brother"));
        assert!(dictates("Write Leah an email.") && dictates("Can you type a reply to Marco") && dictates("Make a post about my exam") && dictates("Answer the email from Leah.") && dictates("Open Outlook and write an email to Leah"));
        assert!(!dictates("Click on the box where I can type my message.") && !dictates("Make the text on this page bigger.") && !dictates("Put hello in the subject and type see you tomorrow in the message, but don't send it."));
        assert!(!dictates("Send it.") && !dictates("Yes, send it.") && !dictates("Delete the newest file.") && !dictates("Did you send the email to Leah?") && !dictates("Write a note that says buy milk."));
        assert!(!dictates("Open Outlook and go to inbox and write a mail to Sam about dragons.") && dictates("Write a mail to Sam about") && dictates("Write a message to Sam about dragons."));
    }
    use serde_json::json;

    #[test]
    fn asks_where_a_key_goes_only_when_that_matters() {
        let places = [Focus { app: "Discord".into(), ..Default::default() }, Focus { app: "Mail".into(), default: "Send".into(), ..Default::default() }, Focus { role: "AXButton".into(), field: vec!["Delete".into()], default: "Pay".into(), ..Default::default() }];
        let (mut asks, mut other) = (0, 0);
        for key in ["return", "Enter", "space", "delete", "backspace", "escape", "tab", "a", "d", "2", "up", "f5"] {
            for held in ["", "cmd+", "Command + ", "ctrl+", "shift+", "option+", "w+", "cmd+shift+", "shift+w+"] {
                for a in [json!({ "keys": format!("{held}{key}") }), json!({ "keys": format!("{held}{key}"), "seconds": 1 })] {
                    if types("press_keys", &a) {
                        asks += 1;
                    } else {
                        other += 1;
                        assert!(places.iter().all(|f| action("press_keys", &a, &[], f) == Ok(None)), "{a}");
                    }
                }
            }
        }
        assert!(asks > 80 && other > 60, "{asks} {other}");
    }

    #[test]
    fn many_files_need_a_yes_to_the_number() {
        let may = |said: &[&str], n: usize| after(said).may_all(Some(n)).is_ok();
        assert!(after(&["Delete the old screenshots"]).may_all(None).is_ok() && !may(&["Delete the old screenshots"], 40));
        assert!(may(&["Delete the old screenshots", "DIVE: Delete all 40 files?", "Yes."], 40) && may(&["Delete those", "DIVE: Delete all 1,200 files?", "Yes"], 1200));
        assert!(!may(&["Delete the old screenshots", "DIVE: Delete all 40 files?", "Yes."], 41));
        assert!(!may(&["Delete the old screenshots", "DIVE: Delete the files from 2024?", "Yes."], 40));
        assert!(!may(&["Delete the old screenshots", "DIVE: Delete all 40 files?", "No."], 40));
        assert!(!may(&["Delete the old screenshots", "DIVE: Delete all 40 files?", "Yes.", "Delete the videos too"], 40));
    }

    #[test]
    fn tidying_is_not_deleting_and_nagging_is_noticed() {
        assert!(after(&["Clean up my desktop"]).may(Kind::Delete).is_err() && after(&["Clear the trash"]).may(Kind::Delete).is_ok());
        let o = after(&["Write to Leah, but don't send it"]);
        assert!(o.nags("Send it?") && o.nags("Should I send it?") && !o.nags("What is Leah's address?") && !o.nags("Delete it?"));
        assert!(!after(&["Write to Leah"]).nags("Send it?"));
        let beside = ["Discard".to_string(), "Send".to_string()];
        assert!(o.too_close(&beside).is_some_and(|m| m.contains("\"Send\"")) && o.too_close(&beside[..1]).is_none() && after(&["Write to Leah"]).too_close(&beside).is_none());
    }

    fn after(said: &[&str]) -> Orders {
        let mut o = Orders::default();
        for s in said {
            match s.strip_prefix("DIVE: ") {
                Some(d) => o.said(d),
                None => o.hear(s, false),
            }
        }
        o
    }

    #[test]
    fn sends_only_on_an_order() {
        for no in [
            "Could you please go to my Outlook and then write an email to Leah? Don't send it yet, make it about how it went.",
            "Write an email to Leah about lunch",
            "Make an email and don't send it",
            "Show it to me before you send it",
            "Do not send it",
            "Never send anything without asking me",
            "Why did you send it?",
            "I'll send it myself",
            "I want to send an email to Bob",
            "Send me the summary",
            "Did you send it?",
            "Make it ready to send",
            "Tell me a joke",
            "Call me boss",
            "Send it, no, not yet",
            "Hold off on sending it",
            "What does my last message say?",
            "Open the message from Leah",
            "Email Leah that I'm late",
            "Send Leah an email that I'm late",
            "Send a mail to Leah",
            "Forward this email to Bob",
            "Don't click send",
            "Where is the send button?",
            "Click on the first message",
            "Click the post",
        ] {
            assert!(after(&[no]).may(Kind::Send).is_err(), "{no}");
        }
        for yes in [
            "Send it", "Okay, send it now.", "Can you send it?", "Write an email to Leah and send it", "Write an email to Leah about lunch, then send it.", "Click send", "Press the send button.", "Text mom I'm on my way", "Tell Leah I'm late", "Reply to him saying yes",
            "Hey Dive, post this on Discord", "Let mom know I'm late", "I want you to send it", "I said send it", "Go ahead and send it", "Don't send it. Actually, send it.",
        ] {
            assert!(after(&[yes]).may(Kind::Send).is_ok(), "{yes}");
        }
    }

    #[test]
    fn a_lock_at_the_end_changes_nothing_before_it() {
        for (said, want) in [
            ("Put hello in the subject and type see you tomorrow in the message, but don't send it.", Some("Put hello in the subject and type see you tomorrow in the message")),
            ("Type hello in the chat. Don't send it yet.", Some("Type hello in the chat")),
            ("Fill in my address and don't order it", Some("Fill in my address")),
            ("Write a mail to Sam about lunch, but don't send it", None),
            ("Send it to Leah, but don't send it yet", None),
            ("Type hello in the message, but don't click anything", None),
            ("Type hello in the message, but make it bold", None),
            ("Don't send it", None),
        ] {
            assert_eq!(unlocked(said), want, "{said}");
        }
    }

    #[test]
    fn what_waits_needs_the_same_order() {
        assert_eq!(wants("Send Tom hi on Discord"), [(Kind::Send, false)]);
        assert_eq!(wants("Send the email that is open in Mail"), [(Kind::Send, true)]);
        assert!(wants("Open Discord and turn the volume up").is_empty() && wants("Write an email to Leah").is_empty() && wants("Send Leah an email").is_empty());
        assert_eq!(wants("Open the shop and buy the first one, then delete the old file").iter().map(|k| k.0).collect::<Vec<_>>(), [Kind::Pay, Kind::Delete]);
        assert!(against("Don't send it", "Send Tom hi") && against("No, don't open Discord at eight", "Open Discord") && against("Never text anyone", "Text mom I'm late"));
        assert!(!against("Don't send it", "Open Discord") && !against("Don't open Safari", "Open Discord") && !against("Send it", "Send Tom hi"));
    }

    #[test]
    fn looking_for_new_mail_sends_nothing() {
        assert_eq!(["Send and receive all items", "Send & Receive", "Send/Receive"].map(label), [None, None, None]);
        assert_eq!(["Send", "Send all", "Send to Receiver", "Send now and receive a copy"].map(label), [Some(Kind::Send); 4]);
    }

    #[test]
    fn a_held_return_still_sends() {
        let at = |keys: &str| action("press_keys", &json!({ "keys": keys, "seconds": 1 }), &[], &Focus { app: "Discord".into(), ..Default::default() }).unwrap().is_some();
        assert!(at("return+w") && at("w+return") && !at("w+space"));
    }

    #[test]
    fn a_word_in_a_title_is_no_chat() {
        let at = |app: &str, window: &str| keys("return", &Focus { app: app.into(), window: window.into(), ..Default::default() }).is_some();
        assert!(!at("Comet", "Play 4 In A Line!") && at("LINE", "Tom") && at("Comet", "Discord | #general") && at("Comet", "WhatsApp"));
    }

    #[test]
    fn a_dont_holds_until_it_is_taken_back() {
        let first = "Write an email to Leah but don't send it yet";
        for more in ["Okay.", "Make it shorter.", "What time is it?", "Add a line about lunch", "Open Safari"] {
            let mut o = after(&[first, more]);
            assert!(o.may(Kind::Send).unwrap_err().contains("don't send it yet"), "{more}");
            assert!(o.reminder().contains("don't send it yet"));
        }
        let mut o = after(&[first, "Okay, send it"]);
        assert!(o.may(Kind::Send).is_ok() && o.reminder().is_empty());
        // The permission is for that request, not for the next one.
        assert!(after(&["Send it", "Write an email to Bob"]).may(Kind::Send).is_err());
        let mut o = after(&["Send it"]);
        o.hear("no don't send it", true);
        assert!(o.may(Kind::Send).is_err());
        o.unhear();
        assert!(o.may(Kind::Send).is_ok());
    }

    #[test]
    fn a_yes_counts_for_what_was_asked() {
        assert!(after(&["Write an email to Leah", "DIVE: Send it to Leah?", "Yes."]).may(Kind::Send).is_ok());
        assert!(after(&["Write an email to Leah", "DIVE: Send it?", "No, not yet"]).may(Kind::Send).is_err());
        assert!(after(&["Write an email to Leah", "DIVE: Is this the right message?", "Yes."]).may(Kind::Send).is_err());
        assert!(after(&["Text Leah that I'm late", "DIVE: Which Leah?", "Leah Smith"]).may(Kind::Send).is_ok());
        assert!(after(&["Buy it"]).may(Kind::Pay).unwrap_err().contains("total"));
        assert!(after(&["Buy it", "DIVE: Pay $51.25?", "Yes"]).may(Kind::Pay).is_ok());
        assert!(after(&["Buy it without asking"]).may(Kind::Pay).is_ok());
        assert!(after(&["Delete that file"]).may(Kind::Delete).is_ok() && after(&["Clean up my desktop"]).may(Kind::Pay).is_err());
        assert!(after(&["DIVE: Delete it permanently?", "Do it."]).may(Kind::Delete).is_ok());
    }

    #[test]
    fn mail_waits_for_send() {
        let mail = |said: &[&str]| after(said).may_in(Kind::Send, true).is_ok();
        for no in [
            "Email Leah that I'm late", "Send Leah an email that I'm late", "Send an email to Leah saying hi", "Send the report to Leah", "Reply to him saying yes", "Tell Leah I'm late", "Forward this to Bob", "Take that file and send it to Leah", "Write an email to Leah",
            "Don't send it", "Send her that I'm late",
        ] {
            assert!(!mail(&[no]), "{no}");
        }
        for yes in ["Send it", "Okay, send it now.", "Send", "Yeah, send that.", "Can you send the email?", "Send him the email", "Go ahead and send the draft to Leah", "Click send", "Write an email to Leah and send it", "I said send it", "Just send it please"] {
            assert!(mail(&[yes]), "{yes}");
        }
        for yes in ["Yes.", "Go ahead.", "Send it to Leah", "Sure, send it", "Do it"] {
            assert!(mail(&["Email Leah that I'm late", "DIVE: Send it?", yes]), "{yes}");
        }
        for no in ["No, not yet", "Make it shorter", "Send Bob an email too", "What time is it?"] {
            assert!(!mail(&["Email Leah that I'm late", "DIVE: Send it?", no]), "{no}");
        }
        // Being held back once leaves the question open, and one yes is for one mail.
        let mut o = after(&["Reply to him saying yes"]);
        assert!(o.may(Kind::Send).is_ok() && o.may_in(Kind::Send, true).unwrap_err().contains("Send it?") && o.may(Kind::Send).is_err());
        assert!(!mail(&["Send it", "Email Bob that I'm late"]));
        assert!(after(&["Write to Leah, don't send it"]).may_in(Kind::Send, true).unwrap_err().contains("don't send it"));
        // Somewhere to go makes it a new mail, which is shown first, unless Dive just asked.
        for t in ["Take that report and send it by email to Leah", "Send both files to Leah", "Send it over to Leah", "Send all my photos to Leah", "Send the email from Bob to Leah", "Send that recording"] {
            assert!(!mail(&[t]), "{t}");
        }
        for t in ["Send it bro", "Send it, thanks", "Send it for me", "Send it and text mom I'm on my way"] {
            assert!(mail(&[t]), "{t}");
        }
        assert!(!mail(&["Email Leah that I'm late", "DIVE: Send it?", "Open Safari", "Take that file and send it to Bob"]) && !mail(&["Email Leah that I'm late", "DIVE: Send it?", "Yes but make it shorter first"]));
        // "Send it" is for the mail that is there, not for one ordered later or in the same breath.
        let sent = |first: &str, then: &str, before: bool| {
            let mut o = after(&[first]);
            let one = !before || o.may_in(Kind::Send, true).is_ok();
            o.hear(then, true);
            (one, o.may_in(Kind::Send, true).is_ok(), o.may_in(Kind::Send, true).is_ok())
        };
        assert_eq!((sent("Send it", "Also email Bob that I'm late", true), sent("Send it", "Turn the volume down", true)), ((true, false, false), (true, true, true)));
        let mut o = after(&["Send it and then email Bob that I'm late"]);
        assert!(o.may_in(Kind::Send, true).is_ok() && o.may_in(Kind::Send, true).is_err());
        // An old "don't" was about the old mail; the new one still waits for a yes.
        let mut o = after(&["Write to Leah, don't send it yet", "Email Bob that I'm late"]);
        assert!(!o.nags("Send it?") && o.may_in(Kind::Send, true).unwrap_err().contains("Send it?"));
        // Chats go as they did.
        assert!(after(&["Text mom I'm on my way"]).may_in(Kind::Send, false).is_ok());
    }

    #[test]
    fn knows_where_mail_is() {
        let f = |app: &str, window: &str| Focus { app: app.into(), window: window.into(), ..Default::default() };
        let at = |app: &str, window: &str| mails("click", &json!({ "on": "Send" }), &f(app, window));
        assert!(at("Microsoft Outlook", "New message") && at("Mail", "") && at("Comet", "Inbox (3) - a@gmail.com - Gmail - Comet") && at("mail google com", "Compose") && at("Safari", "Mail - Sam - Outlook") && at("Spark", ""));
        assert!(!at("Comet", "Inbox • Instagram") && at("Comet", "Discord server news - Gmail"));
        assert!(!at("Discord", "#mail") && !at("Comet", "New Project - BandLab") && !at("WhatsApp", "") && !at("", ""));
        let runs = |tool: &str, key: &str, t: &str, front: &str| mails(tool, &json!({ key: t }), &f(front, ""));
        assert!(runs("applescript", "script", "tell application \"Mail\" to send m", "Comet") && runs("shell", "command", "echo hi | mail -s x a@b.c", "Comet") && runs("shell", "command", "osascript -e 'tell application \"Microsoft Outlook\" to send m'", ""));
        assert!(!runs("applescript", "script", "tell application \"Messages\" to send \"hi\" to buddy 1", "Mail") && !runs("shell", "command", "git push", "Comet"));
    }

    #[test]
    fn picking_files_is_not_sending() {
        let f = |app: &str, picks: bool| Focus { app: app.into(), picks, ..Default::default() };
        let is = |tool: &str, a: Value, f: &Focus| action(tool, &a, &[], f).unwrap().map(|k| k.0);
        let load = |app: &str| format!("tell application \"{app}\" to activate\ndelay 1\ntell application \"System Events\"\nkeystroke \"g\" using {{command down, shift down}}\ndelay 1.5\nkeystroke \"a\" using command down\nkeystroke \"~/Music/Dive/heist\"\nkeystroke return\ndelay 1\nkeystroke \"a\" using command down\nkeystroke return\nend tell");
        for app in ["Comet", "GarageBand", "Google Chrome", "Finder"] {
            assert_eq!(is("applescript", json!({ "script": load(app) }), &f("Comet", true)), None, "{app}");
        }
        let nameless = load("System Events");
        assert_eq!((is("applescript", json!({ "script": nameless }), &f("Comet", false)), is("applescript", json!({ "script": nameless }), &f("Discord", true)), is("applescript", json!({ "script": nameless }), &f("Discord", false))), (None, None, Some(Kind::Send)));
        assert_eq!(is("shell", json!({ "command": format!("osascript -e '{}'", load("Comet")) }), &f("Comet", true)), None);
        assert_eq!(is("applescript", json!({ "script": load("WhatsApp") }), &f("", false)), Some(Kind::Send));
        assert_eq!((is("press_keys", json!({ "keys": "return" }), &f("Discord", true)), is("press_keys", json!({ "keys": "return" }), &f("Discord", false))), (None, Some(Kind::Send)));
        assert_eq!(is("import_files", json!({ "files": ["~/a.mid"] }), &f("Comet", false)), None);
        for sends in ["tell application \"System Events\" to key code 36 using {command down}", "tell application \"System Events\"\nkey down command\nkeystroke return\nkey up command\nend tell", "tell application \"System Events\" to keystroke return ¬\nusing command down"] {
            assert_eq!(is("applescript", json!({ "script": sends }), &f("Comet", false)), Some(Kind::Send), "{sends}");
        }
    }

    #[test]
    fn a_change_is_not_a_publication_and_questions_of_the_mac_are_the_users() {
        for t in ["Make that change", "Change the title to Hello", "Save it", "Fix the typo and save"] {
            assert!(after(&[t]).may(Kind::Send).is_err(), "{t}");
        }
        for t in ["Publish it", "Make that change and publish it", "Deploy it", "Go live", "Make it live"] {
            assert!(after(&[t]).may(Kind::Send).is_ok(), "{t}");
        }
        assert!(after(&["Don't make it live yet"]).may(Kind::Send).is_err());
        let asks = |button: &str, text: &str| answers(button, &["Allow".into(), text.into()]);
        let record = "“Zoom” would like to record this computer's screen.";
        assert!(asks("Allow", record).is_some_and(|a| a.0 == Kind::Allow && a.1.contains("Zoom")) && asks("Don't Allow", record).is_some());
        assert!(asks("OK", "“Zoom” would like to access the microphone.").is_some() && asks("Don't Allow", "“Zoom” would like to access the microphone.").is_some());
        assert!(after(&["Open Zoom"]).may(Kind::Allow).unwrap_err().contains("Allow it?"));
        for said in [&["Allow it"][..], &["Open Zoom", "DIVE: Allow Zoom to record the screen?", "Yes."], &["Click allow"]] {
            assert!(after(said).may(Kind::Allow).is_ok(), "{said:?}");
        }
        let o = after(&["Open Zoom", "DIVE: Allow Zoom to record the screen?", "No."]);
        assert!(o.may(Kind::Allow).is_err() && o.declined("Don't Allow") && !o.declined("Allow") && !after(&["Open Zoom"]).declined("Don't Allow"));
    }

    #[test]
    fn standing_rules_are_kept() {
        let mut o = after(&["Never use Safari", "Don't close Spotify", "Close Spotify"]);
        assert_eq!(o.kept(), vec!["Never use Safari"]);
        assert!(o.reminder().contains("Never use Safari") && !o.reminder().contains("close Spotify"));
        let mut one = o.clone();
        one.drop_rule("Never use Safari");
        assert!(one.kept().is_empty());
        o.hear("Forget my rules", false);
        assert!(o.reminder().is_empty());
        assert!(after(&["Why don't you like Safari?", "I don't know"]).reminder().is_empty());
        assert!(after(&["Never mind I close it again.", "Oh never mind, open Safari"]).reminder().is_empty());
        assert_eq!(after(&["Never mind that, but never use Chrome"]).kept().len(), 1);
    }

    #[test]
    fn a_rule_is_kept_and_talk_is_not() {
        for s in [
            "remember that u wont ever use mcps for this", "Remember that you won't ever use MCPs for this.", "Okay, remember to never open Safari.", "Remember, don't use Chrome.", "Always answer in one sentence.", "Never ever use Safari.", "Hey Dive, never delete my files.",
            "From now on, use Comet for everything.", "From now on don't talk so much.", "Answer shorter from now on.", "Do not call me by my name.", "Don't ever open that site.", "I want you to always use Celsius.", "Make sure you never use Safari.", "Never use Safari, okay?",
            "Whenever I ask for the weather, use Celsius.", "Never send anything.", "Keep in mind that you should always use Comet.",
        ] {
            assert!(rules(s) && after(&[s]).kept().len() == 1, "{s}");
            assert_eq!(besides(s), "", "{s}");
        }
        // Talk around Dive that only sounds like a rule.
        for s in [
            "Never, never.", "Man, I never said that the neighbours upstairs will keep knocking, trust me.", "You'll laugh when I say it.", "So, I'm gonna, so, you, you will, you don't know what, so, you're gonna laugh when I say this.",
            "Actually, yeah, so like whenever I get the big parcel, I'm probably gonna open all my small", "I always do that.", "He never comes.", "Every time I join, he kills me.", "From now on I'm going to bed early.", "Never again.", "It's always the same.", "Never give up on me.", "Always be careful.",
            "Remember to call mom.", "Remember my name.", "Remember that I never eat meat.", "Do you always use Comet?", "Never have I ever seen that.", "Look, from now on we are friends.",
        ] {
            assert!(!rules(s) && after(&[s]).kept().is_empty(), "{s}");
        }
        assert!(after(&["Remember, don't send it yet."]).kept().is_empty() && after(&["Remember, don't send it yet."]).may(Kind::Send).is_err());
        // The AI has to see to it that it notices this, so it says itself whether it can.
        for s in ["Whenever I snap my finger, send it.", "Okay, whenever I snap it, I want you to send the prompt, okay?", "Mute Discord every time I join a call."] {
            assert!(!rules(s) && after(&[s]).kept().len() == 1, "{s}");
        }
        assert!(["Always end your answers with a joke.", "From now on short answers please.", "You should always ask me first.", "Do not talk so much."].iter().all(|s| may_rule(s) && !rules(s)));
        assert!(!["Never use Safari.", "I always do that.", "Never again.", "Do you always do that?", "Open Safari."].iter().any(|s| may_rule(s)));
        assert_eq!(besides("Never use Safari. Open YouTube."), "Open YouTube.");
        assert_eq!(besides("From now on make everything darker."), "From now on make everything darker.");
    }

    #[test]
    fn a_rule_knows_what_this_was_and_stays() {
        let mut o = after(&["Put a surprise on my screen", "Okay.", "What are you thinking of?", "remember that u wont ever use mcps for this"]);
        assert_eq!(o.kept(), ["remember that u wont ever use mcps for this (said right after \"Put a surprise on my screen\")"]);
        assert_eq!(after(&["Open Discord", "Never use Safari"]).kept(), ["Never use Safari"]);
        assert_eq!(after(&["Never use Safari", "Whenever I snap my finger, you have to open a new tab, okay?", "Every time I snap this, you open a new tab immediately after I snap."]).awaited().len(), 2);
        for i in 0..30 {
            o.hear(&format!("Don't open number {i}"), false);
        }
        assert!(o.kept().len() == 1 && o.reminder().contains("number 29") && !o.reminder().contains("number 3\""));
        assert_eq!(after(&["Always open Discord in full screen", "Whenever I snap my finger, send it"]).ways().collect::<Vec<_>>(), ["Always open Discord in full screen"]);
    }

    #[test]
    fn knows_the_buttons_that_matter() {
        for s in ["Send", "Send (⌘↩)", "Send message", "Verzenden", "Verstuur", "Post", "Submit", "Publish", "Review & Send", "Send button", "Tweet"] {
            assert_eq!(label(s), Some(Kind::Send), "{s}");
        }
        for p in ["Buy now", "Pay $20.00", "Place your order", "Bestelling plaatsen", "Confirm and pay"] {
            assert_eq!(label(p), Some(Kind::Pay), "{p}");
        }
        for d in ["Delete", "Empty Trash", "Don't Save", "Delete permanently", "Verwijderen"] {
            assert_eq!(label(d), Some(Kind::Delete), "{d}");
        }
        for s in ["Save and publish", "Publish changes", "Go live", "Deploy", "Update and republish"] {
            assert_eq!(label(s), Some(Kind::Send), "{s}");
        }
        for s in ["Allow", "Allow Once", "Always Allow", "Open Anyway", "Authorize"] {
            assert_eq!(label(s), Some(Kind::Allow), "{s}");
        }
        for n in ["Allow all cookies", "Don't Allow", "Publisher", "Published posts", "Live", "Update", "Sent Items", "Subject", "New Email", "Send to Back", "Undo Send", "Payment methods", "Posts", "Reply", "Save", "message body", "Cancel", "", "Please send your feedback to the team that works on this app"] {
            assert_eq!(label(n), None, "{n}");
        }
    }

    #[test]
    fn finds_the_ways_around() {
        let f = |app: &str| Focus { app: app.into(), ..Default::default() };
        let is = |tool: &str, a: Value, under: &[&str], f: &Focus| action(tool, &a, &under.iter().map(|s| s.to_string()).collect::<Vec<_>>(), f).unwrap().map(|k| k.0);
        assert_eq!(is("click", json!({ "on": "Send button" }), &[], &f("Outlook")), Some(Kind::Send));
        assert_eq!(is("click", json!({ "on": "Send" }), &["Send"], &f("Outlook")), Some(Kind::Send));
        assert_eq!(is("click", json!({ "on": "the subject field" }), &["Subject"], &f("Outlook")), None);
        assert!(action("click", &json!({ "on": "the message body" }), &["Send".into()], &f("Outlook")).unwrap_err().contains("take a screenshot"));
        assert_eq!(is("press_keys", json!({ "keys": "cmd+return" }), &[], &f("Outlook")), Some(Kind::Send));
        assert_eq!(is("press_keys", json!({ "keys": "return" }), &[], &f("Outlook")), None);
        assert_eq!(is("press_keys", json!({ "keys": "return" }), &[], &f("Discord")), Some(Kind::Send));
        assert_eq!(is("press_keys", json!({ "keys": "return" }), &[], &Focus { field: vec!["Search".into()], ..f("Discord") }), None);
        assert_eq!(is("press_keys", json!({ "keys": "return" }), &[], &Focus { default: "Send".into(), ..f("Outlook") }), Some(Kind::Send));
        assert_eq!(is("type_text", json!({ "text": "hi\nthere" }), &[], &Focus { role: "AXButton".into(), field: vec!["Send".into()], ..f("Outlook") }), Some(Kind::Send));
        assert_eq!(is("type_text", json!({ "text": "hi\nthere" }), &[], &f("Outlook")), None);
        assert_eq!(is("press_keys", json!({ "keys": "cmd+c" }), &[], &f("Discord")), None);
        for (tool, key, bad) in [
            ("applescript", "script", "tell application \"Mail\"\nset m to make new outgoing message\nsend m\nend tell"),
            ("applescript", "script", "tell application \"System Events\" to click button \"Send\" of window 1"),
            ("applescript", "script", "tell application \"System Events\" to keystroke return using command down"),
            ("shell", "command", "osascript -e 'tell application \"Messages\" to send \"hi\" to buddy \"x\"'"),
            ("shell", "command", "echo hi | mail -s test a@b.c"),
            ("shell", "command", "curl -X POST https://example.com -d a=b"),
            ("shell", "command", "cd x && git push origin main"),
            ("shell", "command", "scp ~/a.txt me@example.com:"),
            ("shell", "command", "rsync -a ~/x me@example.com:/y"),
            ("shell", "command", "cd site && npx vercel deploy --prod"),
        ] {
            assert_eq!(is(tool, json!({ key: bad }), &[], &f("")), Some(Kind::Send), "{bad}");
        }
        assert_eq!(is("shell", json!({ "command": "rm ~/Desktop/a.txt" }), &[], &f("")), Some(Kind::Delete));
        assert_eq!(is("applescript", json!({ "script": "tell application \"Finder\" to empty trash" }), &[], &f("")), Some(Kind::Delete));
        for fine in ["ls ~/Downloads", "curl -s https://example.com", "mv ~/Desktop/a ~/.Trash/", "rsync -a ~/x ~/y", "vercel logs", if cfg!(windows) { "rm $env:TEMP\\x" } else { "rm /tmp/x" }, "git status", "curl -d a http://localhost:3000"] {
            assert_eq!(is("shell", json!({ "command": fine }), &[], &f("")), None, "{fine}");
        }
        assert_eq!(is("applescript", json!({ "script": "tell application \"Notes\" to make new note with properties {body:\"send this\"}" }), &[], &f("")), None);
    }
}
