#!/usr/bin/env python3
"""Use an isolated, prebuilt Louvre CLI, local HTTP and real operating system windows."""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import time
from smoke_cli import MAC, WIN, ROOT, SUFFIX, build_application, call, copy_cli, isolated, native_runner, require, visible

CHILD = '''--!strict
local ui, win = require("ui"), require("window")
local round = assert(require("env").get("ROUND"))
win.onMessage(function(message, sender)
    if message == "ping" then win.post(sender, "pong-"..round) end
end)
return ui.app{title="Studio Child",width=310,height=185,root=ui.Text{"子窗口"}}
'''

MAIN = r'''--!strict
local ui = require("ui")
local env, app, log = require("env"), require("app"), require("log")
local state, task, timer = require("state"), require("task"), require("timer")
local window,menu,shortcut = require("window"),require("menu"),require("shortcut")
local screen,system = require("screen"),require("system")
local http,fs = require("http"),require("fs")
local json,store = require("json"),require("store")
local clipboard = require("clipboard")
local tray = require("tray")
local process = require("process")

local round = assert(env.get("ROUND"))
local api = assert(env.get("API"))
local status = state.new(round)
if env.isPackaged then
    assert(round == "release" and not env.has("SECRET") and env.mode=="production")
else
    assert(env.get("SECRET")=="only available in development")
end
assert((ui :: any).async==nil)
assert(require("ws").connect and require("tcp").connect and require("udp").connect and require("sse").connect)
assert(require("dialog").open and require("shell").openUrl and require("notification").show)
assert(require("i18n").locale() and require("path").basename("test.txt")=="test.txt")
local b64=require("base64")
assert(b64.decode(b64.encode("A\255\000"))=="A\255\000")
assert(require("toml").parse("n=2").n==2 and #require("uuid").v4()==36)
local url=require("url")
assert(url.parse(api).host=="127.0.0.1")
local replied=false
local presses, contextual=0,0
window.onMessage(function(msg, from)
    if msg=="pong-"..round and from=="details" then replied=true end
end)
local function verify()
    local info=await(window.info())
    assert(info.id=="main" and info.scale>0 and info.width>0)
    local view=await(screen.list())
    assert(#view>0)
    local theme=await(system.theme())
    assert(theme=="light" or theme=="dark")
    local sys=system.info()
    assert(sys.cpuCount>0 and sys.totalMemory>0)
    local batteries=await(system.batteries())
    for _,battery in ipairs(batteries) do assert(battery.percent>=0) end
    local response=await(http.get(api.."/data",{timeout=5000,query={round=round}}))
    assert(response.ok and response.json().name=="轻办")
    local original="中文\000\255"
    await(fs.write("binary.dat",original))
    assert(await(fs.read("binary.dat"))==original)
    await(store.set("profile",{n=123}))
    assert(await(store.get("profile")).n==123)
    local program=assert(env.get("ECHO"))
    local exit=await(process.exec(program,{"--version"},10000))
    assert(exit.success and string.match(exit.stdout,"^%s*(.-)%s*$")==__CLI_VERSION__, "unexpected CLI version")
    if env.get("CLIP")=="1" then
        -- Only enabled on a disposable hosted CI desktop.
        local marker="Louvre ✷ 剪贴板 "..round
        await(clipboard.writeText(marker))
        await(task.sleep(80))
        assert(await(clipboard.readText())==marker)
    end
    local removeMenu=await(menu.set({{id="orders",label="订单"},{id="print",label="打印"}},function(action)
        status:set(action)
    end))
    local removeContext=await(menu.context({{id="disabled",label="不可用",disabled=true},
        {separator=true},{id="copy",label="复制"}},function(id)
        assert(id=="copy")
        contextual+=1
        log.info("CONTEXT",round,contextual)
    end))
    local removeLocal=await(shortcut.register("mod+shift+j",function()
        presses+=1
        log.info("KEY",round,presses)
    end))
    if env.get("TRAY")=="1" then
        local drop=await(tray.create({tooltip="Louvre test",items={{id="open",label="Open"}}},function(_) end))
        drop()
    end
    if env.get("GLOBAL")=="1" then
        local unregister=await(shortcut.global("mod+alt+shift+F8",function() end))
        unregister()
        local again=await(shortcut.global("mod+alt+shift+F8",function() end))
        again()
    end
    -- The same native child must outlive a hot reload, while its VM sees
    -- the newly committed settings and replies with that round.
    local target="details"
    if round~="two" then
        assert(await(window.open("src/child.luau",{id=target,title="Studio Child"}))==target)
        assert(await(window.info(target)).title=="Studio Child")
        await(window.setTitle("Studio Details",target))
        await(window.resize(340,240,target))
    end
    assert(#await(window.list())==2)
    assert(await(window.info(target)).title=="Studio Details")
    log.info("CHILD_VISIBLE",round)
    await(task.sleep(800))
    await(window.post(target,"ping"))
    for _=1,100 do if replied then break end
        await(task.sleep(25)) end
    assert(replied,"no inter-window response")
    if round~="one" then
        await(window.close(target))
        for _=1,100 do if #await(window.list())==1 then break end
            await(task.sleep(25)) end
        assert(#await(window.list())==1)
    end
    await(window.focus())
    if env.get("KEYS")=="1" then
        log.info("PRESS",round)
        for _=1,150 do if presses>0 then break end
        await(task.sleep(40)) end
        assert(presses==1,"expected a single keyboard callback")
        log.info("RIGHT_CLICK",round)
        for _=1,150 do if contextual>0 then break end
            await(task.sleep(40)) end
        assert(contextual==1,"right click menu did not select the enabled item")
        log.info("DISMISS",round)
        assert(await(menu.popup({{id="cancel",label="取消"}}))==nil)
    end
    local posted=await(http.post(api.."/done",{json={round=round,mode=env.mode,child=replied}}))
    assert(posted.status==200 and json.decode(posted.text).ok==true)
    status:set("Verified "..round)
    log.info("VERIFIED",round)
    if round~="one" then
        removeLocal()
        removeMenu()
        removeContext()
        await(task.sleep(500))
        app.quit()
    end
end
if not env.isPreview then
    timer.after(200,function()
        async(function()
            local ok,why=pcall(verify)
            if not ok then log.error("STDLIB_FAILURE",why); app.quit() end
        end)
    end)
end
return ui.app{title="Louvre Standard",width=460,height=280,
    root=ui.Column{style={padding=36,gap=16},ui.Text{"Louvre UI"},ui.Text{id="status-"..round,text=status}}}
'''


@contextmanager
def server():
    reports = []

    class Handler(BaseHTTPRequestHandler):
        def answer(self, obj):
            raw = json.dumps(obj, ensure_ascii=False).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)

        def do_GET(self):
            require(self.path.startswith("/data?round="), self.path)
            self.answer({"name": "轻办"})

        def do_POST(self):
            require(self.path == "/done", self.path)
            reports.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
            self.answer({"ok": True})

        def log_message(self, *args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as http:
        thread = threading.Thread(target=http.serve_forever, daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{http.server_port}", reports
        finally:
            http.shutdown()
            thread.join(3)


def exercise(command, cwd, env, probe, rounds, reports, project, keys):
    output = cwd / "window.log"
    with output.open("wb") as log:
        child = subprocess.Popen(command, cwd=cwd, env=env, stdout=log, stderr=log)
        try:
            seen = False
            for turn in rounds:
                if turn == "two":
                    (project / ".env.development.local").write_text("ROUND=two\n", encoding="utf-8")
                fired = clicked = dismissed = False
                seen_child = False
                deadline = time.monotonic() + 40
                while child.poll() is None and time.monotonic() < deadline:
                    data = output.read_text(encoding="utf-8", errors="replace")
                    if not seen:
                        seen = visible(child, "Louvre Standard", probe)
                    if not seen_child and "CHILD_VISIBLE " + turn in data:
                        # CGWindow titles can be redacted without screen-recording access.
                        if MAC:
                            seen_child = subprocess.run([probe, str(child.pid), "2"], timeout=8).returncode == 0
                        else:
                            seen_child = visible(child, "Studio Details", probe)
                    if "STDLIB_FAILURE" in data:
                        break
                    if keys and not fired and "PRESS " + turn in data:
                        subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^Louvre Standard$",
                                        "windowfocus", "--sync", "key", "--clearmodifiers", "ctrl+shift+j"],
                                       timeout=6, check=True)
                        fired = True
                    if keys and not clicked and "RIGHT_CLICK " + turn in data:
                        # On bare Xvfb windowfocus changes only keyboard focus. The
                        # still-open child can obscure the middle of its parent.
                        target = subprocess.check_output(
                            ["xdotool", "search", "--onlyvisible", "--pid", str(child.pid),
                             "--all", "--name", "^Louvre Standard$"], text=True, timeout=5).strip().splitlines()
                        require(len(target) == 1, f"ambiguous main window: {target}")
                        win = target[0]
                        subprocess.run(["xdotool", "windowraise", win, "windowfocus", "--sync", win,
                                        "mousemove", "--window", win, "30", "80", "sleep", "0.1",
                                        "getmouselocation", "--shell", "click", "3",
                                        "sleep", "0.25", "key", "--delay", "80", "Down", "Return"],
                                       check=True, timeout=6)
                        clicked = True
                    if keys and not dismissed and "DISMISS " + turn in data:
                        subprocess.run(["xdotool", "sleep", "0.25", "key", "Escape"], check=True, timeout=6)
                        dismissed = True
                    if "VERIFIED " + turn in data and seen:
                        break
                    time.sleep(0.08)
                data = output.read_text(encoding="utf-8", errors="replace")
                require(seen and seen_child and "VERIFIED " + turn in data and "STDLIB_FAILURE" not in data,
                        f"Window validation failed at {turn}, exit={child.poll()}\n{data[-3200:]}")
                if keys:
                    require(data.count("KEY " + turn + " ") == 1, "duplicate local shortcut")
                    require(data.count("CONTEXT " + turn + " ") == 1, "duplicate context menu action")
                expected = {"round": turn, "mode": "production" if turn == "release" else "development", "child": True}
                require(reports and reports[-1] == expected, f"unexpected reports: {reports}")
                print("Desktop validated", reports[-1], flush=True)
            require(child.wait(timeout=10) == 0, "app.quit did not exit cleanly")
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=10)


def verify(cli, desktop=False, clipboard=False, tray=False, hotkey=False, keys=False, analyzer=None, compiler_home=None):
    with tempfile.TemporaryDirectory(prefix="louvre-stdlib-") as tmp, server() as (origin, reports):
        base = Path(tmp).resolve()
        env = isolated(base)
        env["LOUVRE_HOME"] = str(base / "profile")
        binary = copy_cli(cli, base)
        project = base / "开发 目录"
        project.mkdir()
        src = project / "src"
        src.mkdir()
        version = call([binary, "--version"], base, env).strip()
        require(version.startswith(("louvre ", "louvre-ui ")), f"unexpected CLI version: {version}")
        (src / "main.luau").write_text(MAIN.replace("__CLI_VERSION__", json.dumps(version)), encoding="utf-8")
        (src / "child.luau").write_text(CHILD, encoding="utf-8")
        (project / ".env").write_text("ROUND=one\nSECRET=only available in development\n", encoding="utf-8")
        (project / ".env.production").write_text("ROUND=release\nSECRET=must-not-ship\n", encoding="utf-8")
        config = f"""
[package]
name="Louvre Standard"
version="1.2.3"
identifier="org.example.louvre.standard"
[env]
public=["API","ROUND","CLIP","ECHO","TRAY","GLOBAL","KEYS"]
[env.defaults]
API="{origin}"
CLIP="{int(clipboard)}"
TRAY="{int(tray)}"
GLOBAL="{int(hotkey)}"
KEYS="{int(keys)}"
ECHO={json.dumps(str(binary), ensure_ascii=False)}
[permissions]
network=["{origin}"]
clipboard={str(clipboard).lower()}
tray={str(tray).lower()}
shortcut={str(hotkey).lower()}
process=[{json.dumps(str(binary), ensure_ascii=False)}]
[scripts]
test=["louvre-ui","check","."]
"""
        (project / "louvre.toml").write_text(config, encoding="utf-8")

        def run(*args):
            return call([binary, *args], project, env)

        run("add", "json", "--offline")
        for package in ("http", "ws", "sse", "tcp", "udp", "tray"):
            run("add", package, "--native", "--offline")
        run("install", "--locked", "--offline")
        run("run", "test")
        if analyzer:
            env["LUAU_ANALYZE"] = str(analyzer)
            run("check", ".", "--types")
            del env["LUAU_ANALYZE"]
        require("status-one" in run("inspect", "--json"), "missing dev configuration")
        output = base / ("native" + SUFFIX)
        build_application(binary, project, output, env, compiler_home)
        exe = native_runner(output)
        probe = base / "visible"
        if desktop:
            if MAC:
                subprocess.run(["swiftc", ROOT / "scripts/visible.swift", "-o", probe], check=True)
            exercise([binary, "dev", project], base, env, probe, ["one", "two"], reports, project, keys)
        shutil.rmtree(project)
        description = call([exe, "--louvre-inspect"], base, env)
        require("status-release" in description and "must-not-ship" not in description, "incorrect packaged env")
        require(len(reports) == (2 if desktop else 0), "preview performed live work")
        if desktop:
            exercise([exe], base, env, probe, ["release"], reports, project, keys)
        print("Standard library CLI, native installs, production config and standalone bytecode OK", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--desktop", action="store_true")
    parser.add_argument("--ci-clipboard", action="store_true", help="only on an isolated CI desktop")
    parser.add_argument("--keys", action="store_true", help="send an X11 shortcut to the test app")
    parser.add_argument("--tray", action="store_true")
    parser.add_argument("--hotkey", action="store_true")
    parser.add_argument("--analyzer", type=Path)
    parser.add_argument("--size-home", type=Path, help="compile a specialized runner using this disposable cache")
    args = parser.parse_args()
    if (args.ci_clipboard or args.keys) and os.getenv("GITHUB_ACTIONS") != "true":
        raise SystemExit("Keyboard and clipboard probes run only on a disposable CI desktop")
    verify(args.binary.resolve(strict=True), args.desktop, args.ci_clipboard, args.tray, args.hotkey, args.keys, args.analyzer, args.size_home)
