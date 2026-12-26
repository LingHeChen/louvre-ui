#!/usr/bin/env python3
"""Compare production CLIs on identical inputs, away from the developer's caches."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess
import tempfile
import time

from smoke_cli import MAC, ROOT, SUFFIX, call, isolated, native_runner, require


def measure(command, root, env, rounds, *, before=None, after=None):
    # Time includes process startup and (on macOS) the system time wrapper.
    prefix = ["/usr/bin/time", "-l"] if MAC else []
    times, peaks = [], []
    for index in range(rounds + 1):
        if before:
            before(index)
        start = time.perf_counter_ns()
        result = subprocess.run([*prefix, *command], cwd=root, env=env, capture_output=True, timeout=180)
        times.append((time.perf_counter_ns() - start) / 1e6)
        stderr = result.stderr.decode("utf-8", "replace")
        require(result.returncode == 0, f"{command} {stderr[-2000:]}")
        if MAC:
            match = re.search(r"(\d+)\s+maximum resident set size", stderr)
            require(match, stderr[-1000:])
            peaks.append(int(match[1]))
        if after:
            after(index)
    return {"first_ms": round(times[0], 2), "median_ms": round(statistics.median(times[1:]), 2),
            "peak_rss_bytes_median": statistics.median(peaks[1:]) if peaks else None,
            "warm_ms": [round(value, 2) for value in times[1:]]}


def application_bytes(path):
    if path.is_file():
        return path.stat().st_size
    return sum(p.stat().st_size for p in path.rglob("*") if p.is_file() and not p.is_symlink())


def startup_cases(cli, project, root, env, current):
    """Same button, changing only when a native package is first touched."""
    function = """local function verify()
        local db = require("sqlite").open()
        local re = require("regex")
        local rows = db:query("select 42 as answer")
        assert(rows[1].answer == 42 and db:close())
        assert(re.isMatch("[a-z]+","louvre"))
    end
    """
    inputs = {
        "plain": "local function verify() end",
        "deferred": function,
        "regex": function + 'assert(require("regex").isMatch("[a-z]+","louvre"))',
        "sqlite": function + 'assert(require("sqlite").open():close())',
        "both": function + "verify()",
    }
    # A full worker workload, separately named so these times cannot be
    # confused with the five initialization probes above.
    data = '''local function record(i)
        return {pattern="^RC-[0-9]{4}$",text=if i%2==0 then "RC-0418" else "RC-042O"}
    end
    '''
    inputs["serial512"] = data + '''local function verify()
        local host = require("host")
        for i=1,512 do
            local ok = host.call("native.call", {package="regex",method="is_match",params=record(i)})
            assert(ok == (i%2==0))
        end
    end
    verify()'''
    if current:
        inputs["batch512"] = data + '''local function verify()
            local host = require("host")
            for round=1,8 do
                local calls = {}
                for i=1,64 do calls[i]={method="is_match",params=record(i)} end
                local out = host.call("native.batch", {package="regex",calls=calls})
                for i=1,64 do assert(out[i].ok == (i%2==0)) end
            end
        end
        verify()'''
    cases = {}
    for name, body in inputs.items():
        source = ('local ui=require("ui")\n' + body + '\n'
                  'return ui.app{title="Test",root=ui.Button{id="btn",text="Verify",onClick=verify}}\n')
        (project / "src/main.luau").write_text(source, encoding="utf-8")
        out = root / (name + SUFFIX)
        call([cli, "build", project, "-o", out], root, env)
        cases[name] = native_runner(out)
    return cases


def worker_cache(exe, root, env, rounds):
    """Reuse the executable, provisioning a new Louvre home in every round."""
    samples = {"empty": [], "warm": [], "off": []}
    footprints = []
    worker = "worker.exe" if os.name == "nt" else "worker"

    def files(home):
        return {p.relative_to(home).as_posix(): (p.stat().st_size, p.stat().st_mtime_ns, p.stat().st_ino)
                for p in (home / "cache-v1/workers").glob("*/" + worker)}

    def run(key, home):
        context = dict(env, LOUVRE_HOME=str(home), LOUVRE_CACHE="off" if key == "off" else "1")
        prefix = ["/usr/bin/time", "-l"] if MAC else []
        start = time.perf_counter_ns()
        text = call([*prefix, exe, "--louvre-check"], root, context)
        samples[key].append(round((time.perf_counter_ns() - start) / 1e6, 2))
        require("38 nodes" in text, text)

    # The executable has already been checked once. Only the application
    # profile is cold. Alternate the position of the cache-disabled probe.
    for index in range(rounds):
        with tempfile.TemporaryDirectory(dir=root) as tmp:
            empty = Path(tmp) / "profile"
            disabled = Path(tmp) / "off"
            if index % 2 == 0:
                run("off", disabled)
            run("empty", empty)
            before = files(empty)
            run("warm", empty)
            require(before == files(empty), "warm startup rewrote the worker cache")
            footprints.append(sum(row[0] for row in before.values()))
            if index % 2:
                run("off", disabled)
            require(not files(disabled), "worker cache written while disabled")
    return {"worker_file_bytes": footprints,
            "timings": {key: {"median_ms": statistics.median(values), "samples_ms": values}
                        for key, values in samples.items()}}


def compare(label, cli, options, destination):
    print(f"Testing {label} ({cli.name})", flush=True)
    with tempfile.TemporaryDirectory(prefix="louvre-bench-") as tmp:
        root = Path(tmp).resolve()
        env = dict(isolated(root), LOUVRE_HOME=str(root / "home"))
        dev = root / "sources"
        project = dev / "optimizer"
        hello = dev / "hello.luau"
        shutil.copytree(ROOT / "examples/optimizer", project, ignore=shutil.ignore_patterns("dist", ".louvre"))
        shutil.copy2(ROOT / "examples/hello.luau", hello)
        call([cli, "sync", project, "--locked", "--offline"], root, env)
        stats = {"cli_bytes": cli.stat().st_size, "sha256": hashlib.sha256(cli.read_bytes()).hexdigest(),
                 "timings": {}, "apps": {}, "imports": {}}
        build_home = options.compiler_home or root / "compiler-home"
        cargo_env = dict(os.environ, LOUVRE_HOME=str(build_home.resolve()))

        def sample(key, *args, **hooks):
            summary = measure(args, root, env, options.rounds, **hooks)
            stats["timings"][key] = summary
            print(f"  {key}  {summary['median_ms']} ms", flush=True)

        for name, source in (("hello", hello), ("receipts", project)):
            sample(name + ".analyze", cli, "analyze", source, "--json")
            sample(name + ".build", cli, "build", source, "--force", "-o", root / (name + SUFFIX))
        stats["hello_app_bytes"] = application_bytes(root / ("hello" + SUFFIX))

        main = project / "src/main.luau"
        original = main.read_text(encoding="utf-8")
        report = project / "src/report.luau"
        report_text = report.read_text(encoding="utf-8")
        # Make the computed amount observable in the inspector. Only change
        # the imported module during timing. Never repeat a cached input.
        main.write_text(original.replace('id="receipt-"..tostring(index)', 'id="receipt-"..tostring(row.amount)'),
                        encoding="utf-8")
        changing = root / ("receipts" + SUFFIX)

        def change(index):
            report.write_text(report_text.replace("680)", f"{700 + index})"), encoding="utf-8")

        def verify(index):
            snap = json.loads(call([native_runner(changing), "--louvre-inspect"], root, env))
            require(snap["focus"] == [f"receipt-{700 + index}", "receipt-240", "receipt-96"],
                    f"stale module after change {index}")

        sample("receipts.rebuild", cli, "build", project, "--force", "-o", changing, before=change, after=verify)
        report.write_text(report_text, encoding="utf-8")
        main.write_text(original, encoding="utf-8")
        statement = 'local report = require("./report")'
        require(statement in original, "receipt example changed")
        for kind, replacement in {
            "literal": statement,
            "parenthesized": 'local report = require(("./report"))',
            "local": 'local path="./report"\nlocal report=require(path)',
            "typed": 'local path: string="./report"\nlocal report=require(path)',
            "concat": 'local report = require("./" .. "report")',
            "pcall": 'local ok, report = pcall(require, "./report")',
            "pcall_local": 'local path="./report"\nlocal ok, report=pcall(require,path)',
            "alias": 'local fetch=require\nlocal report=fetch("./report")',
            "computed": 'local path=string.lower("./REPORT")\nlocal report=require(path)',
        }.items():
            main.write_text(original.replace(statement, replacement), encoding="utf-8")
            plan = json.loads(call([cli, "analyze", project, "--json"], root, env))
            stats["imports"][kind] = {"packages": plan["totals"]["packages_after"],
                                      "files": plan["totals"]["files_after"], "fallbacks": plan["fallbacks"]}
            if label == "current":
                if kind == "computed":
                    require(plan["fallbacks"] and plan["totals"]["packages_after"] == 5,
                            "unexpected pruning of opaque runtime import")
                else:
                    require(stats["imports"][kind] == {"packages": 2, "files": 4, "fallbacks": []},
                            f"unexpected import plan: {kind} {stats['imports'][kind]}")
        main.write_text(original, encoding="utf-8")

        modes = {"none": [], "auto": []}
        if options.startup and label == "current":
            modes["auto-full"] = []
        if options.custom and label == "current":
            for mode in ["size", "speed"]:
                modes[mode] = []
                modes[mode + "-inline"] = ["--in-process", "sqlite", "--in-process", "regex"]
        apps = {}
        manifest = project / "louvre.toml"
        original_manifest = manifest.read_text(encoding="utf-8")
        for name, flags in modes.items():
            # Same window and application code, with all GPUI renderers
            # retained to exercise the independently shipped worker path.
            config = original_manifest
            if name == "auto-full":
                config = config.replace("[package]", '[package]\nkeep-renderers=["canvas","grid","image"]', 1)
                require(config != original_manifest, "receipt example has no package section")
            manifest.write_text(config, encoding="utf-8")
            output = destination / label / name
            output.mkdir(parents=True)
            out = output / ("票据核对" + SUFFIX)
            mode = name.split("-")[0]
            args = [project, "--optimize=" + mode, *flags]
            plan = json.loads(call([cli, "analyze", *args, "--json"], root, env))
            (output / "plan.json").write_text(json.dumps(plan, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            subprocess.run([cli, "build", *args, "-o", out], cwd=root,
                           env=env if mode in ("none", "auto") else cargo_env, check=True, timeout=3600)
            apps[name] = native_runner(out)
            stats["apps"][name] = {"app_bytes": application_bytes(out), "profile": plan["profile"],
                                   "template": (plan.get("output") or {}).get("template"),
                                   "renderers": plan.get("renderers"), "linked_workers": plan.get("linked_workers", []),
                                   "packages": plan["totals"]["packages_after"],
                                   "bytecode": plan["totals"]["bytecode_after"]}
        manifest.write_text(original_manifest, encoding="utf-8")
        probes = startup_cases(cli, project, root, env, label == "current") if options.startup else {}
        shutil.rmtree(dev)
        target = dict(env, LOUVRE_HOME=str(root / "empty-install"))
        expected = None
        for name, exe in apps.items():
            summary = measure([exe, "--louvre-check"], root, target, options.rounds)
            stats["timings"]["check." + name] = summary
            snap = json.loads(call([exe, "--louvre-inspect"], root, target))
            identity = {key: snap[key] for key in ("nodes", "focus", "modules", "route", "pending_tasks")}
            require(len(identity["nodes"]) == 38 and identity["focus"] == ["receipt-1", "receipt-2", "receipt-3"],
                    "unexpected receipt layout")
            if expected is None:
                expected = identity
            require(identity == expected, f"changed layout or focus in {name}")
            print(f"  {name}  {stats['apps'][name]['app_bytes']:,} bytes  {summary['median_ms']} ms", flush=True)
        stats["layout_sha256"] = hashlib.sha256(json.dumps(expected, sort_keys=True).encode()).hexdigest()
        for name, exe in probes.items():
            install = dict(env, LOUVRE_HOME=str(root / ("client-" + name)))
            summary = measure([exe, "--louvre-check"], root, install, options.rounds)
            stats["timings"][("rpc." if name.endswith("512") else "startup.") + name] = summary
            print(f"  {name}  {summary['median_ms']} ms", flush=True)
        if options.startup and label == "current":
            stats["worker_cache"] = {mode: worker_cache(apps[mode], root, env, options.rounds)
                                     for mode in ("auto", "auto-full")}
            for name, data in stats["worker_cache"].items():
                print("  worker cache", name, {k: v["median_ms"] for k, v in data["timings"].items()}, flush=True)
        return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--baseline", type=Path, help="earlier CLI with analyze and --optimize=auto")
    parser.add_argument("--rounds", type=int, default=7)
    parser.add_argument("--output", type=Path, required=True, help="new directory for samples, reports and apps")
    parser.add_argument("--custom", action="store_true", help="also compile size and speed, isolated and in-process")
    parser.add_argument("--startup", action="store_true", help="measure a button with and without native calls")
    parser.add_argument("--compiler-home", type=Path, help="reuse a dedicated Rust compilation cache")
    options = parser.parse_args()
    if not 1 <= options.rounds <= 100:
        parser.error("use 1..100 timed rounds")
    dest = options.output.resolve()
    dest.mkdir(parents=True, exist_ok=False)
    report = {"os": platform.system(), "architecture": platform.machine(), "rounds": options.rounds}
    if options.baseline:
        report["baseline"] = compare("baseline", options.baseline.resolve(strict=True), options, dest)
    report["current"] = compare("current", options.cli.resolve(strict=True), options, dest)
    if options.baseline:
        require(report["baseline"]["layout_sha256"] == report["current"]["layout_sha256"],
                "changed layout or focus across versions")
    (dest / "bench.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
