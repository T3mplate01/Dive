#!/bin/zsh
# Tests the installed Dive on the real screen, then puts Dive and its settings back.
#   self-test.sh        clicks, a drawing's ✕ and Esc Esc (click-target.swift)
#   self-test.sh logo   clicks through the logo, on a card, its ✕ and the stop button (logo-target.swift)
#   self-test.sh names  finds, points at and clicks things by their name (names-target.swift), and times that in the apps that are open
# The test runs through Dive by voice, so it has Dive's permissions.
set -u
# A sleeping screen locks the Mac in the middle of a test.
caffeinate -d -w $$ &!
cd "${0:A:h}/../.."
kind=${1:-click}
if [[ -z "${CLIP_ONLY:-}" ]] && ioreg -n Root -d1 -a | grep -A1 CGSSessionScreenIsLocked | grep -q true; then echo "The Mac is locked"; exit 2; fi
a="$HOME/Library/Application Support/Dive"
t=$(mktemp -d)
swiftc -O -o "$t/target" scripts/test/$kind-target.swift 2>/dev/null || exit 1
cp scripts/test/hand.py "$t/"; : > "$t/log.txt"
said=("4000|Hey Dive, run the mouse test.")
[[ $kind == logo ]] && said+=("20000|What is the capital of France?" "31000|What is the capital of Spain?" "42000|Look at my screen.")
[[ $kind == names ]] && said=("4000|Hey Dive, click the lantern button." "10000|Where is the anchor button?" "16000|Click on garden." "22000|What did I just click?")
in=(); mix=""; n=0
for l in $said; do
  say -v Samantha -r 180 "${l#*|}" -o "$t/$n.aiff"
  in+=(-i "$t/$n.aiff"); mix+="[$n]adelay=${l%%|*}[a$n];"; n=$((n + 1))
done
ffmpeg -loglevel error -y $in -filter_complex "$mix$(for i in {0..$((n - 1))}; do printf "[a$i]"; done)amix=inputs=$n:normalize=0,apad=pad_dur=100" -ac 1 -ar 16000 "$t/clip.wav"
if [[ -n "${CLIP_ONLY:-}" ]]; then cp "$t/clip.wav" "$CLIP_ONLY"; rm -rf "$t"; exit; fi
cp "$a/settings.json" "$t/settings.json"
quit() { osascript -e 'tell application id "app.dive.voice" to quit'; sleep 1.5 }
start() { env -i HOME="$HOME" USER="$USER" PATH=/usr/bin:/bin open -g "$@" /Applications/Dive.app }
# Also when it is stopped halfway: Dive would go on with the recording for its microphone and the test's instructions.
back() { trap - EXIT INT TERM HUP; pkill -f "$t/target"; quit; cp "$t/settings.json" "$a/settings.json"; start; rm -rf "$t"; exit }
trap back EXIT INT TERM HUP
quit
if [[ $kind == names ]]; then
  for app in Finder Comet Discord Safari Notes Claude; do
    pid=$(pgrep -ax "$app" | head -1); [[ -n "$pid" ]] || continue
    open -n -g --stdout "$t/names.txt" -a /Applications/Dive.app --args names $pid
    sleep 1.5; echo "$app: $(grep -E '^(window|menus)' "$t/names.txt" | tr '\n' ' ')"; rm -f "$t/names.txt"
  done
  "$t/target" "$t/log.txt" &
  for i in {1..50}; do sleep 1; grep -qE "ready|busy|not in " "$t/log.txt" && break; done
  open -n -g --stdout "$t/names.txt" -a /Applications/Dive.app --args names $!; sleep 1.5; head -12 "$t/names.txt"
  if ! grep -q ready "$t/log.txt"; then cat "$t/log.txt"; exit 1; fi
fi
python3 - "$a/settings.json" "$t" $kind <<'P'
import json, sys
p, t, kind = sys.argv[1:]
d = json.load(open(p))
d["muted"] = False
run = f"{t}/target {t}/log.txt"
# Left to itself: while Dive runs a command it is at work, and its stop button would end the test.
if kind == "logo": run = f"nohup {run} >/dev/null 2>&1 &"
if kind == "click": run += f" self {t}/hand.py"
if kind != "names": d["instructions"] = f"When I say 'run the mouse test', run this shell command with a timeout of 150: {run}"
json.dump(d, open(p, "w"), separators=(",", ":"))
P
n=$(wc -l < "$a/activity.log")
start --env DIVE_MIC_FILE="$t/clip.wav"
for i in {1..$([[ $kind == names ]] && echo 32 || echo 100)}; do
  sleep 1
  if [[ $kind == logo ]]; then grep -q finished "$t/log.txt" && break
  elif [[ $kind == click ]]; then tail -n +$((n + 1)) "$a/activity.log" | awk '/Stopped|Answer|problem/{f=1} END{exit !f}' && break; fi
done
sleep 3
echo "--- Dive"; tail -n +$((n + 1)) "$a/activity.log" | cut -c15-200
echo "--- test window"; cat "$t/log.txt"
