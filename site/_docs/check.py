"""Check static pages as a crawler would. Optionally run every exported Luau app."""
import argparse
from functools import lru_cache
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.parse import urljoin, urlsplit, unquote
from xml.etree import ElementTree
import zipfile

from catalog import BASE, ROOT, HERE, CONTROLS, LIBRARIES
from indexes import make_pages
from release import RELEASE, VERSION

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
    check(url.path.startswith(urlsplit(BASE).path), f"URL outside project {href}")
    file = SITE / unquote(url.path[len(urlsplit(BASE).path):])
    if file.is_dir():
        file /= "index.html"
    check(file.resolve().is_relative_to(SITE) and file.is_file() and file.stat().st_size,
          f"Missing link target {href}")
    if url.fragment:
        target = (file.with_suffix("") / "index.html") if file.suffix == ".md" else file
        check(unquote(url.fragment) in ids(target), f"Missing anchor {href}")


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


def run_examples(cli):
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        examples = DOCS / "examples"
        for project in ("image", "project"):
            with zipfile.ZipFile(examples / (project + ".zip")) as archive:
                archive.extractall(root)
        files = sorted(examples.glob("*.luau")) + [root / "image", root / "project"]
        for path in files:
            subprocess.run([cli, "check", path], check=True, cwd=root, timeout=30, stdout=subprocess.DEVNULL)
        print(f"CLI passed for all {len(files)} standalone and project downloads.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, help="Also check published scripts and unzipped projects with this CLI.")
    args = parser.parse_args()
    verify()
    if args.cli:
        run_examples(args.cli.resolve())
