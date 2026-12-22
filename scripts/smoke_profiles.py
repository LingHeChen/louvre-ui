#!/usr/bin/env python3
"""Package and start all combinations of the optional native transports."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

from smoke_cli import MAC, WIN, ROOT, SUFFIX, call, isolated, native_runner, require, window
from smoke_stdlib import server


def verify(cli, desktop=False, tray=False):
    with tempfile.TemporaryDirectory(prefix="louvre-profiles-") as tmp, server() as (origin, _reports):
        root = Path(tmp).resolve()
        work = root / "Development"
        work.mkdir()
        env = isolated(root)
        env["LOUVRE_HOME"] = str(root / "profile")
        binary = work / cli.name
        shutil.copy2(cli, binary)
        out = root / "Downloads"
        out.mkdir()
        probe = root / "visible"
        if MAC and desktop:
            subprocess.run(["swiftc", ROOT / "scripts/visible.swift", "-o", probe], check=True)
        runners = {}
        for profile, packages in {
            "base": (), "tray": ("tray",), "network": ("http",), "both": ("tray", "http")
        }.items():
            app = work / profile
            (app / "src").mkdir(parents=True)
            title = "Louvre Runtime " + profile
            permissions = ["[permissions]"]
            program = ['local ui, env = require("ui"), require("env")']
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
            program += [
                'assert(env.isDev or env.isPackaged)',
                'if not env.isPreview then async(function()',
                'assert(env.isPackaged)',
                *live,
                'require("log").info("RUNTIME_READY",env.arch)',
                'end) end',
                'return ui.app{title=' + json.dumps(title) + ',root=ui.Text{"Independent"}}',
            ]
            (app / "louvre.toml").write_text("\n".join(permissions) + "\n", encoding="utf-8")
            (app / "src/main.luau").write_text("\n".join(program), encoding="utf-8")
            for package in packages:
                call([binary, "add", package, "--native", "--offline"], app, env)
            dest = out / (profile + SUFFIX)
            call([binary, "build", app, "-o", dest], root, env)
            runners[profile] = (native_runner(dest), title)

        # The app must contain the selected runtime and all its dependencies.
        shutil.rmtree(work)
        sizes = {}
        for profile, (exe, title) in runners.items():
            sizes[profile] = exe.stat().st_size
            require("1 nodes" in call([exe, "--louvre-check"], out, env), profile)
            if desktop:
                with window([exe], out, env, title, probe) as wait:
                    wait(title, "RUNTIME_READY")
        require(sizes["base"] < min(sizes["network"], sizes["tray"]), f"unused code in base: {sizes}")
        require(max(sizes["network"], sizes["tray"]) < sizes["both"] < cli.stat().st_size,
                f"unexpected native images: {sizes}")
        print("Verified standalone runtime bytes", json.dumps(sizes, sort_keys=True), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--desktop", action="store_true")
    parser.add_argument("--tray", action="store_true")
    args = parser.parse_args()
    verify(args.binary.resolve(strict=True), args.desktop, args.tray)
