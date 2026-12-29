use super::{PathBuf, ending, fs, name, plain, stopped, walk};
use crate::engine::{cmd, home, run};
use crate::ink::Picture;
use crate::mac;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, Prefix};
use std::time::{Duration, Instant};
use windows::Win32::Storage::IndexServer::{CHUNK_TEXT, IFILTER_INIT_APPLY_INDEX_ATTRIBUTES, IFILTER_INIT_CANON_PARAGRAPHS, IFILTER_INIT_CANON_SPACES, IFilter, LoadIFilter, STAT_CHUNK};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName};
use windows::core::{HSTRING, Interface, PWSTR};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

pub const UNFIT: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
pub const BIN: &str = "Recycle Bin";
pub const KEEPS: &str = "the user's AppData";
pub const TOPS: [&str; 10] = ["Desktop", "Documents", "Downloads", "AppData", "Videos", "Music", "Pictures", "OneDrive", "Saved Games", "Favorites"];

fn drive(p: &Path) -> Option<u8> {
    match p.components().next()? {
        Component::Prefix(x) => match x.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => Some(d.to_ascii_uppercase()),
            _ => None,
        },
        _ => None,
    }
}

// Windows does not care about the size of letters.
fn under(p: &Path, dir: &Path) -> bool {
    let mut all = p.components();
    dir.components().all(|d| all.next().is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(d.as_os_str()))) && all.next().is_some()
}

pub fn theirs(p: &Path, home: &Path) -> bool {
    let system = std::env::var_os("SystemDrive").and_then(|d| d.to_string_lossy().bytes().next()).unwrap_or(b'C').to_ascii_uppercase();
    // Folders the user put elsewhere, like Documents on another disk, are on one that is not the system's.
    let other = drive(p).is_some_and(|d| d != system) && p.components().count() > 2 && !["$recycle.bin", "system volume information", "windowsapps", "program files", "program files (x86)"].iter().any(|n| p.components().nth(2).is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(n)));
    under(p, home) && !under(p, &library()) && !p.as_os_str().eq_ignore_ascii_case(library().as_os_str()) || other || under(p, &std::env::temp_dir())
}

// What Windows and the apps put in folders and do not show.
pub fn veiled(p: &Path) -> bool {
    const HIDDEN: u32 = 2;
    const SYSTEM: u32 = 4;
    fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & (HIDDEN | SYSTEM) != 0)
}

pub fn library() -> PathBuf {
    home().join("AppData")
}

// What an app left behind is named one by one, never a whole part of what all apps keep, or of what is Windows' own.
pub fn left(p: &Path) -> bool {
    let Ok(r) = p.strip_prefix(library()) else { return false };
    let all: Vec<String> = r.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    let own = |n: &str| ["microsoft", "windows"].iter().any(|w| n == *w || n.starts_with(&format!("{w}.")) || n.starts_with("microsoftwindows."));
    match &all[..] {
        [_, name] => !own(name) && !["packages", "programs", "temp", "connecteddevicesplatform", "publishers"].contains(&name.as_str()),
        [_, maker, name] => !own(maker) && !own(name) && maker != "temp",
        _ => false,
    }
}

// Apps are taken off by Windows itself, not by throwing a file away.
pub fn app(_: &Path) -> bool {
    false
}

pub fn days(all: &[PathBuf]) -> Result<Vec<String>, String> {
    let day = |p: &PathBuf| {
        let at = fs::metadata(p).and_then(|m| m.modified()).ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(crate::engine::date(Some(at.as_secs() as i64), "%Y-%m-%d"))
    };
    Ok(all.iter().filter_map(day).collect())
}

pub fn elsewhere(e: &std::io::Error, from: &Path, to: &Path) -> bool {
    const OTHER_DISK: i32 = 17;
    e.raw_os_error() == Some(OTHER_DISK) || drive(from) != drive(to)
}

pub fn copy(_how: &str, from: &Path, to: &Path) -> std::io::Result<bool> {
    let about = fs::symlink_metadata(from)?;
    if !about.is_dir() {
        // Keeps the time it was changed by itself.
        return fs::copy(from, to).map(|_| true);
    }
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        copy(_how, &e.path(), &to.join(e.file_name()))?;
    }
    Ok(true)
}

pub fn takes(m: &fs::Metadata) -> u64 {
    m.len()
}

// The files in a folder with these words in them, from Windows' own index, or by reading them where that has nothing.
pub fn holding(dir: &Path, words: &str) -> Result<Vec<PathBuf>, String> {
    let words = words.replace('\'', "''");
    let ask = format!("SELECT System.ItemPathDisplay FROM SystemIndex WHERE SCOPE='file:{}' AND CONTAINS('\"{words}*\"')", dir.display().to_string().replace('\\', "/").replace('\'', "''"));
    let script = format!("$r=New-Object -ComObject ADODB.Recordset; $r.Open({}, \"Provider=Search.CollatorDSO;Extended Properties='Application=Windows'\"); while (-not $r.EOF) {{ [string]$r.Fields.Item(0).Value; $r.MoveNext() }}", mac::quote(&ask));
    let known: Vec<PathBuf> = mac::powershell(&script, 15).unwrap_or_default().lines().map(PathBuf::from).filter(|p| p.is_file()).collect();
    if !known.is_empty() {
        return Ok(known);
    }
    let (until, want) = (Instant::now() + Duration::from_secs(12), words.to_lowercase());
    let mut found = Vec::new();
    walk(dir, until, &mut |p, m| {
        const READS: [&str; 14] = ["txt", "md", "csv", "html", "htm", "json", "xml", "docx", "odt", "xlsx", "pptx", "pdf", "rtf", "log"];
        if m.is_file() && m.len() < 20_000_000 && READS.contains(&ending(p).as_str()) && super::text(p).is_ok_and(|t| t.to_lowercase().contains(&want)) {
            found.push(p.to_path_buf());
        }
    });
    Ok(found)
}

pub fn pack(src: &Path, itself: bool, to: &Path) -> Result<(), String> {
    fn add(z: &mut ZipWriter<fs::File>, p: &Path, name: &str) -> Result<(), String> {
        if stopped() {
            return Err(super::STOPPED.into());
        }
        let m = fs::metadata(p).map_err(|e| e.to_string())?;
        if m.is_dir() {
            if !name.is_empty() {
                z.add_directory(name, SimpleFileOptions::default()).map_err(|e| e.to_string())?;
            }
            for e in fs::read_dir(p).map_err(|e| e.to_string())? {
                let e = e.map_err(|e| e.to_string())?;
                let inner = e.file_name().to_string_lossy().to_string();
                add(z, &e.path(), &if name.is_empty() { inner } else { format!("{name}/{inner}") })?;
            }
            return Ok(());
        }
        z.start_file(name, SimpleFileOptions::default().large_file(m.len() > 4_000_000_000)).map_err(|e| e.to_string())?;
        std::io::copy(&mut fs::File::open(p).map_err(|e| e.to_string())?, z).map(drop).map_err(|e| e.to_string())
    }
    let mut z = ZipWriter::new(fs::File::create(to).map_err(|e| e.to_string())?);
    add(&mut z, src, &if itself || src.is_file() { name(src) } else { String::new() })?;
    z.finish().map(drop).map_err(|e| e.to_string())
}

pub fn unpack(p: &Path, to: &Path) -> Result<(), String> {
    if ending(p) == "zip" {
        return ZipArchive::new(fs::File::open(p).map_err(|e| e.to_string())?).and_then(|mut z| z.extract(to)).map_err(|e| e.to_string());
    }
    let mut c = cmd("C:\\Windows\\System32\\tar.exe");
    c.arg("-xf").arg(p).arg("-C").arg(to);
    run(c, None, Duration::from_secs(600)).map(drop)
}

pub fn traces_of(app: &str, _there: Option<&Path>) -> Vec<PathBuf> {
    let common = std::env::var_os("ProgramData").map(PathBuf::from);
    let mut all: Vec<PathBuf> = ["Roaming", "Local", "LocalLow", "Local\\Packages", "Local\\Programs"].iter().flat_map(|d| traces(&library().join(d), app)).collect();
    all.extend(common.iter().flat_map(|d| traces(d, app)));
    all.sort();
    all.dedup();
    all
}

// In a folder, and in those of the makers in it.
fn traces(dir: &Path, app: &str) -> Vec<PathBuf> {
    let bare = |t: &str| t.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let want = bare(app);
    let is = |p: &Path| {
        let n = name(p).to_lowercase();
        want.len() > 2 && !n.starts_with("microsoft") && (bare(&n) == want || n.split(['.', '_']).any(|x| bare(x) == want))
    };
    let inside = |d: &Path| fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let mut all = Vec::new();
    for p in inside(dir) {
        if is(&p) {
            all.push(p);
        } else if p.is_dir() && !name(&p).eq_ignore_ascii_case("microsoft") && !name(&p).eq_ignore_ascii_case("packages") {
            all.extend(inside(&p).into_iter().filter(|p| p.is_dir() && is(p)));
        }
    }
    all
}

// What the shell and the papers' readers do has to run on a thread that is only theirs.
fn alone<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let r = std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let r = f();
        CoUninitialize();
        r
    });
    r.join().unwrap_or_else(|_| Err("Windows stopped it".into()))
}

pub fn trash(all: &[PathBuf]) -> Result<(), String> {
    let mine = all.to_vec();
    alone(move || unsafe {
        let said = |e: windows::core::Error| e.message();
        let go: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(said)?;
        // Where there is no bin, as on a stick, Windows asks the user first.
        go.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).map_err(said)?;
        for p in &mine {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(p.as_path()), None).map_err(said)?;
            go.DeleteItem(&item, None).map_err(said)?;
        }
        go.PerformOperations().map_err(said)?;
        if go.GetAnyOperationsAborted().is_ok_and(|a| a.as_bool()) || mine.iter().any(|p| fs::symlink_metadata(p).is_ok()) {
            return Err("something still uses it, or it was not allowed".into());
        }
        Ok(())
    })
}

fn html(p: &Path) -> Result<String, String> {
    let escaped = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    if ["html", "htm"].contains(&ending(p).as_str()) {
        return fs::read_to_string(p).map_err(|e| e.to_string());
    }
    let lines = super::text(p)?;
    let mono = !["docx", "doc", "odt", "rtf"].contains(&ending(p).as_str());
    let style = if mono { "font:10.5pt Consolas,monospace" } else { "font:11pt Calibri,'Segoe UI',sans-serif;line-height:1.4" };
    Ok(format!("<!doctype html><meta charset=utf-8><body style=\"margin:0;{style};white-space:pre-wrap;overflow-wrap:anywhere\">{}", escaped(&lines)))
}

// A document as Word itself makes it, where that is there; else its text on paper.
fn printed(p: &Path, part: &Path) -> Result<(), String> {
    if ["docx", "doc", "rtf", "odt"].contains(&ending(p).as_str()) {
        let script = format!(
            "$t=[type]::GetTypeFromProgID('Word.Application'); if (-not $t) {{ throw 'none' }}; $w=[Activator]::CreateInstance($t); try {{ $w.Visible=$false; $w.DisplayAlerts=0; $d=$w.Documents.Open({},$false,$true,$false); $d.ExportAsFixedFormat({},17); $d.Close(0) }} finally {{ $w.Quit(0) }}",
            mac::quote(&p.display().to_string()), mac::quote(&part.display().to_string())
        );
        if mac::powershell(&script, 90).is_ok() && part.is_file() {
            return Ok(());
        }
    }
    let page = part.with_extension("html");
    fs::write(&page, html(p)?).map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    c.arg("print").arg(&page).arg(part);
    run(c, None, Duration::from_secs(60)).map(drop)
}

// One page as large as the picture on it.
pub fn pictured(pic: &Picture) -> Result<Document, String> {
    let jpeg = pic.jpeg().ok_or("it is no picture")?;
    let (w, h) = (pic.w as i64, pic.h as i64);
    let mut d = Document::with_version("1.5");
    let image = d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode" }, jpeg).with_compression(false));
    let draws = d.add_object(Stream::new(dictionary! {}, format!("q {w} 0 0 {h} 0 0 cm /P Do Q").into_bytes()));
    let pages = d.new_object_id();
    let page = d.add_object(dictionary! { "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), w.into(), h.into()], "Contents" => draws, "Resources" => dictionary! { "XObject" => dictionary! { "P" => image } } });
    d.objects.insert(pages, dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into());
    let top = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    d.trailer.set("Root", top);
    Ok(d)
}

// What a page has from the groups it is in, it needs itself once it is in another.
fn whole_page(d: &Document, id: ObjectId) -> Option<Dictionary> {
    let mut page = d.get_dictionary(id).ok()?.clone();
    let mut up = page.get(b"Parent").and_then(Object::as_reference).ok();
    for _ in 0..50 {
        let Some(group) = up.and_then(|u| d.get_dictionary(u).ok()) else { break };
        for k in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
            if !page.has(k) && let Ok(v) = group.get(k) {
                page.set(k, v.clone());
            }
        }
        up = group.get(b"Parent").and_then(Object::as_reference).ok();
    }
    Some(page)
}

// One PDF of all of them; gives how many pages it has.
pub fn bind(to: &Path, part: &Path, all: &[PathBuf]) -> Result<String, String> {
    const PICTURES: [&str; 9] = ["png", "jpg", "jpeg", "heic", "tif", "tiff", "gif", "bmp", "webp"];
    let mut out = Document::with_version("1.7");
    let (group, mut kids) = (out.new_object_id(), Vec::new());
    for p in all {
        let failed = |e: String| format!("could not read {}: {e}", name(p));
        let mut d = match ending(p).as_str() {
            "pdf" => Document::load(p).map_err(|e| failed(e.to_string()))?,
            e if PICTURES.contains(&e) => Picture::open(p).ok_or("it is no picture".to_string()).and_then(|p| pictured(&p)).map_err(failed)?,
            _ => {
                let _ = fs::remove_file(part);
                printed(p, part).map_err(failed)?;
                Document::load(part).map_err(|e| failed(e.to_string()))?
            }
        };
        if d.is_encrypted() {
            return Err(failed("it is locked".into()));
        }
        d.renumber_objects_with(out.max_id + 1);
        out.max_id = d.max_id;
        for id in d.get_pages().into_values() {
            let mut page = whole_page(&d, id).ok_or_else(|| failed("a page is damaged".into()))?;
            page.set("Parent", group);
            d.objects.insert(id, page.into());
            kids.push(Object::from(id));
        }
        out.objects.extend(d.objects);
    }
    let n = kids.len();
    out.objects.insert(group, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => n as i64 }.into());
    let top = out.add_object(dictionary! { "Type" => "Catalog", "Pages" => group });
    out.trailer.set("Root", top);
    out.prune_objects();
    out.compress();
    out.save(to).map_err(|e| format!("could not write {}: {e}", name(to)))?;
    Ok(n.to_string())
}

// What Windows itself reads out of a file for its search.
fn filtered(p: &Path) -> Result<String, String> {
    let path = HSTRING::from(p);
    alone(move || unsafe {
        let mut raw = std::ptr::null_mut();
        LoadIFilter(&path, None, &mut raw).map_err(|e| e.message())?;
        let f = IFilter::from_raw(raw);
        let mut flags = 0;
        f.Init((IFILTER_INIT_CANON_PARAGRAPHS.0 | IFILTER_INIT_CANON_SPACES.0 | IFILTER_INIT_APPLY_INDEX_ATTRIBUTES.0) as u32, &[], &mut flags);
        let (mut out, mut misses) = (String::new(), 0);
        let until = Instant::now() + Duration::from_secs(50);
        while Instant::now() < until && misses < 100 {
            const NO_MORE: u32 = 0x8004_1700;
            let mut chunk = STAT_CHUNK::default();
            let r = f.GetChunk(&mut chunk);
            if r < 0 {
                if r as u32 == NO_MORE {
                    break;
                }
                misses += 1;
                continue;
            }
            if chunk.flags.0 & CHUNK_TEXT.0 == 0 {
                continue;
            }
            if !out.is_empty() && !out.ends_with('\n') {
                out.push(if chunk.breakType.0 >= 3 { '\n' } else { ' ' });
            }
            loop {
                let mut buf = vec![0u16; 8192];
                let mut n = buf.len() as u32 - 1;
                if f.GetText(&mut n, PWSTR(buf.as_mut_ptr())) < 0 {
                    break;
                }
                out += &String::from_utf16_lossy(&buf[..n as usize]).replace("\r\n", "\n").replace(['\r', '\u{2029}'], "\n").replace('\0', "");
            }
        }
        if out.trim().is_empty() { Err("nothing in it can be read".into()) } else { Ok(out) }
    })
}

// How many pages a PDF has, and on the next lines its text.
pub fn paper(p: &Path) -> Result<String, String> {
    let d = Document::load(p).ok();
    let pages: Vec<u32> = d.iter().flat_map(|d| d.get_pages().into_keys()).collect();
    let text = filtered(p).ok().or_else(|| d.as_ref()?.extract_text(&pages).ok());
    if text.is_none() && d.is_none() { Err("locked or damaged".into()) } else { Ok(format!("{}\n{}", pages.len(), text.unwrap_or_default())) }
}

// The words of a document that is XML inside, with a new line after each paragraph.
fn flow(xml: &str, text: Option<&str>, ends: &[&str], tabs: &[&str], breaks: &[&str]) -> String {
    let (mut out, mut takes) = (String::new(), text.is_none());
    for part in xml.split('<').skip(1) {
        let (tag, after) = part.split_once('>').unwrap_or((part, ""));
        let bare = tag.trim_end_matches('/').split([' ', '\n', '\r', '\t']).next().unwrap_or("");
        if let Some(t) = text {
            takes = bare == t && !tag.ends_with('/');
        }
        if ends.contains(&bare) || breaks.contains(&bare) {
            out.push('\n');
        } else if tabs.contains(&bare) {
            out.push('\t');
        } else if bare == "text:s" {
            out.push(' ');
        }
        if takes {
            out += &plain(after);
        }
    }
    out
}

pub fn document(p: &Path) -> Result<String, String> {
    match ending(p).as_str() {
        "docx" => {
            let xml = part(p, "word/document.xml");
            if xml.is_empty() { Err("it is damaged or locked".into()) } else { Ok(flow(&xml, Some("w:t"), &["/w:p"], &["w:tab"], &["w:br", "w:cr"])) }
        }
        "odt" => {
            let xml = part(p, "content.xml");
            let body = xml.split_once("<office:text").and_then(|x| x.1.split_once('>')).map(|x| x.1).ok_or("it is damaged or locked")?;
            Ok(flow(&format!("<x>{body}"), None, &["/text:p", "/text:h"], &["text:tab"], &["text:line-break"]))
        }
        "html" | "htm" => {
            let all = fs::read(p).map_err(|e| e.to_string())?;
            let mut page = String::from_utf8_lossy(&all).to_string();
            for (open, end) in [("<!--", "-->"), ("<script", "</script>"), ("<style", "</style>")] {
                while let Some(i) = page.to_ascii_lowercase().find(open) {
                    let to = page[i..].to_ascii_lowercase().find(end).map_or(page.len(), |n| i + n + end.len());
                    page.replace_range(i..to, "");
                }
            }
            let text = flow(&format!("<x>{}", page.replace(['\r', '\n'], " ")), None, &["/p", "/div", "/li", "/tr", "/h1", "/h2", "/h3", "/h4", "/title"], &["/td", "/th"], &["br"]);
            Ok(text.replace("&nbsp;", " ").replace("&#39;", "'"))
        }
        "webarchive" | "rtfd" => Err("only a Mac can read that".into()),
        _ => filtered(p),
    }
}

pub fn part(zip: &Path, inner: &str) -> String {
    let read = || {
        let mut z = ZipArchive::new(fs::File::open(zip).ok()?).ok()?;
        let mut out = Vec::new();
        z.by_name(inner).ok()?.take(200_000_000).read_to_end(&mut out).ok()?;
        Some(String::from_utf8_lossy(&out).trim_start_matches('\u{feff}').to_string())
    };
    read().unwrap_or_default()
}

// The names of what is in an archive, one on each line.
pub fn inside(zip: &Path) -> String {
    fs::File::open(zip).ok().and_then(|f| ZipArchive::new(f).ok()).map(|z| z.file_names().flatten().collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::{Hold, act, heap, own};
    use super::*;
    use serde_json::json;

    #[test]
    fn leaves_what_is_not_the_users_own() {
        for p in ["~", "~\\AppData\\Local\\Discord", "~\\.ssh", "C:\\", "C:\\Windows\\System32", "C:\\Program Files\\x", "~\\Documents\\..\\AppData", "Z:\\"] {
            assert!(own(&mac::expand(p)).is_err(), "{p}");
        }
        assert!(own(&mac::expand("~\\Downloads")).is_ok() && own(Path::new("Z:\\Photos")).is_ok() && own(&home().join("downloads").join("x")).is_ok());
        let throws = |p: &str| heap(&json!({ "files": [p] }));
        assert!(throws("~\\AppData").is_err() && throws("~\\AppData\\Local\\Temp").is_err() && throws("C:\\Windows").is_err() && throws("~\\nothing there").is_err());
        let l = |p: &str| left(&library().join(p));
        assert!(l("Roaming\\Discord") && l("Local\\Adobe\\Photoshop") && l("Local\\Packages\\Spotify_x"));
        assert!(!l("Local") && !l("Local\\Microsoft") && !l("Roaming\\Microsoft\\Windows") && !l("Local\\Packages") && !l("Local\\Packages\\Microsoft.X") && !l("Local\\a\\b\\c"));
    }

    #[test]
    fn finds_what_an_app_left() {
        let hold = Hold::new().unwrap();
        for p in ["Adobe\\Photoshop", "Discord", "Microsoft\\Discord", "Spotify.Spotify_zp", "Dragonfly"] {
            fs::create_dir_all(hold.0.join(p)).unwrap();
        }
        let names = |app: &str| traces(&hold.0, app).iter().map(|p| name(p)).collect::<Vec<_>>();
        assert_eq!((names("Photoshop"), names("Discord"), names("Spotify"), names("Dragon")), (vec!["Photoshop".to_string()], vec!["Discord".into()], vec!["Spotify.Spotify_zp".into()], vec![]));
    }

    #[test]
    fn reads_documents_and_makes_a_pdf() {
        let xml = "<w:p><w:r><w:t>Total</w:t><w:tab/><w:t xml:space=\"preserve\">51,25 &amp; more</w:t></w:r></w:p><w:p><w:pPr/><w:t>The dragon sleeps</w:t></w:p>";
        assert_eq!(flow(xml, Some("w:t"), &["/w:p"], &["w:tab"], &["w:br"]), "Total\t51,25 & more\nThe dragon sleeps\n");
        let hold = Hold::new().unwrap();
        let docx = hold.0.join("b.docx");
        fs::create_dir_all(hold.0.join("x\\word")).unwrap();
        fs::write(hold.0.join("x\\word\\document.xml"), xml).unwrap();
        pack(&hold.0.join("x"), false, &hold.0.join("x.zip")).unwrap();
        fs::rename(hold.0.join("x.zip"), &docx).unwrap();
        assert!(super::super::text(&docx).unwrap().contains("The dragon sleeps"));
        let (page, picture, both) = (hold.0.join("a.pdf"), hold.0.join("p.png"), hold.0.join("All.pdf"));
        fs::write(&picture, Picture { w: 40, h: 20, px: vec![200; 40 * 20 * 4] }.png().unwrap()).unwrap();
        assert_eq!(bind(&page, &hold.0.join("part.pdf"), std::slice::from_ref(&picture)).as_deref(), Ok("1"));
        assert_eq!(bind(&both, &hold.0.join("part.pdf"), &[page.clone(), picture, page]).as_deref(), Ok("3"));
        let d = Document::load(&both).unwrap();
        assert!(d.get_pages().len() == 3 && d.get_pages().into_values().all(|p| whole_page(&d, p).unwrap().has(b"Resources")));
        fs::write(hold.0.join("k.txt"), "-----BEGIN OPENSSH PRIVATE KEY-----\nabc").unwrap();
        assert!(super::super::text(&hold.0.join("k.txt")).is_err());
    }

    #[test]
    fn puts_in_the_bin_what_can_be_taken_out_again() {
        let hold = Hold::new().unwrap();
        let f = hold.0.join("a dragon.txt");
        fs::write(&f, "x").unwrap();
        assert_eq!(act(&json!({ "do": "trash", "files": [f] })).as_deref(), Ok("Put in the Recycle Bin: a dragon.txt"));
        assert!(!f.exists());
    }
}
