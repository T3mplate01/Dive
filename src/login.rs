use crate::engine::{Shared, cmd, lock, run};
use serde_json::json;
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

static BUSY: LazyLock<Mutex<Vec<String>>> = LazyLock::new(Default::default);

pub fn signed(id: &str) -> bool {
    let quick = |mut c: std::process::Command| run(
        { c.stdin(Stdio::null()); c },
        None,
        Duration::from_secs(15),
    );
    match id {
        "claude" => {
            let mut c = cmd("claude");
            c.args(["auth", "status"]);
            quick(c).ok().and_then(|o| serde_json::from_str::<serde_json::Value>(&o).ok()).is_some_and(|v| v["loggedIn"] == true)
        }
        "codex" => {
            let mut c = cmd("codex");
            c.args(["login", "status"]);
            quick(c).is_ok()
        }
        _ => false,
    }
}

pub fn push(sh: &Arc<Shared>) {
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| signed("claude"));
        let b = s.spawn(|| signed("codex"));
        (a.join().unwrap_or(false), b.join().unwrap_or(false))
    });
    let busy = lock(&BUSY).clone();
    sh.send(json!({ "t": "auth", "claude": a, "codex": b, "busy": busy }));
}

pub fn start(sh: Arc<Shared>, id: String) {
    let (bin, args): (&str, &[&str]) = match id.as_str() {
        "claude" => ("claude", &["auth", "login"]),
        "codex" => ("codex", &["login"]),
        _ => return,
    };
    {
        let mut b = lock(&BUSY);
        if b.contains(&id) {
            return;
        }
        b.push(id.clone());
    }
    std::thread::spawn(move || {
        push(&sh);
        sh.log("Your browser opens so you can sign in");
        let mut c = cmd(bin);
        c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let child = c.spawn();
        let start = Instant::now();
        let mut ok = false;
        if let Ok(mut child) = child {
            while start.elapsed() < Duration::from_secs(900) {
                std::thread::sleep(Duration::from_secs(2));
                if signed(&id) {
                    ok = true;
                    break;
                }
                if child.try_wait().ok().flatten().is_some() && !signed(&id) {
                    break;
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        } else {
            sh.problem(format!("Could not start {bin}. Is it installed?"));
        }
        lock(&BUSY).retain(|x| *x != id);
        if ok { sh.log("Signed in") } else { sh.problem("Sign-in did not finish") }
        push(&sh);
    });
}

pub fn logout(sh: Arc<Shared>, id: String) {
    std::thread::spawn(move || {
        let (bin, args): (&str, &[&str]) = if id == "claude" { ("claude", &["auth", "logout"]) } else { ("codex", &["logout"]) };
        let mut c = cmd(bin);
        c.args(args);
        let _ = run(c, None, Duration::from_secs(20));
        push(&sh);
    });
}
