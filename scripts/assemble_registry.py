#!/usr/bin/env python3
"""Publish pure Lua and a single portable Rust package with prebuilt targets."""
import argparse
import hashlib
import os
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


def portable_fixture(cli, target):
    """Resolve once on the index builder, then share only the manifest, lock and source."""
    dest = target / "cross-platform"
    with tempfile.TemporaryDirectory(prefix="louvre-lock-") as tmp:
        work = Path(tmp)
        for item in target.iterdir():
            if item.is_file():
                shutil.copyfile(item, work / item.name)
        project = work / "sample"
        (project / "src").mkdir(parents=True)
        (project / "louvre.toml").write_bytes(b'entry = "src/main.luau"\n')
        (project / "src/main.luau").write_bytes((
            'local row = require("csv").parse("flower,amount\\nrose,128\\n")[1]\n'
            'local json = require("json")\n'
            'assert(json.decode(json.encode(row)).amount == "128")\n'
            'return require("ui").Text{row.flower}\n'
        ).encode())
        env = dict(os.environ, LOUVRE_HOME=str(work / "profile"))
        for name, flags in [("json", []), ("csv", ["--native"])]:
            subprocess.run([cli.resolve(), "add", name, *flags, "--registry", "../registry.toml"],
                           env=env, cwd=project, check=True)
        dest.mkdir(exist_ok=True)
        (dest / "src").mkdir(exist_ok=True)
        for name in ("louvre.toml", "louvre.lock", "src/main.luau"):
            shutil.copyfile(project / name, dest / name)
        print("Generated cross-platform lock", hashlib.sha256((dest / "louvre.lock").read_bytes()).hexdigest())



if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    parser.add_argument("workers", type=Path)
    parser.add_argument("target", type=Path)
    parser.add_argument("--single", action="store_true", help="test one local target")
    parser.add_argument("--fixture", action="store_true", help="also generate a portable CI test project")
    args = parser.parse_args()
    assemble(args.cli, args.workers, args.target, args.single)
    if args.fixture:
        portable_fixture(args.cli, args.target)
