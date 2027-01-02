use crate::engine::{Config, LONGEST, STOPPED, Who, apart, b64, cmd, end_tree, home, lock, patience, system};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

pub enum Ev {
    // The CLI has taken this many of the messages sent to it.
    Echo(usize),
    // The AI starts to think once more.
    Round,
    Delta(String),
    Tool(String),
    // It writes the same thing over and over.
    Loops,
    // There is no internet connection.
    Lost,
    // A step of a plan that is still being written: the number of the call, which step it is, and the step.
    Step(String, usize, Value),
    // All steps it wrote down in one answer, and whether it goes on from what is there after them.
    Written(String, Vec<Value>, bool),
    // The quick one leaves the hard part of the order to the stronger one: what that has to do.
    Over(String),
    // Which tool, what it said, and whether it failed.
    ToolDone(String, String, bool),
    Done(Result<String, String>),
}

pub struct Claude {
    // A new conversation still needs the recap of what came before.
    pub new: bool,
    // Screenshots so far; each one makes every later answer read more.
    pub shots: usize,
    // When it got a message that has not been listened to yet.
    pub asked: Option<Instant>,
    // The last thing it was told, when that was not what the user said.
    pub misheard: Option<String>,
    quick: bool,
    // The size of the conversation in tokens, the most this model can hold, and the size of the pictures in it.
    held: Arc<[AtomicUsize; 3]>,
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Ev>,
}

pub const UNCLEAR: &str = "It is not clear to it what they mean";

// What a mind has no use for.
const MIND_WRITES: &str = "mcp__dive__do,mcp__dive__click,mcp__dive__type_text,mcp__dive__press_keys";

// One request can carry 32 MB, and the pictures are by far the most of it.
const PICTURES: usize = 24_000_000;
// Every step sends all of them again: 4 MB, about 45 pictures, made each one 0.6 s later, and as many words nothing.
const HEAVY: usize = 1_200_000;
// Room for one long task on top of a conversation that is almost full, and for the summing up to stay out of the way.
const SPARE: usize = 100_000;

impl Claude {
    // A mind only answers questions; the others are the hands.
    pub fn spawn(work: &Path, cfg: &Config, who: Who) -> Result<Self, String> {
        let (mind, quick) = (matches!(who, Who::Mind | Who::QuickMind), matches!(who, Who::Quick));
        let mut c = cmd("claude");
        // Claude Code has no switch that really turns off Haiku's thinking: with `--thinking disabled` it still thought in 9 of 16 orders. What it does with old thoughts has to go along, or the request is refused.
        if cfg.effort == "none" && cfg.quick() {
            c.env("CLAUDE_CODE_EXTRA_BODY", r#"{"thinking":{"type":"disabled"},"context_management":null}"#);
        }
        // Without this, Claude Code spends about 1.4 s after every answer on background traffic, and the next question waits for it.
        c.env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
        // Only what is new goes along with each step, instead of every picture so far. Claude Code does this by itself, but not without that traffic.
        c.env("CLAUDE_CODE_TETHER_LIVE", "1");
        // Near this it sums the conversation up in the middle of an order, which then takes 13 seconds. Dive starts a new one before that, between two orders.
        c.env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", (cfg.memory * 1000 + SPARE).to_string());
        // Without this, a call comes only once all of it is written, and its first step waits for the last.
        c.env("CLAUDE_CODE_ENABLE_FINE_GRAINED_TOOL_STREAMING", "1");
        c.current_dir(work)
            .args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--replay-user-messages"])
            .args(["--model", &cfg.claude_model, "--effort", if cfg.effort == "none" { "low" } else { &cfg.effort }]).args(told(work, system(cfg.words, &cfg.theirs(), who))?).args(["--setting-sources", "project", "--no-session-persistence"])
            .args(["--disable-slash-commands", "--strict-mcp-config", "--mcp-config", &mcp_config(mind), "--add-dir"])
            .arg(work)
            // The hands write down all they do: with anything to call, they often began with a call that did nothing.
            .args(if mind { &["--disallowedTools", MIND_WRITES, "--tools", "Read,WebSearch", "--allowedTools", "Read", "WebSearch", "mcp__dive"][..] } else { &["--tools", ""] })
            // The newest Sonnet, Opus and Fable think all the same.
            .args(if cfg.effort == "none" { &["--thinking", "disabled"][..] } else { &[] })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c.spawn().map_err(|e| format!("Could not start Claude: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        // Claude Code answers this with the models this account can pick, without a request to the AI.
        let hello = json!({ "type": "control_request", "request_id": "models", "request": { "subtype": "initialize" } });
        writeln!(stdin, "{hello}").map_err(|e| e.to_string())?;
        let out = child.stdout.take().ok_or("no stdout")?;
        let (tx, rx) = mpsc::channel();
        let held = Arc::new([const { AtomicUsize::new(0) }; 3]);
        let count = held.clone();
        std::thread::spawn(move || {
            // Only Dive's own Mac tools are actions; reading a photo or loading a skill is not an answer by itself.
            let mut acts = std::collections::HashMap::new();
            let fresh = || crate::plan::Written::by(quick);
            // Only the first call of a message can start early: a later one waits for those before it.
            let (mut calls, mut plan) = (0, None);
            let (mut message, mut told, mut lines) = (String::new(), 0, fresh());
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                let ev = &v["event"];
                if v["type"] == "rate_limit_event" {
                    crate::usage::heard(&v["rate_limit_info"]);
                }
                // It would go on trying by itself for three minutes, without a word.
                if v["subtype"] == "api_retry" && v["error_status"].is_null() && !crate::net::up("claude") {
                    let _ = tx.send(Ev::Lost);
                }
                if ev["type"] == "message_start" && v["parent_tool_use_id"].is_null() {
                    if !mind {
                        crate::ahead::answers();
                    }
                    let u = &ev["message"]["usage"];
                    count[0].store(["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"].iter().filter_map(|k| u[k].as_u64()).sum::<u64>() as usize, SeqCst);
                } else if v["type"] == "user" && v["isReplay"] != true {
                    // The line itself holds every picture twice.
                    count[2].fetch_add(v["message"].to_string().len(), SeqCst);
                } else if let Some(most) = v["modelUsage"].as_object().and_then(|m| m.values().filter_map(|u| u["contextWindow"].as_u64()).max()) {
                    count[1].store(most as usize, SeqCst);
                }
                match ev["type"].as_str() {
                    Some("message_start") => {
                        (calls, plan) = (0, None);
                        (message, told, lines) = (ev["message"]["id"].as_str().unwrap_or("").to_string(), 0, fresh());
                    }
                    Some("content_block_start") if ev["content_block"]["type"] == "tool_use" => {
                        calls += 1;
                        plan = (calls == 1 && ev["content_block"]["name"] == "mcp__dive__do").then(|| (ev["content_block"]["id"].as_str().unwrap_or("").to_string(), 0, crate::plan::Steps::default()));
                    }
                    Some("content_block_stop") => {
                        plan = None;
                        lines.end();
                    }
                    _ => {}
                }
                let written = ev["delta"]["type"] == "text_delta" && !mind;
                let words = if written { lines.push(ev["delta"]["text"].as_str().unwrap_or("")) } else { ev["delta"]["text"].as_str().unwrap_or("").to_string() };
                if lines.loops() {
                    lines = fresh();
                    let _ = tx.send(Ev::Loops);
                }
                for step in &lines.steps[told..] {
                    let _ = tx.send(Ev::Step(message.clone(), told, step.clone()));
                    told += 1;
                }
                if ev["type"] == "message_delta" && lines.unsure() {
                    lines.over = Some(if lines.steps.is_empty() {
                        format!("{UNCLEAR}; it would have asked: \"{}\". Work out what they most likely mean, look at the screen if that helps, and do it. Ask only when you cannot find out either", lines.asks())
                    } else {
                        format!("It did the steps above and then gave up: \"{}\". Look whether that is so, find another way, and do what is left of the order", lines.asks())
                    });
                }
                let words = if ev["type"] == "message_delta" { words + &lines.rest() } else { words };
                if ev["type"] == "message_delta" && (told > 0 || lines.look) {
                    let all = std::mem::take(&mut lines);
                    told = 0;
                    let _ = tx.send(Ev::Written(message.clone(), all.steps, all.look));
                    lines.over = all.over;
                }
                if ev["type"] == "message_delta" && let Some(what) = lines.over.take() {
                    let _ = tx.send(Ev::Over(what));
                }
                if let Some((id, n, steps)) = plan.as_mut().filter(|_| ev["delta"]["type"] == "input_json_delta") {
                    for step in steps.push(ev["delta"]["partial_json"].as_str().unwrap_or("")) {
                        let _ = tx.send(Ev::Step(id.clone(), *n, step));
                        *n += 1;
                    }
                }
                let sent = match v["type"].as_str() {
                    Some("stream_event") if ev["type"] == "message_start" && v["parent_tool_use_id"].is_null() => tx.send(Ev::Round),
                    Some("stream_event") if ev["type"] == "content_block_delta" && ev["delta"]["type"] == "text_delta" => if words.is_empty() { Ok(()) } else { tx.send(Ev::Delta(words)) },
                    Some("stream_event") if ev["type"] == "content_block_start" && ev["content_block"]["type"] == "text" => tx.send(Ev::Delta(" ".into())),
                    // The final result lands about a second after the text ends; a block's end is enough to show its last sentence.
                    Some("stream_event") if ev["type"] == "content_block_stop" => tx.send(Ev::Delta(" ".into())),
                    Some("assistant") => v["message"]["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "tool_use").try_for_each(|c| {
                        let full = c["name"].as_str().unwrap_or("");
                        if let Some(tool) = full.strip_prefix("mcp__dive__").filter(|t| !looks(t)) {
                            acts.insert(c["id"].as_str().unwrap_or("").to_string(), tool.to_string());
                        }
                        tx.send(Ev::Tool(format!("{} {}", full.trim_start_matches("mcp__dive__"), c["input"])))
                    }),
                    Some("user") if v["isReplay"] == true => tx.send(Ev::Echo(taken(&v))),
                    Some("control_response") => {
                        let ids: Vec<String> = v["response"]["response"]["models"].as_array().into_iter().flatten().filter_map(|m| exact(m["resolvedModel"].as_str()?)).collect();
                        if !ids.is_empty() {
                            *lock(&OFFERED) = ids;
                        }
                        Ok(())
                    }
                    Some("user") => v["message"]["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "tool_result").filter_map(|c| Some((acts.remove(c["tool_use_id"].as_str().unwrap_or(""))?, c))).try_for_each(|(tool, c)| {
                        let text = match &c["content"] {
                            Value::String(t) => t.clone(),
                            Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(" "),
                            _ => String::new(),
                        };
                        tx.send(Ev::ToolDone(tool, text, c["is_error"] == true))
                    }),
                    Some("result") => {
                        let text = v["result"].as_str().unwrap_or("").to_string();
                        tx.send(Ev::Done(if v["is_error"] == true { Err(if text.is_empty() { "Claude returned an error".into() } else { text }) } else { Ok(text) }))
                    }
                    _ => Ok(()),
                };
                if sent.is_err() {
                    return;
                }
            }
            let _ = tx.send(Ev::Done(Err("Claude stopped. Is it signed in?".into())));
        });
        Ok(Self { new: true, shots: 0, asked: None, misheard: None, quick, held, child, stdin, rx })
    }

    // Whether a new conversation should take over: this one is as long as it may get, or as this model can hold.
    pub fn full(&self, most: usize) -> bool {
        let [held, room, pictures] = [0, 1, 2].map(|i| self.held[i].load(SeqCst));
        held >= most.min(if room == 0 { most } else { room.saturating_sub(SPARE / 2) }) || pictures >= PICTURES
    }

    // Whether its old pictures make it slow, long before it is full.
    pub fn heavy(&self) -> bool {
        self.held[2].load(SeqCst) >= HEAVY
    }

    pub fn ask(&mut self, text: &str) -> Result<(), String> {
        self.ask_about(text, &[])
    }

    // An AI that does not think gets the very first order of a conversation wrong far more often than the next ones.
    pub fn prime(&mut self) {
        let start = Instant::now();
        if self.ask(&format!("[Nobody said anything; this only keeps you ready. Reply only {}]", crate::engine::QUIET)).is_ok() {
            while start.elapsed() < Duration::from_secs(6) && !matches!(self.next(Duration::from_millis(50)), Ok(Ev::Done(_)) | Err(RecvTimeoutError::Disconnected)) {}
        }
    }

    pub fn ask_about(&mut self, text: &str, jpegs: &[Vec<u8>]) -> Result<(), String> {
        self.show(text, jpegs.iter().map(|j| json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": b64(j) } })).collect())
    }

    pub fn show(&mut self, text: &str, mut all: Vec<Value>) -> Result<(), String> {
        if let Some(sh) = crate::aside::APP.get() {
            crate::local::status(sh, if all.is_empty() { "Sending context to Claude" } else { "Sending images to Claude" });
        }
        self.shots += all.len();
        self.held[2].fetch_add(all.iter().filter_map(|p| p["source"]["data"].as_str()).map(str::len).sum(), SeqCst);
        let text = if self.quick { text.replace(crate::list::BY_NUMBER, crate::list::BY_NAME) } else { text.into() };
        all.push(json!({ "type": "text", "text": text }));
        let line = json!({ "type": "user", "message": { "role": "user", "content": all } });
        writeln!(self.stdin, "{line}").and_then(|_| self.stdin.flush()).map_err(|_| "Claude stopped. Is it signed in?".to_string())
    }

    // Ends an answer nobody waits for. False if it does not end, and then this one is of no use any more.
    pub fn take_back(&mut self, text: String) -> bool {
        self.misheard = Some(text);
        // Steps that are only written down do not wait for Dive, so it may be done already.
        if self.rx.try_iter().any(|ev| matches!(ev, Ev::Done(_))) {
            return true;
        }
        self.interrupt();
        let start = Instant::now();
        while let Some(left) = Duration::from_secs(2).checked_sub(start.elapsed()) {
            match self.next(left) {
                Ok(Ev::Done(_)) => return true,
                // Before it had taken the message, the first one did nothing.
                Ok(Ev::Echo(_)) => self.interrupt(),
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        false
    }

    pub fn next(&self, wait: Duration) -> Result<Ev, RecvTimeoutError> {
        self.rx.recv_timeout(wait)
    }

    pub fn interrupt(&mut self) {
        let line = json!({ "type": "control_request", "request_id": format!("stop-{}", crate::engine::now()), "request": { "subtype": "interrupt" } });
        let _ = writeln!(self.stdin, "{line}").and_then(|_| self.stdin.flush());
    }
}

// What was sent while it answered comes back as one message, with a text for each: counted as one, Dive waited 90 seconds for the others.
fn taken(v: &Value) -> usize {
    v["message"]["content"].as_array().map_or(1, |c| c.iter().filter(|p| p["type"] == "text").count().max(1))
}

impl Drop for Claude {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(target_os = "macos")]
fn told(_work: &Path, all: String) -> Result<[String; 2], String> {
    Ok(["--system-prompt".into(), all])
}

// Windows starts nothing with more than 32,767 letters after its name.
#[cfg(windows)]
fn told(work: &Path, all: String) -> Result<[String; 2], String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    all.hash(&mut h);
    let file = work.join(format!("told-{:x}.txt", h.finish()));
    if !file.is_file() {
        std::fs::write(&file, all).map_err(|e| e.to_string())?;
    }
    Ok(["--system-prompt-file".into(), file.display().to_string()])
}

fn me() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "dive".into())
}

fn mcp_config(mind: bool) -> String {
    if mind { json!({ "mcpServers": { "dive": { "command": me(), "args": ["mcp", "mind"] } } }) } else { json!({ "mcpServers": {} }) }.to_string()
}

// What the user does not see happen: what they get is the answer after it.
fn looks(tool: &str) -> bool {
    ["screenshot", "look_at", "look_up", "recall", "watch", "browser", "wait_for_change"].contains(&tool)
}

// What a line of ChatGPT's progress means to Dive: an action on the Mac that starts or ended. Like Claude's, a screenshot is no result to show.
fn progress(v: &Value) -> Option<Ev> {
    let i = &v["item"];
    if i["type"] != "mcp_tool_call" || i["server"] != "dive" {
        return None;
    }
    let tool = i["tool"].as_str()?;
    match v["type"].as_str()? {
        "item.started" => Some(Ev::Tool(format!("{tool} {}", i["arguments"]))),
        "item.completed" if !looks(tool) => {
            let said: Vec<&str> = i["result"]["content"].as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect();
            let text = if said.is_empty() { i["error"]["message"].as_str().unwrap_or("").to_string() } else { said.join(" ") };
            Some(Ev::ToolDone(tool.to_string(), text, i["status"] == "failed" || !i["error"].is_null() || i["result"]["isError"] == true))
        }
        _ => None,
    }
}

// ChatGPT says nothing while it thinks, which takes longer at high effort.
const THINKS: Duration = Duration::from_secs(120);

#[allow(clippy::too_many_arguments)]
// Beside the user's own work it may only look things up: nothing it reads there can make it touch the Mac.
pub fn codex(work: &Path, prompt: &str, jpegs: &[Vec<u8>], cfg: &Config, ended: Option<Instant>, stop: &dyn Fn() -> bool, waiting: &dyn Fn() -> bool, on: &mut dyn FnMut(Ev)) -> Result<String, String> {
    let aside = ended.is_none();
    let mark = |key, value| {
        if let Some(e) = ended { crate::trip::phase(e, key, value); }
    };
    mark("bytes", Some(prompt.len()));
    mark("images", Some(jpegs.len()));
    mark("image_bytes", Some(jpegs.iter().map(Vec::len).sum()));
    static INVOCATION: AtomicUsize = AtomicUsize::new(0);
    let id = INVOCATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let files = work.join(format!("codex-{}-{id}", std::process::id()));
    std::fs::create_dir(&files).map_err(|e| e.to_string())?;
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let _cleanup = Cleanup(files.clone());
    let out = files.join("reply.txt");
    let mut c = cmd("codex");
    c.current_dir(work).args(["exec", "--json", "--skip-git-repo-check", "--ephemeral", "-s", "read-only", "-c"]).arg(format!("model_reasoning_effort={:?}", if cfg.effort == "none" { "low" } else { &cfg.effort })).arg("-o").arg(&out);
    let model = if cfg.codex_model.is_empty() { codex_own() } else { cfg.codex_model.clone() };
    if !model.is_empty() {
        c.arg("-m").arg(model);
    }
    // ChatGPT's own connections, like the one to Outlook, would get around what Dive checks, shows and stops.
    c.arg("--ignore-user-config");
    for own in ["apps", "plugins", "remote_plugin", "computer_use", "browser_use", "browser_use_external", "in_app_browser", "image_generation", "multi_agent", "hooks", "memories"] {
        c.arg("-c").arg(format!("features.{own}=false"));
    }
    c.arg("-c").arg(format!("service_tier={:?}", if cfg.fast_mode == "on" { "fast" } else { "default" }));
    c.arg("-c").arg(format!("mcp_servers.dive.command={:?}", me())).arg("-c").arg(if aside { "mcp_servers.dive.args=[\"mcp\",\"mind\"]" } else { "mcp_servers.dive.args=[\"mcp\"]" });
    if aside {
        c.arg("-c").arg("mcp_servers.dive.enabled_tools=[\"look_up\"]");
    }
    c.arg("-c").arg("mcp_servers.dive.default_tools_approval_mode=\"approve\"");
    // ChatGPT's own shell is read-only here, and it would pick that one over Dive's.
    c.args(["-c", "features.shell_tool=false", "-c", "features.unified_exec=false"]);
    // It would be told that files are read-only, which holds for that shell alone, and then not even try with Dive's.
    c.args(["-c", "include_permissions_instructions=false", "-c", "include_environment_context=false"]);
    for (i, j) in jpegs.iter().enumerate() {
        let file = files.join(format!("picture-{i}.jpg"));
        std::fs::write(&file, j).map_err(|e| e.to_string())?;
        c.arg("-i").arg(file);
    }
    if let Some(sh) = crate::aside::APP.get() {
        crate::local::status(sh, if jpegs.is_empty() { "Sending context to ChatGPT" } else { "Sending images to ChatGPT" });
    }
    mark("spawn_start", None);
    let mut child = apart(&mut c).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("Could not start ChatGPT: {e}"))?;
    mark("spawned", None);
    if let Some(mut stdin) = child.stdin.take() {
        if let Err(e) = stdin.write_all(prompt.as_bytes()) {
            end_tree(child.id());
            let _ = child.wait();
            mark("exit", None);
            return Err(e.to_string());
        }
        mark("input_written", None);
    }
    let lines = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || BufReader::new(lines).lines().map_while(Result::ok).try_for_each(|l| tx.send(l)));
    let mut pending = std::collections::HashMap::new();
    let mut count = 0;
    let mut completed = false;
    let mut terminal_failure = false;
    let (start, mut last, mut doing, mut wrong) = (Instant::now(), Instant::now(), false, String::new());
    loop {
        if waiting() {
            last = Instant::now();
        }
        let stopped = stop();
        if stopped || last.elapsed() > patience(doing).max(THINKS) || start.elapsed() > LONGEST {
            end_tree(child.id());
            let _ = child.wait();
            mark("exit", None);
            return Err(if stopped { STOPPED } else { "ChatGPT took too long" }.into());
        }
        let line = match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(l) => l,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        last = Instant::now();
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if stop() { continue; }
        mark("first_event", None);
        let kind = v["type"].as_str().unwrap_or("");
        if matches!(kind, "turn.completed" | "turn.failed") {
            completed = kind == "turn.completed";
            terminal_failure |= !completed;
            mark("final_event", None);
        }
        let item = &v["item"];
        if let Some(e) = ended
            && item["server"] == "dive" && item["type"] == "mcp_tool_call"
            && let Some(id) = item["id"].as_str()
        {
            if kind == "item.started" {
                count += 1;
                pending.insert(id.to_owned(), count);
                crate::trip::tool(e, count, true, false, false);
                if item["tool"].as_str().is_some_and(|name| !looks(name)) { mark("first_action", None); }
            } else if kind == "item.completed" && let Some(index) = pending.remove(id) {
                let failed = item["status"] == "failed" || !item["error"].is_null() || item["result"]["isError"] == true;
                let verified = !failed && item["tool"] == "tabs" && item["arguments"]["exact"] == true
                    && item["result"]["content"][0]["text"].as_str().is_some_and(|s| s.starts_with("In front now: "));
                crate::trip::tool(e, index, false, failed, verified);
            }
        }
        if let Some(e) = v["error"]["message"].as_str().or(v["message"].as_str()) {
            wrong = e.to_string();
        }
        if let Some(ev) = progress(&v) {
            doing = !pending.is_empty() || matches!(ev, Ev::Tool(_));
            on(ev);
        }
    }
    let success = child.wait().is_ok_and(|s| s.success());
    mark("exit", None);
    if stop() { return Err(STOPPED.into()); }
    if !success || terminal_failure || !completed || !pending.is_empty() {
        return Err(if wrong.is_empty() { "ChatGPT stopped. Is it signed in?".into() } else { wrong });
    }
    std::fs::read_to_string(&out).map(|s| s.trim().to_string()).map_err(|e| e.to_string())
}

// What Claude Code said it can use, beside the ones known here.
static OFFERED: Mutex<Vec<String>> = Mutex::new(Vec::new());
const KNOWN: [&str; 12] = [
    "claude-haiku-5-5", "claude-haiku-4-5", "claude-sonnet-5-6", "claude-sonnet-5-5", "claude-sonnet-5", "claude-opus-5-6", "claude-opus-5-5", "claude-opus-5", "claude-opus-4-8", "claude-fable-5-2", "claude-fable-5-1", "claude-fable-5",
];
const FAMILIES: [&str; 4] = ["haiku", "sonnet", "opus", "fable"];

// "claude-sonnet-5-6-20260901[1m]" gives "claude-sonnet-5-6"; None for what is not one exact model.
fn exact(id: &str) -> Option<String> {
    let id = id.split('[').next()?;
    let id = id.rsplit_once('-').filter(|(_, d)| d.len() == 8 && d.chars().all(|c| c.is_ascii_digit())).map_or(id, |(a, _)| a);
    version(id).map(|_| id.to_string())
}

fn version(id: &str) -> Option<(&str, Vec<u32>)> {
    let (family, v) = id.strip_prefix("claude-")?.split_once('-')?;
    let v: Vec<u32> = v.split('-').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    (family.chars().all(|c| c.is_ascii_lowercase()) && v.len() <= 2 && v.iter().all(|n| *n < 100)).then_some((family, v))
}

// The model a setting stands for. Older settings hold only a family, which means its newest one.
pub fn claude_model(v: &str) -> Option<String> {
    if FAMILIES.contains(&v) {
        return KNOWN.iter().find(|id| version(id).is_some_and(|(f, _)| f == v)).map(|id| id.to_string());
    }
    exact(v)
}

pub fn model_name(id: &str) -> String {
    let Some((family, v)) = version(id) else { return id.to_string() };
    let v = v.iter().map(u32::to_string).collect::<Vec<_>>().join(".");
    format!("{}{} {v}", family[..1].to_uppercase(), &family[1..])
}

pub fn reported() -> bool {
    !lock(&OFFERED).is_empty()
}

// Every exact Claude model, by family, the newest first.
pub fn claude_models() -> Vec<(String, String)> {
    let mut all: Vec<String> = KNOWN.iter().map(|m| m.to_string()).chain(lock(&OFFERED).iter().cloned()).collect();
    let place = |id: &str| version(id).map(|(f, v)| (FAMILIES.iter().position(|x| *x == f).unwrap_or(FAMILIES.len()), f.to_string(), std::cmp::Reverse(v)));
    all.sort_by_key(|id| place(id));
    all.dedup();
    all.into_iter().map(|id| (model_name(&id), id)).map(|(name, id)| (id, name)).collect()
}

fn codex_own() -> String {
    let text = std::fs::read_to_string(home().join(".codex/config.toml")).unwrap_or_default();
    text.lines().take_while(|l| !l.trim_start().starts_with('[')).find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == "model").map(|(_, v)| v.split('#').next().unwrap_or("").trim().trim_matches(['"', '\'']).to_string())).unwrap_or_default()
}

// The model Codex uses when none is picked here.
pub fn codex_default() -> String {
    let id = codex_own();
    codex_models().into_iter().find(|(slug, _)| *slug == id).map_or(id, |(_, name)| name)
}

fn catalog() -> Vec<Value> {
    let text = std::fs::read_to_string(home().join(".codex/models_cache.json")).unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    v["models"].as_array().or(v.as_array()).cloned().unwrap_or_default()
}

// What fast mode does for a model, like "2x speed, increased usage"; None if it has none.
fn fast(m: &Value) -> Option<String> {
    let tier = m["service_tiers"].as_array()?.iter().find(|t| t["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("fast")))?;
    Some(tier["description"].as_str().unwrap_or("").to_string())
}

// The models with a fast mode, by the name of the setting; the empty one is Codex's own choice.
pub fn codex_fast() -> Value {
    let (all, own) = (catalog(), codex_own());
    let with = |id: &str| all.iter().find(|m| m["slug"] == id).and_then(fast);
    let mut found: serde_json::Map<String, Value> = all.iter().filter_map(|m| Some((m["slug"].as_str()?.to_string(), json!(fast(m)?)))).collect();
    if let Some(d) = with(&own) {
        found.insert(String::new(), json!(d));
    }
    Value::Object(found)
}

// The models Codex itself offers, read from its own cache so new ones show up without a Dive update.
pub fn codex_models() -> Vec<(String, String)> {
    catalog().iter()
        .filter(|m| m["visibility"] == "list")
        .filter_map(|m| {
            let slug = m["slug"].as_str()?.to_string();
            Some((slug.clone(), m["display_name"].as_str().unwrap_or(&slug).to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_messages_taken_together() {
        let text = |t: &str| json!({ "type": "text", "text": t });
        let n = |c: Value| taken(&json!({ "type": "user", "isReplay": true, "message": { "role": "user", "content": c } }));
        assert_eq!([n(json!("Hi")), n(json!([{ "type": "image" }, text("Hi")])), n(json!([text("I'm"), text("I'm up.")])), n(json!([]))], [1, 1, 2, 1]);
    }

    #[test]
    fn names_the_exact_model() {
        let is = |a: &str, b: &str| assert_eq!(claude_model(a).as_deref(), Some(b), "{a}");
        is("sonnet", "claude-sonnet-5-6");
        is("haiku", "claude-haiku-5-5");
        is("claude-opus-5-5", "claude-opus-5-5");
        is("claude-haiku-4-5-20251001", "claude-haiku-4-5");
        is("claude-opus-6[1m]", "claude-opus-6");
        assert!(["gpt", "", "claude-", "claude-sonnet", "claude-sonnet-5 --x", "claude-3-5-sonnet"].iter().all(|m| claude_model(m).is_none()));
        assert_eq!((model_name("claude-sonnet-5-6"), model_name("claude-opus-5")), ("Sonnet 5.6".into(), "Opus 5".into()));
        *lock(&OFFERED) = vec!["claude-sonnet-5-10".into(), "claude-opus-5-5".into(), "claude-nova-1".into()];
        let all: Vec<String> = claude_models().into_iter().map(|m| m.1).collect();
        lock(&OFFERED).clear();
        assert_eq!(all[2..5], ["Sonnet 5.10", "Sonnet 5.6", "Sonnet 5.5"]);
        assert_eq!((all.len(), all.last().map(String::as_str)), (14, Some("Nova 1")));
    }

    #[test]
    fn knows_which_models_can_go_fast() {
        let m = |tiers: Value| json!({ "slug": "gpt-x", "service_tiers": tiers });
        assert_eq!(fast(&m(json!([{ "id": "priority", "name": "Fast", "description": "2x speed" }]))).as_deref(), Some("2x speed"));
        assert_eq!((fast(&m(json!([]))), fast(&m(Value::Null)), fast(&m(json!([{ "id": "flex", "name": "Flex" }])))), (None, None, None));
    }

    // Asks the user's own ChatGPT account: cargo test --release chatgpt_answers -- --ignored
    #[test]
    #[ignore]
    fn chatgpt_answers() {
        let work = std::env::temp_dir().join(format!("dive-gpt-{}", std::process::id()));
        std::thread::scope(|s| {
            for (model, fast) in [("", "off"), ("gpt-6.1-terra", "on")] {
                let work = work.join(fast);
                s.spawn(move || {
                    std::fs::create_dir_all(&work).unwrap();
                    let cfg = Config::from(&json!({ "codex_model": model, "fast_mode": fast }));
                    let (t, r) = (Instant::now(), codex(&work, "What is the capital of Australia? One word.", &[], &cfg, Some(Instant::now()), &|| false, &|| false, &mut |_| {}));
                    println!("{model:?} fast {fast}: {r:?} in {} ms", t.elapsed().as_millis());
                    assert!(r.unwrap().contains("Canberra"));
                });
            }
        });
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn reads_what_chatgpt_does() {
        let line = |kind: &str, tool: &str, status: &str, error: Value| json!({ "type": kind, "item": { "type": "mcp_tool_call", "server": "dive", "tool": tool, "arguments": { "app": "Notes" }, "result": { "content": [{ "type": "text", "text": "Opened Notes" }] }, "error": error, "status": status } });
        assert!(matches!(progress(&line("item.started", "open", "in_progress", Value::Null)), Some(Ev::Tool(w)) if w == r#"open {"app":"Notes"}"#));
        assert!(matches!(progress(&line("item.completed", "open", "completed", Value::Null)), Some(Ev::ToolDone(t, r, false)) if t == "open" && r == "Opened Notes"));
        assert!(matches!(progress(&line("item.completed", "open", "failed", Value::Null)), Some(Ev::ToolDone(_, _, true))));
        assert!(progress(&line("item.completed", "screenshot", "completed", Value::Null)).is_none());
        assert!(progress(&json!({ "type": "item.completed", "item": { "type": "agent_message", "text": "Hi" } })).is_none());
        let broke = json!({ "type": "item.completed", "item": { "type": "mcp_tool_call", "server": "dive", "tool": "open", "result": null, "error": { "message": "No such app" }, "status": "failed" } });
        assert!(matches!(progress(&broke), Some(Ev::ToolDone(_, r, true)) if r == "No such app"));
    }
}
