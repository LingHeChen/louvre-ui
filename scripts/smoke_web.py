#!/usr/bin/env python3
"""Exercise the prebuilt Web CLI in a clean workspace. Playwright is optional."""
import argparse
from contextlib import contextmanager
import hashlib
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
from urllib.parse import urlsplit


def check(ok, why):
    if not ok:
        raise RuntimeError(why)


def export(cli, examples, work, env):
    def call(*args):
        return subprocess.run([cli, *args], cwd=work, env=env, timeout=60, check=True,
                              stdout=subprocess.PIPE, encoding="utf-8").stdout

    single, app, site = work / "Hello world.html", work / "New app", work / "site"
    call("build", examples / "hello.luau", "--web", "--single-file", "-o", single)
    check(single.stat().st_size < 1_000_000, "The small offline export grew beyond 1 MB")
    doc = single.read_text(encoding="utf-8")
    check("wasm-unsafe-eval" in doc and "'unsafe-eval'" not in doc and '"gzip":' in doc,
          "Missing CSP or embedded VM")
    call("new", app)
    call("check", "--web", app)
    call("package", app, "--format", "web", "-o", site)
    record = (site / "louvre-build.json").read_bytes()
    for name, expected in json.loads(record).items():
        check(hashlib.sha256((site / name).read_bytes()).hexdigest() == expected, name)
    call("build", app, "--target=web", "-o", site, "--force")
    check((site / "louvre-build.json").read_bytes() == record, "Non-reproducible build")
    for worker in site.glob("*.js"):
        check(str(work).encode() not in worker.read_bytes(), "Leaked workspace path")
    call("check", examples / "web", "--web")
    call("build", examples / "web", "--target", "web", "--single-file", "-o", "Pigment.html")
    call("build", examples / "async.luau", "--web", "--single-file", "-o", "Timers.html")

    # Real third-party packages, bundled with the CLI. No network or Rust.
    libs = work / "Libraries"
    call("new", libs)
    for package in ["json", "classic"]:
        subprocess.run([cli, "add", package, "--offline"], cwd=libs, env=env, timeout=30,
                       check=True, stdout=subprocess.PIPE)
    call("sync", libs, "--locked", "--offline")
    source = libs / "src/main.luau"
    source.write_text('local ui = require("ui")\nlocal json = require("json")\n'
                      'return ui.Text{json.encode({1})}\n', encoding="utf-8")
    call("build", libs, "--web")
    notices = libs / "dist/web/licenses.txt"
    json_notice = "json 0.1.2\nCopyright (c) 2020 rxi"
    classic_notice = "classic 1.0.0\nCopyright (c) 2014, rxi"
    text = notices.read_text(encoding="utf-8")
    check(json_notice in text and "classic 1.0.0" not in text, "Incorrect pruned package licenses")
    source.write_text(PROGRAM, encoding="utf-8")
    call("build", libs, "--web", "--force")
    text = notices.read_text(encoding="utf-8")
    check(json_notice in text and classic_notice in text, "Missing Web package licenses")
    call("build", libs, "--web", "--single-file")
    print("Web CLI passed standalone, project, target aliases, checksums, reproducibility, json + classic")
    return app


PROGRAM = r"""
local ui = require("ui")
local json = require("json")
local Object = require("classic")
local env, web = require("env"), require("web")
assert(web.licenses():find("classic 1.0.0\nCopyright (c) 2014, rxi", 1, true))
assert(web.licenses():find("json 0.1.2\nCopyright (c) 2020 rxi", 1, true))
local window, timer = require("window"), require("timer")
local clipboard = require("clipboard")
local example = Object:extend()
function example:new() self.name = "café" end
assert(example():is(Object))
assert(env.platform=="web" and env.arch=="wasm32")
assert(js==nil and getfenv==nil and loadstring==nil and io==nil and debug==nil)
local msg = ui.state(json.decode(json.encode({name=example().name})).name)
local denied = ui.state("")
local small = ui.state("pending")
window.on("resize",function(value) small:set(if value.width<500 then "phone" else "wide") end)
local open=ui.state(true)
local count=ui.state(0)
local mounted=ui.state(0)
local node=ui.component{
    key="counter",
    onMount=function()
        mounted:set(mounted:get()+1)
        timer.interval(85,function() count:set(count:get()+1) end)
    end,
    onUnmount=function() mounted:set(mounted:get()-1) end,
    render=function() return ui.Text{"Mounted",id="child"} end,
}
local rows=ui.rows({{key="a",cells={"Day"}},{key="b",cells={"Night"}}})
local selected=ui.state(0)
return ui.app{title="Libraries",root=ui.Column{
    ui.Text{id="format",text=small},ui.Text{id="message",text=msg},
    ui.Text{id="mounted",text=ui.binding(function() return tostring(mounted:get()) end)},
    ui.Text{id="count",text=ui.binding(function() return tostring(count:get()) end)},
    ui.Toggle{id="toggle",text="Run",model=open},
    ui.binding(function() return if open:get() then node else ui.Text{"Stopped"} end),
    ui.Button{id="permission",text="Clipboard",onClick=function()
        async(function()
            local ok=pcall(function() await(clipboard.writeText("not granted")) end)
            denied:set(if ok then "unexpected" else "blocked")
        end)
    end},
    ui.Text{id="result",text=denied},
    ui.VirtualList{id="list",label="Display",source=rows,selected=selected,style={height=92},
        onRowClick=function(row) msg:set(row.key);selected:set(row.index) end},
    ui.Button{id="title",text="Change title",onClick=function() web.setTitle("Journal") end},
}}
"""


@contextmanager
def preview(cli, project, work, env, development=True):
    with (work / "server.log").open("wb") as log:
        proc = subprocess.Popen([cli, "dev" if development else "run", project, "--web", "--port", "0"],
                                cwd=work, env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            for _ in range(300):
                status = (work / "server.log").read_text(encoding="utf-8", errors="replace")
                found = re.search(r"http://127\.0\.0\.1:\d+/", status)
                if found:
                    yield found[0]
                    return
                if proc.poll() is not None:
                    break
                time.sleep(0.05)
            raise RuntimeError("Preview failed: " + status[-600:])
        finally:
            proc.terminate()
            proc.wait(timeout=10)


def request(url, path, host=None):
    addr = urlsplit(url)
    client = HTTPConnection(addr.hostname, addr.port, timeout=5)
    try:
        client.request("GET", path, headers={"Host": host} if host else {})
        response = client.getresponse()
        return response.status, response.read()
    finally:
        client.close()


def verify(binary, examples, browsers=()):
    binary, examples = Path(binary).resolve(), Path(examples).resolve()
    with TemporaryDirectory(prefix="louvre web ") as tmp:
        work = Path(tmp)
        env = dict(os.environ, LOUVRE_HOME=str(work / "home"))
        app = export(binary, examples, work, env)
        with preview(binary, app, work, env, False) as url:
            check(request(url, "/")[0] == 200, "Preview did not serve index.html")
            for path in ["/_louvre/revision", "/louvre.toml", "/.env", "/../src/main.luau", "/%2e%2e/foo"]:
                check(request(url, path)[0] == 404, "Unexpected preview resource " + path)
            check(request(url, "/", "other.example")[0] == 403, "Unexpected Host accepted")
        if browsers:
            from playwright.sync_api import sync_playwright
            with sync_playwright() as p:
                for name in browsers:
                    browser_checks(getattr(p, name), binary, app, work, env)


def browser_checks(engine, cli, app, work, env):
    from playwright.sync_api import expect
    profile = dict(env)
    if engine.name == "firefox" and sys.platform == "darwin":
        home = work / "firefox"
        for child in ("Library/Application Support/Firefox/Profiles", "Library/Caches/Firefox/Profiles",
                      "Library/Preferences", "Downloads", "Desktop", "Documents"):
            (home / child).mkdir(parents=True, exist_ok=True)
        profile.update(HOME=str(home), CFFIXED_USER_HOME=str(home))
    browser = engine.launch(headless=True, env=profile)
    errors = []
    try:
        page = browser.new_page(viewport={"width": 980, "height": 720}, reduced_motion="no-preference")
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on("request", lambda r: errors.append(r.url[:120]) if r.url.startswith(("http:", "https:"))
                and not r.url.startswith("http://127.0.0.1:") else None)
        page.add_init_script("""{
            window.framesReceived=[];
            const Original=window.Worker;
            window.Worker=class extends Original {
                constructor(...args) {
                    super(...args);
                    this.addEventListener("message",({data})=>{
                        if(data.frame?.root) framesReceived.push(JSON.stringify(data.frame.root).length);
                    });
                }
            };
        }""")

        def load(path):
            if isinstance(path, Path):
                path = path.as_uri()
            page.goto(path, wait_until="domcontentloaded")
            page.wait_for_selector("#louvre[aria-busy=false]", timeout=25000)
            error = page.locator("#louvre-error")
            if error.count():
                raise RuntimeError(error.text_content())

        def field(name):
            return page.locator('[data-control="' + name + '"]')

        load(work / "Hello world.html")
        field("increment").click()
        expect(field("value")).to_contain_text("1")
        load(work / "Timers.html")
        field("go").click()
        expect(field("phase")).to_have_text("正在加载…")
        field("go").click()
        expect(field("phase")).to_have_text("已取消加载")
        field("go").click()
        expect(field("phase")).to_have_text("订单、库存已就绪")
        load(work / "Libraries/dist/web.html")
        expect(field("message")).to_have_text("café")
        expect(field("format")).to_have_text("wide")
        expect(field("mounted")).to_have_text("1")
        expect(field("count")).not_to_have_text("0")
        field("toggle").click()
        expect(field("mounted")).to_have_text("0")
        count = field("count").text_content()
        page.wait_for_timeout(240)
        expect(field("count")).to_have_text(count)
        field("toggle").click()
        expect(field("count")).not_to_have_text(count)
        field("permission").click()
        expect(field("result")).to_have_text("blocked")
        field("title").click()
        expect(page).to_have_title("Journal")
        field("list").get_by_role("option").last.click()
        expect(field("message")).to_have_text("b")
        expect(field("list").get_by_role("option").last).to_have_attribute("aria-selected", "true")
        page.set_viewport_size({"width": 390, "height": 700})
        expect(field("format")).to_have_text("phone")
        expect(page).to_have_title("Journal")
        field("toggle").click()
        load(work / "Pigment.html")
        expect(field("panes")).to_have_css("flex-direction", "column")
        page.set_viewport_size({"width": 1000, "height": 760})
        expect(field("panes")).to_have_css("flex-direction", "row")
        expect(field("palette")).to_have_attribute("aria-rowcount", "1025")
        check(field("palette").get_by_role("row").count() < 32, "Not virtualized")
        field("motion").click()
        expect(field("motion")).to_have_attribute("aria-checked", "false")
        check(field("print").evaluate("n=>n.getAnimations({subtree:true})[0].playState") == "paused", "Animation")
        field("palette").press("End")
        row = field("palette").locator('[aria-selected=true]')
        expect(row).to_contain_text("P 1024")
        expect(field("hex")).to_have_text(row.locator("span").last.text_content())
        check(page.evaluate("framesReceived.at(-1)<10000"), "Selection retransmitted the page")
        field("palette").press("Home")
        expect(row).to_contain_text("P 0001")
        field("palette").get_by_text("P 0003", exact=True).click()
        expect(row).to_contain_text("P 0003")
        field("motion").click()
        expect(field("motion")).to_have_attribute("aria-checked", "true")
        check(field("print").evaluate("n=>n.getAnimations({subtree:true})[0].playState") == "running", "Resume")
        with page.expect_download() as download:
            field("save").click()
        download.value.save_as(work / "result.css")
        check(field("hex").text_content() in (work / "result.css").read_text(), "Wrong selected color")
        source = app / "src/counter.luau"
        original = source.read_text(encoding="utf-8")
        with preview(cli, app, work, env) as url:
            try:
                load(url)
                field("increment").click()
                expect(field("value")).to_contain_text("1")
                source.write_text("return !!!invalid", encoding="utf-8")
                for _ in range(80):
                    if b"Keeping the last working preview" in (work / "server.log").read_bytes():
                        break
                    page.wait_for_timeout(100)
                else:
                    raise RuntimeError("Build error was not reported")
                check(request(url, "/_louvre/revision") == (200, b"1"), "Bad edit replaced preview")
                field("increment").click()
                expect(field("value")).to_contain_text("2")
                source.write_text(original.replace("再点一次", "Updated"), encoding="utf-8")
                expect(field("increment")).to_have_text("Updated", timeout=12000)
                expect(field("value")).to_contain_text("0")
            finally:
                source.write_text(original, encoding="utf-8")
        check(not errors, errors)
        print(f"{engine.name} passed Web exports, libraries, async, lifecycle, resize, rows, SVG, download and live reload")
    finally:
        browser.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--examples", type=Path, default=Path(__file__).resolve().parents[1] / "examples")
    parser.add_argument("--browser", choices=["chromium","webkit","firefox"], action="append")
    args = parser.parse_args()
    verify(args.cli, args.examples, args.browser or ())
