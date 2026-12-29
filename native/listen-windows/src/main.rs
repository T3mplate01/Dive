// A recognizer that writes along while someone talks, and one that knows sounds: Windows has neither. Everything else is in src/second.rs and src/noise.rs.
// In: a kind (1 byte), a length (4 bytes, little end first), then that many bytes; only sound with "sounds". Out: one line of JSON each time.
use serde_json::{Map, Value, json};
use sherpa_onnx::{AudioTagging, AudioTaggingConfig, OnlineRecognizer, OnlineRecognizerConfig, OnlineStream};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

const RATE: i32 = 16000;
// It works through this much at a time, and its last words come out only when that much silence follows them.
const CHUNK: usize = 20480;
const AFTER: usize = CHUNK * 5 / 4;
// Alone it would write something down every 1.3 s. Several that began a little apart take turns, and the first makes up its mind in the end.
const EARS: usize = 8;
// It writes a word down this long after it was said.
const LAG: f64 = 0.15;
// How much sound a look takes in, and how much is new each time.
const LOOK: usize = RATE as usize;
const STEP: usize = RATE as usize / 4;

fn put(v: Value) {
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{v}").and_then(|()| out.flush()).is_err() {
        std::process::exit(0);
    }
}

fn give_up(why: &str) -> ! {
    put(json!({ "error": why }));
    std::process::exit(1);
}

fn samples(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<2>().0.iter().map(|c| f32::from(i16::from_le_bytes(*c)) / 32768.0).collect()
}

fn orders() -> Receiver<(u8, Vec<u8>)> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut from = std::io::stdin().lock();
        let mut head = [0; 5];
        while from.read_exact(&mut head).is_ok() {
            let mut data = vec![0; u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize];
            if from.read_exact(&mut data).is_err() || tx.send((head[0], data)).is_err() {
                break;
            }
        }
        std::process::exit(0);
    });
    rx
}

struct Ear {
    knows: OnlineRecognizer,
    // Each with how much of what was said it has worked through.
    all: Vec<(OnlineStream, isize)>,
    told: (isize, String),
    // The turn to make up its mind for, and whether it did.
    asked: Option<u8>,
    done: bool,
}

impl Ear {
    fn new(dir: &Path) -> Option<Self> {
        let at = |n: &str| Some(dir.join(n).to_string_lossy().into_owned());
        let mut c = OnlineRecognizerConfig::default();
        c.model_config.transducer.encoder = at("encoder.onnx");
        c.model_config.transducer.decoder = at("decoder.onnx");
        c.model_config.transducer.joiner = at("joiner.onnx");
        c.model_config.tokens = at("tokens.txt");
        c.model_config.num_threads = 2;
        c.decoding_method = Some("greedy_search".into());
        let mut ear = Self { knows: OnlineRecognizer::create(&c)?, all: Vec::new(), told: Default::default(), asked: None, done: false };
        ear.begin();
        Some(ear)
    }

    fn begin(&mut self) {
        let one = |i| {
            let (s, early) = (self.knows.create_stream(), i * CHUNK / EARS);
            s.accept_waveform(RATE, &vec![0.0; early]);
            (s, -(early as isize))
        };
        self.all = (0..EARS).map(one).collect();
        (self.told, self.asked, self.done) = (Default::default(), None, false);
    }

    fn take(&mut self, (kind, data): (u8, Vec<u8>)) {
        match kind {
            b'n' => self.begin(),
            b'a' if !self.done => {
                let sound = samples(&data);
                self.all.iter().for_each(|(s, _)| s.accept_waveform(RATE, &sound));
            }
            b'f' if !self.done => self.asked = data.first().copied(),
            _ => {}
        }
    }

    fn heard(&self, i: usize) -> (String, f64) {
        let r = self.knows.get_result(&self.all[i].0);
        r.map_or_else(Default::default, |r| (r.text.trim().to_string(), r.timestamps.and_then(|t| t.last().copied()).unwrap_or(0.0).into()))
    }

    // One bit of work, or false when there is none.
    fn work(&mut self) -> bool {
        if let Some(turn) = self.asked.take() {
            let first = &self.all[0].0;
            first.accept_waveform(RATE, &[0.0; AFTER]);
            first.input_finished();
            while self.knows.is_ready(first) {
                self.knows.decode(first);
            }
            let (text, end) = self.heard(0);
            put(json!({ "turn": turn, "text": text, "end": (end - LAG).max(0.0) }));
            self.done = true;
        }
        if self.done {
            return false;
        }
        let ready = (0..EARS).filter(|i| self.knows.is_ready(&self.all[*i].0));
        let Some(i) = ready.max_by_key(|i| (*i == 0, self.all[*i].1)) else { return false };
        self.knows.decode(&self.all[i].0);
        self.all[i].1 += CHUNK as isize;
        let (text, _) = self.heard(i);
        if self.all[i].1 > self.told.0 && !text.is_empty() {
            if text != self.told.1 {
                put(json!({ "so_far": text }));
            }
            self.told = (self.all[i].1, text);
        }
        true
    }
}

fn speech(models: &Path) {
    let orders = orders();
    let Some(mut ear) = Ear::new(&models.join("streaming")) else { give_up("its model is missing") };
    ear.take((b'a', vec![0; CHUNK * 4]));
    while ear.work() {}
    ear.begin();
    put(json!({ "ready": true }));
    while let Ok(first) = orders.recv() {
        ear.take(first);
        loop {
            orders.try_iter().for_each(|o| ear.take(o));
            if !ear.work() {
                break;
            }
        }
    }
}

fn sounds(models: &Path) {
    let at = |n: &str| Some(models.join("sounds").join(n).to_string_lossy().into_owned());
    let mut c = AudioTaggingConfig::default();
    c.model.zipformer.model = at("model.int8.onnx");
    c.model.num_threads = 2;
    c.labels = at("class_labels_indices.csv");
    let Some(knows) = AudioTagging::create(&c) else { give_up("its model is missing") };
    let (mut from, mut heard, mut new) = (std::io::stdin().lock(), vec![0.0; LOOK], vec![0; STEP * 2]);
    while from.read_exact(&mut new).is_ok() {
        heard.drain(..STEP);
        heard.extend(samples(&new));
        let one = knows.create_stream();
        one.accept_waveform(RATE, &heard);
        put(Value::Object(knows.compute(&one, 527).into_iter().map(|e| (e.name, json!(e.prob))).collect::<Map<_, _>>()));
    }
}

fn main() {
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("models")));
    let models = std::env::var_os("LISTEN_MODELS").map(PathBuf::from).or(beside).unwrap_or_default();
    if std::env::args().nth(1).as_deref() == Some("sounds") { sounds(&models) } else { speech(&models) }
}
