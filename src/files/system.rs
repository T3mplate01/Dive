use super::{PathBuf, ending, fs, name};
use crate::engine::{cmd, home, run};
use std::path::Path;
use std::time::Duration;

pub const UNFIT: [char; 2] = ['/', ':'];
pub const BIN: &str = "Trash";
pub const KEEPS: &str = "the user's Library";
pub const TOPS: [&str; 9] = ["Desktop", "Documents", "Downloads", "Library", "Movies", "Music", "Pictures", "Public", "Applications"];

pub fn theirs(p: &Path, home: &Path) -> bool {
    p.starts_with(home) && p != home && !p.starts_with(home.join("Library")) || p.starts_with("/Volumes") && p.components().count() > 3 || ["/tmp", "/private/tmp", "/private/var/folders", "/var/folders"].iter().any(|t| p.starts_with(t) && p != Path::new(t))
}

pub fn veiled(_: &Path) -> bool {
    false
}

pub fn library() -> PathBuf {
    home().join("Library")
}

// What an app left behind is named one by one, never a whole part of the Library.
pub fn left(p: &Path) -> bool {
    p.strip_prefix(library()).is_ok_and(|r| r.components().count() == 2)
}

pub fn app(p: &Path) -> bool {
    p.starts_with("/Applications") && ending(p) == "app"
}

pub fn days(all: &[PathBuf]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for some in all.chunks(500) {
        let mut c = cmd("/usr/bin/stat");
        c.args(["-f", "%Sm", "-t", "%Y-%m-%d"]).args(some);
        out.extend(run(c, None, Duration::from_secs(20))?.lines().map(String::from));
    }
    Ok(out)
}

// Whether it could not be moved because it goes to another disk.
pub fn elsewhere(e: &std::io::Error, _from: &Path, _to: &Path) -> bool {
    e.raw_os_error() == Some(18)
}

pub fn copy(how: &str, from: &Path, to: &Path) -> std::io::Result<bool> {
    Ok(std::process::Command::new("/bin/cp").arg(how).arg(from).arg(to).status()?.success())
}

pub fn takes(m: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    m.blocks() * 512
}

// The files in a folder with these words in them.
pub fn holding(dir: &Path, words: &str) -> Result<Vec<PathBuf>, String> {
    let mut c = cmd("mdfind");
    c.arg("-onlyin").arg(dir).arg(format!("kMDItemTextContent == \"*{words}*\"cd"));
    Ok(run(c, None, Duration::from_secs(20))?.lines().map(PathBuf::from).collect())
}

pub fn pack(src: &Path, itself: bool, to: &Path) -> Result<(), String> {
    let mut c = cmd("ditto");
    c.args(["-c", "-k", "--sequesterRsrc"]);
    if itself {
        c.arg("--keepParent");
    }
    c.arg(src).arg(to);
    run(c, None, Duration::from_secs(600)).map(drop)
}

pub fn unpack(p: &Path, to: &Path) -> Result<(), String> {
    let mut c = if ending(p) == "zip" { cmd("ditto") } else { cmd("tar") };
    if ending(p) == "zip" {
        c.args(["-x", "-k"]).arg(p).arg(to);
    } else {
        c.arg("-xf").arg(p).arg("-C").arg(to);
    }
    run(c, None, Duration::from_secs(600)).map(drop)
}

pub fn traces_of(app: &str, there: Option<&Path>) -> Vec<PathBuf> {
    let id = there.map(|p| {
        let mut c = cmd("defaults");
        c.arg("read").arg(p.join("Contents/Info")).arg("CFBundleIdentifier");
        run(c, None, Duration::from_secs(5)).unwrap_or_default().trim().to_lowercase()
    });
    traces(&library(), app, id.as_deref().unwrap_or(""))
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

pub fn trash(all: &[PathBuf]) -> Result<(), String> {
    let mut c = cmd("/usr/bin/trash");
    c.args(all);
    run(c, None, Duration::from_secs(120)).map(drop)
}

const PDF: &str = include_str!("../js/pdf.js");
const TEXT: &str = "ObjC.import('PDFKit');function run(a){const d=$.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(a[0]));if(d.isNil()||d.isLocked)throw new Error('locked or damaged');return d.pageCount+'\\n'+(d.string.js||'')}";

fn script(js: &str) -> std::process::Command {
    let mut c = cmd("osascript");
    c.args(["-l", "JavaScript", "-e", js]);
    c
}

// One PDF of all of them; gives how many pages it has.
pub fn bind(to: &Path, part: &Path, all: &[PathBuf]) -> Result<String, String> {
    let mut c = script(PDF);
    c.arg(to).arg(part).args(all);
    run(c, None, Duration::from_secs(180))
}

// How many pages a PDF has, and on the next lines its text.
pub fn paper(p: &Path) -> Result<String, String> {
    let mut c = script(TEXT);
    c.arg(p);
    run(c, None, Duration::from_secs(60))
}

pub fn document(p: &Path) -> Result<String, String> {
    let mut c = cmd("textutil");
    c.args(["-convert", "txt", "-stdout"]).arg(p);
    run(c, None, Duration::from_secs(60))
}

pub fn part(zip: &Path, inner: &str) -> String {
    let mut c = cmd("unzip");
    c.arg("-p").arg(zip).arg(inner);
    run(c, None, Duration::from_secs(30)).unwrap_or_default()
}

// The names of what is in an archive, one on each line.
pub fn inside(zip: &Path) -> String {
    let mut c = cmd("unzip");
    c.arg("-Z1").arg(zip);
    run(c, None, Duration::from_secs(30)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::Hold;
    use super::*;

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
}
