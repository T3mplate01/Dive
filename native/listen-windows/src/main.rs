// A recognizer that writes along while someone talks, and one that knows sounds: Windows has neither. Everything else is in src/second.rs and src/noise.rs.
// In: a kind (1 byte), a length (4 bytes, little end first), then that many bytes; only sound with "sounds". Out: one line of JSON each time.
use serde_json::{Map, Value, json};
use sherpa_onnx::{AudioTagging, AudioTaggingConfig, OnlineRecognizer, OnlineRecognizerConfig, OnlineStream};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

const RATE: i32 = 16000;
// Its last words come out only when some silence follows them.
const AFTER: usize = RATE as usize * 3 / 5;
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

fn threads(most: usize) -> i32 {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, most)) as i32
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
    now: OnlineStream,
    told: String,
}

impl Ear {
    fn new(dir: &Path) -> Option<Self> {
        let at = |n: &str| Some(dir.join(n).to_string_lossy().into_owned());
        let mut c = OnlineRecognizerConfig::default();
        c.model_config.transducer.encoder = at("encoder.int8.onnx");
        c.model_config.transducer.decoder = at("decoder.int8.onnx");
        c.model_config.transducer.joiner = at("joiner.int8.onnx");
        c.model_config.tokens = at("tokens.txt");
        c.model_config.num_threads = threads(4);
        c.decoding_method = Some("greedy_search".into());
        let knows = OnlineRecognizer::create(&c)?;
        let now = knows.create_stream();
        Some(Self { knows, now, told: String::new() })
    }

    fn begin(&mut self) {
        self.now = self.knows.create_stream();
        self.told.clear();
    }

    fn hear(&mut self, sound: &[f32]) -> (String, f64) {
        self.now.accept_waveform(RATE, sound);
        while self.knows.is_ready(&self.now) {
            self.knows.decode(&self.now);
        }
        let r = self.knows.get_result(&self.now);
        r.map_or_else(Default::default, |r| (r.text.trim().to_string(), r.timestamps.and_then(|t| t.last().copied()).unwrap_or(0.0).into()))
    }

    fn settle(&mut self) -> (String, f64) {
        self.now.accept_waveform(RATE, &[0.0; AFTER]);
        self.now.input_finished();
        self.hear(&[])
    }
}

fn speech(models: &Path) {
    let orders = orders();
    let Some(mut ear) = Ear::new(&models.join("streaming")) else { give_up("its model is missing") };
    ear.hear(&[0.0; RATE as usize]);
    ear.begin();
    put(json!({ "ready": true }));
    while let Ok(first) = orders.recv() {
        let mut all = vec![first];
        all.extend(orders.try_iter());
        // What was said before a new beginning is no longer asked for.
        if let Some(n) = all.iter().rposition(|o| o.0 == b'n') {
            all.drain(..n);
        }
        let mut sound = Vec::new();
        for (kind, data) in all {
            match kind {
                b'n' => ear.begin(),
                b'a' => sound.extend(samples(&data)),
                b'f' => {
                    ear.hear(&std::mem::take(&mut sound));
                    let (text, end) = ear.settle();
                    put(json!({ "turn": data.first(), "text": text, "end": end }));
                }
                _ => {}
            }
        }
        if !sound.is_empty() {
            let (text, _) = ear.hear(&sound);
            if text != ear.told {
                put(json!({ "so_far": text }));
                ear.told = text;
            }
        }
    }
}

fn sounds(models: &Path) {
    let at = |n: &str| Some(models.join("sounds").join(n).to_string_lossy().into_owned());
    let mut c = AudioTaggingConfig::default();
    c.model.zipformer.model = at("model.int8.onnx");
    c.model.num_threads = threads(2);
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
