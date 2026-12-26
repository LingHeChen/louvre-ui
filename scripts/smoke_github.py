#!/usr/bin/env python3
"""Opt-in integration test against real GitHub assets and a pinned Rust workspace."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from smoke_cli import MAC, WIN, ROOT, SUFFIX, call, copy_cli, isolated, native_runner, require, window

REPO = "LingHeChen/louvre-ui"
TAG = "v0.4.0"
COMMIT = "56ed924c6b07ee0e19b6e49d80fb52252e330071"
TREE = "558d3f71e8e52228f6c9de1e64b01dfd05d08bf0cdac5e0fdc67a23ccf646fa4"
CSV = "6779c36d6fba468e47d861568b58fb18568e547bc541a4d333c376eec352723e"
JSON = "3bccc372e5c271d82076834777b825bfe35c5f6e169884e26cd1fee1324ff57d"

EXAMPLE = ROOT / "examples/github-packages/src/main.luau"


def verify(cli, mode, desktop, keep):
    with tempfile.TemporaryDirectory(prefix="louvre-github-") as tmp:
        base = Path(tmp).resolve()
        home = base / "开发者 with spaces"
        project = home / "orders"
        (project / "src").mkdir(parents=True)
        env = isolated(home)
        env["LOUVRE_HOME"] = str(home / "profile")
        binary = copy_cli(cli, home)
        legacy = binary.with_name("louvre-ui" + (".exe" if WIN else ""))
        shutil.copy2(cli.with_name(legacy.name), legacy)
        title = f"Louvre CSV {mode}"
        manifest = project / "louvre.toml"
        manifest.write_text('entry = "src/main.luau"\n', encoding="utf-8")
        main = EXAMPLE.read_text(encoding="utf-8").replace('title="Louvre CSV"', f'title="{title}"')
        require(title in main, "expected example title")
        (project / "src/main.luau").write_text(main, encoding="utf-8")
        lock = project / "louvre.lock"
        cache = project / ".louvre"
        probe = base / "visible"
        if MAC and desktop:
            subprocess.run(["swiftc", ROOT / "scripts/visible.swift", "-o", probe], check=True)
        if WIN:
            import ctypes
            ctypes.windll.kernel32.SetErrorMode(0x0001 | 0x0002)

        def run(*args, ok=True, cargo=False):
            if cargo:
                build = dict(os.environ, LOUVRE_HOME=env["LOUVRE_HOME"])
                subprocess.run([binary, *args], cwd=project, env=build, check=True, timeout=900)
                return
            return call([binary, *args], project, env, ok)

        def check_frame(frame):
            nodes = {n["id"] for n in json.loads(frame)["nodes"]}
            require({"verified-json", "verified-csv"} <= nodes, "missing CSV + JSON view")

        print(f"GitHub {mode} using {run('--version').strip()}", flush=True)
        if mode == "prebuilt":
            run("add", "csv", "--github", f"{REPO}@{TAG}", "--native", "--sha256", CSV)
            run("add", "json", "--github", REPO, "--tag", TAG, "--asset", "json-0.1.2.lvpk",
                "--sha256", JSON)
            require(not (cache / "builds").exists(), "prebuilt install built a local worker")
            worker = cache / "packages" / (CSV + ".lvpk")
            require(hashlib.sha256(worker.read_bytes()).hexdigest() == CSV, "incorrect release asset")
        else:
            run("add", f"github.com/{REPO}/packages/json@{COMMIT}", "--source", "--sha256", TREE)
            args = ["add", f"github.com/{REPO}/extensions/csv@{TAG}", "--source", "--native"]
            before = manifest.read_bytes(), lock.read_bytes()
            run(*args, "--sha256", "0" * 64, ok=False)
            require(before == (manifest.read_bytes(), lock.read_bytes()), "hash mismatch changed project")
            require(not (cache / "builds").exists(), "built unverified sources")
            run(*args, "--sha256", TREE, cargo=True)
            worker, = (cache / "builds").glob("*.worker")
            require(COMMIT in run("list") and TREE in run("list"), "incomplete source pin")

        print(f"{mode} installed, checking offline use without Rust", flush=True)
        snapshot = manifest.read_bytes(), lock.read_bytes()
        require(snapshot[1].startswith(b"format = 2") and snapshot[1].count(b"[[package]]") == 2,
                "expected flat v2 lockfile")
        run("lock", "--offline")
        run("update", "csv")
        run("sync", "--locked", "--offline")
        require(snapshot == (manifest.read_bytes(), lock.read_bytes()), "stable update changed pins")
        require(f" {mode})" in run("tree"), "wrong mode in the dependency tree")
        run("check")
        check_frame(run("inspect", "--json"))

        def tamper(wait=None):
            original = worker.read_bytes()
            worker.write_bytes(original + b"tampered")
            run("check", ok=False)
            run("sync", "--locked", "--offline", "--allow-native", ok=False)
            if wait:
                wait(title, "checksum mismatch" if mode == "prebuilt" else "unapproved or changed")
            worker.write_bytes(original)
            if wait:
                wait(title, "Reloaded · " + title)
            run("revoke", "csv")

        if desktop:
            with window([binary, "dev", project], home, env, title, probe) as wait:
                wait(title, "Watching ")
                tamper(wait)
        else:
            tamper()
        run("check", ok=False)
        run("sync", "--locked", "--offline", ok=False)
        shutil.rmtree(cache)
        tree = json.loads(call([legacy, "tree", "--json"], project, env))
        require(tree["roots"] == ["csv", "json"], "locked graph unavailable without the cache")
        require(all(p["mode"] == mode for p in tree["packages"]), "wrong source mode")
        lock.rename(base / "original.lock")
        run("lock")
        require(snapshot == (manifest.read_bytes(), lock.read_bytes()), "cold lock changed pins")
        require(not cache.exists(), "lock or tree created install state")
        require(not any((home / "profile/approved").glob("*")), "lock granted native access")
        print(f"{mode} cold lock without Rust, local tree and update OK", flush=True)
        run("sync", "--locked", "--offline", "--allow-native", ok=False)
        run("sync", "--locked", ok=False)
        run("sync", "--locked", "--allow-native", cargo=mode == "source")
        require(snapshot == (manifest.read_bytes(), lock.read_bytes()), "cold restore changed project")
        call([legacy, "install", "--locked", "--offline"], project, env)
        run("sync", "--locked", "--offline")
        check_frame(run("inspect", "--json"))
        if desktop:
            with window([binary, "run", project], home, env, title, probe):
                pass
        app = base / (title + SUFFIX)
        run("build", ".", "-o", app)
        if keep:
            shutil.copytree(project, keep / mode, ignore=shutil.ignore_patterns(".louvre"))
        run("remove", "csv")
        require(not worker.exists(), "removed worker left behind")
        run("check", ok=False)
        shutil.rmtree(home)
        env["LOUVRE_HOME"] = str(base / "fresh-profile")
        runner = native_runner(app)
        check_frame(call([runner, "--louvre-inspect"], base, env))
        licenses = call([runner, "--louvre-licenses"], base, env)
        require("csv 1.0.0" in licenses and "json 0.1.2" in licenses, "missing package licenses")
        if desktop:
            with window([runner], base, env, title, probe):
                pass
        if keep:
            shutil.move(str(app), str(keep / app.name))
        print(f"{mode} passed cold restore, tamper, revocation, run and standalone app", flush=True)


if __name__ == "__main__":
    flags = argparse.ArgumentParser(description=__doc__)
    flags.add_argument("binary", type=Path)
    flags.add_argument("--mode", choices=["prebuilt", "source", "both"], default="both")
    flags.add_argument("--desktop", action="store_true")
    flags.add_argument("--keep", type=Path, help="new directory for the two examples and apps")
    args = flags.parse_args()
    if args.keep:
        args.keep.mkdir(parents=True, exist_ok=False)
    for kind in ("prebuilt", "source"):
        if args.mode in (kind, "both"):
            verify(args.binary.resolve(), kind, args.desktop, args.keep)
