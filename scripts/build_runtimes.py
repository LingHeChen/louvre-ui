#!/usr/bin/env python3
"""Build the four release runners natively. Only maintainers need this step."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[1]
PROFILES = ((), ("tray",), ("network",), ("network", "tray"))
VERSION = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M).group(1)


def build(target, output):
    env = {k: v for k, v in os.environ.items() if k not in ("LOUVRE_NATIVE_DIR", "LOUVRE_RUNTIME_ARCHIVE")}
    env["LOUVRE_TEMPLATE"] = "1"
    cmd = ["cargo", "build", "--locked", "--release", "--no-default-features", "-p", "louvre-cli"]
    root = Path(os.getenv("CARGO_TARGET_DIR", ROOT / "target"))
    if target:
        cmd += ["--target", target]
        root = root / target
    binary = root / "release" / ("louvre-ui.exe" if os.name == "nt" else "louvre-ui")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="louvre-runners-", dir=output.parent) as tmp:
        raw = Path(tmp) / "runners"
        blob = Path(tmp) / "packed"
        index = bytearray()
        with raw.open("wb") as stream:
            for features in PROFILES:
                subprocess.run(cmd + ["--features", ",".join(("desktop", *features))], env=env, cwd=ROOT, check=True)
                signature = subprocess.check_output([binary, "--louvre-template"], text=True).split()
                if signature != [VERSION, str(int("network" in features)), str(int("tray" in features))]:
                    raise RuntimeError(f"unexpected runner configuration: {signature}")
                image = binary.read_bytes()
                index.extend(struct.pack("<Q", len(image)) + hashlib.sha256(image).digest())
                stream.write(image)
                print(f"Runtime {features or ('base',)}: {len(image):,} bytes", flush=True)
        # A shared compression window avoids shipping four copies of GPUI.
        # There is a plain zlib fallback for source builders without zstd.
        zstd = shutil.which("zstd")
        if zstd:
            subprocess.run([zstd, "-q", "-16", "--long=26", "--no-check", "-o", blob, raw], check=True)
        else:
            blob.write_bytes(zlib.compress(raw.read_bytes(), 9))
        with (Path(tmp) / "finished").open("wb") as writer, blob.open("rb") as reader:
            writer.write(b"LVRT1" + bytes([int(bool(zstd))]) + index)
            shutil.copyfileobj(reader, writer)
        (Path(tmp) / "finished").replace(output)
    print(f"Embedded runtime set: {output.stat().st_size:,} bytes", flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("output", type=Path)
    cli.add_argument("--target")
    args = cli.parse_args()
    build(args.target, args.output.resolve())
