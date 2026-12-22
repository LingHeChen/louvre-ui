#!/usr/bin/env python3
"""Consumer acceptance using only a release CLI, package sources and a registry."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from smoke_cli import MAC, WIN, ROOT, SUFFIX, call, isolated, native_runner, require, window
from smoke_modules import verify as verify_modules

CSV = r'''
local csv = require("csv")
local host = require("@sdk/host")
local sample = csv.encode({"order", "note"}, {{"ORD-301", "中文, flower"}, {"ORD-302", "hello\nworld"}})
local parsed = csv.parse(sample)
assert(#parsed == 2 and parsed[1].note == "中文, flower" and parsed[2].note == "hello\nworld")
assert(not pcall(csv.parse, "a,b\n1,2,3\n"))
assert(csv.parse("code\nLouvre\n")[1].code == "Louvre")
assert(not pcall(host.call, "native.call", {package = "csv", method = "undeclared"}))
if not require("env").isPreview then
    local task = require("task")
    async(function()
        local parse, find = task.wrap(csv.parseAsync), task.wrap(regex.findAsync)
        local records = await(parse(sample))
        local id = await(find("[0-9]+", records[1].order))
        assert(id == "301" and records[2].note == "hello\nworld")
        local conn = sqlite.open(":memory:")
        local query = task.wrap(conn.queryAsync, conn)
        assert(await(query("SELECT ? AS n", {id}))[1].n == "301")
        assert(await(query("SELECT 42 AS n", nil))[1].n == 42)
        assert(not pcall(function() await(query("SELECT * FROM missing_table", nil)) end))
        assert(conn:close())
        require("log").info("AWAIT_CSV_REGEX_SQLITE_OK")
    end)
end
'''


def verify(cli, registry, desktop, source, url=None):
    with tempfile.TemporaryDirectory(prefix="louvre-packages-") as tmp:
        base = Path(tmp).resolve()
        home = base / "用户项目 with spaces"
        home.mkdir()
        env = isolated(home)
        env["LOUVRE_HOME"] = str(home / "profile")
        for key in ("TMPDIR", "TEMP", "TMP"):
            env[key] = str(base)
        binary = home / cli.name
        shutil.copy2(cli, binary)
        project = home / "orders"
        source = source.resolve()
        shutil.copytree(source, project, ignore=shutil.ignore_patterns(".louvre", "dist"))
        manifest, lock = project / "louvre.toml", project / "louvre.lock"
        original = lock.read_bytes()
        probe = base / "visible"
        if MAC and desktop:
            subprocess.run(["swiftc", ROOT / "scripts/visible.swift", "-o", probe], check=True)
        if WIN:
            import ctypes
            ctypes.windll.kernel32.SetErrorMode(0x0001 | 0x0002)

        def run(*args, ok=True):
            return call([binary, *args], project, env, ok)

        def first_frame():
            frame = json.loads(run("inspect", "--json"))
            require(len(frame["nodes"]) == 28 and "select-3" in frame["focus"], "orders frame")
            require(any(n["id"] == "total" for n in frame["nodes"]), "missing total")

        print("Cold consumer", run("--version").strip(), "without Cargo/Rust on PATH", flush=True)
        run("check", ok=False)
        run("install", "--locked", "--offline")
        require(original == lock.read_bytes(), "locked installation changed portable lock")
        first_frame()
        print("rxi/json.lua encode+decode, classic, regex, rusqlite 3 rows total=412 OK", flush=True)
        run("remove", "classic")
        run("check", ok=False)
        run("add", "classic@^1")
        run("update", "json")
        first_frame()
        before = (manifest.read_bytes(), lock.read_bytes())
        run("add", "json@^99", ok=False)
        require((manifest.read_bytes(), lock.read_bytes()) == before, "failed resolution changed project")

        index = url or "registry/registry.toml"
        if not url:
            shutil.copytree(registry, project / "registry")
        require("1.0.0" in run("list"), "stock packages missing")
        def digest_of(name):
            return hashlib.sha256((registry / name).read_bytes()).hexdigest()

        lua_digest = digest_of("json-0.1.2.lvpk")
        digest = digest_of("csv-1.0.0.lvpk")
        run("add", "json", "--registry", index, "--sha256", lua_digest)
        require(lua_digest in run("list"), "external Lua module missing")
        first_frame()
        print("External json.lua", lua_digest, "from", index, "OK", flush=True)
        run("add", "csv", "--registry", index, ok=False)
        before = (manifest.read_bytes(), lock.read_bytes())
        run("add", "csv", "--native", "--registry", index, "--sha256", "0"*64, ok=False)
        require(before == (manifest.read_bytes(), lock.read_bytes()), "hash mismatch changed lock")
        require(not (home / "profile/approved" / digest).exists(), "unverified executable trusted")
        run("add", "csv", "--native", "--registry", index, "--sha256", digest)
        print("Portable lock SHA256", hashlib.sha256(lock.read_bytes()).hexdigest(), flush=True)
        require("csv@1.0.0" in run("list"), "native extension missing")
        main = project / "src/main.luau"
        file = main.read_text(encoding="utf-8")
        file = file.replace("local rows =", CSV + "\nlocal rows =")
        require("local csv" in file, "test must invoke external extension")
        main.write_text(file, encoding="utf-8")
        first_frame()
        cached = project / ".louvre/packages" / (digest + ".lvpk")
        with cached.open("ab") as f:
            f.write(b"tampered")
        run("check", ok=False)
        cached.unlink()
        shutil.rmtree(home / "profile")
        run("install", "--locked", ok=False)
        run("install", "--locked", "--allow-native")
        if not url:
            fixture = project / "registry/cross-platform"
            if fixture.is_dir():
                shared = (fixture / "louvre.lock").read_bytes()
                run("install", fixture, "--locked", "--offline", "--allow-native")
                run("check", fixture)
                require((fixture / "louvre.lock").read_bytes() == shared, "cross-target lock changed")
                print("Replayed cross-platform lock", hashlib.sha256(shared).hexdigest(), "OK", flush=True)
            shutil.rmtree(project / "registry")
        run("install", "--offline", "--locked")
        first_frame()
        run("revoke", "json", ok=False)
        run("revoke", "sqlite", ok=False)
        run("revoke", "csv")
        run("check", ok=False)
        run("install", "--locked", "--offline", "--allow-native")
        print("External csv worker", digest, "quoted Unicode, error recovery, tamper and consent checks OK", flush=True)
        if desktop:
            with window([binary, "run", project], home, env, "Louvre Orders 412", probe) as wait:
                wait("Louvre Orders 412", "AWAIT_CSV_REGEX_SQLITE_OK")
            with window([binary, "dev", project], home, env, "Louvre Orders 412", probe) as wait:
                wait("Louvre Orders 412", "Watching ")
                main.write_text(file.replace("total == 412", "error('rejected-order-edit')"), encoding="utf-8")
                wait("Louvre Orders 412", "rejected-order-edit")
                main.write_text(file.replace("Louvre Orders 412", "Louvre Orders Reloaded"), encoding="utf-8")
                wait("Louvre Orders Reloaded", "Reloaded · Louvre Orders Reloaded")
                # Authorization, manifest and lock changes must be observed without editing the main file.
                run("revoke", "csv")
                wait("Louvre Orders Reloaded", "unapproved native executable")
                run("install", "--locked", "--allow-native", "--offline")
                local = project / "vendor/heading"
                (local / "src").mkdir(parents=True)
                (local / "package.toml").write_text('name="heading"\nversion="1.0.0"\nentry="src/index.lua"\n',
                                                    encoding="utf-8")
                (local / "LICENSE").write_text("Louvre test fixture", encoding="utf-8")
                title = local / "src/index.lua"
                title.write_text('return "Louvre Package A"', encoding="utf-8")
                run("add", "heading", "--path", "vendor/heading", "--offline")
                main.write_text(file.replace('"Louvre Orders 412"', 'require("heading")'), encoding="utf-8")
                wait("Louvre Package A", "Reloaded · Louvre Package A")
                title.write_text('error("rejected-dependency-edit")', encoding="utf-8")
                run("update", "heading", "--offline")
                wait("Louvre Package A", "rejected-dependency-edit")
                title.write_text('return "Louvre Package B"', encoding="utf-8")
                run("update", "heading", "--offline")
                wait("Louvre Package B", "Reloaded · Louvre Package B")
            print("Real run, dev, native approval revocation, dependency reload and failure recovery OK", flush=True)
        run("run", "build")
        app = project / "dist" / ("春日花店" + SUFFIX)
        independent = base / ("Independent" + SUFFIX)
        app.rename(independent)
        shutil.rmtree(home)
        env["LOUVRE_HOME"] = str(base / "fresh-user")
        runner = native_runner(independent)
        result = call([runner, "--louvre-check"], base, env)
        require("28 nodes" in result, "relocated app failed")
        notices = call([runner, "--louvre-licenses"], base, env)
        for marker in ("csv 1.0.0", "classic 1.0.0", "json 0.1.2", "sqlite 1.0.0", "regex 1.0.0"):
            require(marker in notices, "missing dependency license " + marker)
        if desktop:
            with window([runner], base, env, "Louvre Package B", probe) as wait:
                wait("Louvre Package B", "AWAIT_CSV_REGEX_SQLITE_OK")
        print("Independent app after removing CLI, sources, registry, cache and old profile:", result.strip(), flush=True)

    verify_modules(cli, registry, desktop)


if __name__ == "__main__":
    flags = argparse.ArgumentParser()
    flags.add_argument("binary", type=Path)
    flags.add_argument("registry", type=Path)
    flags.add_argument("--desktop", action="store_true")
    flags.add_argument("--example", type=Path, default=ROOT / "examples/package-lab")
    flags.add_argument("--url", help="Exercise HTTPS instead of a local copy of the same index")
    args = flags.parse_args()
    verify(args.binary.resolve(strict=True), args.registry.resolve(strict=True), args.desktop, args.example, args.url)
