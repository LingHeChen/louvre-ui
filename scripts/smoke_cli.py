#!/usr/bin/env python3
"""Validate a downloaded CLI and its native apps without Cargo or project sources."""
import argparse
import contextlib
import ctypes
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
MAC = sys.platform == "darwin"
WIN = sys.platform == "win32"
SUFFIX = ".app" if MAC else (".exe" if WIN else "")
WORKBENCH = ROOT / "examples" / "workbench"
TIMEOUT = 60

def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def call(argv, cwd, env, success=True):
    result = subprocess.run(argv, cwd=cwd, env=env, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, timeout=120)
    output = result.stdout.decode("utf-8", errors="replace")
    errors = result.stderr.decode("utf-8", errors="replace")
    require((result.returncode == 0) == success,
            f"{argv} exited {result.returncode}\n{output[-1200:]}\n{errors[-2600:]}")
    return output


def build_application(binary, project, output, env, compiler_home=None):
    # Only the optional specialized build can see Rust. All run/check steps
    # continue to use the isolated deployment environment.
    args = [binary, "build", project, "-o", output]
    if compiler_home is None:
        call(args, project, env)
        return
    build_env = dict(os.environ, LOUVRE_HOME=str(compiler_home.resolve()))
    subprocess.run([*args, "--optimize=size"], cwd=project, env=build_env, check=True, timeout=3600)


def copy_cli(binary, folder):
    # A modern louvre-ui is only a launcher. Bring the full executable into
    # isolation, while still accepting standalone louvre-ui releases.
    suffix = ".exe" if WIN else ""
    if binary.name == "louvre-ui" + suffix:
        primary = binary.with_name("louvre" + suffix)
        if primary.is_file():
            binary = primary
    return Path(shutil.copy2(binary, folder / binary.name))


def isolated(home):
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("CARGO", "RUST", "LUAU_", "LOUVRE_", "GH_", "GITHUB_"))}
    # Use only OS tools. Never call a development checkout's CLI or compiler.
    if WIN:
        windows = os.environ["SystemRoot"]  # os.environ handles Windows' case-insensitive keys.
        env["PATH"] = os.pathsep.join((os.path.join(windows, "System32"), windows))
    else:
        env["PATH"] = "/usr/bin:/bin:/usr/sbin:/sbin"
    env["CARGO_HOME"] = str(home / "no-cargo")
    env["RUSTUP_HOME"] = str(home / "no-rustup")
    env["LOUVRE_HOME"] = str(home / "profile")
    for command in ("cargo", "rustc", "louvre", "louvre-ui"):
        require(not shutil.which(command, path=env["PATH"]), f"unexpected tool on isolated PATH: {command}")
    return env


def windows_titles(pid):
    from ctypes import wintypes as w
    titles = []
    user = ctypes.WinDLL("user32", use_last_error=True)
    callback = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    user.GetWindowThreadProcessId.argtypes = [w.HWND, ctypes.POINTER(w.DWORD)]
    user.IsWindowVisible.argtypes = [w.HWND]
    user.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, ctypes.c_int]

    @callback
    def collect(hwnd, _):
        owner = w.DWORD()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user.IsWindowVisible(hwnd):
            text = ctypes.create_unicode_buffer(1024)
            user.GetWindowTextW(hwnd, text, len(text))
            titles.append(text.value)
        return True

    user.EnumWindows(collect, 0)
    return titles


def visible(proc, title, mac_probe):
    if WIN:
        names = windows_titles(proc.pid)
        return title in names if title else any(names)
    if MAC:
        # CoreGraphics exposes bounds for this PID without screen-recording
        # permission. The dev runner reports the committed frame title.
        return subprocess.run([mac_probe, str(proc.pid)], timeout=8).returncode == 0
    args = ["xdotool", "search", "--onlyvisible"]
    if title:
        args += ["--name", "^" + title + "$"]
    else:
        args += ["--pid", str(proc.pid)]
    return subprocess.run(args, stdout=subprocess.DEVNULL, timeout=8).returncode == 0


@contextlib.contextmanager
def window(argv, cwd, env, title, mac_probe):
    log = cwd / "window.log"
    with log.open("wb") as stream:
        child = subprocess.Popen(argv, cwd=cwd, env=env, stdout=stream, stderr=stream)

        def wait(expected, marker=None):
            start = time.monotonic()
            while time.monotonic() - start < TIMEOUT:
                if child.poll() is not None:
                    break
                if (not marker or marker in log.read_text(encoding="utf-8", errors="replace")) and \
                        visible(child, expected, mac_probe):
                    return
                time.sleep(0.18)
            titles = windows_titles(child.pid) if WIN else []
            raise RuntimeError(f"Expected visible window {expected!r} for {argv!r}, "
                               f"exit={child.poll()}, titles={titles}\n"
                               + log.read_text(encoding="utf-8", errors="replace")[-3000:])
        try:
            wait(title)
            yield wait
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=10)


def replace_on_save(replacement, entry):
    # A Windows reader can briefly deny rename after the rejected edit.
    # Retry the same atomic save, never truncate the live project as a fallback.
    deadline = time.monotonic() + 2
    while True:
        try:
            os.replace(replacement, entry)
            return
        except OSError as error:
            if not WIN or error.winerror not in (5, 32, 33) or time.monotonic() >= deadline:
                raise
            time.sleep(0.05)


def source(title):
    return f'''--!strict
local ui = require("@sdk/ui")
local count = ui.state(0, "count")
return ui.app {{
    title = "{title}", width = 460, height = 320,
    root = ui.Column {{
        ui.Text {{ id = "version", text = "{title}" }},
        ui.Button {{ id = "add", text = ui.binding(function() return tostring(count:get()) end),
            onClick = function() count:set(count:get() + 1) end }},
    }},
}}
'''


def native_runner(output):
    if MAC:
        subprocess.run(["/usr/bin/codesign", "--verify", "--strict", output], check=True)
        return output / "Contents/MacOS/LouvreRuntime"
    return output


def verify(binary, desktop, dmg):
    with tempfile.TemporaryDirectory(prefix="louvre-verify-") as tmp:
        base = Path(tmp).resolve()
        home = base / "测试 with spaces"
        home.mkdir()
        env = isolated(home)
        cli = copy_cli(binary, home)
        probe = base / "visible"
        if MAC and desktop:
            subprocess.run(["swiftc", ROOT / "scripts/visible.swift", "-o", probe], check=True)
        if WIN:
            ctypes.windll.kernel32.SetErrorMode(0x0001 | 0x0002)

        def run(*args, success=True):
            return call([cli, *args], home, env, success)

        print(f"Testing {run('--version').strip()} on {sys.platform} with no Cargo/Rust on PATH", flush=True)
        project = home / "新建 项目"
        run("new", project)
        require((project / "louvre.toml").is_file(), "TOML scaffold missing")
        require("8 nodes" in run("run", "check", "--project", project), "custom script failed")
        script = home / "单 文件.luau"
        workbench = home / "写作台"
        shutil.copytree(WORKBENCH, workbench)
        require("72 nodes" in run("check", workbench), "workbench initial frame")
        tree = run("run", "tree", "--project", workbench, "--", "--json")
        require(len(json.loads(tree)["modules"]) == 3, "script failed to inspect workbench")
        projects = ((script, script, "Single"), (project, project / "src/main.luau", "Project"))
        for path, entry, kind in projects:
            title = "Louvre " + kind
            entry.write_text(source(title), encoding="utf-8")
            require("3 nodes" in run("check", path), "unexpected node count")
            require(json.loads(run("inspect", path, "--json"))["focus"] == ["add"], "focus order")
            if desktop:
                with window([cli, "run", path], home, env, title, probe):
                    pass
                with window([cli, "dev", path], home, env, title, probe) as wait:
                    wait(title, "Watching ")
                    entry.write_text("error('test-broken-update')", encoding="utf-8")
                    wait(title, "test-broken-update")
                    replacement = entry.with_suffix(".tmp")
                    title = title + " Reloaded"
                    replacement.write_text(source(title), encoding="utf-8")
                    replace_on_save(replacement, entry)
                    wait(title, "Reloaded · " + title)
                print(kind, "real run + dev, rejected edit and recovery in the same window OK", flush=True)
        if MAC and dmg:
            image = home / "工作台.dmg"
            run("package", workbench, "--format", "dmg", "-o", image)
            subprocess.run(["/usr/bin/hdiutil", "verify", "-quiet", image], check=True)
            print("DMG verified", image.stat().st_size, flush=True)

        apps = []
        for path, kind, nodes in ((script, "Single", 3), (project, "Project", 3), (workbench, "Workbench", 72)):
            out = home / ("应用 " + kind + SUFFIX)
            run("build" if kind == "Single" else "package", path, "-o", out)
            run("build", path, "-o", out, success=False)
            run("package", path, "--force", "-o", out)
            if WIN:
                with out.open("rb") as f:
                    f.seek(60)
                    offset = int.from_bytes(f.read(4), "little")
                    f.seek(offset + 24 + 68)
                    require(f.read(2) == b"\x02\x00", "packaged application still opens a console")
            apps.append((out, kind, nodes))

        # Move to an unrelated directory. Remove only temporary fixtures.
        independent = base / "relocated"
        independent.mkdir()
        for src in (project, workbench):
            shutil.rmtree(src)
        script.unlink()
        cli.unlink()
        env["LOUVRE_HOME"] = str(independent / "fresh-profile")
        for out, kind, nodes in apps:
            moved = independent / out.name
            out.rename(moved)
            exe = native_runner(moved)
            info = call([exe, "--louvre-check"], independent, env)
            require(f"{nodes} nodes" in info, f"unexpected {kind} frame: {info!r}")
            if kind == "Workbench":
                report = json.loads(call([exe, "--louvre-inspect"], independent, env))
                require(len(report["modules"]) == 3, "lost plugin contributions")
                require(all(m["active"] for m in report["modules"]), "inactive plugin")
            if desktop:
                expected = None if kind == "Workbench" else "Louvre " + kind + " Reloaded"
                with window([exe], independent, env, expected, probe):
                    pass
            print(kind, "standalone after removal of CLI and sources:", info.strip(), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--desktop", action="store_true", help="require real OS windows and live edits")
    parser.add_argument("--dmg", action="store_true", help="also build and verify a macOS disk image")
    args = parser.parse_args()
    verify(args.binary.resolve(strict=True), args.desktop, args.dmg)
