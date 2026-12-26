#!/usr/bin/env python3
"""Build independently addressable desktop templates. Only maintainers need Cargo."""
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
# Stable LVRT indices. Keep the first four in tray/network bitmask order.
PROFILES = (
    ("base", (), None),
    ("tray", ("tray",), None),
    ("network", ("network",), None),
    ("network+tray", ("network", "tray"), None),
    ("core", (), "@core"),
    ("light", (), "@light"),
    ("files", (), "@files"),
    ("http", ("net-http",), "@http"),
    # Exact core-only combinations. An empty capability string disables
    # optional renderers. No template opts a worker into the app process.
    ("compact", (), ""),
    ("compact+regex", ("linked-regex",), ""),
    ("compact+sqlite", ("linked-sqlite",), ""),
    ("compact+regex+sqlite", ("linked-regex", "linked-sqlite"), ""),
)
VERSION = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M).group(1)
NO_DICT = 255
# A frame needs at most two parents. Keep the common small UI case standalone.
DICTIONARIES = (4, 0, 4, 2, NO_DICT, 4, 0, 2, 4, 8, 8, 8)


def archive(images, output, zstd):
    """Independently addressable frames with bounded zstd dictionary dependencies."""
    index = bytearray(b"LVRT3" + bytes([len(images)]))
    frames = []
    for i, image in enumerate(images):
        data = image.read_bytes()
        block = image.with_suffix(".packed")
        dictionary = NO_DICT
        if zstd:
            cmd = [zstd, "-q", "-19", "--no-check", "-f", "-o", block, image]
            parent = DICTIONARIES[i]
            if parent != NO_DICT:
                # Older zstd releases may not support patch mode.
                patched = subprocess.run([*cmd, "--patch-from=" + str(images[parent])], capture_output=True)
                if patched.returncode == 0:
                    dictionary = parent
            if dictionary == NO_DICT:
                subprocess.run(cmd, check=True)
        else:
            block.write_bytes(zlib.compress(data, 9))
        frames.append(block)
        index.extend(struct.pack("<Q32sQBB", len(data), hashlib.sha256(data).digest(),
                                 block.stat().st_size, int(bool(zstd)), dictionary))
        print(f"Frame {i}: {block.stat().st_size:,} bytes, dictionary {dictionary}", flush=True)
    target = images[0].parent / "finished"
    with target.open("wb") as writer:
        writer.write(index)
        for block in frames:
            with block.open("rb") as reader:
                shutil.copyfileobj(reader, writer)
    target.replace(output)


def build(target, output, zstd):
    env = {k: v for k, v in os.environ.items() if k not in ("LOUVRE_NATIVE_DIR", "LOUVRE_RUNTIME_ARCHIVE", "LOUVRE_CAPS")}
    env.update(LOUVRE_TEMPLATE="1", CARGO_PROFILE_RELEASE_STRIP="symbols",
               CARGO_PROFILE_RELEASE_LTO="fat", CARGO_PROFILE_RELEASE_OPT_LEVEL="z",
               CARGO_PROFILE_RELEASE_CODEGEN_UNITS="1", CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_STRIP="none")
    inputs = ("capabilities.rs", "runtime_config.rs", "gpui/build.rs", "cli/build.rs")
    env["LOUVRE_BUILD_INPUT"] = hashlib.sha256(b"".join(
        (ROOT / "crates" / name).read_bytes() for name in inputs)).hexdigest()
    cmd = ["cargo", "build", "--locked", "--release", "--no-default-features", "-p", "louvre-cli", "--bin", "louvre"]
    root = Path(os.getenv("CARGO_TARGET_DIR", ROOT / "target"))
    if target:
        cmd += ["--target", target]
        root = root / target
    binary = root / "release" / ("louvre.exe" if os.name == "nt" else "louvre")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="louvre-runners-", dir=output.parent) as tmp:
        images = []
        for name, features, preset in PROFILES:
            if preset is not None:
                env["LOUVRE_CAPS"] = preset
            else:
                env.pop("LOUVRE_CAPS", None)
            subprocess.run(cmd + ["--features", ",".join(("desktop", *features))], env=env, cwd=ROOT, check=True)
            signature = subprocess.check_output([binary, "--louvre-template"], text=True).split()
            network = "network" in features or "net-http" in features
            if signature != [VERSION, str(int(network)), str(int("tray" in features))]:
                raise RuntimeError(f"unexpected runner configuration: {signature}")
            caps = subprocess.check_output([binary, "--louvre-capabilities"], text=True).strip()
            if bool(caps) == (preset in ("@core", "")) or (name == "http" and "http" not in caps.split(",")):
                raise RuntimeError(f"unexpected runtime capabilities: {caps}")
            renderers = subprocess.check_output([binary, "--louvre-renderers"], text=True).strip()
            expected = "" if preset == "" else "canvas,grid,image"
            if renderers != expected:
                raise RuntimeError(f"unexpected GPUI renderers for {name}: {renderers}")
            for worker in ("regex", "sqlite"):
                # A linked worker accepts clean EOF. Unknown names must fail.
                probe = subprocess.run([binary, "--louvre-worker", worker], input=b"",
                                       capture_output=True, timeout=15)
                if (probe.returncode == 0) != ("linked-" + worker in features):
                    raise RuntimeError(f"unexpected {worker} dispatch for {name}: {probe.stderr!r}")
            path = Path(tmp) / name
            shutil.copyfile(binary, path)
            images.append(path)
            print(f"Runtime {name}: {path.stat().st_size:,} bytes", flush=True)
        archive(images, output, zstd)
    print(f"Embedded runtime set: {output.stat().st_size:,} bytes", flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("output", type=Path)
    cli.add_argument("--target")
    cli.add_argument("--zlib", action="store_true", help="use zlib even when zstd is available")
    args = cli.parse_args()
    build(args.target, args.output.resolve(), None if args.zlib else shutil.which("zstd"))
