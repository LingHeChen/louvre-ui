#!/usr/bin/env python3
"""Consume the public download and HTTPS registry using an independently supplied SHA256SUMS hash."""
import argparse
import hashlib
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile

from smoke_cli import ROOT, WIN, call, isolated, require
from smoke_packages import verify
from smoke_stdlib import verify as verify_stdlib
from smoke_profiles import verify as verify_profiles


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def download(url, path):
    subprocess.run([
        "curl.exe" if WIN else "curl", "-q", "--fail", "--silent", "--show-error", "--location",
        "--proto", "=https", "--proto-redir", "=https", "--retry", "4", "--retry-all-errors",
        "--connect-timeout", "25", "--max-time", "360", "--output", path, url,
    ], check=True, timeout=900)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("checksums_sha256", help="SHA-256 of the expected SHA256SUMS file")
    parser.add_argument("--desktop", action="store_true", help="also require real application windows")
    parser.add_argument("--local", type=Path, help="exercise staged assets before publishing")
    parser.add_argument("--arch", choices=("arm64", "x64"), help="also supports Intel CLI under Rosetta")
    args = parser.parse_args()
    require(re.fullmatch(r"[0-9a-f]{64}", args.checksums_sha256), "Expected a lowercase SHA-256 digest")
    cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    version = re.search(r'^version = "(\d+\.\d+\.\d+)"$', cargo, re.MULTILINE).group(1)
    base = "https://github.com/LingHeChen/louvre-ui/releases/download/v" + version + "/"
    system = {"darwin": "macos", "win32": "windows", "linux": "linux"}[sys.platform]
    arch = args.arch or {"x86_64": "x64", "amd64": "x64", "arm64": "arm64", "aarch64": "arm64"}[platform.machine().lower()]
    folder = f"louvre-ui-{version}-{system}-{arch}"
    name = folder + (".zip" if WIN else ".tar.gz")
    with tempfile.TemporaryDirectory(prefix="louvre-download-") as tmp:
        root = Path(tmp)
        registry = root / "registry"
        registry.mkdir()

        def get(file, expected, dest=root):
            path = dest / file
            if args.local:
                shutil.copyfile(args.local / file, path)
            else:
                download(base + file, path)
            require(digest(path) == expected, "checksum mismatch " + file)
            print("Verified", file, expected, flush=True)
            return path

        sums = get("SHA256SUMS", args.checksums_sha256).read_text(encoding="utf-8")
        checks = {}
        for line in sums.splitlines():
            sha, file = line.split("  ")
            require(file not in checks and re.fullmatch(r"[0-9a-f]{64}", sha), "bad checksum entry")
            checks[file] = sha
        libraries = {"registry.toml", "json-0.1.2.lvpk", "classic-1.0.0.lvpk", "csv-1.0.0.lvpk"}
        platforms = ("macos-arm64.tar.gz", "macos-x64.tar.gz", "linux-x64.tar.gz", "windows-x64.zip")
        expected = libraries | {f"louvre-ui-{version}-{target}" for target in platforms}
        require(expected <= checks.keys(), f"missing release checksums: {expected - checks.keys()}")
        archive = get(name, checks[name])
        for file in sorted(libraries):
            get(file, checks[file], registry)
        shutil.unpack_archive(archive, root / "unpacked")
        install = root / "unpacked" / folder
        binary = install / ("louvre.exe" if WIN else "louvre")
        legacy = install / ("louvre-ui.exe" if WIN else "louvre-ui")
        require(legacy.is_file(), "missing louvre-ui compatibility entry")
        env = isolated(root)
        if tuple(map(int, version.split("."))) >= (0, 5, 0):
            require(binary.is_file(), "missing louvre executable")
            for cli in (binary, legacy):
                actual = call([cli, "--version"], root, env).strip()
                require(actual == f"{cli.stem} {version}", f"version mismatch for {cli}: {actual}")
                tree = call([cli, "tree", install / "examples/package-lab", "--json"], root, env)
                require('"roots"' in tree, f"missing dependency tree from {cli}")
            for sample in sorted((ROOT / "site/examples").glob("*.luau")):
                script = Path(shutil.copy2(sample, root))
                call([binary, "check", script], root, env)
            print(f"Verified both CLI entry points and website examples for {version} on {system}-{arch}", flush=True)
        else:
            # Public releases through 0.4.0 shipped only the original name.
            binary = legacy
        if tuple(map(int, version.split("."))) >= (0, 6, 0):
            from smoke_web import verify as verify_web
            verify_web(binary, install / "examples")
        verify(binary, registry, args.desktop, install / "examples/package-lab",
               None if args.local else base + "registry.toml")
        verify_stdlib(binary, desktop=args.desktop)
        verify_profiles(binary, desktop=args.desktop, tray=args.desktop and sys.platform in ("darwin", "win32"))


if __name__ == "__main__":
    main()
