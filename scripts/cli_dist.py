#!/usr/bin/env python3
"""Assemble a native CLI download. Ship examples and notices, no project build cache."""
import argparse
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"


def main():
    args = argparse.ArgumentParser()
    args.add_argument("binary", type=Path)
    binary = args.parse_args().binary.resolve(strict=True)
    version = subprocess.check_output([binary, "--version"], text=True).strip().split()
    if len(version) != 2 or version[0] != "louvre-ui":
        raise SystemExit("Unrecognized CLI")
    system = {"darwin": "macos", "win32": "windows", "linux": "linux"}[sys.platform]
    arch = {"x86_64": "x64", "amd64": "x64", "arm64": "arm64", "aarch64": "arm64"}[platform.machine().lower()]
    name = f"louvre-ui-{version[1]}-{system}-{arch}"
    DIST.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="louvre-cli-") as tmp:
        root = Path(tmp) / name
        root.mkdir()
        shutil.copyfile(binary, root / binary.name)
        (root / binary.name).chmod(0o755)
        for file in ["README.md", "NOTICE.md", "LICENSE", "Cargo.lock"]:
            shutil.copyfile(ROOT / file, root / file)
        for folder in ["docs", "examples", "crates/cli/sdk"]:
            # Build only from git's tracked inputs. Local dist/, .env and logs stay out.
            fixed = subprocess.check_output(["git", "ls-files", "-z", "--", folder], cwd=ROOT)
            for raw in fixed.split(b"\0"):
                if raw:
                    relative = Path(raw.decode())
                    dest = root / relative
                    dest.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(ROOT / relative, dest)
        if system == "windows":
            archive = DIST / f"{name}.zip"
            with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
                for file in sorted(root.rglob("*")):
                    if file.is_file():
                        z.write(file, file.relative_to(tmp))
        else:
            archive = DIST / f"{name}.tar.gz"
            with tarfile.open(archive, "w:gz", compresslevel=9) as tar:
                tar.add(root, arcname=name)
        print(archive.name, archive.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
