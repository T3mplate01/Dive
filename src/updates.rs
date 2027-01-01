// Notify only. The response cannot choose a URL to open or a program to run.
use crate::engine::{Shared, cmd, run};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

const RELEASES: &str = "https://github.com/T3mplate01/Dive/releases";

pub fn open() {
    #[cfg(target_os = "macos")]
    let _ = cmd("/usr/bin/open").arg(RELEASES).spawn();
    #[cfg(windows)]
    let _ = crate::os::launch(RELEASES, None);
}

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let d = parts.next()?;
        if !d.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = d.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}

fn latest() -> Option<(String, bool)> {
    #[cfg(target_os = "macos")]
    let mut c = cmd("/usr/bin/curl");
    #[cfg(windows)]
    let mut c = {
        let windows = std::path::PathBuf::from(std::env::var_os("SystemRoot")?);
        cmd(windows.join("System32").join("curl.exe").to_str()?)
    };
    c.args([
        "-q",
        "--silent",
        "--max-time",
        "8",
        "--max-filesize",
        "1048576",
        "https://api.github.com/repos/T3mplate01/Dive/releases/latest",
    ]);
    let data: Value = serde_json::from_str(&run(c, None, Duration::from_secs(10)).ok()?).ok()?;
    if data["message"] == "Not Found" {
        return Some(("No public release found.".into(), false));
    }
    let tag = data["tag_name"].as_str()?;
    let newer = version(tag)? > version(env!("CARGO_PKG_VERSION"))?;
    Some((
        if newer {
            format!("Dive {tag} is available.")
        } else {
            "You're up to date.".into()
        },
        newer,
    ))
}

pub fn check(sh: Arc<Shared>) {
    if crate::mcp::dry() {
        return;
    }
    std::thread::spawn(move || {
        let (text, newer) =
            latest().unwrap_or_else(|| ("Could not check GitHub. Try again later.".into(), false));
        sh.send(json!({"t":"release","text":text,"newer":newer}));
    });
}

#[test]
fn compares_only_numeric_release_tags() {
    assert!(version("v1.10.0") > version("1.9.4"));
    for s in ["1.0", "v2.0.0-beta", "1.0.0.0", "v1.0.0/url"] {
        assert!(version(s).is_none());
    }
}
