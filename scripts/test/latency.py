#!/usr/bin/env python3
"""Run the isolated, synthetic latency cases on macOS. No live account tests."""
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[2]

def run(case):
    with tempfile.TemporaryDirectory(prefix="dive-latency-") as directory:
        root = Path(directory)
        fake = root / ".local/bin/codex"
        fake.parent.mkdir(parents=True)
        shutil.copyfile(repo / "scripts/test/fake-codex.py", fake)
        fake.chmod(0o700)
        env = dict(os.environ, HOME=directory, DIVE_DIR=directory, DIVE_DRY_RUN="1",
                   DIVE_FAKE_SCREEN=str(repo / "scripts/ready.png"), DIVE_FRONT="Comet",
                   DIVE_OFFLINE=str(root / "offline"), DIVE_SAID=str(root / "said"),
                   CARGO_HOME=os.environ.get("CARGO_HOME", str(Path.home() / ".cargo")),
                   RUSTUP_HOME=os.environ.get("RUSTUP_HOME", str(Path.home() / ".rustup")))
        command = ["cargo", "test", "--release", "--offline", "--locked", "engine::latency::" + case,
                   "--", "--ignored", "--nocapture", "--test-threads=1"]
        return subprocess.run(command, cwd=repo, env=env, check=True, text=True, stdout=subprocess.PIPE).stdout

def summary(values):
    return [round(statistics.median(values), 3), round(sorted(values)[28], 3)]

if __name__ == "__main__":
    run("latency_regression")
    print("Regression passed")
    results = run("latency_bench")
    for case in ("tab", "blocked", "overlap"):
        samples = [list(map(int, row.split("BENCH " + case + " ", 1)[1].split())) for row in results.splitlines() if "BENCH " + case + " " in row]
        assert len(samples) == 31
        print(case, "cold", samples[0])
        warm = samples[1:]
        print("warm n", len(warm), "calls", sum(s[1] for s in warm), "effects", sum(s[2] for s in warm),
              "failed clicks", sum(s[3] for s in warm))
        for index, name in enumerate(("last step ms", "worker ms", "next queue ms", "next completion ms"), 4):
            print(name, "median/p95", summary([s[index] / (1 if index == 4 else 1000) for s in warm]))
