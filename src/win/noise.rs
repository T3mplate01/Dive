// Which sounds there are, by a helper that knows them, as Windows itself has nothing that tells them apart.
use super::judge;
use crate::engine::{beside, cmd, end_left, own_dir};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::OnceLock;

// What the rest of Dive calls them, and the model.
const SOUNDS: [(&str, &str); 95] = [
    ("finger_snapping", "Finger snapping"), ("clapping", "Clapping"), ("whistling", "Whistling"), ("knock", "Knock"), ("door_bell", "Doorbell"), ("door_slam", "Slam"), ("door", "Door"), ("telephone_bell_ringing", "Telephone bell ringing"),
    ("telephone", "Telephone"), ("ringtone", "Ringtone"), ("alarm_clock", "Alarm clock"), ("smoke_detector", "Smoke detector, smoke alarm"), ("fire_alarm", "Fire alarm"), ("siren", "Siren"), ("buzzer", "Buzzer"), ("dog_bark", "Bark"), ("dog", "Dog"),
    ("dog_growl", "Growling"), ("dog_whimper", "Whimper (dog)"), ("dog_howl", "Howl"), ("cat_meow", "Meow"), ("cat_purr", "Purr"), ("cat", "Cat"), ("bird", "Bird"), ("bird_chirp_tweet", "Chirp, tweet"), ("crow_caw", "Caw"), ("owl_hoot", "Hoot"),
    ("rooster_crow", "Crowing, cock-a-doodle-doo"), ("duck_quack", "Quack"), ("cow_moo", "Moo"), ("horse_neigh", "Neigh, whinny"), ("sheep_bleat", "Bleat"), ("pig_oink", "Oink"), ("frog_croak", "Croak"), ("cricket_chirp", "Cricket"), ("mosquito_buzz", "Mosquito"),
    ("bee_buzz", "Bee, wasp, etc."), ("baby_crying", "Baby cry, infant cry"), ("baby_laughter", "Baby laughter"), ("crying_sobbing", "Crying, sobbing"), ("cough", "Cough"), ("sneeze", "Sneeze"), ("sniff", "Sniff"), ("laughter", "Laughter"), ("giggling", "Giggle"),
    ("applause", "Applause"), ("cheering", "Cheering"), ("booing", "Booing"), ("speech", "Speech"), ("whispering", "Whispering"), ("shout", "Shout"), ("yell", "Yell"), ("screaming", "Screaming"), ("singing", "Singing"), ("humming", "Humming"),
    ("snoring", "Snoring"), ("breathing", "Breathing"), ("gasp", "Gasp"), ("sigh", "Sigh"), ("burp", "Burping, eructation"), ("hiccup", "Hiccup"), ("person_walking", "Walk, footsteps"), ("glass_breaking", "Shatter"), ("glass_clink", "Glass"),
    ("typing_computer_keyboard", "Computer keyboard"), ("typing", "Typing"), ("vacuum_cleaner", "Vacuum cleaner"), ("microwave_oven", "Microwave oven"), ("blender", "Blender"), ("hair_dryer", "Hair dryer"), ("toothbrush", "Electric toothbrush"),
    ("toilet_flush", "Toilet flush"), ("water_tap_faucet", "Water tap, faucet"), ("boiling", "Boiling"), ("beep", "Beep, bleep"), ("tap", "Tap"), ("thump_thud", "Thump, thud"), ("bell", "Bell"), ("bicycle_bell", "Bicycle bell"), ("church_bell", "Church bell"),
    ("thunder", "Thunder"), ("rain", "Rain"), ("wind", "Wind"), ("fire_crackle", "Crackle"), ("fireworks", "Fireworks"), ("gunshot_gunfire", "Gunshot, gunfire"), ("music", "Music"), ("car_horn", "Vehicle horn, car horn, honking"), ("train", "Train"),
    ("helicopter", "Helicopter"), ("airplane", "Fixed-wing aircraft, airplane"), ("motorcycle", "Motorcycle"), ("chainsaw", "Chainsaw"), ("drill", "Drill"), ("hammer", "Hammer"),
];

pub fn known() -> &'static [String] {
    static ALL: OnceLock<Vec<String>> = OnceLock::new();
    ALL.get_or_init(|| SOUNDS.iter().map(|s| s.0.to_string()).collect())
}

pub struct Listener {
    child: Child,
    to: ChildStdin,
}

impl Listener {
    pub fn new() -> Option<Self> {
        let tool = beside("listen")?;
        let noted = own_dir().join("sounds.pid");
        end_left(&noted, &tool);
        let mut child = cmd(&tool).arg("sounds").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let _ = std::fs::write(&noted, child.id().to_string());
        let (to, from) = (child.stdin.take()?, child.stdout.take()?);
        std::thread::spawn(move || {
            for l in BufReader::new(from).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) else { continue };
                judge(|name| SOUNDS.iter().find(|s| s.0 == name).and_then(|s| v[s.1].as_f64()).unwrap_or(0.0));
            }
        });
        Some(Self { child, to })
    }

    pub fn hear(&mut self, samples: &[i16]) {
        let _ = self.to.write_all(&samples.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>());
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
