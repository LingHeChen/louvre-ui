#!/usr/bin/env python3
"""Time complete saves up to the dev runtime's Reloaded message on a real desktop."""
import argparse
import json
from pathlib import Path
import queue
import statistics
import subprocess
import tempfile
import threading
import time

from smoke_cli import call, isolated, require, source


def sample(cli, root, single, count):
    env = dict(isolated(root), LOUVRE_HOME=str(root / "home"))
    project = root / ("Standalone.luau" if single else "Project")
    entry = project if single else project / "src/main.luau"
    if not single:
        call([cli, "new", project], root, env)
    entry.write_text(source("Original"), encoding="utf-8")
    events = queue.Queue()
    process = subprocess.Popen([cli, "dev", project], cwd=root, env=env, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT)

    def collect():
        for line in process.stdout:
            events.put((time.perf_counter_ns(), line.decode("utf-8", "replace")))
        events.put((None, "process exited"))

    reader = threading.Thread(target=collect, daemon=True)
    reader.start()

    def until(marker):
        logs = []
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            try:
                end, line = events.get(timeout=max(0.01, deadline - time.monotonic()))
            except queue.Empty:
                break
            logs.append(line)
            if end is None:
                break
            if marker in line:
                return end
        raise RuntimeError(f"Missing {marker!r} in {''.join(logs)[-1500:]}")

    try:
        until("Watching ")
        # Discard the initial window creation and one update.
        time.sleep(0.35)
        results = {"write": [], "replace": []}
        for i in range(2 * count + 1):
            title = f"Reload {i:03}"
            text = source(title)
            if i % 2:
                save = entry.with_suffix(".tmp")
                save.write_text(text, encoding="utf-8")
                start = time.perf_counter_ns()
                save.replace(entry)
                key = "replace"
            else:
                start = time.perf_counter_ns()
                entry.write_text(text, encoding="utf-8")
                key = "write"
            elapsed = (until("Reloaded · " + title) - start) / 1e6
            if i:
                results[key].append(round(elapsed, 2))
        require(process.poll() is None, "dev exited")
        return {k: {"median_ms": statistics.median(v), "samples_ms": v} for k, v in results.items()}
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)
        reader.join(timeout=1)
        process.stdout.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--rounds", type=int, default=9)
    args = parser.parse_args()
    if not 1 <= args.rounds <= 100:
        parser.error("use 1..100 samples per save method")
    with tempfile.TemporaryDirectory(prefix="louvre-dev-bench-") as tmp:
        print(json.dumps({name: sample(args.cli.resolve(strict=True), Path(tmp).resolve(), name == "single", args.rounds)
                          for name in ("single", "project")}, indent=2))
