// The user's files: sorting, renaming, gathering, packing and reading them. Whatever is moved here can be put back.
use crate::engine::{cmd, home, lock, own_dir, run};
use crate::mac;
use crate::pick;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MANY: usize = 3000;
const PART: usize = 7000;
const BACK: usize = 20;
const STOPPED: &str = "Stopped: the user stopped Dive";

pub fn act(a: &Value) -> Result<String, String> {
    match a["do"].as_str().unwrap_or("") {
        "sort" => sort(a),
        "rename" => rename(a),
        "gather" => gather(a),
        "zip" => zip(a),
        "unzip" => unzip(a),
        "big" => big(a),
        "leftovers" => leftovers(a),
        "read" => read(a),
        "pdf" => pdf(a),
        "copy" => keep(a),
        "undo" => undo(),
        "trash" => trash(a),
        other => Err(format!("Unknown: {other}")),
    }
}

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a[k].as_str().map(str::trim).filter(|v| !v.is_empty())
}

pub fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

fn ending(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn short(p: &Path) -> String {
    p.strip_prefix(home()).map_or_else(|_| p.display().to_string(), |r| format!("~/{}", r.display()))
}

fn hidden(p: &Path) -> bool {
    p.strip_prefix(home()).unwrap_or(p).components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
}

// What macOS and the apps keep for themselves, and the home folder as a whole, stay as they are.
fn own(p: &Path) -> Result<&Path, String> {
    let home = home();
    let theirs = p.starts_with(&home) && p != home && !p.starts_with(home.join("Library")) || p.starts_with("/Volumes") && p.components().count() > 3 || ["/tmp", "/private/tmp", "/private/var/folders", "/var/folders"].iter().any(|t| p.starts_with(t) && p != Path::new(t));
    if p.components().any(|c| matches!(c, std::path::Component::ParentDir)) || !theirs || hidden(p) {
        return Err(format!("Not done: {} is not one of the user's own folders", p.display()));
    }
    Ok(p)
}

fn folder(a: &Value) -> Result<PathBuf, String> {
    let p = mac::expand(s(a, "folder").ok_or("Which folder? Give folder, like ~/Downloads")?);
    if !p.is_dir() {
        return Err(format!("There is no folder {}", p.display()));
    }
    own(&p).map(Path::to_path_buf)
}

// A new place for a file, next to what has that name already.
pub fn free(p: &Path) -> PathBuf {
    if fs::symlink_metadata(p).is_err() {
        return p.to_path_buf();
    }
    let (stem, end) = (p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    (2..).map(|n| p.with_file_name(format!("{stem} {n}{end}"))).find(|p| fs::symlink_metadata(p).is_err()).unwrap_or_else(|| p.to_path_buf())
}

fn loose(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut all: Vec<PathBuf> = fs::read_dir(dir).map_err(|e| format!("Could not open {}: {e}", short(dir)))?.flatten().map(|e| e.path()).filter(|p| !name(p).starts_with('.') && p.is_file()).collect();
    const HALF: [&str; 5] = ["crdownload", "download", "part", "partial", "opdownload"];
    all.retain(|p| !HALF.contains(&ending(p).as_str()));
    all.sort_by_key(|p| name(p).to_lowercase());
    if all.len() > MANY { Err(format!("That is {} files; at most {MANY} at a time", all.len())) } else { Ok(all) }
}

// "*.pdf", "invoice*" or words that are in the name.
fn fits(name: &str, pattern: &str) -> bool {
    let (name, pattern) = (name.to_lowercase(), pattern.trim().to_lowercase());
    if !pattern.contains('*') {
        return !pattern.is_empty() && name.contains(&pattern);
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let Some(mut rest) = name.strip_prefix(parts[0]) else { return false };
    for (i, p) in parts.iter().enumerate().skip(1) {
        if i + 1 == parts.len() {
            return rest.ends_with(p);
        }
        let Some(at) = rest.find(p) else { return false };
        rest = &rest[at + p.len()..];
    }
    rest.is_empty()
}

fn any(name: &str, patterns: &str) -> bool {
    patterns.split([',', '|']).any(|p| fits(name, p))
}

fn kind(p: &Path) -> &'static str {
    match ending(p).as_str() {
        "png" | "jpg" | "jpeg" | "heic" | "gif" | "webp" | "tif" | "tiff" | "bmp" | "svg" | "raw" | "dng" | "cr2" | "cr3" | "nef" | "arw" | "avif" | "ico" | "icns" | "psd" | "ai" => "Pictures",
        "mov" | "mp4" | "m4v" | "mkv" | "avi" | "webm" | "wmv" | "flv" | "mpg" | "mpeg" => "Movies",
        "mp3" | "m4a" | "wav" | "aif" | "aiff" | "flac" | "aac" | "ogg" | "opus" | "mid" | "midi" => "Music",
        "xls" | "xlsx" | "xlsm" | "csv" | "tsv" | "numbers" | "ods" => "Spreadsheets",
        "ppt" | "pptx" | "key" | "odp" => "Presentations",
        "pdf" | "doc" | "docx" | "pages" | "rtf" | "rtfd" | "odt" | "txt" | "md" | "epub" | "tex" => "Documents",
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" => "Archives",
        "dmg" | "pkg" | "iso" | "mpkg" => "Installers",
        "ttf" | "otf" | "woff" | "woff2" | "ttc" => "Fonts",
        "stl" | "obj" | "fbx" | "blend" | "step" | "stp" | "3mf" | "glb" | "gltf" | "usdz" | "dae" => "3D models",
        "js" | "ts" | "py" | "rs" | "lua" | "luau" | "swift" | "c" | "h" | "cpp" | "java" | "kt" | "go" | "rb" | "php" | "sh" | "html" | "css" | "json" | "xml" | "yaml" | "yml" | "toml" | "sql" | "ipynb" => "Code",
        _ => "Other",
    }
}

// Year, month and day of when each file was last changed, in the user's own time.
fn days(all: &[PathBuf]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for some in all.chunks(500) {
        let mut c = cmd("/usr/bin/stat");
        c.args(["-f", "%Sm", "-t", "%Y-%m-%d"]).args(some);
        out.extend(run(c, None, Duration::from_secs(20))?.lines().map(String::from));
    }
    if out.len() == all.len() { Ok(out) } else { Err("Could not see when these files were changed".into()) }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Moved {
    what: String,
    // From where to where.
    files: Vec<(PathBuf, PathBuf)>,
    // Folders that were not there before.
    made: Vec<PathBuf>,
}

impl Moved {
    fn from(v: &Value) -> Self {
        let paths = |v: &Value| v.as_array().into_iter().flatten().filter_map(|p| p.as_str().map(PathBuf::from)).collect::<Vec<_>>();
        let pair = |v: &Value| Some((PathBuf::from(v[0].as_str()?), PathBuf::from(v[1].as_str()?)));
        Moved { what: v["what"].as_str().unwrap_or("").into(), files: v["files"].as_array().into_iter().flatten().filter_map(pair).collect(), made: paths(&v["made"]) }
    }

    fn json(&self) -> Value {
        json!({ "what": self.what, "files": self.files, "made": self.made })
    }
}

static BOOK: Mutex<()> = Mutex::new(());

fn book() -> PathBuf {
    if cfg!(test) && let Some(p) = std::env::var_os("DIVE_FILES") {
        return p.into();
    }
    own_dir().join("moved.json")
}

pub fn last_move() -> Option<String> {
    let _one = lock(&BOOK);
    moves().pop().map(|m| format!("{} · {} files", m.what, m.files.len()))
}

fn moves() -> Vec<Moved> {
    let v = fs::read(book()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or_default();
    v.as_array().into_iter().flatten().map(Moved::from).collect()
}

fn note(all: &[Moved]) -> Result<(), String> {
    let tmp = book().with_extension("part");
    fs::write(&tmp, Value::Array(all.iter().map(Moved::json).collect()).to_string()).and_then(|()| fs::rename(&tmp, book())).map_err(|e| format!("Could not keep how to put it back: {e}"))
}

fn stopped() -> bool {
    crate::mcp::taken_back()
}

fn shift(from: &Path, to: &Path) -> std::io::Result<()> {
    match fs::rename(from, to) {
        // To another disk it is a copy, and the first one goes only once the second is whole.
        Err(e) if e.raw_os_error() == Some(18) => {
            let ok = std::process::Command::new("/bin/cp").arg("-pR").arg(from).arg(to).status()?.success();
            if !ok {
                let _ = if to.is_dir() { fs::remove_dir_all(to) } else { fs::remove_file(to) };
                return Err(e);
            }
            if from.is_dir() { fs::remove_dir_all(from) } else { fs::remove_file(from) }
        }
        r => r,
    }
}

// Moves them one by one, and keeps after each how to put it back: whatever ends it halfway, nothing is lost.
fn move_all(what: &str, all: Vec<(PathBuf, PathBuf)>) -> Result<usize, String> {
    let _one = lock(&BOOK);
    let mut kept = moves();
    let mut m = Moved { what: what.into(), ..Default::default() };
    let mut wrong = None;
    for (from, to) in all {
        if from == to {
            continue;
        }
        if stopped() {
            wrong = Some(STOPPED.to_string());
            break;
        }
        if let Some(d) = to.parent().filter(|d| !d.exists()) {
            m.made.extend(d.ancestors().take_while(|x| !x.exists()).map(Path::to_path_buf));
            if let Err(e) = fs::create_dir_all(d) {
                wrong = Some(format!("Could not make {}: {e}", short(d)));
                break;
            }
        }
        // Only the letters' size differs: to macOS that is the same file, so it is not in its own way.
        let same = from.parent() == to.parent() && name(&from).to_lowercase() == name(&to).to_lowercase();
        let to = if same { to } else { free(&to) };
        if let Err(e) = shift(&from, &to) {
            wrong = Some(format!("{} could not be moved: {e}", name(&from)));
            break;
        }
        m.files.push((from, to));
        if m.files.len().is_multiple_of(50) {
            note(&[&kept[..], std::slice::from_ref(&m)].concat())?;
        }
    }
    let n = m.files.len();
    if n > 0 {
        kept.push(m);
        let old = kept.len().saturating_sub(BACK);
        note(&kept[old..])?;
    }
    match wrong {
        Some(e) if n == 0 => Err(e),
        Some(e) => Err(format!("{e}. {n} files were done before that; files undo puts those back")),
        None => Ok(n),
    }
}

fn undo() -> Result<String, String> {
    let _one = lock(&BOOK);
    let mut all = moves();
    let mut m = all.pop().ok_or("No files were moved that could be put back")?;
    let (mut n, mut left) = (0, Vec::new());
    while let Some((from, to)) = m.files.pop() {
        let ok = to.exists() && fs::create_dir_all(from.parent().unwrap_or(&from)).is_ok() && {
            let same = from.parent() == to.parent() && name(&from).to_lowercase() == name(&to).to_lowercase();
            shift(&to, &if same { from.clone() } else { free(&from) }).is_ok()
        };
        if ok { n += 1 } else { left.push(name(&to)) }
    }
    // A folder that was made for them goes only when it is empty again.
    m.made.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in &m.made {
        let _ = fs::remove_file(d.join(".DS_Store"));
        let _ = fs::remove_dir(d);
    }
    note(&all)?;
    let gone = if left.is_empty() { String::new() } else { format!(". Not found any more: {}", left.join(", ")) };
    if n == 0 { Err(format!("Nothing could be put back{gone}")) } else { Ok(format!("Put back {n} files ({}){gone}", m.what)) }
}

fn sort(a: &Value) -> Result<String, String> {
    let dir = folder(a)?;
    let all: Vec<PathBuf> = loose(&dir)?.into_iter().filter(|p| s(a, "match").is_none_or(|m| any(&name(p), m))).collect();
    let by = s(a, "by").unwrap_or("kind");
    let groups = a["groups"].as_object();
    let mut plan = Vec::new();
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let dates = if groups.is_none() && ["day", "month", "year"].contains(&by) { days(&all)? } else { Vec::new() };
    for (i, p) in all.into_iter().enumerate() {
        let to = match groups {
            Some(g) => g.iter().find(|(_, v)| match v {
                Value::Array(l) => l.iter().filter_map(Value::as_str).any(|m| any(&name(&p), m)),
                v => v.as_str().is_some_and(|m| any(&name(&p), m)),
            }).map(|(k, _)| k.clone()),
            None => match by {
                "kind" => Some(kind(&p).to_string()),
                "day" => Some(dates[i].clone()),
                "month" => Some(dates[i].chars().take(7).collect()),
                "year" => Some(dates[i].chars().take(4).collect()),
                "letter" => name(&p).chars().next().map(|c| c.to_uppercase().to_string()),
                other => return Err(format!("Unknown by: {other}. Use kind, day, month, year, letter, or give groups")),
            },
        };
        let Some(to) = to.map(|t| t.replace(['/', ':'], "-")).filter(|t| !t.is_empty() && !t.starts_with('.')) else { continue };
        *count.entry(to.clone()).or_default() += 1;
        let destination = dir.join(to);
        if destination.is_symlink() {
            return Err(format!("Will not sort into a symbolic link: {}", short(&destination)));
        }
        plan.push((p.clone(), destination.join(name(&p))));
    }
    if plan.is_empty() {
        return Err(format!("There is nothing to sort in {}", short(&dir)));
    }
    let n = move_all(&format!("sorting {}", short(&dir)), plan)?;
    let told: Vec<String> = count.iter().map(|(k, n)| format!("{k} {n}")).collect();
    Ok(format!("Sorted {n} files in {}: {}", short(&dir), told.join(", ")))
}

// The files named one by one, or those in a folder.
pub fn chosen(a: &Value) -> Result<Vec<PathBuf>, String> {
    if a["files"].is_array() {
        return pick::files(a);
    }
    let all: Vec<PathBuf> = loose(&folder(a)?)?.into_iter().filter(|p| s(a, "match").is_none_or(|m| any(&name(p), m))).collect();
    if all.is_empty() { Err("There are no such files in that folder".into()) } else { Ok(all) }
}

fn rename(a: &Value) -> Result<String, String> {
    let all = if a["names"].is_object() {
        let dir = s(a, "folder").map(mac::expand);
        a["names"].as_object().into_iter().flatten().map(|(f, t)| {
            let p = if f.starts_with(['/', '~']) { mac::expand(f) } else { dir.clone().ok_or("Give the folder these files are in")?.join(f) };
            if !p.exists() {
                return Err(format!("Not there: {}", p.display()));
            }
            Ok((own(&p)?.to_path_buf(), t.as_str().unwrap_or("").to_string()))
        }).collect::<Result<Vec<_>, String>>()?
    } else {
        let (find, with, to) = (s(a, "find"), a["with"].as_str(), s(a, "to"));
        if find.zip(with).is_none() && to.is_none() {
            return Err("Say how: names (old name to new name), find and with, or to with {name}, {n} and {date} in it".into());
        }
        let all = chosen(a)?;
        let wide = all.len().to_string().len();
        let dates = if to.is_some_and(|t| t.contains("{date}")) { days(&all)? } else { Vec::new() };
        all.into_iter().enumerate().map(|(i, p)| {
            own(&p)?;
            let mut stem = p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if let Some((f, w)) = find.zip(with) {
                stem = stem.replace(f, w);
            }
            if let Some(to) = to {
                let n = format!("{:0wide$}", i + 1);
                stem = to.replace("{name}", &stem).replace("{n}", &n).replace("{date}", dates.get(i).map_or("", String::as_str));
            }
            Ok((p, stem))
        }).collect::<Result<Vec<_>, String>>()?
    };
    let mut plan = Vec::new();
    for (p, to) in all {
        let to = to.trim().replace(['/', ':'], "-");
        if to.is_empty() || to.starts_with('.') {
            return Err(format!("{} would get no proper name", name(&p)));
        }
        let end = ending(&p);
        // The ending stays: another one would only make the file open wrongly.
        let to = if end.is_empty() || to.to_lowercase().ends_with(&format!(".{end}")) { to } else { format!("{to}.{}", p.extension().unwrap_or_default().to_string_lossy()) };
        plan.push((p.clone(), p.with_file_name(to)));
    }
    let example = plan.iter().find(|(a, b)| a != b).map(|(a, b)| format!(", like {} to {}", name(a), name(b))).ok_or("They have those names already")?;
    plan.retain(|(f, t)| f != t);
    let n = plan.len();
    move_all("renaming", in_turn(plan))?;
    Ok(format!("Renamed {n} files{example}"))
}

// One may take the name that another is about to give up, so that one goes first. Two that swap names go by a third.
fn in_turn(mut plan: Vec<(PathBuf, PathBuf)>) -> Vec<(PathBuf, PathBuf)> {
    let mut out = Vec::new();
    while !plan.is_empty() {
        let held: std::collections::HashSet<PathBuf> = plan.iter().map(|p| p.0.clone()).collect();
        let (now, later): (Vec<_>, Vec<_>) = plan.into_iter().partition(|(f, t)| f == t || !held.contains(t));
        plan = later;
        if now.is_empty() {
            let (f, t) = plan.remove(0);
            let aside = f.with_file_name(format!("{} (moving)", name(&f)));
            out.push((f, aside.clone()));
            plan.push((aside, t));
        }
        out.extend(now);
    }
    out
}

// Goes through a folder and what is in it, leaving out what is hidden or belongs to an app.
fn walk(dir: &Path, until: Instant, each: &mut dyn FnMut(&Path, &fs::Metadata)) -> bool {
    let Ok(all) = fs::read_dir(dir) else { return true };
    for p in all.flatten().map(|e| e.path()) {
        if Instant::now() > until || stopped() {
            return false;
        }
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.is_dir() && !name(&p).starts_with('.') && !["node_modules", "target"].contains(&name(&p).as_str()) && !packed(&p) {
            if !walk(&p, until, each) {
                return false;
            }
        } else if !name(&p).starts_with('.') {
            each(&p, &m);
        }
    }
    true
}

// A folder that is one thing to the user.
fn packed(p: &Path) -> bool {
    ["app", "photoslibrary", "musiclibrary", "tvlibrary", "imovielibrary", "fcpbundle", "bundle", "framework", "pages", "numbers", "key", "rtfd", "xcodeproj", "logicx", "band", "sparsebundle"].contains(&ending(p).as_str())
}

fn weight(p: &Path, until: Instant) -> u64 {
    use std::os::unix::fs::MetadataExt;
    let Ok(m) = fs::symlink_metadata(p) else { return 0 };
    if !m.is_dir() {
        return m.blocks() * 512;
    }
    fs::read_dir(p).into_iter().flatten().flatten().take_while(|_| Instant::now() < until).map(|e| weight(&e.path(), until)).sum()
}

pub fn size(n: u64) -> String {
    match n {
        0..1_000_000 => format!("{} KB", n.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}

fn gather(a: &Value) -> Result<String, String> {
    let into = mac::expand(s(a, "into").ok_or("Into which folder? Give into, like ~/Desktop/Invoices")?);
    own(&into)?;
    let places = match s(a, "folder") {
        Some(_) => vec![folder(a)?],
        None => ["Desktop", "Documents", "Downloads"].iter().map(|d| home().join(d)).collect(),
    };
    let (by, holds) = (s(a, "match"), s(a, "text"));
    let since = a["days"].as_f64().map(|d| Duration::from_secs_f64((d * 86400.0).clamp(0.0, 1e10)));
    if by.is_none() && holds.is_none() && since.is_none() {
        return Err("Say which files: match (words in the name or *.pdf), text (words in the file) or days".into());
    }
    let until = Instant::now() + Duration::from_secs(30);
    let mut found = Vec::new();
    let young = |m: &fs::Metadata| since.is_none_or(|d| m.modified().ok().and_then(|t| t.elapsed().ok()).is_none_or(|e| e <= d));
    for dir in &places {
        if let Some(words) = holds {
            let mut c = cmd("mdfind");
            c.arg("-onlyin").arg(dir).arg(format!("kMDItemTextContent == \"*{}*\"cd", words.replace(['"', '\\', '*'], " ").trim()));
            let hits = run(c, None, Duration::from_secs(20))?;
            found.extend(hits.lines().map(PathBuf::from).filter(|p| p.is_file() && !hidden(p) && by.is_none_or(|m| any(&name(p), m)) && fs::metadata(p).is_ok_and(|m| young(&m))));
        } else if !walk(dir, until, &mut |p, m| if m.is_file() && by.is_none_or(|b| any(&name(p), b)) && young(m) { found.push(p.to_path_buf()) }) {
            return Err(if stopped() { STOPPED.into() } else { format!("{} is too large to go through; name a smaller folder", short(dir)) });
        }
    }
    found.retain(|p| !p.starts_with(&into));
    found.sort();
    found.dedup();
    match found.len() {
        0 => return Err("No such files were found".into()),
        n if n > MANY => return Err(format!("That is {n} files; at most {MANY} at a time")),
        _ => {}
    }
    if a["copy"] == true {
        fs::create_dir_all(&into).map_err(|e| e.to_string())?;
        for p in &found {
            fs::copy(p, free(&into.join(name(p)))).map_err(|e| format!("{} could not be copied: {e}", name(p)))?;
        }
        return Ok(format!("Copied {} files to {}: {}", found.len(), short(&into), some(&found)));
    }
    let told = some(&found);
    let n = move_all(&format!("gathering in {}", short(&into)), found.into_iter().map(|p| (p.clone(), into.join(name(&p)))).collect())?;
    Ok(format!("Moved {n} files to {}: {told}", short(&into)))
}

fn some(all: &[PathBuf]) -> String {
    let told: Vec<String> = all.iter().take(8).map(|p| name(p)).collect();
    told.join(", ") + &if all.len() > 8 { format!(" and {} more", all.len() - 8) } else { String::new() }
}

fn zip(a: &Value) -> Result<String, String> {
    let all = whole(a)?;
    let first = &all[0];
    let dir = first.parent().unwrap_or(first);
    let to = s(a, "into").map_or_else(|| dir.join(if all.len() == 1 { format!("{}.zip", name(first)) } else { "Archive.zip".into() }), mac::expand);
    let to = if to.is_dir() { to.join(format!("{}.zip", name(first))) } else if ending(&to) == "zip" { to } else { PathBuf::from(format!("{}.zip", to.display())) };
    own(&to)?;
    if let Some(d) = to.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let to = free(&to);
    let hold = Hold::new()?;
    let src = if all.len() == 1 { first.clone() } else {
        let d = hold.0.join(to.file_stem().unwrap_or_default());
        fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        pick::copy(&all, &d)?;
        d
    };
    let mut c = cmd("ditto");
    c.args(["-c", "-k", "--sequesterRsrc"]);
    if all.len() == 1 && src.is_dir() {
        c.arg("--keepParent");
    }
    c.arg(&src).arg(&to);
    run(c, None, Duration::from_secs(600)).inspect_err(|_| drop(fs::remove_file(&to))).map_err(|e| format!("Could not zip it: {e}"))?;
    Ok(format!("Zipped {} in {}, {}", if all.len() == 1 { name(first) } else { format!("{} files", all.len()) }, short(&to), size(fs::metadata(&to).map_or(0, |m| m.len()))))
}

// Files and folders as they are named, a folder as one thing.
fn whole(a: &Value) -> Result<Vec<PathBuf>, String> {
    let all: Vec<PathBuf> = if a["files"].is_array() {
        a["files"].as_array().into_iter().flatten().filter_map(Value::as_str).map(mac::expand).collect()
    } else if s(a, "match").is_some() {
        chosen(a)?
    } else {
        vec![folder(a)?]
    };
    if all.is_empty() {
        return Err("Give files, or a folder".into());
    }
    if let Some(p) = all.iter().find(|p| !p.exists()) {
        return Err(format!("Not there: {}", p.display()));
    }
    all.iter().try_for_each(|p| own(p).map(drop))?;
    Ok(all)
}

// A folder of its own for a moment.
pub struct Hold(pub PathBuf);

impl Hold {
    pub fn new() -> Result<Self, String> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let d = std::env::temp_dir().join(format!("dive-hold-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        Ok(Hold(d))
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn unzip(a: &Value) -> Result<String, String> {
    let mut told = Vec::new();
    for p in whole(a)? {
        if !p.is_file() {
            return Err(format!("{} is not an archive", name(&p)));
        }
        let stem = p.file_stem().map(|n| n.to_string_lossy().trim_end_matches(".tar").to_string()).unwrap_or_default();
        let to = free(&s(a, "into").map_or_else(|| p.with_file_name(&stem), |d| mac::expand(d).join(&stem)));
        own(&to)?;
        fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        let mut c = if ending(&p) == "zip" { cmd("ditto") } else { cmd("tar") };
        if ending(&p) == "zip" {
            c.args(["-x", "-k"]).arg(&p).arg(&to);
        } else {
            c.arg("-xf").arg(&p).arg("-C").arg(&to);
        }
        run(c, None, Duration::from_secs(600)).inspect_err(|_| drop(fs::remove_dir_all(&to))).map_err(|e| format!("Could not unpack {}: {e}", name(&p)))?;
        // A folder with only one folder in it is one too many.
        let inside: Vec<PathBuf> = fs::read_dir(&to).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| name(p) != "__MACOSX").collect();
        let at = match inside.as_slice() {
            [one] => {
                let up = free(&to.with_file_name(format!("{}.unpacked", name(&to))));
                let end = fs::rename(one, &up).and_then(|()| fs::remove_dir_all(&to)).map(|()| free(&to.with_file_name(name(one))));
                end.and_then(|at| fs::rename(&up, &at).map(|()| at)).map_err(|e| e.to_string())?
            }
            _ => to,
        };
        told.push(short(&at));
    }
    Ok(format!("Unpacked to {}", told.join(", ")))
}

fn big(a: &Value) -> Result<String, String> {
    let dir = s(a, "folder").map_or_else(home, mac::expand);
    if !dir.is_dir() {
        return Err(format!("There is no folder {}", dir.display()));
    }
    let until = Instant::now() + Duration::from_secs(25);
    let mut files: Vec<(u64, PathBuf)> = Vec::new();
    let mut folders: BTreeMap<PathBuf, u64> = BTreeMap::new();
    let all = walk(&dir, until, &mut |p, m| {
        let n = if m.is_dir() { weight(p, until) } else { m.len() };
        if let Some(top) = p.strip_prefix(&dir).ok().and_then(|r| r.components().next()).filter(|_| p.parent() != Some(&dir)) {
            *folders.entry(dir.join(top)).or_default() += n;
        }
        files.push((n, p.to_path_buf()));
        if files.len() > 4000 {
            files.sort_by_key(|f| std::cmp::Reverse(f.0));
            files.truncate(20);
        }
    });
    if stopped() {
        return Err(STOPPED.into());
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut tops: Vec<_> = folders.into_iter().collect();
    tops.sort_by_key(|f| std::cmp::Reverse(f.1));
    let line = |p: &Path, n: u64| format!("{} {}", size(n), short(p));
    let told = |l: Vec<String>| l.join("\n");
    let part = if all { "" } else { "\nIt was too much to go through all of it, so there may be more." };
    Ok(format!("Largest files:\n{}\nLargest folders:\n{}{part}", told(files.iter().take(12).map(|(n, p)| line(p, *n)).collect()), told(tops.iter().take(8).map(|(p, n)| line(p, *n)).collect())))
}

// What an app keeps outside itself. Only looked for: throwing it away is a step of its own.
fn leftovers(a: &Value) -> Result<String, String> {
    let app = s(a, "app").ok_or("Of which app?")?;
    let there = mac::find_app(app);
    let id = there.as_ref().map(|(_, p)| {
        let mut c = cmd("defaults");
        c.arg("read").arg(p.join("Contents/Info")).arg("CFBundleIdentifier");
        run(c, None, Duration::from_secs(5)).unwrap_or_default().trim().to_lowercase()
    });
    let all = traces(&home().join("Library"), app, id.as_deref().unwrap_or(""));
    let until = Instant::now() + Duration::from_secs(20);
    let lines: Vec<String> = all.iter().map(|p| format!("{} {}", size(weight(p, until)), short(p))).collect();
    let still = there.map_or_else(|| format!("{app} is not installed any more."), |(n, p)| format!("{n} is still installed, in {}.", short(&p)));
    Ok(if lines.is_empty() { format!("{still} It left nothing behind in the user's Library.") } else { format!("{still} What it keeps:\n{}", lines.join("\n")) })
}

fn traces(library: &Path, app: &str, id: &str) -> Vec<PathBuf> {
    const PLACES: [&str; 12] = ["Application Support", "Caches", "Preferences", "Logs", "Containers", "Group Containers", "Saved Application State", "HTTPStorages", "WebKit", "LaunchAgents", "Application Scripts", "Cookies"];
    let bare = |t: &str| t.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let want = bare(app);
    let mut all = Vec::new();
    for p in PLACES.iter().flat_map(|d| fs::read_dir(library.join(d)).into_iter().flatten().flatten()).map(|e| e.path()) {
        let n = name(&p).to_lowercase();
        let part = |t: &str| t.split('.').any(|x| bare(x) == want);
        // What Apple's own are called says nothing about another maker's app.
        if want.len() > 2 && !n.starts_with("com.apple.") && (bare(&n) == want || part(&n)) || !id.is_empty() && (n == id || n.starts_with(&format!("{id}."))) {
            all.push(p);
        }
    }
    all.sort();
    all
}

fn keep(a: &Value) -> Result<String, String> {
    let mut c = cmd("date");
    c.arg("+%Y-%m-%d %H.%M");
    let now = run(c, None, Duration::from_secs(5)).unwrap_or_default().trim().to_string();
    let mut told = Vec::new();
    let all: Vec<PathBuf> = if a["files"].is_array() { a["files"].as_array().into_iter().flatten().filter_map(Value::as_str).map(mac::expand).collect() } else { whole(a)? };
    for p in all {
        if !p.exists() {
            return Err(format!("Not there: {}", p.display()));
        }
        let (stem, end) = if p.is_dir() { (name(&p), String::new()) } else { (p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default()) };
        let to = free(&p.with_file_name(format!("{stem} (copy {now}){end}")));
        let ok = std::process::Command::new("/bin/cp").arg("-cpR").arg(&p).arg(&to).status().is_ok_and(|s| s.success());
        ok.then_some(()).ok_or(format!("Could not copy {}", name(&p)))?;
        told.push(short(&to));
    }
    Ok(format!("Kept a copy: {}", told.join(", ")))
}

fn heap(a: &Value) -> Result<Vec<PathBuf>, String> {
    let library = home().join("Library");
    let all: Vec<PathBuf> = if a["files"].is_array() { a["files"].as_array().into_iter().flatten().filter_map(Value::as_str).map(mac::expand).collect() } else { whole(a)? };
    if all.is_empty() {
        return Err("Give files".into());
    }
    for p in &all {
        if fs::symlink_metadata(p).is_err() {
            return Err(format!("Not there: {}", p.display()));
        }
        // What an app left behind is named one by one, never a whole part of the Library.
        let left = p.strip_prefix(&library).is_ok_and(|r| r.components().count() == 2);
        let top = p.parent() == Some(&home()) && ["Desktop", "Documents", "Downloads", "Library", "Movies", "Music", "Pictures", "Public", "Applications"].contains(&name(p).as_str());
        if top || !left && own(p).is_err() && !(p.starts_with("/Applications") && ending(p) == "app") {
            return Err(format!("Not done: {} is not one of the user's own files", p.display()));
        }
    }
    Ok(all)
}

// How many files that would throw away, folders counted by what is in them.
pub fn how_many(a: &Value) -> usize {
    let until = Instant::now() + Duration::from_secs(5);
    heap(a).unwrap_or_default().iter().map(|p| {
        let mut n = 0;
        if p.is_dir() && !packed(p) && !p.starts_with(home().join("Library")) { walk(p, until, &mut |_, _| n += 1); } else { n = 1; }
        n.max(1)
    }).sum()
}

fn trash(a: &Value) -> Result<String, String> {
    let all = heap(a)?;
    let mut c = cmd("/usr/bin/trash");
    c.args(&all);
    run(c, None, Duration::from_secs(120)).map_err(|e| format!("Could not put it in the Trash: {e}"))?;
    Ok(format!("Put in the Trash: {}", some(&all)))
}

const PDF: &str = include_str!("js/pdf.js");
const TEXT: &str = "ObjC.import('PDFKit');function run(a){const d=$.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(a[0]));if(d.isNil()||d.isLocked)throw new Error('locked or damaged');return d.pageCount+'\\n'+(d.string.js||'')}";

fn script(js: &str) -> std::process::Command {
    let mut c = cmd("osascript");
    c.args(["-l", "JavaScript", "-e", js]);
    c
}

fn pdf(a: &Value) -> Result<String, String> {
    let all = chosen(a)?;
    let to = s(a, "into").map_or_else(|| all[0].with_extension("pdf"), mac::expand);
    let to = if to.is_dir() { to.join(name(&all[0].with_extension("pdf"))) } else if ending(&to) == "pdf" { to } else { PathBuf::from(format!("{}.pdf", to.display())) };
    own(&to)?;
    if let Some(d) = to.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let (to, hold) = (free(&to), Hold::new()?);
    let mut c = script(PDF);
    c.arg(&to).arg(hold.0.join("part.pdf")).args(&all);
    let pages = run(c, None, Duration::from_secs(180)).map_err(|e| format!("Could not make the PDF: {}", e.lines().last().unwrap_or("")))?;
    Ok(format!("Made {}, {} pages", short(&to), pages.trim()))
}

fn part(zip: &Path, inner: &str) -> String {
    let mut c = cmd("unzip");
    c.arg("-p").arg(zip).arg(inner);
    run(c, None, Duration::from_secs(30)).unwrap_or_default()
}

fn plain(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some((text, more)) = rest.split_once('<') {
        out += text;
        rest = more.split_once('>').map_or("", |x| x.1);
    }
    out += rest;
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

// Everything between an opening tag and its end, with what stands in the tag.
fn tags<'a>(xml: &'a str, tag: &str) -> Vec<(&'a str, &'a str)> {
    let (open, end) = (format!("<{tag}"), format!("</{tag}>"));
    let mut all = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        rest = &rest[i + open.len()..];
        if !rest.starts_with([' ', '>', '/', '\n', '\r', '\t']) {
            continue;
        }
        let Some((head, more)) = rest.split_once('>') else { break };
        if head.ends_with('/') {
            all.push((head, ""));
            rest = more;
            continue;
        }
        let Some((body, after)) = more.split_once(&end) else { break };
        all.push((head, body));
        rest = after;
    }
    all
}

fn attr<'a>(head: &'a str, k: &str) -> &'a str {
    head.split_once(&format!(" {k}=\"")).and_then(|x| x.1.split_once('"')).map_or("", |x| x.0)
}

// A cell with where it is, so the AI can name it: "B3 = 40".
fn sheet(xml: &str, shared: &[String]) -> String {
    let mut out = String::new();
    for (_, row) in tags(xml, "row") {
        let cells: Vec<String> = tags(row, "c").into_iter().filter_map(|(h, c)| {
            let v = tags(c, "v").first().map(|v| plain(v.1)).unwrap_or_default();
            let v = match attr(h, "t") {
                "s" => shared.get(v.parse::<usize>().ok()?)?.clone(),
                "inlineStr" => tags(c, "t").iter().map(|t| plain(t.1)).collect(),
                _ => v,
            };
            let f = tags(c, "f").first().map(|f| plain(f.1)).filter(|f| !f.is_empty()).map(|f| format!(" (={f})")).unwrap_or_default();
            (!v.is_empty() || !f.is_empty()).then(|| format!("{} = {v}{f}", attr(h, "r")))
        }).collect();
        if !cells.is_empty() {
            out += &cells.join(" | ");
            out.push('\n');
        }
    }
    out
}

fn numbered(zip: &Path, folder: &str) -> Vec<String> {
    let mut c = cmd("unzip");
    c.arg("-Z1").arg(zip);
    let all = run(c, None, Duration::from_secs(30)).unwrap_or_default();
    let number = |n: &str| n.chars().filter(char::is_ascii_digit).collect::<String>().parse::<u32>().unwrap_or(0);
    let mut all: Vec<String> = all.lines().filter(|l| l.strip_prefix(folder).is_some_and(|r| r.ends_with(".xml") && !r.contains('/'))).map(String::from).collect();
    all.sort_by_key(|n| number(n));
    all
}

pub fn text(p: &Path) -> Result<String, String> {
    let keys = || Err(format!("{} is not read: it may hold keys or passwords", name(p)));
    if hidden(p) || ["pem", "p12", "pfx", "kdbx", "keychain", "keychain-db", "opvault", "agilekeychain"].contains(&ending(p).as_str()) {
        return keys();
    }
    Ok(match ending(p).as_str() {
        "pdf" => {
            let mut c = script(TEXT);
            c.arg(p);
            let all = run(c, None, Duration::from_secs(60)).map_err(|_| format!("{} is locked or damaged", name(p)))?;
            let (pages, text) = all.split_once('\n').unwrap_or((&all, ""));
            if text.trim().is_empty() {
                return Err(format!("{} has {pages} pages that are only pictures of text. Open it and look at the screen", name(p)));
            }
            text.to_string()
        }
        "doc" | "docx" | "rtf" | "rtfd" | "odt" | "html" | "htm" | "webarchive" | "wordml" => {
            let mut c = cmd("textutil");
            c.args(["-convert", "txt", "-stdout"]).arg(p);
            run(c, None, Duration::from_secs(60)).map_err(|e| format!("Could not read {}: {e}", name(p)))?
        }
        "xlsx" | "xlsm" => {
            let shared: Vec<String> = tags(&part(p, "xl/sharedStrings.xml"), "si").iter().map(|x| tags(x.1, "t").iter().map(|t| plain(t.1)).collect()).collect();
            let book = part(p, "xl/workbook.xml");
            let names: Vec<String> = tags(&book, "sheet").iter().map(|x| plain(attr(x.0, "name"))).collect();
            numbered(p, "xl/worksheets/").iter().enumerate().map(|(i, f)| format!("Sheet {}:\n{}", names.get(i).cloned().unwrap_or_else(|| (i + 1).to_string()), sheet(&part(p, f), &shared))).collect::<Vec<_>>().join("\n")
        }
        "pptx" => numbered(p, "ppt/slides/").iter().enumerate().map(|(i, f)| {
            let xml = part(p, f);
            let lines: Vec<String> = tags(&xml, "a:p").iter().map(|x| tags(x.1, "a:t").iter().map(|t| plain(t.1)).collect::<String>()).filter(|l| !l.trim().is_empty()).collect();
            format!("Slide {}:\n{}", i + 1, lines.join("\n"))
        }).collect::<Vec<_>>().join("\n\n"),
        "png" | "jpg" | "jpeg" | "heic" | "tif" | "tiff" | "gif" | "webp" | "bmp" => {
            if crate::record::unseen(p) {
                return Err("Not done: something the user keeps private is in that picture".into());
            }
            let pic = crate::ink::Picture::open(p).ok_or(format!("Could not open {}", name(p)))?;
            crate::ink::words(&pic, true).iter().map(|w| w.text.clone()).collect::<Vec<_>>().join(" ")
        }
        _ => {
            let bytes = fs::read(p).map_err(|e| format!("Could not read {}: {e}", name(p)))?;
            if bytes.iter().take(4000).any(|b| *b == 0) {
                return Err(format!("{} is not a document that can be read as text", name(p)));
            }
            let t = String::from_utf8_lossy(&bytes).to_string();
            if t.contains("PRIVATE KEY-----") {
                return keys();
            }
            t
        }
    })
}

fn read(a: &Value) -> Result<String, String> {
    let all = match a["files"].as_array() {
        Some(_) => whole(a)?,
        None => chosen(a)?,
    };
    let each = (PART / all.len().min(10)).max(500);
    let from = a["from"].as_u64().unwrap_or(0) as usize;
    let mut out = Vec::new();
    for p in all.iter().take(20) {
        let t = match text(p) {
            Ok(t) => t,
            Err(e) if all.len() > 1 => e,
            Err(e) => return Err(e),
        };
        let t = match s(a, "find") {
            Some(f) => {
                let low = f.to_lowercase();
                let hits: Vec<&str> = t.lines().filter(|l| l.to_lowercase().contains(&low)).take(40).collect();
                if hits.is_empty() { format!("\"{f}\" is not in it") } else { hits.join("\n") }
            }
            None => t,
        };
        let long = t.chars().count();
        let shown: String = t.chars().skip(from).take(each).collect();
        let more = if from + each < long { format!("\n[{} of {long} characters; go on with from {}]", from + each, from + each) } else { String::new() };
        out.push(if all.len() == 1 { shown + &more } else { format!("{}:\n{}{more}", name(p), shown.trim()) });
    }
    if all.len() > 20 {
        out.push(format!("[{} more files were not read]", all.len() - 20));
    }
    Ok(out.join("\n\n"))
}

pub fn tool() -> Value {
    json!({
        "do": { "type": "string", "enum": ["sort", "rename", "gather", "zip", "unzip", "big", "leftovers", "read", "pdf", "copy", "trash", "undo"], "description": "sort: the loose files of a folder into subfolders. rename: many at once. gather: find files and bring them together in into. big: what takes the most room. leftovers: what an app keeps in the Library. read: the text of PDF, Word, Excel, PowerPoint, pictures and text files. pdf: one PDF of documents, pictures and PDFs, in order. copy: a dated copy beside it, before you change a file that matters. undo: put back what was moved or renamed last." },
        "folder": { "type": "string", "description": "Like ~/Downloads: all files in it, unless match or files says which." },
        "files": { "type": "array", "items": { "type": "string" }, "description": "Full paths, instead of folder." },
        "match": { "type": "string", "description": "Only these: words in the name or *.pdf, several with commas." },
        "by": { "type": "string", "enum": ["kind", "day", "month", "year", "letter"], "description": "For sort. Default kind." },
        "groups": { "type": "object", "description": "For sort, instead of by: {\"Invoices\":\"invoice, *.pdf\"}, folder name to match." },
        "names": { "type": "object", "description": "For rename: {\"old.pdf\":\"new name\"}, as after reading them." },
        "to": { "type": "string", "description": "For rename, instead of names: a pattern with {name}, {n} and {date}, like Trip {n}." },
        "find": { "type": "string", "description": "For rename: what to replace in the names, with with. For read: only the lines with this." },
        "with": { "type": "string" },
        "into": { "type": "string", "description": "The folder or new file it goes to." },
        "text": { "type": "string", "description": "For gather: words that are in the file itself." },
        "days": { "type": "number", "description": "For gather: only changed in this many days." },
        "copy": { "type": "boolean", "description": "For gather: true copies instead of moves." },
        "app": { "type": "string", "description": "For leftovers." },
        "from": { "type": "integer", "description": "For read: go on at this character." }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(dir: &Path, names: &[&str]) {
        fs::create_dir_all(dir).unwrap();
        names.iter().for_each(|n| fs::write(dir.join(n), *n).unwrap());
    }

    fn there(dir: &Path) -> Vec<String> {
        let mut all = Vec::new();
        walk(dir, Instant::now() + Duration::from_secs(5), &mut |p, _| all.push(p.strip_prefix(dir).unwrap().display().to_string()));
        all.sort();
        all
    }

    // One test for all that keeps a book of what was moved: they would otherwise take each other's last one.
    #[test]
    fn moves_files_and_puts_them_back() {
        let hold = Hold::new().unwrap();
        unsafe { std::env::set_var("DIVE_FILES", hold.0.join("moved.json")) };
        let d = hold.0.join("loose");
        let f = d.display().to_string();
        let first = ["Photo.JPG", "a.pdf", "b.xlsx", "clip.mov", "half.crdownload", "notes", "photo 2.png"];
        put(&d, &first);
        put(&d.join("Pictures"), &["Photo.JPG"]);
        let before = there(&d);
        assert!(act(&json!({ "do": "sort", "folder": f })).unwrap().starts_with("Sorted 6 files in "));
        assert_eq!(there(&d), ["Documents/a.pdf", "Movies/clip.mov", "Other/notes", "Pictures/Photo 2.JPG", "Pictures/Photo.JPG", "Pictures/photo 2.png", "Spreadsheets/b.xlsx", "half.crdownload"].map(String::from));
        assert!(undo().unwrap().starts_with("Put back 6 files"));
        assert_eq!(there(&d), before);
        assert!(!d.join("Movies").exists() && d.join("Pictures").exists(), "only folders that were made for it go away");

        act(&json!({ "do": "sort", "folder": f, "groups": { "Mine": "photo", "Papers": ["*.pdf", "*.xlsx"] } })).unwrap();
        assert!(d.join("Mine/Photo.JPG").exists() && d.join("Papers/b.xlsx").exists() && d.join("notes").exists());
        undo().unwrap();
        assert_eq!(there(&d), before);

        let r = d.join("r");
        let g = r.display().to_string();
        put(&r, &["1.txt", "2.txt", "3.txt"]);
        act(&json!({ "do": "rename", "folder": g, "names": { "1.txt": "2", "2.txt": "3.txt", "3.txt": "1" } })).unwrap();
        assert_eq!(["1.txt", "2.txt", "3.txt"].map(|n| fs::read_to_string(r.join(n)).unwrap()), ["3.txt", "1.txt", "2.txt"]);
        undo().unwrap();
        assert_eq!(["1.txt", "2.txt", "3.txt"].map(|n| fs::read_to_string(r.join(n)).unwrap()), ["1.txt", "2.txt", "3.txt"]);
        act(&json!({ "do": "rename", "folder": g, "to": "Trip {n}" })).unwrap();
        assert_eq!(there(&r), ["Trip 1.txt", "Trip 2.txt", "Trip 3.txt"]);
        act(&json!({ "do": "rename", "folder": g, "find": "Trip", "with": "TRIP" })).unwrap();
        assert!(fs::read_dir(&r).unwrap().flatten().all(|e| e.file_name().to_string_lossy().starts_with("TRIP ")));
        undo().unwrap();
        undo().unwrap();
        assert_eq!(there(&r), ["1.txt", "2.txt", "3.txt"]);
        assert!(act(&json!({ "do": "rename", "folder": g, "names": { "1.txt": "../x" } })).is_ok_and(|_| r.join("..-x.txt").exists()) || !d.join("x.txt").exists());

        let into = hold.0.join("Found");
        assert!(act(&json!({ "do": "gather", "folder": f, "match": "*.pdf, *.xlsx", "into": into, "copy": true })).unwrap().starts_with("Copied 2 files"));
        assert!(act(&json!({ "do": "gather", "folder": f, "match": "*.pdf, *.xlsx", "into": into })).unwrap().starts_with("Moved 2 files"));
        assert_eq!(there(&into), ["a 2.pdf", "a.pdf", "b 2.xlsx", "b.xlsx"]);
        undo().unwrap();
        assert!(d.join("a.pdf").exists() && !into.join("a 2.pdf").exists());
        assert!(undo().is_err() || !hold.0.join("moved.json").exists() || moves().is_empty());
        unsafe { std::env::remove_var("DIVE_FILES") };
    }

    #[test]
    fn leaves_what_is_not_the_users_own() {
        for p in ["~", "~/Library/Mail", "~/.ssh", "/", "/System", "/Applications", "~/Documents/../Library", "/Volumes/Disk"] {
            assert!(own(&mac::expand(p)).is_err(), "{p}");
        }
        assert!(own(&mac::expand("~/Downloads")).is_ok() && own(&mac::expand("/Volumes/Disk/Photos")).is_ok());
        let throws = |p: &str| heap(&json!({ "files": [p] }));
        assert!(throws("~/Downloads").is_err() && throws("~/Library").is_err() && throws("/System/Library").is_err() && throws("~/nothing there").is_err());
    }

    #[test]
    fn names_by_pattern() {
        for (n, p, yes) in [("Invoice May.PDF", "*.pdf", true), ("Invoice May.pdf", "invoice", true), ("a.pdf.zip", "*.pdf", false), ("IMG_12.heic", "img_*.heic", true), ("x", "", false), ("ab", "a*b*c", false), ("abc", "a*b*c", true), ("aa", "aa*a", false)] {
            assert_eq!(fits(n, p), yes, "{n} {p}");
        }
    }

    #[test]
    fn packs_and_unpacks() {
        let hold = Hold::new().unwrap();
        let d = hold.0.join("Trip");
        put(&d, &["a.txt", "b.txt"]);
        let said = act(&json!({ "do": "zip", "folder": d })).unwrap();
        assert!(hold.0.join("Trip.zip").exists(), "{said}");
        act(&json!({ "do": "unzip", "files": [hold.0.join("Trip.zip")] })).unwrap();
        assert_eq!(there(&hold.0.join("Trip 2")), ["a.txt", "b.txt"]);
        act(&json!({ "do": "zip", "files": [d.join("a.txt"), d.join("b.txt")], "into": hold.0.join("Both.zip") })).unwrap();
        act(&json!({ "do": "unzip", "files": [hold.0.join("Both.zip")] })).unwrap();
        assert_eq!(there(&hold.0.join("Both")), ["a.txt", "b.txt"]);
        assert!(d.join("a.txt").exists());
        let kept = act(&json!({ "do": "copy", "files": [d.join("a.txt")] })).unwrap();
        assert!(kept.contains("a (copy 20") && fs::read_dir(&d).unwrap().count() == 3);
    }

    #[test]
    fn reads_documents_and_makes_a_pdf() {
        let hold = Hold::new().unwrap();
        let (txt, doc, out) = (hold.0.join("a.txt"), hold.0.join("b.docx"), hold.0.join("All.pdf"));
        fs::write(&txt, "Total 51,25\nThe dragon sleeps").unwrap();
        let mut c = cmd("textutil");
        c.args(["-convert", "docx", "-output"]).arg(&doc).arg(&txt);
        run(c, None, Duration::from_secs(20)).unwrap();
        assert!(text(&doc).unwrap().contains("The dragon sleeps"));
        let said = act(&json!({ "do": "pdf", "files": [doc, txt], "into": out })).unwrap();
        assert!(said.ends_with("2 pages"), "{said}");
        assert!(text(&out).unwrap().contains("51,25"));
        assert_eq!(act(&json!({ "do": "read", "files": [out], "find": "total" })).unwrap().matches("51,25").count(), 2);
        fs::write(hold.0.join("k.txt"), "-----BEGIN OPENSSH PRIVATE KEY-----\nabc").unwrap();
        assert!(text(&hold.0.join("k.txt")).is_err() && text(&home().join(".zshrc")).is_err());
    }

    #[test]
    fn reads_a_sheet_and_slides() {
        let shared = vec!["Name".to_string(), "Gold & silver".to_string()];
        let xml = r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"/><c r="C1" t="s"><v>1</v></c></row><row r="2"><c r="A2"><v>40</v></c><c r="B2"><f>SUM(A1:A2)</f><v>41.5</v></c></row></sheetData>"#;
        assert_eq!(sheet(xml, &shared), "A1 = Name | C1 = Gold & silver\nA2 = 40 | B2 = 41.5 (=SUM(A1:A2))\n");
        assert_eq!(tags("<a:t>x</a:t><a:tab/><a:t xml:space=\"p\">y &amp; z</a:t>", "a:t").iter().map(|t| plain(t.1)).collect::<Vec<_>>(), ["x", "y & z"]);
    }

    #[test]
    fn finds_what_an_app_left() {
        let hold = Hold::new().unwrap();
        for p in ["Caches/com.adobe.Photoshop", "Application Support/Adobe", "Preferences/com.apple.adobe.plist", "Logs/Other", "Containers/nl.maker.Dragon.helper", "Preferences/nl.maker.Dragonfly.plist"] {
            fs::create_dir_all(hold.0.join(p)).unwrap();
        }
        let names = |app: &str, id: &str| traces(&hold.0, app, id).iter().map(|p| name(p)).collect::<Vec<_>>();
        assert_eq!(names("Adobe", ""), ["Adobe", "com.adobe.Photoshop"]);
        assert_eq!(names("Dragon", "nl.maker.dragon"), ["nl.maker.Dragon.helper"]);
    }

    #[test]
    fn tells_the_largest() {
        let hold = Hold::new().unwrap();
        put(&hold.0.join("in"), &["small"]);
        fs::write(hold.0.join("in/large"), vec![0; 3_000_000]).unwrap();
        let said = act(&json!({ "do": "big", "folder": hold.0 })).unwrap();
        assert!(said.starts_with("Largest files:\n3.0 MB ") && said.contains("Largest folders:\n3.0 MB "), "{said}");
    }
}
