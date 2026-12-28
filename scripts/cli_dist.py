#!/usr/bin/env python3
"""Assemble a native CLI download. Ship examples and notices, no project build cache."""
import argparse
import json
import os
import re
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"


def third_party(crates=("louvre-cli", "louvre-regex", "louvre-sqlite", "louvre-csv")):
    """Group identical license texts from the target's actual Cargo graph."""
    def command(*args):
        return subprocess.check_output(args, text=True, encoding="utf-8", cwd=ROOT)

    host = next(line.split()[1] for line in command("rustc", "-vV").splitlines()
                if line.startswith("host:"))
    packages = json.loads(command(
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", host,
        "--features", "louvre-cli/desktop"))["packages"]
    selected_crates = [part for name in crates for part in ("-p", name)]
    features = ["--features", "louvre-cli/desktop"] if "louvre-cli" in crates else []
    tree = command("cargo", "tree", "--locked", "--target", host, *features,
                   *selected_crates, "--prefix", "none", "--edges", "normal,build", "--format", "{p}")
    selected = {tuple(line.split()[:2]) for line in tree.splitlines()}
    notices = {}
    entries = []
    for pkg in packages:
        key = (pkg["name"], "v" + pkg["version"])
        if not pkg["source"] or key not in selected:
            continue
        folder = Path(pkg["manifest_path"]).parent
        files = {p for p in folder.iterdir() if p.is_file() and
                 p.name.lower().startswith(("license", "licence", "notice", "copying", "copyright"))}
        if pkg["license_file"]:
            path = (folder / pkg["license_file"]).resolve()
            if path.is_file() and folder.resolve() in path.parents:
                files.add(path)
        refs = []
        for path in sorted(files):
            content = path.read_text(encoding="utf-8", errors="replace").strip()
            if content:
                refs.append(str(notices.setdefault(content, len(notices) + 1)))
        title = " ".join(key)
        url = pkg["repository"] or f"https://crates.io/crates/{pkg['name']}/{pkg['version']}"
        entries.append(f"{title} | {pkg['license'] or 'see license file'} | {url} | {', '.join(refs)}")
    if not entries or not notices:
        raise SystemExit("No third-party notices found")
    with_licenses = [f"[{num}]\n{text}" for text, num in notices.items()]
    return ("Louvre UI CLI / " + host + "\nCrate | License | Source | Texts in package\n\n"
            + "\n".join(sorted(entries)) + "\n\n" + "\n\n".join(with_licenses) + "\n")


def adapt_links(root, version):
    # Keep the release self-contained for CLI users. Link to the exact tag
    # when a reference targets a source file outside the binary distribution.
    for doc in root.rglob("*.md"):
        def link(match):
            url = match.group(2)
            if ":" in url or url.startswith("#"):
                return match.group()
            path, marker, fragment = url.partition("#")
            target = (doc.parent / path).resolve()
            if target.exists():
                return match.group()
            rel = target.relative_to(root.resolve()).as_posix()
            return f"{match.group(1)}https://github.com/LingHeChen/louvre-ui/blob/v{version}/{rel}{marker}{fragment})"

        data = doc.read_text(encoding="utf-8")
        doc.write_text(re.sub(r"(\[[^\]]*\]\()([^)]+)\)", link, data), encoding="utf-8")


def main():
    args = argparse.ArgumentParser()
    args.add_argument("binary", type=Path)
    args.add_argument("--registry", type=Path, help="Exercise package installation from the extracted download")
    parsed = args.parse_args()
    binary = parsed.binary.resolve(strict=True)
    suffix = ".exe" if sys.platform == "win32" else ""
    if binary.name == "louvre-ui" + suffix:
        binary = binary.with_name("louvre" + suffix).resolve(strict=True)
    compatibility = binary.with_name("louvre-ui" + suffix).resolve(strict=True)
    version = subprocess.check_output([binary, "--version"], text=True).strip().split()
    if len(version) != 2 or version[0] != "louvre":
        raise SystemExit("Unrecognized CLI")
    system = {"darwin": "macos", "win32": "windows", "linux": "linux"}[sys.platform]
    arch = {"x86_64": "x64", "amd64": "x64", "arm64": "arm64", "aarch64": "arm64"}[platform.machine().lower()]
    name = f"louvre-ui-{version[1]}-{system}-{arch}"
    DIST.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="louvre-cli-") as tmp:
        root = Path(tmp) / name
        root.mkdir()
        for program in (binary, compatibility):
            shutil.copyfile(program, root / program.name)
            (root / program.name).chmod(0o755)
        for file in ["README.md", "NOTICE.md", "LICENSE", "Cargo.lock"]:
            shutil.copyfile(ROOT / file, root / file)
        # Ship the self-contained measurement tools with their local helpers.
        # No source repository, Cargo or third-party Python modules are
        # needed to benchmark a prebuilt CLI.
        (root / "scripts").mkdir()
        for script in ("bench_optimize.py", "bench_reload.py", "smoke_cli.py", "smoke_optimize.py", "smoke_web.py", "visible.swift"):
            shutil.copyfile(ROOT / "scripts" / script, root / "scripts" / script)
        for folder in ["docs", "examples", "crates/cli/sdk"]:
            # Build only from git's tracked inputs. Local dist/, .env and logs stay out.
            fixed = subprocess.check_output(["git", "ls-files", "-z", "--", folder], cwd=ROOT)
            for raw in fixed.split(b"\0"):
                if raw:
                    relative = Path(raw.decode())
                    dest = root / relative
                    dest.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(ROOT / relative, dest)
        notices = [third_party(), (ROOT / "crates/cli/web/vendor/LICENSE.txt").read_text(encoding="utf-8")]
        for package in ("json", "classic"):
            notices.extend([package, (ROOT / "packages" / package / "LICENSE").read_text(encoding="utf-8")])
        (root / "THIRD_PARTY.txt").write_text("\n".join(notices), encoding="utf-8")
        adapt_links(root, version[1])
        if system == "windows":
            archive = DIST / f"{name}.zip"
            with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
                for file in sorted(root.rglob("*")):
                    if file.is_file():
                        z.write(file, file.relative_to(tmp))
        else:
            archive = DIST / f"{name}.tar.gz"
            with tarfile.open(archive, "w:gz", compresslevel=9) as tar:
                tar.add(root, arcname=name)
        # Check the deliverable, including executable bits, module layout and
        # script resolution, after extraction to a different filesystem path.
        clean = Path(tmp) / "fresh download"
        shutil.unpack_archive(archive, clean)
        installed = clean / name
        bin_path = installed / binary.name
        legacy = installed / compatibility.name
        for script in ("bench_optimize.py", "bench_reload.py", "smoke_optimize.py"):
            subprocess.run([sys.executable, "-B", installed / "scripts" / script, "--help"],
                           cwd=clean, check=True, stdout=subprocess.DEVNULL, timeout=30)
        for path, src, command in [(bin_path, binary, "louvre"), (legacy, compatibility, "louvre-ui")]:
            if path.read_bytes() != src.read_bytes():
                raise SystemExit("CLI changed in transit")
            text = subprocess.check_output([path, "--version"], text=True, cwd=clean)
            if text.strip().split() != [command, version[1]]:
                raise SystemExit(f"Unexpected CLI version from {path}")
        for topic, phrase in (("stdlib", "state"), ("http", "add http --native"), ("env", "[env]"),
                              ("github", "--source --native"), ("analyze", "--optimize=auto|none|size|speed"),
                              ("cache", "cache prune")):
            help_text = subprocess.check_output([bin_path, "help", topic], cwd=installed, timeout=15)
            if phrase.encode("utf-8") not in help_text:
                raise SystemExit(f"Missing offline help for {topic}")
        for example in ("examples/package-lab", "examples/network", "examples/optimizer"):
            manifest = installed / example / "louvre.lock"
            original = manifest.read_bytes()
            subprocess.run([bin_path, "sync", example, "--locked", "--offline"],
                           cwd=installed, check=True, timeout=60)
            subprocess.run([legacy, "install", example, "--locked", "--offline"],
                           cwd=installed, check=True, timeout=60)
            tree = json.loads(subprocess.check_output([legacy, "tree", example, "--json"],
                                                      cwd=installed, timeout=60))
            if not tree["roots"] or manifest.read_bytes() != original:
                raise SystemExit("Compatibility entry or strict sync changed the locked graph")
        # Exercise @sdk aliases from the extracted directory, never from the
        # checkout. An analyzer remains optional for CLI users and builders.
        type_flags = ["--types"] if os.getenv("LUAU_ANALYZE") else []
        for path in ("examples/hello.luau", "examples/async.luau", "examples/workbench", "examples/desktop",
                     "examples/package-lab", "examples/network", "examples/optimizer"):
            subprocess.run([bin_path, "check", path, *type_flags], cwd=installed, check=True, timeout=60)
        plan = json.loads(subprocess.check_output(
            [bin_path, "analyze", "examples/optimizer", "--json"], cwd=installed, timeout=60))
        if (plan["native"] != ["regex", "sqlite"] or plan["fallbacks"] or
                plan["totals"]["packages_before"] != 5 or plan["profile"] != "core" or
                plan["output"]["template"] != "compact+regex+sqlite" or
                plan["linked_workers"] != plan["native"] or plan["in_process"] or plan["renderers"]):
            raise SystemExit("The optimizer example did not select the prebuilt core with two isolated workers")
        report = subprocess.check_output([bin_path, "run", "tree", "--project", "examples/workbench",
                                          "--", "--json"], cwd=installed, timeout=60)
        if len(json.loads(report)["modules"]) != 3:
            raise SystemExit("Archive is missing workbench plugins")
        subprocess.run([sys.executable, "-B", installed / "scripts/smoke_web.py", bin_path],
                       cwd=clean, check=True, timeout=240)
        if parsed.registry:
            # Windows also searches cwd for executables. Start outside the
            # archive's bin directory to exercise the same clean consumer PATH.
            subprocess.run([sys.executable, "-B", ROOT / "scripts/smoke_packages.py", bin_path,
                            parsed.registry.resolve(strict=True), "--example", installed / "examples/package-lab"],
                           cwd=clean, check=True, timeout=240)
        print(archive.name, archive.stat().st_size, "bytes. Extracted CLI and examples OK.")


if __name__ == "__main__":
    main()
