"""Build the public site in target/site. Never publish the docs tooling or its scratch files."""
from pathlib import Path
import argparse
import hashlib
import json
import re
import shutil
import tempfile
import zipfile

from catalog import HERE, ROOT, BASE, DOCS, CONTROLS, LIBRARIES, REPO, download, screenshot
from agent import START, SKILL, EVALUATION, TRIALS, TRIAL_FILES, RECIPES, task_url, write_assistant_files
from indexes import make_pages, collection, llms
from render import render_page
from release import DOWNLOAD, RELEASE, VERSION
from lab_build import generate as build_lab, cache_imports
from web_apps import export_apps

SITE = HERE.parent
OUT = ROOT / "target" / "site"


def write(path, text):
    path.parent.mkdir(exist_ok=True, parents=True)
    path.write_text(text.rstrip() + "\n", encoding="utf-8")


def json_file(path, data):
    write(path, json.dumps(data, ensure_ascii=False, separators=(",", ":")))


def bundle(inputs, target):
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for member, path in sorted(inputs.items()):
            entry = zipfile.ZipInfo(member)
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, path.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)


def examples(docs):
    out = docs / "examples"
    out.mkdir()
    for path in sorted((HERE / "examples").glob("*.luau")):
        shutil.copyfile(path, out / path.name)
    for project, files in {
        "image": ("louvre.toml", "mark.svg", "src/main.luau"),
        "project": ("louvre.toml", "src/main.luau", "src/exhibit.luau"),
        "host": ("Cargo.toml", "Cargo.lock", "README.md", "src/*.luau", "src/bin/*.rs"),
    }.items():
        items = {p.relative_to(HERE).as_posix(): p for file in files for p in (HERE / project).glob(file)}
        items[project + "/LICENSE"] = ROOT / "LICENSE"
        bundle(items, out / (project + ".zip"))
    (docs / "screens").mkdir()
    for path in sorted((HERE / "screens").glob("*.png")):
        shutil.copyfile(path, docs / "screens" / path.name)


def manifest(pages, entries):
    return {
        "schema": 1,
        "version": VERSION, "release": RELEASE, "checksums": DOWNLOAD + "/SHA256SUMS",
        "name": "Louvre UI", "language": "zh-CN", "site": DOCS, "repository": REPO,
        "quickstart": START, "skill": SKILL, "trials": TRIALS, "evaluation": EVALUATION,
        "llms": BASE + "llms.txt", "full_text": BASE + "llms-full.txt",
        "component_text": BASE + "llms-components.txt",
        "tasks": [{"key": key, "title": title, "task": task, "context": task_url(key), "pages": paths}
                  for key, title, task, paths in RECIPES],
        "pages": entries,
        "components": [{
            "name": c.name, "label": c.label, "section": c.section, "description": c.summary,
            "url": pages[c.path].url, "markdown": pages[c.path].markdown, "props": c.props(),
            "note": c.advice, "mode": c.kind, "code": c.code.read_text(encoding="utf-8"),
            "download": download(c.slug, c.kind), "screenshot": screenshot(c.slug),
            "related": c.related.split()
        } for c in CONTROLS],
        "modules": [{
            "name": lib.name, "label": lib.label, "section": lib.section, "kind": lib.group,
            "url": pages[lib.path].url, "markdown": pages[lib.path].markdown,
            "description": lib.summary, "code": lib.snippet,
            "permissions": lib.permission, "install": lib.install,
            "definition": lib.definition
        } for lib in LIBRARIES]
    }


def build(stage):
    pages = make_pages()
    docs = stage / "docs"
    docs.mkdir()
    for name in ("assets", "examples"):
        shutil.copytree(SITE / name, stage / name)
    for name in ("index.html", "site.js", "styles.css"):
        shutil.copyfile(SITE / name, stage / name)
    for name in ("docs.css", "docs.js", "symbols.svg"):
        shutil.copyfile(HERE / name, docs / name)
    examples(docs)
    build_lab(docs / "lab")
    write(stage / "llms.txt", llms(pages))
    write(stage / "llms-components.txt", collection(pages, "components"))
    write(stage / "llms-full.txt", collection(pages))
    # Content-derived cache key also invalidates the search index on API changes.
    digest = hashlib.sha256()
    for file in (stage / "llms-full.txt", docs / "docs.css", docs / "docs.js", docs / "symbols.svg"):
        digest.update(file.read_bytes())
    for file in sorted((docs / "lab").rglob("*")):
        if file.is_file():
            digest.update(file.read_bytes())
    cache = digest.hexdigest()[:12]
    cache_imports(docs / "lab", cache)
    entries, search = [], []
    for p in pages.values():
        body = p.export(pages)
        write(docs / ((p.path or "index") + ".md"), body)
        html, headings = render_page(p, pages, cache)
        write(docs / p.path / "index.html", html)
        record = dict(path=p.path, title=p.full_title, group=p.group, section=p.section,
                      summary=p.summary, headings=headings, url=p.url, markdown=p.markdown)
        if p.mode:
            record.update(mode=p.mode, download=download(p.slug, p.mode), screenshot=screenshot(p.slug))
        record["bytes"] = len((body.rstrip() + "\n").encode("utf-8"))
        entries.append(record)
        # Keep the fast local search independent from the much larger machine-readable manifest.
        tokens = re.findall(r"[A-Za-z_][\w.-]{1,50}", p.body, re.ASCII)
        terms = " ".join(dict.fromkeys(t.lower().strip(".") for t in tokens if not t.startswith("https")))
        search.append(dict(path=p.path, title=p.full_title, summary=p.summary, section=p.section,
                           keywords=p.keywords, headings=headings, terms=terms, bytes=record["bytes"]))
    write_assistant_files(stage, pages)
    sources = {"trials/" + name: HERE / "trials" / name for name in TRIAL_FILES}
    bundle({**sources, "trials/LICENSE": ROOT / "LICENSE"}, docs / "ai/first-drafts.zip")
    json_file(docs / "manifest.json", manifest(pages, entries))
    json_file(docs / "search.json", search)
    urls = [BASE] + [page.url for page in pages.values()]
    sitemap = "\n".join(f"  <url><loc>{url}</loc></url>" for url in urls)
    write(stage / "sitemap.xml", '<?xml version="1.0" encoding="UTF-8"?>\n'
          '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n' + sitemap + "\n</urlset>")
    return len(pages)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", help="Also build the standalone interactive Web demos with this Louvre CLI.")
    args = parser.parse_args()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=OUT.parent, prefix="docs-build-") as tmp:
        stage = Path(tmp) / "site"
        stage.mkdir()
        count = build(stage)
        if args.cli:
            export_apps(stage / "docs", args.cli)
        if OUT.exists():
            shutil.rmtree(OUT)
        stage.rename(OUT)
    print(f"Built {count} HTML + Markdown pages, {len(CONTROLS)} components and {len(LIBRARIES)} API entries in {OUT}")
