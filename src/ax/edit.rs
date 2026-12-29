// What stands in the document in front: finding words in it, sliders, and the whole text of a web page.
use super::*;

#[repr(C)]
struct Range {
    at: isize,
    long: isize,
}

const RANGE: u32 = 4;
const FLOAT: isize = 13;
const FIELDS: [&str; 3] = ["AXTextArea", "AXTextField", "AXComboBox"];

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringGetLength(s: Cf) -> isize;
    fn CFStringGetMaximumSizeForEncoding(len: isize, encoding: u32) -> isize;
    fn CFNumberCreate(alloc: Cf, kind: isize, value: *const c_void) -> Cf;
}

// As long as it is, where the other questions only take a short text.
fn long(v: &El) -> String {
    if unsafe { CFGetTypeID(v.0) } != CFStringGetTypeID() {
        return String::new();
    }
    let size = unsafe { CFStringGetMaximumSizeForEncoding(CFStringGetLength(v.0), UTF8) } + 1;
    let mut buf = vec![0u8; size.clamp(1, 40_000_000) as usize];
    if !unsafe { CFStringGetCString(v.0, buf.as_mut_ptr().cast(), buf.len() as isize, UTF8) } {
        return String::new();
    }
    buf.truncate(buf.iter().position(|b| *b == 0).unwrap_or(0));
    String::from_utf8(buf).unwrap_or_default()
}

fn decimal(e: &El, what: &str) -> Option<f64> {
    let (v, mut n) = (e.get(what).filter(|v| unsafe { CFGetTypeID(v.0) } == CFNumberGetTypeID())?, 0f64);
    unsafe { CFNumberGetValue(v.0, FLOAT, (&raw mut n).cast()) }.then_some(n)
}

// Everything in a window, up to a time, as long as `each` wants more.
fn through(from: El, most: Duration, each: &mut dyn FnMut(&El, &str) -> bool) {
    let start = Instant::now();
    let mut todo = vec![from];
    while let Some(e) = todo.pop() {
        if start.elapsed() > most || HANGS.get() {
            return;
        }
        let role = e.text("AXRole");
        if each(&e, &role) {
            todo.extend(e.all("AXChildren").into_iter().rev());
        }
    }
}

fn window() -> Option<(El, El)> {
    HANGS.set(false);
    let app = front().and_then(El::app)?;
    let win = app.get("AXFocusedWindow").or_else(|| app.get("AXMainWindow"))?;
    Some((app, win))
}

// The text the user is working in: where the text cursor is, or else the largest one there is.
fn document() -> Option<El> {
    let (app, win) = window()?;
    let is = |e: &El| FIELDS.contains(&e.text("AXRole").as_str()) && e.text("AXSubrole") != "AXSecureTextField";
    if let Some(e) = app.get("AXFocusedUIElement").filter(is) {
        return Some(e);
    }
    let mut best: Option<(i64, El)> = None;
    through(win, Duration::from_millis(1500), &mut |e, role| {
        if role == "AXTextArea" {
            let n = e.number("AXNumberOfCharacters").unwrap_or(0);
            if best.as_ref().is_none_or(|b| b.0 < n) {
                best = Some((n, El(unsafe { CFRetain(e.0) })));
            }
        }
        role != "AXTextArea"
    });
    best.map(|b| b.1)
}

// Where words stand in a text, counted the way macOS does. Whole words come before pieces of longer ones.
pub fn places(text: &str, words: &str) -> Vec<(usize, usize)> {
    let (low, want) = (text.to_lowercase(), words.trim().to_lowercase());
    // Lower case can be longer or shorter in a few languages, and then the counting would be off.
    let (hay, want) = if low.encode_utf16().count() == text.encode_utf16().count() && low.chars().count() == text.chars().count() { (low, want) } else { (text.to_string(), words.trim().to_string()) };
    if want.is_empty() {
        return Vec::new();
    }
    let all: Vec<usize> = hay.match_indices(&want).map(|m| m.0).collect();
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let edge = |i: &usize| !(letter(hay[..*i].chars().next_back()) && letter(want.chars().next())) && !(letter(hay[i + want.len()..].chars().next()) && letter(want.chars().next_back()));
    let own: Vec<usize> = all.iter().copied().filter(edge).collect();
    let long = want.encode_utf16().count();
    let (mut at, mut from) = (0, 0);
    (if own.is_empty() { all } else { own }).into_iter().map(|i| {
        at += hay[from..i].encode_utf16().count();
        from = i;
        (at, long)
    }).collect()
}

// Whether an app now waits for something short to be filled in, like an address.
pub fn asks() -> bool {
    HANGS.set(false);
    let e = front().and_then(El::app).and_then(|app| app.get("AXFocusedUIElement"));
    e.is_some_and(|e| ["AXTextField", "AXComboBox"].contains(&e.text("AXRole").as_str()))
}

const DEAF: &str = "This app does not tell what its text is. Use its own find (cmd+f) or click in the text and select with keys";

pub fn count(words: &str) -> Result<usize, String> {
    let e = document().ok_or("There is no text to work in here")?;
    let text = e.get("AXValue").map(|v| long(&v)).unwrap_or_default();
    if text.is_empty() {
        return Err(if e.number("AXNumberOfCharacters") == Some(0) { "The text is empty".into() } else { DEAF.into() });
    }
    match places(&text, words).len() {
        0 => Err(format!("\"{words}\" is not in the text")),
        n => Ok(n),
    }
}

// Selects the words, the nth time they are there, counted from 1.
pub fn select(words: &str, nth: usize) -> Result<String, String> {
    let e = document().ok_or("There is no text to work in here")?;
    let text = e.get("AXValue").map(|v| long(&v)).unwrap_or_default();
    let all = places(&text, words);
    if all.is_empty() {
        return Err(if text.is_empty() { DEAF.into() } else { format!("\"{words}\" is not in the text") });
    }
    let (at, long) = *all.get(nth.max(1) - 1).ok_or(format!("\"{words}\" is only {} times in the text", all.len()))?;
    e.flag("AXFocused", true);
    let r = Range { at: at as isize, long: long as isize };
    let made = unsafe { AXValueCreate(RANGE, (&raw const r).cast()) };
    if made.is_null() || !e.set("AXSelectedTextRange", El(made).0) {
        return Err(DEAF.into());
    }
    let start = Instant::now();
    loop {
        // Only what is really selected may be changed.
        let is = e.text("AXSelectedText");
        if is.to_lowercase() == words.trim().to_lowercase() {
            return Ok(format!("Selected \"{is}\"{}", if all.len() > 1 { format!(", which is there {} times", all.len()) } else { String::new() }));
        }
        if start.elapsed() > Duration::from_millis(400) {
            return Err(DEAF.into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

// Which one is meant, by the words on it or beside it.
fn closest(want: &str, names: &[Vec<String>]) -> Option<usize> {
    let want = want.to_lowercase();
    let want = want.trim_end_matches(" slider").trim();
    if names.len() == 1 && want.is_empty() {
        return Some(0);
    }
    let by = |ok: &dyn Fn(&str) -> bool| {
        let mut all = names.iter().enumerate().filter(|(_, n)| n.iter().any(|x| ok(x.to_lowercase().trim_end_matches(':').trim()))).map(|(i, _)| i);
        all.next().filter(|_| all.next().is_none())
    };
    (!want.is_empty()).then(|| by(&|n| n == want).or_else(|| by(&|n| n.starts_with(want))).or_else(|| by(&|n| n.contains(want)))).flatten()
}

pub fn slide(name: &str, to: Option<f64>, percent: Option<f64>) -> Result<String, String> {
    let (_, win) = window().ok_or("There is no window in front")?;
    let (mut sliders, mut texts) = (Vec::new(), Vec::new());
    through(win, Duration::from_millis(2500), &mut |e, role| {
        match role {
            "AXSlider" => sliders.push(El(unsafe { CFRetain(e.0) })),
            "AXStaticText" => texts.extend(placed_of(e).map(|at| (at, e.text("AXValue")))),
            _ => {}
        }
        role != "AXSlider" && role != "AXStaticText"
    });
    if sliders.is_empty() {
        return Err("There is no slider in this window that says what it is. Drag it instead".into());
    }
    let names: Vec<Vec<String>> = sliders.iter().map(|s| {
        let mut n = s.names();
        n.extend(s.get("AXTitleUIElement").map(|t| t.text("AXValue")).filter(|t| !t.is_empty()));
        // The words just left of it or just above it.
        if let Some(at) = placed_of(s) {
            let near = |t: &[f64; 4]| {
                let row = (t[1] + t[3] / 2.0 - at[1] - at[3] / 2.0).abs() < 14.0;
                let left = at[0] - t[0] - t[2];
                let above = at[1] - t[1] - t[3];
                if row && (-4.0..160.0).contains(&left) { Some(left) } else if (-4.0..24.0).contains(&above) && t[0] < at[0] + at[2] && t[0] + t[2] > at[0] { Some(above + 160.0) } else { None }
            };
            let beside = texts.iter().filter_map(|(t, w)| Some((near(t)?, w))).filter(|(_, w)| w.chars().any(char::is_alphabetic)).min_by(|a, b| a.0.total_cmp(&b.0));
            n.extend(beside.map(|b| b.1.clone()));
        }
        n
    }).collect();
    let i = closest(name, &names).ok_or_else(|| format!("Which slider? There are: {}", names.iter().map(|n| n.first().cloned().unwrap_or("one without a name".into())).collect::<Vec<_>>().join(", ")))?;
    let (s, who) = (&sliders[i], names[i].first().cloned().unwrap_or("The slider".into()));
    let (low, high) = (decimal(s, "AXMinValue"), decimal(s, "AXMaxValue"));
    let want = match (to, percent, low.zip(high)) {
        (Some(n), ..) => n,
        (None, Some(p), Some((l, h))) => l + (h - l) * p / 100.0,
        _ => return Err("Set it to what? Give to, a number, or percent".into()),
    };
    if let Some((l, h)) = low.zip(high).filter(|(l, h)| want < *l - 1e-9 || want > *h + 1e-9) {
        return Err(format!("{who} goes from {l} to {h}"));
    }
    let now = || decimal(s, "AXValue").ok_or(format!("{who} does not tell where it is"));
    let near = low.zip(high).map_or(0.01, |(l, h)| (h - l).abs() / 400.0);
    let made = unsafe { CFNumberCreate(std::ptr::null_mut(), FLOAT, (&raw const want).cast()) };
    if !made.is_null() {
        s.set("AXValue", El(made).0);
        std::thread::sleep(Duration::from_millis(60));
    }
    // Some only go step by step.
    let (mut is, mut steps) = (now()?, 0);
    while (is - want).abs() > near && steps < 400 && !HANGS.get() {
        let up = is < want;
        if !s.act(if up { "AXIncrement" } else { "AXDecrement" }) {
            break;
        }
        let next = now()?;
        steps += 1;
        if next == is {
            break;
        }
        let past = (next < want) != up;
        if past && (next - want).abs() >= (is - want).abs() {
            s.act(if up { "AXDecrement" } else { "AXIncrement" });
            is = now()?;
            break;
        }
        is = next;
        if past {
            break;
        }
    }
    let shown = (is * 100.0).round() / 100.0;
    if (is - want).abs() <= near.max((want * 0.01).abs()) { Ok(format!("{who} is at {shown}")) } else { Err(format!("{who} went only to {shown}, not {want}")) }
}

// All the text of the page in the window in front, also what is out of sight.
pub fn page(most: usize) -> Result<(String, String), String> {
    crate::list::front_area().map_err(|e| e.to_string())?;
    let (app, win) = window().ok_or("There is no window in front")?;
    let mut web = None;
    through(win, Duration::from_millis(1500), &mut |e, role| {
        if web.is_none() && role == "AXWebArea" {
            web = Some(El(unsafe { CFRetain(e.0) }));
        }
        web.is_none()
    });
    let Some(web) = web else {
        describe(&app, front().unwrap_or(0));
        return Err("There is no web page in the window in front, or it is still loading".into());
    };
    let (title, mut out, mut line) = (web.text("AXTitle"), String::new(), f64::MIN);
    through(web, Duration::from_secs(6), &mut |e, role| {
        if out.len() > most {
            return false;
        }
        if role == "AXStaticText" {
            let t = e.get("AXValue").map(|v| long(&v)).unwrap_or_default();
            if !t.trim().is_empty() {
                let y = two(&e.get("AXPosition"), 1).map_or(line, |p| p[1]);
                if !out.is_empty() {
                    out.push(if (y - line).abs() < 4.0 { ' ' } else { '\n' });
                }
                line = y;
                out += t.trim();
            }
        }
        role != "AXStaticText"
    });
    if out.is_empty() { Err("The page says nothing about its text".into()) } else { Ok((title, out)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_words_where_macos_counts_them() {
        assert_eq!(places("The dragon and the dragons. Dragon!", "dragon"), [(4, 6), (28, 6)]);
        assert_eq!(places("dragons", "dragon"), [(0, 6)]);
        assert_eq!(places("😀 gold, gold", "gold"), [(3, 4), (9, 4)]);
        assert!(places("abc", " ").is_empty() && places("abc", "d").is_empty());
        let t = "İstanbul is big";
        let (at, long) = places(t, "big")[0];
        assert_eq!(String::from_utf16(&t.encode_utf16().skip(at).take(long).collect::<Vec<_>>()).unwrap(), "big");
    }

    #[test]
    fn knows_which_slider_is_meant() {
        let n = |all: &[&str]| all.iter().map(|x| vec![x.to_string()]).collect::<Vec<_>>();
        assert_eq!(closest("saturation", &n(&["Contrast", "Saturation:", "Exposure"])), Some(1));
        assert_eq!(closest("the slider", &n(&["Volume", "Balance"])), None);
        assert_eq!(closest("", &n(&["Volume"])), Some(0));
        assert_eq!(closest("light", &n(&["Highlights", "Light"])), Some(1));
        assert_eq!(closest("lights", &n(&["Highlights", "Lights off", "Lights on"])), None);
    }
}
