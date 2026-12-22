#!/usr/bin/env python3
"""Publish pure Lua and a single portable Rust package with prebuilt targets."""
import argparse
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
from cli_dist import ROOT, third_party


def assemble(cli, workers, target, single=False):
    target.mkdir(exist_ok=True, parents=True)
    platforms = ("macos-arm64", "macos-x64", "windows-x64", "linux-x64")
    if single:
        system = {"darwin": "macos", "win32": "windows", "linux": "linux"}[sys.platform]
        arch = "arm64" if platform.machine().lower() in ("arm64", "aarch64") else "x64"
        platforms = (system + "-" + arch,)
    with tempfile.TemporaryDirectory(prefix="louvre-registry-") as temp:
        root = Path(temp) / "csv"
        shutil.copytree(ROOT / "extensions/csv/package", root)
        if single:
            manifest = root / "package.toml"
            lines = manifest.read_text(encoding="utf-8").splitlines()
            lines = [line for line in lines if '"bin/' not in line or line.startswith(platforms[0])]
            manifest.write_text("\n".join(lines) + "\n", encoding="utf-8")
        for key in platforms:
            name = "louvre-csv.exe" if key == "windows-x64" else "louvre-csv"
            dest = root / "bin" / key / name
            dest.parent.mkdir(parents=True)
            source = workers / name if single else workers / ("worker-" + key) / name
            shutil.copyfile(source, dest)
        licenses = (ROOT / "LICENSE").read_text(encoding="utf-8") + "\n" + third_party(("louvre-csv",))
        (root / "LICENSE").write_text(licenses, encoding="utf-8")
        records = []
        for package in (ROOT / "packages/classic", ROOT / "packages/json", root):
            record = subprocess.check_output([cli.resolve(), "pack", package], cwd=temp, encoding="utf-8")
            print(record)
            records.append(record)
        archives = list(Path(temp).glob("*.lvpk"))
        if len(archives) != len(records):
            raise RuntimeError("Unexpected number of library archives")
        for package in archives:
            shutil.copyfile(package, target / package.name)
        (target / "registry.toml").write_bytes(("format = 1\n\n" + "\n".join(records)).encode("utf-8"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    parser.add_argument("workers", type=Path)
    parser.add_argument("target", type=Path)
    parser.add_argument("--single", action="store_true", help="test one local target")
    args = parser.parse_args()
    assemble(args.cli, args.workers, args.target, args.single)
