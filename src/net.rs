// Whether the AI can be reached, for telling a lost connection from any other fault.
use crate::engine::{Shared, lock};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const LOST: &str = "No internet connection";
// After this long, what was asked is hardly still wanted.
const MOST: Duration = Duration::from_secs(10 * 60);

fn reach(host: &str) -> bool {
    let host = host.to_string();
    let (tx, rx) = mpsc::channel();
    // Looking up a name can take much longer than it may here.
    std::thread::spawn(move || {
        let found = (host.as_str(), 443).to_socket_addrs().into_iter().flatten().take(4);
        let _ = tx.send(found.into_iter().any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(2)).is_ok()));
    });
    rx.recv_timeout(Duration::from_secs(5)).unwrap_or(false)
}

pub fn up(provider: &str) -> bool {
    // For rehearsals: a file that is there as long as the connection is lost.
    if let Some(f) = std::env::var_os("DIVE_OFFLINE").filter(|_| crate::mcp::dry()) {
        return !std::path::Path::new(&f).exists();
    }
    reach(if provider == "codex" { "chatgpt.com" } else { "api.anthropic.com" })
}

#[derive(PartialEq)]
pub enum Line {
    Back,
    // It was not that, or it took too long.
    Gone,
    Stopped,
}

// Waits for a lost connection to come back.
pub fn back(sh: &Shared, epoch: u64) -> Line {
    let who = lock(&sh.provider).clone();
    if up(&who) {
        return Line::Gone;
    }
    sh.log("The internet connection is lost, so Dive waits for it");
    sh.problem(format!("{LOST}. I'll go on once it's back."));
    let start = Instant::now();
    while start.elapsed() < MOST {
        for _ in 0..20 {
            if sh.cut.load(SeqCst) || sh.epoch.load(SeqCst) != epoch {
                return Line::Stopped;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if up(&who) {
            sh.log("The connection is back, so Dive goes on");
            return Line::Back;
        }
    }
    Line::Gone
}
