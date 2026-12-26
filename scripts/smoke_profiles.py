#!/usr/bin/env python3
"""Package SDK profiles. smoke_optimize covers compact workers and full core."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

from smoke_cli import MAC, WIN, ROOT, SUFFIX, build_application, call, copy_cli, isolated, native_runner, require, window
from smoke_stdlib import server


def verify(cli, desktop=False, tray=False, compiler_home=None):
    with tempfile.TemporaryDirectory(prefix="louvre-profiles-") as tmp, server() as (origin, _reports):
        root = Path(tmp).resolve()
        work = root / "Development"
        work.mkdir()
        env = isolated(root)
        env["LOUVRE_HOME"] = str(root / "profile")
        binary = copy_cli(cli, work)
        cli_size = binary.stat().st_size
        out = root / "Downloads"
        out.mkdir()
        probe = root / "visible"
        if MAC and desktop:
            subprocess.run(["swiftc", ROOT / "scripts/visible.swift", "-o", probe], check=True)
        runners = {}
        for profile, packages in {
            "core": (), "light": (), "files": (), "base": (), "tray": ("tray",),
            "http": ("http",), "network": ("http", "tcp"), "both": ("tray", "http")
        }.items():
            app = work / profile
            (app / "src").mkdir(parents=True)
            title = "Louvre Runtime " + profile
            permissions = ["[permissions]"]
            program = ['local ui = require("ui")']
            if profile != "core":
                program.append('local env = require("env")')
            if profile == "files":
                program.append('assert(type(require("fs"))=="table" and type(require("store"))=="table")')
            if profile == "base":
                program.append('assert(type(require("clipboard").read)=="function")')
            if "tcp" in packages:
                program.append('assert(type(require("tcp").connect)=="function")')
            live = []
            if "http" in packages:
                program.append('local http = require("http")')
                permissions.append(f'network=["{origin}"]')
                live.append(f'assert(await(http.get("{origin}/data?round={profile}")).json().name=="轻办")')
            else:
                program.append('assert(not pcall(require,"http"))')
            if "tray" in packages:
                program.append('local tray = require("tray")')
                if tray:
                    permissions.append('tray=true')
                    live.append('local remove=await(tray.create({items={{id="app",label="Menu"}}},function() end))')
                    live.append('remove()')
            else:
                program.append('assert(not pcall(require,"tray"))')
            if profile != "core":
                program += [
                    'assert(env.isDev or env.isPackaged)',
                    'if not env.isPreview then async(function()',
                    'assert(env.isPackaged)',
                    *live,
                    'require("log").info("RUNTIME_READY",env.arch)',
                    'end) end',
                ]
            program.append('return ui.app{title=' + json.dumps(title) + ',root=ui.Text{"Independent"}}')
            (app / "louvre.toml").write_text("\n".join(permissions) + "\n", encoding="utf-8")
            (app / "src/main.luau").write_text("\n".join(program), encoding="utf-8")
            for package in packages:
                call([binary, "add", package, "--native", "--offline"], app, env)
            report = json.loads(call([binary, "analyze", ".", "--json"], app, env))
            expected = "network+tray" if profile == "both" else profile
            require(report["profile"] == expected and not report["fallbacks"], report)
            dest = out / (profile + SUFFIX)
            build_application(binary, app, dest, env, compiler_home)
            runners[profile] = (native_runner(dest), title)

        # The app must contain the selected runtime and all its dependencies.
        shutil.rmtree(work)
        sizes = {}
        for profile, (exe, title) in runners.items():
            sizes[profile] = exe.stat().st_size
            require("1 nodes" in call([exe, "--louvre-check"], out, env), profile)
            if desktop:
                with window([exe], out, env, title, probe) as wait:
                    if profile == "core":
                        wait(title)
                    else:
                        wait(title, "RUNTIME_READY")
        if not compiler_home:
            require(len(set(sizes.values())) == len(sizes), f"duplicate profile selection: {sizes}")
            require(sizes["core"] < sizes["files"] < sizes["base"], f"unused SDK libraries: {sizes}")
            require(sizes["http"] < sizes["network"], f"unused network services: {sizes}")
        require(sizes["base"] < min(sizes["network"], sizes["tray"]), f"unused code in base: {sizes}")
        require(max(sizes["network"], sizes["tray"]) < sizes["both"] < cli_size,
                f"unexpected native images: {sizes}")
        print("Verified standalone runtime bytes", json.dumps(sizes, sort_keys=True), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--desktop", action="store_true")
    parser.add_argument("--tray", action="store_true")
    parser.add_argument("--size-home", type=Path, help="compile specialized runners using this disposable cache")
    args = parser.parse_args()
    verify(args.binary.resolve(strict=True), args.desktop, args.tray, args.size_home)
