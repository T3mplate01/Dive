// The only assets fetched by the speech picker. Audio never passes through this module.
use crate::engine::{self, Shared, lock};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) struct Model {
    pub name: &'static str,
    pub backend: &'static str,
    pub file: &'static str,
    url: &'static str,
    sha: &'static str,
    limit: u64,
    approximate: u64,
}

pub(crate) fn model(profile: &str) -> Option<Model> {
    Some(match profile {
        "cohere" => Model {
            name: "Cohere Transcribe 2", backend: "cohere_v2",
            file: "cohere-transcribe-2-q5_k.gguf",
            url: "https://huggingface.co/cstr/cohere-transcribe-2.0-GGUF/resolve/main/cohere-transcribe-2-q5_k.gguf",
            sha: "f13ebce25f139a2cff7055b185a54238bc63f47f849ca41cedc5592a9761bb41",
            limit: 1_600_000_000, approximate: 1_520_000_000,
        },
        "nano" => Model {
            name: "Cohere Transcribe 2 Nano", backend: "cohere_v2",
            file: "cohere-transcribe-2-nano-q5_k.gguf",
            url: "https://huggingface.co/cstr/cohere-transcribe-2.0-nano-GGUF/resolve/main/cohere-transcribe-2-nano-q5_k.gguf",
            sha: "3382370e11f8bc6bf69e98873af20fc8fdb04f30bdc57521640f740405f5acbe",
            limit: 400_000_000, approximate: 339_000_000,
        },
        // Optional heavier experimental models: fixed public revisions + SHA-256.
        "musci" => Model {
            name: "Musci ASR (experimental)", backend: "qwen3",
            file: "musci-asr-qwen-1019-q8_0.gguf",
            url: "https://huggingface.co/cstr/musci-asr-qwen-1019-GGUF/resolve/19552b8eb42ef3ca15eb4c1c6543f57cb9f5f7b1/musci-asr-qwen-1019-q8_0.gguf",
            sha: "9ae6398b9c84765ca7f0df34ade7aae3dfc8fb05ae6dcdd24e4e83b3fc075971",
            limit: 2_510_000_000, approximate: 2_506_723_200,
        },
        "ark" => Model {
            name: "ARK-ASR 3B (experimental)", backend: "ark-asr",
            file: "ark-asr-3b-q4_k.gguf",
            url: "https://huggingface.co/cstr/ark-asr-3b-GGUF/resolve/3f228f0d7835ded6e73f399286695534001e4cb2/ark-asr-3b-q4_k.gguf",
            sha: "64cae5996cfe6cfa39f98d1bd086cf3a9c91b3a0c36f134f9aa3b457902af0e6",
            limit: 3_520_000_000, approximate: 3_519_284_928,
        },
        _ => return None,
    })
}

#[derive(Default)]
struct State { profile: String, phase: String, message: String, percent: u64 }
static STATE: Mutex<Option<State>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);

pub fn snapshot() -> Value {
    lock(&STATE).as_ref().map(|s| json!({"profile":s.profile,"phase":s.phase,"message":s.message,"percent":s.percent})).unwrap_or(json!({}))
}

fn publish(sh: &Shared, phase: &str, message: &str, percent: u64) {
    if let Some(s) = lock(&STATE).as_mut() {
        s.phase = phase.into(); s.message = message.into(); s.percent = percent;
    }
    sh.send(json!({"t":"speechDownload","download":snapshot()}));
}

pub fn cancel() { CANCEL.store(true, SeqCst); }

// Give a normal quit a chance to stop the transfer and remove its temporary file.
pub fn shutdown() {
    cancel();
    for _ in 0..40 {
        if snapshot()["phase"] != "running" { return; }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn auto(sh: Arc<Shared>) {
    if sh.local || !crate::prefs::is(&sh, "voice", "on") || lock(&sh.cfg).hearing != "cohere" { return; }
    start(sh, "cohere", true);
}

pub fn start(sh: Arc<Shared>, profile: &str, automatic: bool) {
    if sh.local || crate::mcp::dry() { return; }
    let Some(m) = model(profile) else { return };
    if crate::ears::has_cohere_model(profile) || !crate::ears::has_cohere_runtime() { return; }
    let mut state = lock(&STATE);
    if state.as_ref().is_some_and(|s| s.phase == "running" || (automatic && s.profile == profile)) { return; }
    CANCEL.store(false, SeqCst);
    *state = Some(State { profile: profile.into(), phase: "running".into(), message: "Starting download…".into(), percent: 0 });
    drop(state);
    let profile = profile.to_owned();
    std::thread::spawn(move || {
        publish(&sh, "running", "Starting download…", 0);
        match download(&sh, &m) {
            Ok(()) => {
                publish(&sh, "done", "Model downloaded and verified. Select its level to use it.", 100);
                crate::send_config(&sh);
                if crate::prefs::is(&sh, "voice", "on") && lock(&sh.cfg).hearing == profile { crate::start_ears(&sh, true); }
            }
            Err(e) if CANCEL.load(SeqCst) => publish(&sh, "cancelled", &format!("Download cancelled. {e}"), 0),
            Err(e) => publish(&sh, "failed", &e, 0),
        }
        crate::send_config(&sh);
    });
}

fn system_tool(name: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    return Ok(format!("/usr/bin/{name}"));
    #[cfg(windows)]
    {
        let path = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows system directory not found")?).join("System32").join(format!("{name}.exe"));
        path.to_str().map(str::to_owned).ok_or("Invalid Windows system directory".into())
    }
}

fn model_dir() -> PathBuf {
    engine::home().join(if cfg!(windows) { "AppData/Local/Dive/models" } else { "Library/Application Support/Dive/models" })
}

fn digest_matches(output: &str, expected: &str) -> bool {
    output.split_whitespace().any(|word| word.eq_ignore_ascii_case(expected))
}

fn verify(path: &Path, m: &Model, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut c = { let mut c = engine::cmd(&system_tool("shasum")?); c.args(["-a", "256"]).arg(path); c };
    #[cfg(windows)]
    let mut c = { let mut c = engine::cmd(&system_tool("certutil")?); c.arg("-hashfile").arg(path).arg("SHA256"); c };
    c.stdin(Stdio::null());
    let (ok, out, _) = engine::run_until(c, None, Duration::from_secs(600), cancelled).map_err(|_| "Could not verify the downloaded file".to_owned())?;
    if ok && digest_matches(&out, m.sha) { Ok(()) } else { Err("Model checksum failed. Nothing was installed; retry the download.".into()) }
}

struct Temp(PathBuf);
impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn download(sh: &Shared, m: &Model) -> Result<(), String> {
    if CANCEL.load(SeqCst) { return Err("No model was installed.".into()); }
    let dir = model_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create the models folder: {e}"))?;
    let final_path = dir.join(m.file);
    if final_path.exists() { return Ok(()); }
    // A unique sibling directory keeps partial data invisible to the recognizer.
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
    let temporary = dir.join(format!(".speech-download-{}-{stamp}", std::process::id()));
    fs::create_dir(&temporary).map_err(|e| e.to_string())?;
    let tmp = Temp(temporary);
    let path = tmp.0.join(m.file);
    let mut child = engine::cmd(&system_tool("curl")?).args([
        "-q", "--fail", "--silent", "--location", "--proto", "=https", "--proto-redir", "=https",
        "--connect-timeout", "20", "--max-time", "7200", "--max-filesize", &m.limit.to_string(),
        "--output",
    ]).arg(&path).arg(m.url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
      .spawn().map_err(|e| format!("Could not start download: {e}"))?;
    loop {
        if CANCEL.load(SeqCst) {
            let _ = child.kill(); let _ = child.wait(); return Err("No model was installed.".into());
        }
        let bytes = fs::metadata(&path).map(|p| p.len()).unwrap_or(0);
        if bytes > m.limit {
            let _ = child.kill(); let _ = child.wait(); return Err("Download exceeded the expected model size.".into());
        }
        match child.try_wait() {
            Ok(Some(s)) if s.success() => break,
            Ok(Some(_)) => return Err("Download failed. Check your connection or disk space and retry.".into()),
            Ok(None) => {}
            Err(e) => { let _ = child.kill(); let _ = child.wait(); return Err(format!("Download failed: {e}")); }
        }
        publish(sh, "running", &format!("Downloading model… {} MB", bytes / 1_000_000), (bytes * 100 / m.approximate).min(99));
        std::thread::sleep(Duration::from_secs(1));
    }
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() > m.limit { return Err("Model exceeded the expected size.".into()); }
    publish(sh, "running", "Verifying model checksum…", 99);
    verify(&path, m, &|| CANCEL.load(SeqCst))?;
    if CANCEL.load(SeqCst) { return Err("No model was installed.".into()); }
    if final_path.exists() { return Ok(()); }
    fs::rename(&path, final_path).map_err(|e| format!("Could not install the verified model: {e}"))
}

#[test]
fn catalog_and_checksum_are_fixed() {
    assert!(model("../model").is_none() && model("unrecognized").is_none());
    for name in ["nano", "cohere", "musci", "ark"] {
        let m = model(name).unwrap();
        assert!(m.url.starts_with("https://huggingface.co/cstr/") && m.url.ends_with(m.file));
        assert_eq!(m.sha.len(), 64);
        assert!(m.limit >= m.approximate && digest_matches(&format!("{}  file", m.sha), m.sha));
        assert!(!digest_matches("wrong checksum", m.sha));
    }
}


#[test]
fn rejects_corrupt_model_and_verifies_real_platform_checksum() {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = Temp(std::env::temp_dir().join(format!("dive-checksum-{}-{stamp}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let path = dir.0.join("test.gguf");
    let m = Model { name: "Test", backend: "", file: "test.gguf", url: "", sha: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824", limit: 5, approximate: 5 };
    fs::write(&path, b"hello").unwrap();
    assert!(verify(&path, &m, &|| false).is_ok());
    fs::write(&path, b"wrong").unwrap();
    assert!(verify(&path, &m, &|| false).is_err());
    let saved = dir.0.clone();
    drop(dir);
    assert!(!saved.exists());
}
