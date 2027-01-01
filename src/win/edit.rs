// What stands in the document in front: finding words in it, sliders, and the whole text of a web page.
use super::*;
use windows::Win32::UI::Accessibility::{IUIAutomationRangeValuePattern, IUIAutomationTextRange, TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, UIA_RangeValuePatternId};
use windows::core::BSTR;

const MOST: i32 = 20_000_000;

// Everything in a window, up to a time, as long as `each` wants more.
fn through(from: El, most: Duration, each: &mut dyn FnMut(&El, &Info) -> bool) {
    let start = Instant::now();
    let mut todo = vec![from];
    while let Some(e) = todo.pop() {
        if start.elapsed() > most || HANGS.get() {
            return;
        }
        if each(&e, &e.info()) {
            todo.extend(e.inside().into_iter().rev());
        }
    }
}

fn window() -> Option<El> {
    from_window(*roots(front()?).last()?)
}

fn again(e: &El) -> El {
    El::new(e.e.clone(), e.win)
}

// The text the user is working in: where the text cursor is, or else the largest one there is.
fn document() -> Option<El> {
    if let Some((e, _)) = focused_field().filter(|(_, i)| i.sub != "AXSecureTextField") {
        return Some(e);
    }
    let mut best: Option<(f64, El)> = None;
    through(window()?, Duration::from_millis(1500), &mut |e, i| {
        if i.role == "AXTextArea" {
            let n = i.at.map_or(0.0, |a| a[2] * a[3]);
            if best.as_ref().is_none_or(|b| b.0 < n) {
                best = Some((n, again(e)));
            }
        }
        i.role != "AXTextArea"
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
    focused().is_some_and(|e| ["AXTextField", "AXComboBox"].contains(&e.info().role))
}

const DEAF: &str = "This app does not tell what its text is. Use its own find (ctrl+f) or click in the text and select with keys";

pub fn count(words: &str) -> Result<usize, String> {
    let e = document().ok_or("There is no text to work in here")?;
    let text = e.text(MOST).ok_or(DEAF)?;
    if text.trim_matches(['\r', '\n']).is_empty() {
        return Err("The text is empty".into());
    }
    match places(&text, words).len() {
        0 => Err(format!("\"{words}\" is not in the text")),
        n => Ok(n),
    }
}

// The app looks for the words itself, so it does not matter how it counts its letters.
fn nth_of(all: &IUIAutomationTextRange, words: &str, nth: usize) -> windows::core::Result<IUIAutomationTextRange> {
    let left = unsafe { all.Clone() }?;
    for i in 0.. {
        let found = unsafe { left.FindText(&BSTR::from(words), false, true) }?;
        if i == nth {
            return Ok(found);
        }
        unsafe { left.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &found, TextPatternRangeEndpoint_End) }?;
    }
    unreachable!()
}

// Selects the words, the nth time they are there, counted from 1.
pub fn select(words: &str, nth: usize) -> Result<String, String> {
    let e = document().ok_or("There is no text to work in here")?;
    let text = e.text(MOST).unwrap_or_default();
    let (all, words) = (places(&text, words), words.trim());
    if all.is_empty() {
        return Err(if text.is_empty() { DEAF.into() } else { format!("\"{words}\" is not in the text") });
    }
    let (at, long) = *all.get(nth.max(1) - 1).ok_or(format!("\"{words}\" is only {} times in the text", all.len()))?;
    let units: Vec<u16> = text.encode_utf16().collect();
    // Also inside longer words, as the app counts those too.
    let low = |t: &str| t.to_lowercase();
    let before = low(&String::from_utf16_lossy(&units[..at])).matches(&low(words)).count();
    unsafe {
        let all = e.can::<IUIAutomationTextPattern>(UIA_TextPatternId).and_then(|t| heard(t.DocumentRange())).ok_or(DEAF)?;
        let _ = e.e.SetFocus();
        let r = nth_of(&all, words, before).map_err(|_| DEAF)?;
        r.Select().map_err(|_| DEAF)?;
        let _ = r.ScrollIntoView(false);
    }
    let same = |t: &str| low(t.trim_matches(['\r', '\n'])) == low(words);
    debug_assert_eq!(long, words.encode_utf16().count());
    let start = Instant::now();
    loop {
        // Only what is really selected may be changed.
        if let Some(is) = marked(&e).filter(|t| same(t)) {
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
    let (mut sliders, mut texts) = (Vec::new(), Vec::new());
    through(window().ok_or("There is no window in front")?, Duration::from_millis(2500), &mut |e, i| {
        match i.role {
            "AXSlider" => sliders.push((again(e), i.clone())),
            "AXStaticText" => texts.extend(i.at.map(|at| (at, i.name.clone()))),
            _ => {}
        }
        i.role != "AXSlider" && i.role != "AXStaticText"
    });
    if sliders.is_empty() {
        return Err("There is no slider in this window that says what it is. Drag it instead".into());
    }
    let names: Vec<Vec<String>> = sliders.iter().map(|(_, s)| {
        let mut n = s.names();
        // The words just left of it or just above it.
        if let Some(at) = s.at {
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
    let who = names[i].first().cloned().unwrap_or("The slider".into());
    let s = sliders[i].0.can::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId).ok_or(format!("{who} does not tell where it is. Drag it instead"))?;
    let (low, high) = unsafe { (s.CurrentMinimum().ok(), s.CurrentMaximum().ok()) };
    let want = match (to, percent, low.zip(high)) {
        (Some(n), ..) => n,
        (None, Some(p), Some((l, h))) => l + (h - l) * p / 100.0,
        _ => return Err("Set it to what? Give to, a number, or percent".into()),
    };
    if let Some((l, h)) = low.zip(high).filter(|(l, h)| want < *l - 1e-9 || want > *h + 1e-9) {
        return Err(format!("{who} goes from {l} to {h}"));
    }
    let set = unsafe { s.SetValue(want) };
    let near = low.zip(high).map_or(0.01, |(l, h)| (h - l).abs() / 400.0);
    let start = Instant::now();
    // Some slide there slowly.
    loop {
        let is = heard(unsafe { s.CurrentValue() }).ok_or(format!("{who} does not tell where it is"))?;
        let shown = (is * 100.0).round() / 100.0;
        if (is - want).abs() <= near.max((want * 0.01).abs()) {
            return Ok(format!("{who} is at {shown}"));
        }
        if set.is_err() || start.elapsed() > Duration::from_millis(500) {
            return Err(format!("{who} went only to {shown}, not {want}. Drag it instead"));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

// All the text of the page in the window in front, also what is out of sight.
pub fn page(most: usize) -> Result<(String, String), String> {
    crate::list::front_area().map_err(|e| e.to_string())?;
    let mut web = None;
    through(window().ok_or("There is no window in front")?, Duration::from_millis(1500), &mut |e, i| {
        if web.is_none() && i.role == "AXWebArea" {
            web = Some((again(e), i.name.clone()));
        }
        web.is_none()
    });
    let (web, title) = web.ok_or("There is no web page in the window in front, or it is still loading")?;
    let said = web.text(most as i32).unwrap_or_default();
    // Pictures and the like stand in it as this sign.
    let lines: Vec<&str> = said.split(['\r', '\n', '\u{fffc}']).map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() { Err("The page says nothing about its text".into()) } else { Ok((title, lines.join("\n"))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_whole_words_first() {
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
