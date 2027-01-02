use super::*;
use std::time::Duration;

fn setup() -> (Arc<Shared>, Receiver<Job>) {
    let dir = rehearsal().expect("requires DIVE_DIR and DIVE_DRY_RUN");
    assert!(dir.is_absolute() && std::env::var_os("DIVE_FAKE_SCREEN").is_some());
    assert!(home().starts_with(&dir));
    assert_eq!(fs::read(home().join(".local/bin/codex")).unwrap(), include_bytes!("../scripts/test/fake-codex.py"));
    let (mut sh, rx) = tests::shared();
    Arc::get_mut(&mut sh).unwrap().dir = dir.clone();
    fs::create_dir_all(dir.join("work")).unwrap();
    *lock(&sh.provider) = "codex".into();
    *lock(&sh.cfg) = Config::from(&json!({"codex_model":"gpt-6-luna","fast_mode":"on","effort":"low"}));
    (sh, rx)
}

fn send_order(sh: &Shared, text: &str) -> Instant {
    let ended = Instant::now();
    trip::begin(ended, ended, "fixture");
    route(sh, format!("Hey Dive, {text}"), "voice", ended, String::new());
    ended
}

fn rows(dir: &Path, name: &str) -> Vec<String> {
    fs::read_to_string(dir.join(name)).unwrap_or_default().lines().map(String::from).collect()
}

fn run_order(sh: &Arc<Shared>, rx: &Receiver<Job>) {
    let job = rx.recv_timeout(Duration::from_secs(1)).unwrap();
    let ended = job.ended;
    trip::mark(Some(ended), "dequeue", Instant::now());
    sh.busy.store(true, SeqCst);
    handle(sh, &mut None, &mut None, job);
    sh.busy.store(false, SeqCst);
    crate::hand::rest(sh);
    sh.settle();
    trip::release(ended);
}

#[test]
#[ignore = "requires isolated fake CLI and screen"]
fn latency_regression() {
    let (sh, rx) = setup();
    let cfg = lock(&sh.cfg).clone();
    let lookup = brain::codex(&sh.dir.join("work"), "fixture", &[], &cfg, None, &|| false, &|| false, &mut |_| {}).unwrap();
    assert_eq!(lookup, "Lookup only.");
    fs::remove_file(sh.dir.join("calls")).unwrap();
    let browser = sh.dir.join("browser.json");
    for (titles, active, expected) in [(json!(["Inbox","Project Atlas"]), 1, 2), (json!(["Inbox","Project Atlas"]), 2, 2), (json!(["Project Atlas","Project Atlas"]), 1, 1)] {
        fs::write(&browser, json!({"app":"comet","tabs":titles,"active":active}).to_string()).unwrap();
        send_order(&sh, "Switch to the Project Atlas tab in Comet");
        run_order(&sh, &rx);
        let state: Value = serde_json::from_slice(&fs::read(&browser).unwrap()).unwrap();
        assert_eq!(state["active"], expected);
        assert!(rows(&sh.dir, "calls").is_empty());
    }
    fs::write(&browser, json!({"app":"comet","tabs":["Inbox","Project Atlas"],"active":1,"private":true}).to_string()).unwrap();
    send_order(&sh, "Switch to the Project Atlas tab in Comet");
    run_order(&sh, &rx);
    assert!(rows(&sh.dir, "calls").is_empty());
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(&browser).unwrap()).unwrap()["active"], 1);
    send_order(&sh, "Click the covered button");
    run_order(&sh, &rx);
    assert_eq!(rows(&sh.dir, "calls").len(), 1);
    assert!(rows(&sh.dir, "effects").is_empty());
    send_order(&sh, "Open the crash fixture");
    run_order(&sh, &rx);
    assert_eq!(rows(&sh.dir, "effects").len(), 1);
    assert_eq!(rows(&sh.dir, "calls").len(), 2);
    send_order(&sh, "What about the first one?");
    run_order(&sh, &rx);
    assert!(lock(&sh.history).iter().any(|(_, s)| s.contains("Which one?")));
    send_order(&sh, "Open the stop fixture");
    let other = sh.clone();
    let stop = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(45));
        other.stop_all();
    });
    run_order(&sh, &rx);
    stop.join().unwrap();
    assert_eq!(rows(&sh.dir, "effects").len(), 1);
    assert!(!sh.busy.load(SeqCst));
    let calls = rows(&sh.dir, "calls").len();
    *lock(&sh.provider) = "claude".into();
    send_order(&sh, "Open Notes");
    run_order(&sh, &rx);
    assert_eq!(rows(&sh.dir, "calls").len(), calls);
    assert!(lock(&sh.history).last().unwrap().1.to_lowercase().contains("notes"));
    let (mut offline, receiver) = tests::shared();
    Arc::get_mut(&mut offline).unwrap().dir = sh.dir.clone();
    *lock(&offline.provider) = "codex".into();
    fs::write(sh.dir.join("offline"), "").unwrap();
    send_order(&offline, "Open Notes and open Safari");
    run_order(&offline, &receiver);
    assert!(lock(&offline.history).last().unwrap().1.to_lowercase().contains("notes"));
    assert!(lock(&offline.history).last().unwrap().1.to_lowercase().contains("safari"));
    assert_eq!(rows(&sh.dir, "calls").len(), calls);

    let send = || crate::hand::ordered(&offline, Ok(Some((crate::gate::Kind::Send, "the message".into()))), true);
    lock(&offline.orders).said("Send it?");
    lock(&offline.orders).hear("No", false);
    assert!(send().is_err());
    lock(&offline.orders).said("Send it?");
    lock(&offline.orders).hear("Yes", false);
    assert!(send().is_ok());
    assert!(send().is_err());
}

#[test]
#[ignore = "requires isolated fake CLI and screen"]
fn latency_bench() {
    let (sh, rx) = setup();
    for case in ["tab", "blocked", "overlap"] {
        for i in 0..31 {
            lock(&sh.history).clear();
            lock(&sh.past).clear();
            lock(&sh.notes).clear();
            let before = rows(&sh.dir, "calls").len();
            let actions = rows(&sh.dir, "effects").len();
            let text = match case {
                "tab" => "Switch to the Project Atlas tab in Comet",
                "blocked" => "Click the covered button",
                _ => "Open the delayed fixture",
            };
            if case == "tab" {
                fs::write(sh.dir.join("browser.json"), json!({"app":"comet","tabs":["Inbox","Project Atlas"],"active":1}).to_string()).unwrap();
            }
            let start = send_order(&sh, text);
            let mut next = None;
            std::thread::scope(|scope| {
                let pending = (case == "overlap").then(|| scope.spawn(|| {
                    let until = Instant::now() + Duration::from_secs(1);
                    while rows(&sh.dir, "effects").len() == actions && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    send_order(&sh, "Open Notes")
                }));
                run_order(&sh, &rx);
                next = pending.map(|p| p.join().unwrap());
            });
            let free = start.elapsed().as_micros();
            let elapsed = next.map(|t| {
                let queue = t.elapsed().as_micros();
                run_order(&sh, &rx);
                (queue, t.elapsed().as_micros())
            }).unwrap_or_default();
            let calls = rows(&sh.dir, "calls").len() - before;
            let mut effects = rows(&sh.dir, "effects").len() - actions;
            if case == "tab" && calls == 0 {
                let state: Value = serde_json::from_slice(&fs::read(sh.dir.join("browser.json")).unwrap()).unwrap();
                effects = usize::from(state["active"] == 2);
            }
            assert_eq!(effects, usize::from(case != "blocked"));
            let timings = rows(&sh.dir, "timings.jsonl");
            let trace: Value = serde_json::from_str(&timings[timings.len() - 1 - usize::from(next.is_some())]).unwrap();
            let steps = trace["acts"].as_array().unwrap();
            let last = trace["ms"]["verified"].as_u64().unwrap_or_else(|| steps.last().map(|s| s[1].as_u64().unwrap() + s[2].as_u64().unwrap_or_default()).unwrap_or_default());
            let failed = steps.iter().filter(|s| s[0] == "click").count();
            if case == "overlap" {
                assert!(rows(&sh.dir, "timings.jsonl").last().unwrap().contains("dequeue"));
                assert!(lock(&sh.history).last().unwrap().1.to_lowercase().contains("notes"));
            }
            println!("BENCH {case} {i} {calls} {effects} {failed} {last} {free} {} {}", elapsed.0, elapsed.1);
        }
    }
}
