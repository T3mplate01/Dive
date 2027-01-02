use crate::engine::{beside, cmd, home, lock, run};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Ears {
    port: Mutex<Option<u16>>,
    child: Mutex<Option<Child>>,
    cohere_profile: Mutex<Option<String>>,
}

// How a multilingual model heard a clip: the language it picked, how likely English was, and its own words.
pub struct Lang {
    pub name: String,
    pub english: f64,
    pub text: String,
}

impl Lang {
    // Accented English can sound foreign to the language model, so this only flags a clip; the AI reads both versions and decides.
    pub fn note(&self) -> Option<String> {
        let mut c = self.name.chars();
        let name: String = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
        let text = self.text.trim();
        (self.name != "english" && self.english < 0.3 && !text.is_empty()).then(|| format!("[Sounded like {name}: \"{text}\"] "))
    }
}

const GUARD: [&str; 3] = ["ggml-base.bin", "ggml-small.bin", "ggml-tiny.bin"];

const FAST: [&str; 4] = ["ggml-small.en.bin", "ggml-base.en.bin", "ggml-small.bin", "ggml-base.bin"];
fn speech_file(profile: &str) -> Option<&'static str> {
    crate::speech_download::model(profile).map(|m| m.file)
}

fn find(names: &[&str]) -> Option<PathBuf> {
    let h = home();
    let dirs: &[&str] = if cfg!(windows) { &["AppData/Local/Dive/models", ".openclaw/models"] } else { &["Library/Application Support/Dive/models", ".openclaw/models", ".voicemode/services/whisper/models"] };
    names.iter().find_map(|n| dirs.iter().map(|d| h.join(d).join(n)).find(|p| p.exists()))
}

pub fn has_cohere_runtime() -> bool { beside("crispasr").is_some() }

pub fn has_cohere_model(profile: &str) -> bool {
    speech_file(profile).and_then(|f| find(&[f])).is_some() && has_cohere_runtime()
}

fn model() -> Option<PathBuf> {
    std::env::var("DIVE_MODEL").ok().map(PathBuf::from).filter(|p| p.exists()).or_else(|| find(&FAST))
}

fn secs(wav: &[u8]) -> f64 {
    wav.len().saturating_sub(44) as f64 / 32000.0
}

// Whisper always works through a 30 s window; for the small model a 10 s one is about twice as fast and, in tests, as accurate.
// Only one short size: a window sized to each clip made whisper-server drop all but the first phrase of some longer clips,
// depending on the sizes used before.
fn window(wav: &[u8]) -> Option<u32> {
    (secs(wav) <= 8.0).then_some(512)
}

fn vad_model() -> Option<PathBuf> {
    if cfg!(windows) {
        return find(&["ggml-silero-v6.2.0.bin"]);
    }
    let p = home().join(".openclaw/models/ggml-silero-v6.2.0.bin");
    p.exists().then_some(p)
}

// Whisper spells unfamiliar names by sound ("hey Dive" became "he does"); naming them up front fixes that.
pub const HINT: &str = "Hey Dive. Okay Dive, open Safari. Dive, how are you?";
pub const STOPS: &str = "Hey Dive, stop. Open Safari. Stop. Dive, how are you?";
// Without the bare words themselves: whisper writes down its hint when it hears next to nothing.
pub const UNMUTES: &str = "Hey Dive. Dive, mute the music. Hey Dive, how are you? Dive, unmute the call.";
// Cohere writes the name as "D" and "ive", and a hint pushes no single letter: only the words before it do that.
// Pushed harder than its usual 2, "Hi Dave" and "Hey guys" became "Dive" too.
const NAMES: &str = "Hey Dive,Hi Dive,Okay Dive,Dive";
const STOP: [&str; 3] = ["ggml-base.en.bin", "ggml-tiny.en.bin", "ggml-small.en.bin"];

// From here on the small model made no more mistakes than the large one on the same sentences.
const SURE: f64 = -0.1;
const SURE_WORD: f64 = 0.6;

const NO_MODEL: &str = if cfg!(windows) { "No speech model found. Put a whisper ggml model in %LOCALAPPDATA%\\Dive\\models" } else { "No speech model found. Put a whisper ggml model in ~/Library/Application Support/Dive/models/" };

impl Ears {
    pub fn start(&self) -> Result<(), String> {
        // Dive understands English only.
        self.serve(&model().ok_or(NO_MODEL)?, &["-l", "en", "-nt", "-sns"], "ears.pid", true, false)
    }

    // Beside the small one, which hears along while the user is still talking, this one decides what is in doubt.
    pub fn start_cohere(&self, profile: &str) -> Result<(), String> {
        let definition = crate::speech_download::model(profile).ok_or("unknown speech model")?;
        let m = find(&[definition.file]).ok_or("its model is missing")?;
        let tool = beside("crispasr").ok_or("its program is missing")?;
        let mut c = cmd(&tool);
        c.arg("--server").arg("-m").arg(m).args(["--backend", definition.backend, "-l", "en"]);
        let mut warmed = false;
        self.run(c, &tool, "cohere.pid", |port| {
            // The first clip takes more than a second, and one that is only silence is not worked on.
            let buzz: Vec<i16> = (0..16000).map(|i| (i % 100) * 40).collect();
            warmed = cohere(port, &crate::engine::wav(&buzz), Duration::from_secs(30)).is_ok();
        })?;
        // Don't advertise a new backend if its local API could not answer.
        if !warmed && matches!(profile, "musci" | "ark") {
            self.stop();
            return Err("The experimental model did not respond to its warm-up".into());
        }
        *lock(&self.cohere_profile) = Some(profile.into());
        Ok(())
    }

    pub fn using_cohere(&self, profile: &str) -> bool {
        self.ready() && !self.died() && lock(&self.cohere_profile).as_deref() == Some(profile)
    }

    // The smallest one only listens for "stop" while Dive is at work.
    pub fn start_stops(&self) -> Result<(), String> {
        self.serve(&find(&STOP).ok_or("no small speech model")?, &["-l", "en", "-nt", "-sns"], "stops.pid", false, false)
    }

    // A small multilingual model that only says which language a clip was in.
    pub fn start_guard(&self) -> Result<(), String> {
        let m = find(&GUARD).ok_or("no multilingual speech model")?;
        self.serve(&m, &["-l", "auto", "-nt"], "guard.pid", true, true)
    }

    pub fn language(&self, wav: &[u8]) -> Option<Lang> {
        let port = (*lock(&self.port))?;
        // Without second tries: over a sentence cut off halfway it took 2 s that way, and what came next had to wait.
        let how = [("response_format", "verbose_json"), ("temperature_inc", "0")];
        let v: serde_json::Value = serde_json::from_str(&post(port, wav, window(wav), &how).ok()?).ok()?;
        Some(Lang {
            name: v["language"].as_str()?.to_string(),
            english: v["language_probabilities"]["en"].as_f64().unwrap_or(0.0),
            text: tidy(v["text"].as_str().unwrap_or("")),
        })
    }

    fn serve(&self, m: &std::path::Path, args: &[&str], pid: &str, check: bool, prime: bool) -> Result<(), String> {
        let mut c = cmd("whisper-server");
        c.arg("-m").arg(m).args(args);
        if let Some(v) = vad_model().filter(|_| check) {
            c.arg("--vad").arg("-vm").arg(v);
        }
        self.run(c, "whisper-server", pid, |port| {
            // whisper-server crashes naming the language if the first clip it ever gets has no speech in it;
            // one clip read without the speech check gives it a language to name.
            if prime {
                let _ = post(port, &crate::engine::wav(&[0; 16000]), Some(512), &[("response_format", "verbose_json"), ("vad", "false")]);
            }
        })
    }

    fn run(&self, mut c: Command, program: &str, pid: &str, warm: impl FnOnce(u16)) -> Result<(), String> {
        let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
        c.args(["--host", "127.0.0.1", "--port", &port.to_string()]);
        let pidfile = crate::engine::own_dir().join(pid);
        crate::engine::end_left(&pidfile, &format!("{program} "));
        let child = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        let _ = std::fs::write(&pidfile, child.id().to_string());
        *lock(&self.child) = Some(child);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) && !self.ended() {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                warm(port);
                *lock(&self.port) = Some(port);
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.stop();
        Err("The speech server did not start".into())
    }

    pub fn ready(&self) -> bool {
        lock(&self.port).is_some()
    }

    fn ended(&self) -> bool {
        lock(&self.child).as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(Some(_))))
    }

    // True when the server was up and has since stopped by itself.
    pub fn died(&self) -> bool {
        self.ready() && self.ended()
    }

    pub fn stop(&self) {
        *lock(&self.port) = None;
        *lock(&self.cohere_profile) = None;
        if let Some(mut c) = lock(&self.child).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    pub fn hear(&self, wav: &[u8]) -> Result<String, String> {
        let port = *lock(&self.port);
        match port.map(|p| post(p, wav, window(wav), &[("response_format", "text"), ("prompt", HINT)])) {
            Some(Ok(t)) => Ok(tidy(&t)),
            _ => cli(wav),
        }
    }

    // What Cohere hears, or nothing when it is not there or too slow. One that hangs is ended, and so starts again.
    pub fn decide(&self, wav: &[u8], late: Duration) -> Option<String> {
        let port = (*lock(&self.port))?;
        // Experimental choices get a bounded extra budget. Rapid recognizers and stop handling
        // stay unchanged. A timed-out model still falls back to the existing quick path.
        let heavy = matches!(lock(&self.cohere_profile).as_deref(), Some("musci" | "ark"));
        let extra = if heavy { Duration::from_secs(3) } else { Duration::ZERO };
        let (t0, limit) = (Instant::now(), late + extra + Duration::from_secs_f64(secs(wav) / 10.0));
        let heard = cohere(port, wav, limit);
        if heard.is_err()
            && t0.elapsed() >= limit
            && *lock(&self.port) == Some(port)
            && let Some(c) = lock(&self.child).as_mut()
        {
            let _ = c.kill();
        }
        heard.ok().filter(|text| !heavy || !text.trim().is_empty())
    }

    // What it hears without first checking for speech, which takes a third of the time, and whether it is sure of every word.
    pub fn glimpse(&self, wav: &[u8], hint: &str) -> Option<(String, bool)> {
        let port = (*lock(&self.port))?;
        let how = [("response_format", "verbose_json"), ("no_language_probabilities", "true"), ("vad", "false"), ("prompt", hint)];
        let v: serde_json::Value = serde_json::from_str(&post(port, wav, window(wav), &how).ok()?).ok()?;
        Some((tidy(v["text"].as_str()?), sure(&v)))
    }
}

fn sure(v: &serde_json::Value) -> bool {
    let least = |v: &serde_json::Value, k: &str, least: f64| v[k].as_f64().is_some_and(|p| p >= least);
    v["segments"].as_array().is_some_and(|all| {
        !all.is_empty() && all.iter().all(|s| least(s, "avg_logprob", SURE) && s["words"].as_array().is_some_and(|w| !w.is_empty() && w.iter().all(|w| least(w, "probability", SURE_WORD))))
    })
}

fn tidy(t: &str) -> String {
    crate::words::addresses(&t.split_whitespace().collect::<Vec<_>>().join(" "))
}

// Two seconds of speech take it 0.13 s, a minute 1.5 s.
pub const LATE: Duration = Duration::from_secs(1);

fn cohere(port: u16, wav: &[u8], limit: Duration) -> Result<String, String> {
    ask(port, "/v1/audio/transcriptions", wav, &[("response_format", "text"), ("language", "en"), ("hotwords", NAMES)], limit).map(|t| tidy(&t))
}

// The language check sends no hint: English words in it would tilt every guess toward English.
fn post(port: u16, wav: &[u8], ctx: Option<u32>, how: &[(&str, &str)]) -> Result<String, String> {
    let ctx = ctx.map(|n| n.to_string());
    let how: Vec<(&str, &str)> = how.iter().copied().chain([("temperature", "0")]).chain(ctx.as_deref().map(|n| ("audio_ctx", n))).collect();
    ask(port, "/inference", wav, &how, Duration::from_secs(30))
}

fn ask(port: u16, path: &str, wav: &[u8], how: &[(&str, &str)], limit: Duration) -> Result<String, String> {
    const B: &str = "divebound7d1f";
    let mut body = format!("--{B}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.wav\"\r\nContent-Type: audio/wav\r\n\r\n").into_bytes();
    body.extend_from_slice(wav);
    for (k, v) in how {
        body.extend_from_slice(format!("\r\n--{B}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}").as_bytes());
    }
    body.extend_from_slice(format!("\r\n--{B}--\r\n").as_bytes());
    let mut s = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(limit)).and_then(|_| s.set_write_timeout(Some(limit))).map_err(|e| e.to_string())?;
    let head = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: multipart/form-data; boundary={B}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    s.write_all(head.as_bytes()).and_then(|_| s.write_all(&body)).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    s.read_to_end(&mut out).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out);
    let (status, rest) = text.split_once("\r\n\r\n").ok_or("bad reply from speech server")?;
    if !status.starts_with("HTTP/1.1 200") {
        return Err(status.lines().next().unwrap_or("speech server error").to_string());
    }
    Ok(rest.to_string())
}

fn cli(wav: &[u8]) -> Result<String, String> {
    let m = model().ok_or(NO_MODEL)?;
    let tmp = crate::engine::own_dir().join("work").join(format!("u{}.wav", std::process::id()));
    std::fs::write(&tmp, wav).map_err(|e| e.to_string())?;
    let mut c = cmd("whisper-cli");
    c.arg("-m").arg(&m).arg("-f").arg(&tmp).args(["-nt", "-np", "-sns", "-l", "en", "--prompt", HINT]);
    if let Some(n) = window(wav) {
        c.arg("-ac").arg(n.to_string());
    }
    if let Some(v) = vad_model() {
        c.arg("--vad").arg("-vm").arg(v);
    }
    let out = run(c, None, Duration::from_secs(60));
    let _ = std::fs::remove_file(&tmp);
    Ok(tidy(&out?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_fits_the_clip() {
        let clip = |secs: usize| vec![0u8; 44 + secs * 32000];
        assert_eq!((window(&clip(2)), window(&clip(8)), window(&clip(9))), (Some(512), Some(512), None));
    }

    // Something that takes the sound and never answers, answers, or is not there.
    #[test]
    fn a_silent_cohere_is_ended_and_not_waited_for() {
        let clip = crate::engine::wav(&[900; 16000]);
        let e = Ears::default();
        assert_eq!(e.decide(&clip, LATE), None);
        let (l, gone) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port());
        *lock(&e.port) = Some(gone);
        *lock(&e.child) = Some(cmd("sleep").arg("30").spawn().unwrap());
        assert_eq!(e.decide(&clip, LATE), None);
        assert!(!e.died());
        *lock(&e.port) = Some(l.local_addr().unwrap().port());
        let t0 = Instant::now();
        assert_eq!(e.decide(&clip, LATE), None);
        assert!(t0.elapsed() < Duration::from_secs(3), "{:?}", t0.elapsed());
        std::thread::sleep(Duration::from_millis(200));
        assert!(e.died());
        std::thread::spawn(move || {
            for s in l.incoming().skip(1).flatten() {
                let mut s = s;
                let mut all = Vec::new();
                let mut b = [0u8; 65536];
                while !String::from_utf8_lossy(&all).ends_with("divebound7d1f--\r\n") {
                    let n = s.read(&mut b).unwrap();
                    all.extend_from_slice(&b[..n]);
                }
                let asked = String::from_utf8_lossy(&all);
                assert!(asked.starts_with("POST /v1/audio/transcriptions ") && asked.contains("Okay Dive") && asked.contains("name=\"language\"\r\n\r\nen"));
                s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 14\r\n\r\nOpen  Safari.\n").unwrap();
            }
        });
        assert_eq!(e.decide(&clip, LATE).as_deref(), Some("Open Safari."));
        e.stop();
    }

    #[test]
    fn cohere_profiles_have_distinct_weights_and_track_the_running_server() {
        assert_eq!(speech_file("nano"), Some("cohere-transcribe-2-nano-q5_k.gguf"));
        assert_eq!(speech_file("cohere"), Some("cohere-transcribe-2-q5_k.gguf"));
        assert_eq!(speech_file("musci"), Some("musci-asr-qwen-1019-q8_0.gguf"));
        assert_eq!(speech_file("ark"), Some("ark-asr-3b-q4_k.gguf"));
        assert_eq!(crate::speech_download::model("musci").unwrap().backend, "qwen3");
        assert_eq!(crate::speech_download::model("ark").unwrap().backend, "ark-asr");
        assert!(speech_file("fast").is_none());
        let e = Ears::default();
        assert!(!e.using_cohere("nano"));
        *lock(&e.port) = Some(1);
        *lock(&e.cohere_profile) = Some("nano".into());
        assert!(e.using_cohere("nano") && !e.using_cohere("cohere"));
        e.stop();
        assert!(!e.using_cohere("nano") && lock(&e.cohere_profile).is_none());
    }

    #[test]
    fn is_sure_only_of_every_word() {
        let heard = |lp: f64, words: &[f64]| serde_json::json!({ "segments": [{ "avg_logprob": lp, "words": words.iter().map(|p| serde_json::json!({ "probability": p })).collect::<Vec<_>>() }] });
        assert!(sure(&heard(-0.03, &[0.99, 0.8])));
        assert!(!sure(&heard(-0.03, &[0.99, 0.4])) && !sure(&heard(-0.3, &[0.99, 0.8])) && !sure(&heard(-0.03, &[])));
        assert!(!sure(&serde_json::json!({ "segments": [] })) && !sure(&serde_json::json!({})));
    }

    #[test]
    fn notices_a_server_that_stopped() {
        let e = Ears::default();
        assert!(!e.died());
        *lock(&e.port) = Some(1);
        *lock(&e.child) = Some(cmd("sleep").arg("30").spawn().unwrap());
        assert!(!e.died());
        let mut c = cmd("true").spawn().unwrap();
        c.wait().unwrap();
        let mut old = lock(&e.child).replace(c).unwrap();
        let _ = old.kill().and_then(|_| old.wait());
        assert!(e.died());
        e.stop();
        assert!(!e.died());
    }

    #[test]
    fn only_clearly_foreign_clips_get_a_note() {
        let l = |name: &str, english: f64, text: &str| Lang { name: name.into(), english, text: text.into() };
        assert_eq!(l("dutch", 0.009, "Mam, waar is mijn telefoon?").note().as_deref(), Some("[Sounded like Dutch: \"Mam, waar is mijn telefoon?\"] "));
        assert_eq!(l("dutch", 0.43, "Open safari plezier.").note(), None);
        assert_eq!(l("english", 0.2, "Open Safari.").note(), None);
        assert_eq!(l("german", 0.01, " ").note(), None);
    }
}
