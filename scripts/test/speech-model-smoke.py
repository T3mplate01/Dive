#!/usr/bin/env python3
"""CrispASR runtime smoke benchmark with identical synthetic local speech on macOS."""
import json, math, os, pathlib, re, socket, statistics, subprocess, sys, tempfile, time, urllib.request

COMMANDS = [
    "Hey Dive, open Calculator.", "Open Spotify.", "Open Visual Studio Code.",
    "Find the Downloads folder.", "Close the window.", "Turn on dark mode.",
    "Open Chrome and search for Rust.", "Set the volume to fifty percent.",
    "Stop.", "Hey Dive, what time is it?", "Create a folder named Projects.",
    "Open GitHub.", "Switch to Discord.", "Find the file named config dot JSON.",
    "Show the terminal.", "Open PowerShell.", "Search for Cohere Transcribe.",
    "Open the settings menu.", "Click the Share button.", "Go back one page.",
    "Move the cursor to the left.", "Open the file named README.",
    "Open Microsoft Outlook.", "Pause the music.", "Open the browser.",
    "Show my desktop.", "Search for NVIDIA drivers.",
    "Open the folder called Dive.", "Click the second item.", "Hey Dive, stop."
]

# CI checks representative commands quickly; use the full corpus by default for manual comparisons.
if os.environ.get("DIVE_SPEECH_SMOKE") == "1":
    COMMANDS = [COMMANDS[i] for i in (0, 2, 7, 9, 13, 21, 26, 29)]

def words(s):
    return re.findall(r"[a-z0-9]+", s.lower())

def edits(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        next_row = [i]
        for j, y in enumerate(b, 1):
            next_row.append(min(row[j] + 1, next_row[-1] + 1, row[j-1] + (x != y)))
        row = next_row
    return row[-1]

def transcribe(port, wav):
    boundary = "divebench"
    body = (f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="clip.wav"\r\nContent-Type: audio/wav\r\n\r\n').encode() + wav
    for key, value in [("response_format", "text"), ("language", "en"), ("hotwords", "Hey Dive,Hi Dive,Okay Dive,Dive")]:
        body += (f'\r\n--{boundary}\r\nContent-Disposition: form-data; name="{key}"\r\n\r\n{value}').encode()
    body += (f"\r\n--{boundary}--\r\n").encode()
    request = urllib.request.Request(f"http://127.0.0.1:{port}/v1/audio/transcriptions", body,
        {"Content-Type": f"multipart/form-data; boundary={boundary}", "Connection": "close"})
    before = time.perf_counter()
    with urllib.request.urlopen(request, timeout=90) as response:
        text = response.read().decode().strip()
    return text, (time.perf_counter() - before) * 1000

def benchmark(binary, weights, clips, folder):
    name = weights.name
    backend = "qwen3" if name.startswith("musci-asr-") else "ark-asr" if name.startswith("ark-asr-") else "cohere_v2"
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    log_path = folder / (weights.stem + ".log")
    with log_path.open("w") as log:
        proc = subprocess.Popen([binary, "--server", "-m", str(weights), "--backend", backend,
                                 "-l", "en", "--host", "127.0.0.1", "--port", str(port)],
                                stdout=log, stderr=subprocess.STDOUT)
        try:
            for _ in range(600):
                if proc.poll() is not None:
                    raise RuntimeError(f"server exited: {proc.returncode}")
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=.5):
                        break
                except OSError:
                    time.sleep(.2)
            else:
                raise RuntimeError("speech server timed out")
            for _ in range(2):
                warm, _ = transcribe(port, clips[0])
                if not warm:
                    raise RuntimeError("no response from warm-up")
            readings, errors, count, exact = [], 0, 0, 0
            samples = []
            for expected, clip in zip(COMMANDS, clips):
                actual, ms = transcribe(port, clip)
                if not actual.strip():
                    raise RuntimeError(f"{backend} returned no text for spoken command {expected!r}")
                a, b = words(expected), words(actual)
                errors += edits(a, b); count += len(a); exact += a == b
                readings.append(ms)
                rss = subprocess.check_output(["ps", "-o", "rss=", "-p", str(proc.pid)], text=True).strip()
                if rss.isdigit():
                    samples.append(int(rss) / 1024)
                print("CLIP", json.dumps({"model": weights.stem, "ref": expected, "text": actual, "ms": round(ms, 1)}), flush=True)
            result = {"model": weights.stem, "clips": len(readings),
                      "wer_pct": round(100 * errors / count, 2), "exact_pct": round(100 * exact / len(readings), 2),
                      "median_ms": round(statistics.median(readings), 1),
                      "p95_ms": round(sorted(readings)[math.ceil(.95 * len(readings)) - 1], 1),
                      "peak_sampled_rss_mib": round(max(samples), 1) if samples else None,
                      "within_4sec_pct": round(100 * sum(ms <= 4000 for ms in readings) / len(readings), 2)}
            print("RESULT", json.dumps(result), flush=True)
            return result
        except Exception:
            log.flush()
            print(log_path.read_text()[-8000:], file=sys.stderr)
            raise
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill(); proc.wait()

with tempfile.TemporaryDirectory() as tmp:
    folder = pathlib.Path(tmp)
    clips = []
    for i, command in enumerate(COMMANDS):
        aiff, wav = folder / f"{i}.aiff", folder / f"{i}.wav"
        subprocess.run(["say", "-v", "Samantha", "-r", str(170 + 20 * (i % 3)), command, "-o", str(aiff)], check=True)
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(aiff), "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", str(wav)], check=True)
        clips.append(wav.read_bytes())
    for weights in sys.argv[2:]:
        benchmark(sys.argv[1], pathlib.Path(weights), clips, folder)
