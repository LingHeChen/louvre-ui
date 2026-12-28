"""Check static pages as a crawler would. Optionally run every exported Luau app."""
import argparse
from hashlib import sha256
from functools import lru_cache
from html.parser import HTMLParser
import json
import posixpath
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.parse import urljoin, urlsplit, unquote
from xml.etree import ElementTree
import zipfile

from catalog import BASE, ROOT, HERE, CONTROLS, LIBRARIES
from indexes import make_pages
from web_apps import export_apps
from release import RELEASE, VERSION
from agent import RECIPES, START, SKILL, EVALUATION, TRIALS, TRIAL_FILES, first_read, skill, task_url

SITE = ROOT / "target/site"
DOCS = SITE / "docs"


def check(ok, reason):
    if not ok:
        raise ValueError(reason)


class Article(HTMLParser):
    def __init__(self, file):
        super().__init__()
        self.file = file
        self.ids = set()
        self.links = []
        self.code = []
        self.in_pre = False
        self.alt = ""
        self.canonical = ""
        self.h1 = 0
        self.feed(file.read_text(encoding="utf-8"))
        self.close()

    def handle_starttag(self, tag, attrs):
        attr = dict(attrs)
        if "id" in attr:
            key = attr["id"]
            check(key and key not in self.ids, f"{self.file}: invalid id {key}")
            self.ids.add(key)
        if tag == "img":
            check("alt" in attr, f"{self.file}: missing image alternative")
        if tag == "h1":
            self.h1 += 1
        if tag == "link" and attr.get("type") == "text/markdown":
            self.alt = attr["href"]
        if tag == "link" and attr.get("rel") == "canonical":
            self.canonical = attr["href"]
        if tag == "pre":
            self.in_pre = True
            self.code.append("")
        for key in ("href", "src"):
            if key in attr:
                self.links.append(attr[key])
        for key in ("aria-controls", "aria-labelledby", "for"):
            self.links += ["#" + k for k in attr.get(key, "").split()]

    def handle_endtag(self, tag):
        if tag == "pre":
            self.in_pre = False

    def handle_data(self, text):
        if self.in_pre:
            self.code[-1] += text


@lru_cache(maxsize=None)
def ids(file):
    if file.suffix == ".svg":
        return {e.get("id") for e in ElementTree.parse(file).iter()}
    return Article(file).ids


@lru_cache(maxsize=None)
def link_target(href):
    url = urlsplit(href)
    check(url.scheme == "https", f"Non-HTTPS URL {href}")
    if url.netloc != urlsplit(BASE).netloc:
        return
    # Prisme is published independently on a sibling Pages project.
    if url.path == "/louvre-prisme/" and url.fragment in ("", "collection"):
        return
    check(url.path.startswith(urlsplit(BASE).path), f"URL outside project {href}")
    file = SITE / unquote(url.path[len(urlsplit(BASE).path):])
    if file.is_dir():
        file /= "index.html"
    check(file.resolve().is_relative_to(SITE) and file.is_file() and file.stat().st_size,
          f"Missing link target {href}")
    if url.fragment:
        target = (file.with_suffix("") / "index.html") if file.suffix == ".md" else file
        check(unquote(url.fragment) in ids(target), f"Missing anchor {href}")


def verify_assistant_files(pages, manifest, search, short):
    start = (SITE / "llms-quickstart.txt").read_bytes()
    check(start == first_read().encode() and len(start) <= 4096, "Keep the initial read within 4 KiB")
    check(manifest["quickstart"] == START and manifest["skill"] == SKILL and manifest["trials"] == TRIALS,
          "AI entry points are missing from manifest")
    check(START in short and SKILL in short and START in (DOCS / "ai.md").read_text(encoding="utf-8"),
          "Missing first-read link")
    form = (DOCS / "examples/form.luau").read_text(encoding="utf-8").rstrip()
    for source in (start.decode(), skill()):
        check(re.findall(r"^```luau\n(.*?)\n```", source, re.M | re.S) == [form], "Stale getting-started example")
    for url in re.findall(r"\]\(([^)\s]+)\)", start.decode()):
        link_target(url)
    sizes = {p["path"]: p["bytes"] for p in search}
    for p in manifest["pages"]:
        actual = (DOCS / ((p["path"] or "index") + ".md")).stat().st_size
        check(p["bytes"] == sizes[p["path"]] == actual, "Stale context size: " + p["path"])
    tasks = {item["key"]: item for item in manifest["tasks"]}
    for key, title, task, paths in RECIPES:
        check(all(path in pages and "/" in path for path in paths), "Bad task selection: " + key)
        check(task_url(key) in short and tasks[key]["context"] == task_url(key) and tasks[key]["pages"] == paths,
              "Missing task: " + key)
        body = (DOCS / f"ai/tasks/{key}.txt").read_text(encoding="utf-8")
        check(task in body and all(pages[path].export(pages).strip() in body for path in paths),
              "Incomplete task context: " + title)
    with zipfile.ZipFile(DOCS / "ai/louvre-ui.zip") as z:
        expected = {"louvre-ui/references/" + p.path + ".md" for p in pages.values()
                    if p.group in ("components", "guides", "modules", "reference")}
        expected.update({"louvre-ui/SKILL.md", "louvre-ui/agents/openai.yaml", "louvre-ui/LICENSE"})
        check(set(z.namelist()) == expected and len(z.namelist()) == len(expected), "Unexpected skill content")
        check(z.read("louvre-ui/SKILL.md").decode() == skill(), "Stale SKILL.md")
        check(z.read("louvre-ui/LICENSE") == (ROOT / "LICENSE").read_bytes(), "Missing skill license")
        for name in z.namelist():
            text = z.read(name).decode()
            if not name.endswith(".md"):
                continue
            for url in re.findall(r"\]\(([^)\s]+)\)", text):
                parts = urlsplit(url)
                if parts.scheme:
                    link_target(url)
                elif parts.path:
                    dest = posixpath.normpath(posixpath.join(posixpath.dirname(name), parts.path))
                    check(dest in expected, f"{name}: missing offline reference {url}")
    check((DOCS / "ai/tickets.luau").read_bytes() == (HERE / "trials/tickets/main.luau").read_bytes(),
          "The online trial must match the first draft")
    evaluation = (DOCS / "ai/evaluate.txt").read_bytes()
    check(manifest["evaluation"] == EVALUATION and evaluation == (HERE / "trials/evaluate.txt").read_bytes(),
          "Missing or stale evaluation guide")
    check(b"require(" not in evaluation and b"first-drafts" not in evaluation,
          "Keep implementation details out of the evaluation tasks")
    with zipfile.ZipFile(DOCS / "ai/first-drafts.zip") as z:
        original = z.read("trials/quickstart-v0.4.0.txt")
        check(len(original) == 3728 and sha256(original).hexdigest() ==
              "abdb8a0276fccf5b7191ed75e9d1a31b92620f162086b3fe0b462843fa7e2c64",
              "Preserve the historical first read verbatim")
        check(set(z.namelist()) == {"trials/" + path for path in (*TRIAL_FILES, "LICENSE")},
              "Unexpected trial content")
        for name in z.namelist():
            path = ROOT / "LICENSE" if name.endswith("/LICENSE") else HERE / name
            check(z.read(name) == path.read_bytes(), "Modified AI draft: " + name)
    print(f"AI first read: {len(start):,} bytes. Checked {len(expected) - 3} offline references, "
          f"{len(tasks)} task contexts and two first drafts.")


def verify():
    pages = make_pages()
    short = (SITE / "llms.txt").read_text(encoding="utf-8")
    full = (SITE / "llms-full.txt").read_text(encoding="utf-8")
    collection = (SITE / "llms-components.txt").read_text(encoding="utf-8")
    manifest = json.loads((DOCS / "manifest.json").read_text(encoding="utf-8"))
    search = json.loads((DOCS / "search.json").read_text(encoding="utf-8"))
    check(all(VERSION in file for file in (short, full, collection)), "Missing CLI version in AI docs")
    check(manifest["version"] == VERSION and manifest["release"] == RELEASE, "Stale CLI release in manifest")
    with zipfile.ZipFile(DOCS / "examples/host.zip") as host:
        check(VERSION in host.read("host/README.md").decode("utf-8"), "Stale Rust host guide")
        lock = host.read("host/Cargo.lock").decode("utf-8")
        for crate in ("louvre-ui", "louvre-gpui"):
            check(f'name = "{crate}"\nversion = "{VERSION[1:]}"' in lock, f"Stale {crate} in host example")
    verify_assistant_files(pages, manifest, search, short)
    urls = {element.text for element in ElementTree.parse(SITE / "sitemap.xml").iterfind(".//{*}loc")}
    check(urls == {BASE} | {p.url for p in pages.values()}, "Incomplete sitemap")
    check(set(pages) == {p["path"] for p in manifest["pages"]} == {p["path"] for p in search}, "Incomplete index")
    check(len(pages) == len(list(DOCS.rglob("index.html"))) == len(list(DOCS.rglob("*.md"))), "Page count mismatch")
    components = {c["name"]: c for c in manifest["components"]}
    sdk = ROOT / "crates/cli/sdk"
    ui = (sdk / "ui.luau").read_text(encoding="utf-8").split("type UI = {", 1)[1]
    exports = set(re.findall(r"\b([A-Z]\w*):\s*(?:Control|\()", ui))
    check(exports == set(components) == {c.name for c in CONTROLS}, "SDK component list changed")
    check({p.stem for p in sdk.glob("*.luau")} - {"desktop"} ==
          {lib.name for lib in LIBRARIES if not lib.install}, "SDK module list changed")
    modules = {lib["name"]: lib for lib in manifest["modules"]}
    for lib in LIBRARIES:
        item = modules[lib.name]
        check(item["definition"] == lib.definition and item["code"] == lib.snippet, "Stale module " + lib.name)
    for c in CONTROLS:
        item = components[c.name]
        check(item["props"] == c.props() and item["code"] == c.code.read_text(encoding="utf-8"),
              f"Stale component {c.name}")
        check(item["code"] in collection and "ui." + c.name in item["code"], "Missing code for " + c.name)
    for page in pages.values():
        article = Article(DOCS / page.path / "index.html")
        check(article.h1 == 1 and article.canonical == page.url, "Title or canonical: " + page.path)
        check(urljoin(page.url, article.alt) == page.markdown, "No Markdown alternate: " + page.path)
        text = (DOCS / ((page.path or "index") + ".md")).read_text(encoding="utf-8")
        check(text.strip() == page.export(pages).strip() and text.strip() in full, "Missing or outdated: " + page.path)
        if "/" in page.path:
            check(page.markdown in short, "llms.txt missing " + page.path)
        if page.path.startswith("components/"):
            check(text.strip() in collection, "Missing from component index: " + page.path)
        snippets = re.findall(r"^```[\w-]*\n(.*?)\n```", page.body, re.M | re.S)
        check(snippets == article.code, "HTML and Markdown examples differ: " + page.path)
        if page.mode == "script":
            script = DOCS / "examples" / (page.slug + ".luau")
            check(script.read_text(encoding="utf-8").rstrip() == snippets[0],
                  "Standalone Luau download differs from Markdown: " + page.path)
        if page.path == "components/table":
            orders = DOCS / "examples/orders.luau"
            check(orders.read_text(encoding="utf-8").rstrip() in snippets, "Stale orders example")
            check((DOCS / "examples/orders.html").is_file() == ("../../examples/orders.html" in article.links),
                  "Orders preview and link must be published together")
        for url in article.links:
            link_target(urljoin(page.url, url))
        for url in re.findall(r"\]\(([^)\s]+)\)", text):
            link_target(urljoin(page.markdown, url))
    for url in re.findall(r"\]\(([^)\s]+)\)", short):
        link_target(url)
    for url in re.findall(r'url\("([^"]+)"\)', (DOCS / "docs.css").read_text(encoding="utf-8")):
        link_target(urljoin(BASE + "docs/docs.css", url))
    check(not any(p.suffix in (".py", ".pyc") or p.name.startswith(".") for p in SITE.rglob("*")),
          "Build inputs leaked into public output")
    for bundle in (DOCS / "examples").glob("*.zip"):
        with zipfile.ZipFile(bundle) as archive:
            check(archive.testzip() is None, "Invalid example archive")
            for member in archive.namelist():
                source = ROOT / "LICENSE" if member.endswith("/LICENSE") else HERE / member
                check(source.is_file() and archive.read(member) == source.read_bytes(), "Invalid member " + member)
    print(f"Checked {len(pages)} pages, HTML/Markdown code parity, SDK coverage and {link_target.cache_info().currsize} link targets.")


def run_examples(cli, replay=False):
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        examples = DOCS / "examples"
        for project in ("image", "project"):
            with zipfile.ZipFile(examples / (project + ".zip")) as archive:
                archive.extractall(root)
        files = sorted(examples.glob("*.luau")) + [root / "image", root / "project"]
        with zipfile.ZipFile(DOCS / "ai/first-drafts.zip") as archive:
            archive.extractall(root)
        files += [root / "trials/tickets/main.luau", root / "trials/reader"]
        for path in files:
            subprocess.run([cli, "check", path], check=True, cwd=root, timeout=30, stdout=subprocess.DEVNULL)
            subprocess.run([cli, "check", path, "--web"], check=True, cwd=root, timeout=30, stdout=subprocess.DEVNULL)
        print(f"Desktop and Web checks passed for all {len(files)} standalone and project downloads.")
        # Keep both the sample in the manual and the standalone web API snippet executable.
        for name in ("reference/web", "modules/web"):
            text = (DOCS / (name + ".md")).read_text(encoding="utf-8")
            example = re.search(r"^```luau\n(.*?)\n```", text, re.M | re.S)
            check(example, "No Web example: " + name)
            entry = root / "main.luau"
            entry.write_text(example[1], encoding="utf-8")
            out = root / (name.split("/")[0] + ".html")
            subprocess.run([cli, "build", entry, "--web", "--single-file", "-o", out], cwd=root, timeout=30,
                           check=True, stdout=subprocess.DEVNULL)
            check(out.is_file() and b"louvre" in out.read_bytes(), "Missing Web export: " + name)
        if replay:
            total = 0
            for app, events in (("tickets/main.luau", "tickets-events.json"), ("reader", "reader-events.json")):
                task = root / "trials"
                total += len(json.loads((task / events).read_bytes()))
                result = subprocess.check_output([cli, "inspect", app, "--replay", events, "--json"],
                                                 cwd=task, timeout=30)
                output = json.loads(result)
                check(output["pending_tasks"] == 0 and output["resources"]["timers"] == 0,
                      f"Pending work after replaying {app}")
            print(f"Both downloaded first drafts passed {total} replay steps.")
            # Generate the same actions against every page, including the last
            # row and the transition back to a page with a cleared selection.
            steps = []
            for page in range(1, 51):
                if page > 1:
                    steps.append(dict(op="press", id="next"))
                steps.extend([dict(op="expect", id="page", text=f"{page} / 50"),
                              dict(op="expect", id="selected", text="未选择订单")])
                for index in (1, 7, 1000, 999):
                    key = f"LV-{(page - 1) * 1000 + index:05d}"
                    steps.extend([dict(op="row", id="orders", index=index, key=key),
                                  dict(op="expect", id="selected", text=key)])
            steps.extend([dict(op="press", id="back"), dict(op="expect", id="selected", text="未选择订单"),
                          dict(op="expect", id="page", text="49 / 50")])
            replay_file = root / "orders.json"
            replay_file.write_text(json.dumps(steps), encoding="utf-8")
            subprocess.run([cli, "inspect", examples / "orders.luau", "--replay", replay_file, "--json"],
                           check=True, cwd=root, timeout=60, stdout=subprocess.DEVNULL)
            print(f"Order table passed {len(steps)} steps across 50 pages.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, help="Export the standalone Web demos and check all scripts and projects with this CLI.")
    parser.add_argument("--replay", action="store_true", help="Replay AI trial events with a compatible development CLI.")
    args = parser.parse_args()
    if args.replay and not args.cli:
        parser.error("--replay requires --cli")
    if args.cli:
        export_apps(DOCS, args.cli.resolve())
    verify()
    if args.cli:
        run_examples(args.cli.resolve(), args.replay)
