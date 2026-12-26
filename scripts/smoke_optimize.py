#!/usr/bin/env python3
"""Exercise the optimizer through an installed CLI and the actual packaged bytes."""
import argparse
import base64
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import zlib

from smoke_cli import MAC, WIN, ROOT, SUFFIX, call, copy_cli, isolated, native_runner, require, window

TITLE = "Louvre optimizer"
MAIN = '''local ui = require("ui")
local tools = require("./tools")
return ui.app{title="Louvre optimizer",root=ui.Text{tools.title()}}
'''
TOOLS = '''local function unused()
    return require("http"), require("./heavy"), "DEAD_BODY_14897"
end
return {title=function() return "Louvre" end, unused=unused}
'''
LINKED = '''local ui = require("ui")
local db = require("sqlite").open()
local re = require("regex")
local rows = db:query("select 42 as answer")
assert(rows[1].answer == 42 and db:close())
assert(re.isMatch("[a-z]+","louvre"))
return ui.app{title="Louvre optimizer",root=ui.Text{"Rust linked · 42"}}
'''
BATCH = '''local ui = require("ui")
local calls = {
    {method="is_match",params={pattern="^RC-",text="RC-0418"}},
    {method="find",params={pattern="[0-9]+",text="RC-0418"}},
}
local results = require("host").call("native.batch",{package="regex",calls=calls})
assert(results[1].ok and results[2].ok=="0418")
if not require("env").isPreview then
    async(function()
        local task = require("task")
        await(task.run("native.prewarm", {package="regex"}))
        local replies = await(task.run("native.batchAsync", {package="regex",calls=calls}))
        assert(replies[1].ok and replies[2].ok=="0418")
        require("log").info("BATCH_READY")
    end)
end
return ui.app{title="Louvre optimizer",root=ui.Text{"Batch · 0418"}}
'''


def inspect_payload(out):
    exe = native_runner(out)
    file = out / "Contents/Resources/application.louvre" if MAC else exe
    data = file.read_bytes()
    require(data[-16:] == b"LOUVRE-APP-0001!", "missing application payload")
    size = int.from_bytes(data[-24:-16], "little")
    packed = data[-56-size:-56]
    require(hashlib.sha256(packed).digest() == data[-56:-24], "payload checksum")
    size_on_disk = sum(f.stat().st_size for f in out.rglob("*") if f.is_file()) if MAC else len(data)
    raw = zlib.decompress(packed)
    return json.loads(raw), size + 56, len(raw), size_on_disk


def check_concurrent_workers(root, env, native):
    # Both standalones contain the same two external workers. Race their
    # first launches after removing the project and the development CLI.
    home = root / "shared-profile"
    profile = dict(env, LOUVRE_HOME=str(home))

    def start(label):
        app = native_runner(root / (label + SUFFIX))
        result = call([app, "--louvre-check"], root, profile)
        require("1 nodes" in result, result)

    with ThreadPoolExecutor(max_workers=4) as pool:
        list(pool.map(start, ["workers", "uncached"] * 2))
    for name in ("sqlite", "regex"):
        data = base64.b64decode(native[name]["program"]["External"])
        folder = home / "cache-v1" / "workers" / hashlib.sha256(data).hexdigest()
        worker = folder / ("worker.exe" if WIN else "worker")
        require(worker.is_file() and worker.read_bytes() == data, f"invalid shared {name} worker")
        require(list(folder.iterdir()) == [worker], f"temporary files left behind for {name}")
    print("Verified 4 concurrent cold starts sharing SQLite and regex workers", flush=True)


def verify(cli, *, size=False, compiler_home=None, desktop=False):
    with tempfile.TemporaryDirectory(prefix="louvre-pruning-") as temp:
        root = Path(temp).resolve()
        dev = root / "Dev"
        src = dev / "Probe/src"
        src.mkdir(parents=True)
        project = src.parent
        exe = copy_cli(cli, dev)
        env = isolated(root)
        env["LOUVRE_HOME"] = str(root / "no-rust")
        cargo_env = os.environ.copy()
        cargo_env["LOUVRE_HOME"] = str(compiler_home or root / "compiler-home")
        main = src / "main.luau"
        config = project / "louvre.toml"
        config.write_text('entry="src/main.luau"\n[package]\nname="Probe"\n', encoding="utf-8")
        main.write_text(MAIN, encoding="utf-8")
        (src / "tools.luau").write_text(TOOLS, encoding="utf-8")
        (src / "orphan.luau").write_text('error("orphan")', encoding="utf-8")
        (src / "heavy.luau").write_text('return "Heavy"', encoding="utf-8")

        def run(*args, success=True):
            return call([exe, *args], project, env, success=success)

        for name in ["json", "http", "tray", "sqlite", "regex"]:
            run("add", name, "--offline", *([] if name == "json" else ["--native"]))
        lock = project / "louvre.lock"
        before = config.read_bytes(), lock.read_bytes()
        tools = (src / "tools.luau").read_bytes()
        apps = []
        results = {}

        def analyze(mode, *flags):
            return json.loads(run("analyze", ".", "--json", "--optimize=" + mode, *flags))

        def package(label, mode, *flags):
            report = analyze(mode, *flags)
            out = root / (label + SUFFIX)
            command = ["build", ".", "-o", out]
            if mode in ("size", "speed"):
                command.extend(["--optimize=" + mode, *flags])
                built = subprocess.run([exe, *command], cwd=project, env=cargo_env,
                                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=3600)
                output = built.stdout.decode("utf-8", errors="replace")
                require(built.returncode == 0, output[-4000:])
                if label.endswith("cached"):
                    require("Using cached" in output, output)
            else:
                run(*command, *([] if mode == "auto" else ["--optimize", mode]))
            payload, packed, raw, total = inspect_payload(out)
            info = report["output"]
            require(info["payload_bytes"] == packed and info["payload_raw_bytes"] == raw,
                    f"analysis mismatch for {label}: {info} vs {packed} / {raw}")
            require(set(payload["native"]) == set(report["native"]), label)
            files = {f["path"] for f in report["files"] if f["retained"] and f["scope"] == "app"}
            require(files == set(payload["app"]), f"wrong files in {label}")
            require(before == (config.read_bytes(), lock.read_bytes()), "build changed project metadata")
            require(tools == (src / "tools.luau").read_bytes(), "build edited the source")
            results[label] = total
            apps.append(out)
            return report, payload

        full, raw = package("all", "none")
        require(len(raw["native"]) == 4 and len(raw["licenses"]) == 5, "baseline incomplete")
        require(b"DEAD_BODY_14897" in base64.b64decode(raw["app"]["src/tools.luau"]), "bad baseline")
        report, trimmed = package("pruned", "auto")
        require(report["output"]["template"] == "compact" and not report["renderers"], report)
        require(report["profile"] == "core" and report["totals"]["removed_functions"] == 1
                and report["totals"]["removed_aliases"] == 1, report)
        require(set(trimmed["app"]) == {"src/main.luau", "src/tools.luau"}, "unused files retained")
        require(not any(trimmed[k] for k in ["native", "licenses", "imports"]), "unused deps retained")
        require(b"DEAD_BODY_14897" not in base64.b64decode(trimmed["app"]["src/tools.luau"]), "dead function")
        require(results["pruned"] < results["all"], "no size decrease")
        run("build", "--optimize=unknown", success=False)
        run("build", "--optimize=size", "-o", root / ("no-toolchain" + SUFFIX), success=False)
        require(not (root / ("no-toolchain" + SUFFIX)).exists(), "failed build published an app")
        run("analyze", "--link-native", "regex", success=False)
        run("analyze", "--in-process", "regex", success=False)
        run("analyze", "--optimize=speed", "--in-process", "regex", success=False)
        hot = analyze("auto")
        require(hot["cache"]["analysis_hits"] and hot["cache"]["analysis_misses"] == 0, hot["cache"])
        require(hot["cache"]["bytecode_misses"] == 0, hot["cache"])
        (src / "orphan.luau").write_text('error("orphan2")', encoding="utf-8")
        change = analyze("auto")
        require(change["cache"]["analysis_misses"] == 0 and
                change["cache"]["bytecode_misses"] == 1, change["cache"])
        (src / "orphan.luau").write_text('error("orphan")', encoding="utf-8")

        # A dormant dynamic expression can run later. Analysis never executes it.
        main.write_text('error("analyze must not evaluate the entry")\n' + MAIN, encoding="utf-8")
        require(not analyze("auto")["fallbacks"], "analysis should be side-effect free")
        for expression in ('"./tools"', '"./" .. "tools"', 'if true then "./tools" else "./tools"'):
            main.write_text(f'local path: string = {expression}\n' + MAIN.replace('require("./tools")', "require(path)"),
                            encoding="utf-8")
            plan = analyze("auto")
            require(not plan["fallbacks"] and plan["profile"] == "core" and
                    plan["totals"]["files_after"] == 2, plan)
        package("constant", "auto")
        main.write_text('local path=string.lower("./TOOLS")\n' + MAIN.replace('require("./tools")', "require(path)"),
                        encoding="utf-8")
        report, opaque = package("dynamic", "auto")
        require(report["fallbacks"] and set(opaque["app"]) == set(raw["app"]), "unsafe dynamic pruning")
        require(opaque["native"] == raw["native"], "dynamic worker lost")
        original = config.read_bytes()
        with config.open("a", encoding="utf-8") as stream:
            stream.write('\n[package.dynamic-imports]\n"src/main.luau"=["./tools"]\n')
        declared = analyze("auto")
        require(not declared["fallbacks"] and declared["totals"]["files_after"] == 2, declared)
        config.write_bytes(original)

        for names, body in [
            (["regex"], 'assert(require("regex").isMatch("^a$", "a"))'),
            (["sqlite"], 'assert(require("sqlite").open():close())'),
            (["regex", "sqlite"], None),
        ]:
            label = "compact+" + "+".join(names)
            text = LINKED if body is None else (
                'local ui=require("ui")\n' + body +
                '\nreturn ui.app{title="Louvre optimizer",root=ui.Text{"Ready"}}\n')
            main.write_text(text, encoding="utf-8")
            auto, builtins = package(label, "auto")
            require(auto["output"]["template"] == label and auto["linked_workers"] == names, auto)
            require(not auto["renderers"] and not auto["in_process"] and
                    auto["totals"]["worker_bytes_after"] == 0, auto)
            require(all(builtins["native"][n]["program"] == {"Linked": n} for n in names), auto)
        plan = analyze("size")
        # A raw initial node from SQLite cannot be inferred from constructors.
        # Preview must widen the actual runtime AND replace its linked workers.
        main.write_text("""local ui = require("ui")
local db = require("sqlite").open()
local node = db:query("select 'Canvas' as kind")[1]
assert(db:close())
node.style = {width=40, height=40}
return ui.app{title="Louvre optimizer",root=node}
""", encoding="utf-8")
        dynamic = root / ("raw-node" + SUFFIX)
        run("build", ".", "-o", dynamic)
        raw_data = inspect_payload(dynamic)[0]
        require("External" in raw_data["native"]["sqlite"]["program"], "raw widget lost its renderer")
        apps.append(dynamic)
        # A renderer used after the first frame still rules out the compact template.
        with_canvas = LINKED.split("return ui.app", 1)[0] + '''local show = ui.state(false)
return ui.app{title="Louvre optimizer",root=ui.component{key="main",render=function()
    if show:get() then
        return ui.Canvas{label="Swatch",style={width=40,height=40},
            ui.Rect{x=1,y=1,width=38,height=38,fill="#2765A9"}}
    end
    return ui.Button{id="show",text="Rust linked · 42",onClick=function() show:set(true) end}
end}}
'''
        main.write_text(with_canvas, encoding="utf-8")
        report, independent = package("workers", "auto")
        require(report["output"]["template"] == "core" and not report["linked_workers"], report)
        require(len(independent["licenses"]) == 2 and set(report["native"]) == {"sqlite", "regex"}, "native deps")
        require(all("External" in x["program"] for x in independent["native"].values()), "unpacked workers")
        warm = analyze("auto")
        require(warm["cache"]["measurement_hits"] == 1 and warm["cache"]["worker_hits"] == 0 and
                warm["cache"]["payload_hits"] == 0 and warm["output"] == report["output"],
                "analysis should reuse sizes without loading binaries")
        require(plan["renderers"] == [] and report["renderers"] == ["canvas", "grid", "image"], plan)
        main.write_text(with_canvas.replace("Rust linked", "Changed script"), encoding="utf-8")
        changed = analyze("auto")["cache"]
        require(changed["worker_hits"] == 2 and changed["payload_hits"] >= 2 and
                changed["bytecode_misses"] >= 1, f"worker data not reused across edits: {changed}")
        main.write_text(with_canvas, encoding="utf-8")
        # Damage just our disposable cache. The build must recreate the
        # chunks from trusted inputs and yield the same deployed payload.
        chunks = list((Path(env["LOUVRE_HOME"]) / "cache-v1/build").glob("payload-*"))
        require(len(chunks) >= 2, "missing independently cached native code")
        for file in chunks:
            file.write_bytes(b"broken")
        for file in (Path(env["LOUVRE_HOME"]) / "cache-v1/build").glob("measurement-*"):
            file.write_bytes(b"broken")
        fixed = analyze("auto")
        require(fixed["cache"]["payload_misses"] >= 2 and fixed["output"] == report["output"],
                "corrupt compression cache was reused")
        uncached = dict(env, LOUVRE_CACHE="off")
        clean = root / ("uncached" + SUFFIX)
        call([exe, "build", ".", "-o", clean], project, uncached)
        require(inspect_payload(clean)[0] == independent, "cold build diverged from the cached one")
        apps.append(clean)
        main.write_text(LINKED, encoding="utf-8")
        require(plan["linked_workers"] == ["regex", "sqlite"] and plan["totals"]["worker_bytes_after"] == 0, plan)
        inline = ["--in-process", "sqlite", "--in-process=regex"]
        require(analyze("speed", *inline)["in_process"] == ["regex", "sqlite"], "unexpected handler selection")
        run("analyze", "--optimize=size", *inline, "--in-process", "regex", success=False)
        run("build", "--optimize=speed", *inline, "-o", root / ("speed-no-rust" + SUFFIX), success=False)
        if size:
            # Build on a different machine from the one that installed the stock packages.
            for label in ["linked", "linked-cached"]:
                _, runtime = package(label, "size")
                for name in ["sqlite", "regex"]:
                    require(runtime["native"][name]["program"] == {"Linked": name}, name)
            require(results["linked"] < results["workers"], results)
            _, embedded = package("inline", "speed", *inline)
            for name in ["sqlite", "regex"]:
                require(embedded["native"][name]["program"] == {"InProcess": name}, name)
        # Exercise image decoding and real canvas drawing. Grid is selected
        # explicitly for a host that builds its own row sources at runtime.
        (project / "logo.svg").write_text(
            '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">'
            '<circle cx="12" cy="12" r="10" fill="#0B7665"/></svg>', encoding="utf-8")
        main.write_text('''local ui=require("ui")
return ui.app{title="Louvre optimizer",root=ui.Row{
    ui.Image{id="img",label="Mark",src="logo.svg",style={width=32,height=32}},
    ui.Canvas{id="surface",label="Swatch",style={width=40,height=40},
        ui.Rect{x=2,y=2,width=36,height=36,fill="#2765A9"}},
}}
''', encoding="utf-8")
        original_metadata = before
        require(analyze("size")["renderers"] == ["canvas", "image"], "renderer selection")
        config.write_bytes(before[0].replace(b"[package]", b'[package]\nassets=["logo.svg"]\nkeep-renderers=["grid"]'))
        before = config.read_bytes(), lock.read_bytes()
        require(analyze("size")["renderers"] == ["canvas", "grid", "image"], "explicit renderer lost")
        package("graphics", "size" if size else "auto")
        before = original_metadata
        config.write_bytes(before[0])
        main.write_text(BATCH, encoding="utf-8")
        batch, _ = package("batch", "auto")
        require(not batch["fallbacks"] and batch["native"] == ["regex"], batch)
        # Two unrelated adapters can share worker bytes without sharing their
        # method grants. Use a real regex executable from the native package.
        worker = base64.b64decode(independent["native"]["regex"]["program"]["External"])
        system = "macos" if MAC else "windows" if WIN else "linux"
        arch = "arm64" if platform.machine().lower() in ("aarch64", "arm64") else "x64"
        for name, method in (("matcher", "is_match"), ("searcher", "find")):
            library = project / name
            (library / "src").mkdir(parents=True)
            (library / "bin").mkdir()
            (library / "bin/worker").write_bytes(worker)
            (library / "LICENSE").write_text("test only", encoding="utf-8")
            (library / "package.toml").write_text(f'''name="{name}"
version="1.0.0"
entry="src/index.luau"
[native]
protocol=1
methods=["{method}"]
[native.binaries]
{system}-{arch}="bin/worker"
''', encoding="utf-8")
            (library / "src/index.luau").write_text(f'''local host=require("@sdk/host")
return function(method)
    return host.call("native.call",{{package="{name}",method=method,params={{pattern="a",text="ab"}}}})
end
''', encoding="utf-8")
            run("add", name, "--native", "--path", name, "--offline")
        before = config.read_bytes(), lock.read_bytes()
        main.write_text('''local a,b=require("matcher"),require("searcher")
assert(a("is_match")==true and b("find")=="a")
assert(not pcall(a,"find") and not pcall(b,"is_match"))
return require("ui").Text{"independent methods"}
''', encoding="utf-8")
        report, aliases = package("shared", "auto")
        require(report["shared_workers"] == {"searcher": "matcher"}, report["shared_workers"])
        require(aliases["native"]["searcher"]["program"] == {"Shared": "matcher"}, "duplicate worker retained")
        require(report["totals"]["worker_bytes_after"] == len(worker), report["totals"])
        run("analyze", "--optimize=size", "--link-native", "searcher", success=False)
        run("analyze", "--optimize=size", "--in-process", "searcher", success=False)
        # Compare exactly the same UI module as a local file and a script
        # dependency, then re-check both standalones after removing the project.
        library = project / "kit"
        (library / "src").mkdir(parents=True)
        (library / "LICENSE").write_text("test only", encoding="utf-8")
        (library / "package.toml").write_text('name="kit"\nversion="1.0.0"\nentry="src/index.luau"\n',
                                              encoding="utf-8")
        script = 'local ui=require("@sdk/ui")\nreturn {view=function() return ui.Text{"Ready"} end}'
        for dest in (src / "kit.luau", library / "src/index.luau"):
            dest.write_text(script, encoding="utf-8")
        run("add", "kit", "--path", "kit", "--offline")
        before = config.read_bytes(), lock.read_bytes()
        for label, key in (("script-local", "./kit"), ("script-package", "kit")):
            main.write_text(f'print("loading", true)\nreturn require("{key}").view()', encoding="utf-8")
            scripted, bundle = package(label, "auto")
            require(scripted["output"]["template"] == "compact" and not bundle["native"], scripted)
            require(len(bundle["licenses"]) == int(key == "kit"), bundle["licenses"])
        require("kit" in bundle["imports"][""], bundle["imports"])
        require(abs(results["script-local"] - results["script-package"]) < 16384, results)

        stats = json.loads(run("cache", "stats", "--json"))
        dry = json.loads(run("cache", "prune", "--dry-run", "--json"))
        require(dry["selected"] == stats["total"] and dry["removed"]["bytes"] == 0, dry)
        removed = json.loads(run("cache", "prune", "--json"))
        require(removed["removed"]["bytes"] == dry["selected"]["bytes"] > 0, removed)
        run("check", ".")
        shutil.rmtree(dev)
        check_concurrent_workers(root, env, independent["native"])
        env["LOUVRE_HOME"] = str(root / "fresh-profile")
        probe = root / "visible"
        if MAC and desktop:
            subprocess.run(["swiftc", ROOT / "scripts/visible.swift", "-o", probe], check=True)
        for out in apps:
            app = native_runner(out)
            if out.stem.startswith("script-"):
                frame = json.loads(call([app, "--louvre-inspect"], root, env))
                require(len(frame["nodes"]) == 1, frame)
            checked = call([app, "--louvre-check"], root, env)
            if out.stem == "graphics":
                require("4 nodes" in checked and "1 images" in checked, checked)
            else:
                require("1 nodes" in checked, out)
            if desktop and (out.stem.startswith("compact+") or
                            out.stem in {"pruned", "workers", "linked", "inline", "batch", "graphics", "raw-node"}):
                with window([app], root, env, TITLE, probe) as wait:
                    wait(TITLE, "BATCH_READY" if out.stem == "batch" else None)
        print("Verified independent apps (bytes)", json.dumps(results, sort_keys=True), flush=True)
        return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    parser.add_argument("--size", action="store_true", help="also compile and launch a linked Rust application")
    parser.add_argument("--compiler-home", type=Path, help="reuse a disposable compiler cache")
    parser.add_argument("--desktop", action="store_true")
    options = parser.parse_args()
    verify(options.cli.resolve(), size=options.size, desktop=options.desktop,
           compiler_home=options.compiler_home.resolve() if options.compiler_home else None)
