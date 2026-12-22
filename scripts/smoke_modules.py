#!/usr/bin/env python3
"""Exercise every standard module in a single relocatable application."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from smoke_cli import MAC, SUFFIX, call, isolated, native_runner, require

BUILTINS = """app base64 clipboard collection dialog dirs env event fs host i18n log menu
notification path process router screen shell shortcut state store system task time timer toml
ui url uuid window""".split()
OPTIONAL = "json regex sqlite http ws tcp udp sse tray csv".split()

MAIN = r'''--!strict
local tests = {}
__IMPORTS__
assert(async and await and not pcall(require,"runtime"))
assert(require("state")==require("@sdk/state") and require("http")==require("@pkg/http"))
local ui, env, app, log=require("ui"),require("env"),require("app"),require("log")
local task, event, state = require("task"),require("event"),require("state")
local fs, store, dirs = require("fs"),require("store"),require("dirs")
local path, time, json =require("path"),require("time"),require("json")
local sqlite, regex, csv = require("sqlite"), require("regex"), require("csv")
local function denied(job: task.Task<any>)
    local ok, why=pcall(function() await(job) end)
    assert(not ok and string.find(tostring(why),"permission"), tostring(why))
end
local total=state.new(0)
local changed=state.new(0)
state.watch(total, function(v:number) changed:set(v) end)
local function test()
    assert(env.isPackaged and env.get("VISIBLE")=="production")
    assert(env.get("TEST_LIVE_VAR")=="only-runtime")
    assert(env.get("MISSING")==nil and env.get("SECRET")==nil and env.get("PATH")==nil)
    local db = sqlite.open(":memory:")
    local rows=task.wrap(db.queryAsync, db)
    local records=task.wrap(csv.parseAsync)
    local found=task.wrap(regex.findAsync)
    local a=rows("SELECT ? AS value", {412})
    local b=records("name,count\nflower,3\n")
    local c=found("[0-9]+","invoice-123")
    assert(await(a)[1].value==412 and await(b)[1].count=="3" and await(c)=="123")
    db:close()
    event.once("paid",function(n:number) total:set(n) end)
    assert(event.emit("paid",412)==1 and event.emit("paid",900)==0)
    await(task.nextTick())
    assert(changed:get()==412)
    local file=path.join(dirs.appData(),"中文.dat")
    local when=time.now()
    local bytes="\0\255" .. json.encode({value=total:get(),at=when})
    await(fs.write(file,bytes))
    local saved=await(fs.read(file))
    assert(saved==bytes and json.decode(string.sub(saved,3)).value==412)
    await(store.set("ok",true))
    assert(await(store.get("ok"))==true)
    denied(require("http").get("https://example.invalid/"))
    denied(require("process").exec("/unavailable"))
    denied(require("tray").create({items={{id="a",label="Test"}}},function(_)end))
    denied(require("dialog").open())
    denied(require("notification").show("ungranted"))
    denied(require("shell").openUrl("https://example.invalid/"))
    denied(require("clipboard").readText())
    denied(require("shortcut").global("mod+F8",function()end))
    assert(#await(require("window").list())==1 and #await(require("screen").list())>0)
    log.info("ALL_41_OK",env.platform,env.arch,app.version)
end
if not env.isPreview then
    async(function()
        local ok, why=pcall(test)
        if not ok then log.error("FULL_FAILURE",why) end
        app.quit()
    end)
end
return ui.Text{"Ready"}
'''


def verify(cli, registry, desktop=False, types=False):
    modules = BUILTINS + OPTIONAL
    require(len(set(modules)) == 41, "duplicate or missing standard module")
    imports = "\n".join(f'tests.{name} = require("{name}")' for name in modules)
    with tempfile.TemporaryDirectory(prefix="louvre-all-modules-") as tmp:
        root = Path(tmp).resolve()
        development = root / "build"
        project = development / "project"
        (project / "src").mkdir(parents=True)
        out = root / "standalone"
        out.mkdir()
        env = isolated(root)
        env.update(LOUVRE_HOME=str(development / "user"), TEST_LIVE_VAR="private-builder-123-XYZ")
        binary = development / cli.name
        shutil.copy2(cli, binary)
        (project / "src/main.luau").write_text(MAIN.replace("__IMPORTS__", imports), encoding="utf-8")
        (project / "louvre.toml").write_text(
            '[package]\nname="All"\nidentifier="org.louvre-ui.all"\n'
            '[env]\npublic=["VISIBLE"]\nallow=["TEST_LIVE_VAR"]\n', encoding="utf-8")
        (project / ".env").write_text("VISIBLE=base\nSECRET=private-config-123-XYZ\n", encoding="utf-8")
        (project / ".env.production").write_text("VISIBLE=production\n", encoding="utf-8")
        (project / ".env.local").write_text("MISSING=private-local-123-XYZ\n", encoding="utf-8")
        index = development / "registry"
        index.mkdir()
        for artifact in registry.iterdir():
            if artifact.suffix in (".lvpk", ".toml"):
                shutil.copyfile(artifact, index / artifact.name)
        sha = hashlib.sha256((index / "csv-1.0.0.lvpk").read_bytes()).hexdigest()

        def run(*args):
            return call([binary, *args], project, env)

        for name in OPTIONAL:
            if name == "csv":
                run("add", "csv@1.0.0", "--native", "--registry", "../registry/registry.toml", "--sha256", sha)
            elif name == "json":
                run("add", "json", "--offline")
            else:
                run("add", name, "--native", "--offline")
        run("install", "--locked", "--offline")
        if types:
            call([binary, "check", ".", "--types"], project, dict(env, LUAU_ANALYZE=os.environ["LUAU_ANALYZE"]))
        app = out / ("All" + SUFFIX)
        run("build", ".", "-o", app)
        shutil.rmtree(development)
        env.update(TEST_LIVE_VAR="only-runtime", LOUVRE_HOME=str(root / "consumer"))
        exe = native_runner(app)
        if MAC:
            subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True, timeout=30)
        forbidden = (b"private-builder-123-XYZ", b"private-config-123-XYZ",
                     b"private-local-123-XYZ", str(development).encode())
        for file in (app.rglob("*") if app.is_dir() else [app]):
            if file.is_file():
                data = file.read_bytes()
                require(not any(key in data for key in forbidden), f"development data in {file}")
        require("1 nodes" in call([exe, "--louvre-check"], out, env), "full module load failed")
        print("Verified standalone application with all 41 modules and public configuration", flush=True)
        if desktop:
            proc = subprocess.run([exe], cwd=out, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                  encoding="utf-8", errors="replace", timeout=50)
            require(proc.returncode == 0 and "ALL_41_OK" in proc.stdout and "FULL_FAILURE" not in proc.stdout,
                    f"standalone execution failed ({proc.returncode})\n" + proc.stdout[-1800:])
            print("Verified async queries, runtime allowlist and eight denied operations", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("registry", type=Path)
    parser.add_argument("--desktop", action="store_true")
    parser.add_argument("--types", action="store_true", help="require an explicit LUAU_ANALYZE executable")
    args = parser.parse_args()
    verify(args.binary.resolve(strict=True), args.registry.resolve(strict=True), args.desktop, args.types)
