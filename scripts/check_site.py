"""Offline checks for the static website, including GitHub Pages subpath hosting."""

from html.parser import HTMLParser
from pathlib import Path
import re
from urllib.parse import urlsplit
from xml.etree import ElementTree

SITE = Path(__file__).resolve().parents[1] / "site"


def check(condition, message):
    if not condition:
        raise SystemExit(message)


class Page(HTMLParser):
    def __init__(self):
        super().__init__()
        self.ids = set()
        self.references = []
        self.demos = set()

    def handle_starttag(self, tag, attrs):
        fields = dict(attrs)
        if "id" in fields:
            check(fields["id"] not in self.ids, f'Duplicate id: {fields["id"]}')
            self.ids.add(fields["id"])
        for key in ("href", "src"):
            if key in fields:
                self.references.append(fields[key])
        for image in fields.get("srcset", "").split(","):
            if image.strip():
                self.references.append(image.split()[0])
        for key in ("aria-controls", "aria-labelledby", "data-copy", "data-demo", "for"):
            for name in fields.get(key, "").split():
                self.references.append("#" + name)
        if "data-demo" in fields:
            example = f'examples/{fields["data-demo"]}.luau'
            check(fields.get("href") == example, f"Wrong source link: {example}")
            self.demos.add(example)
        if fields.get("property") == "og:image":
            path = urlsplit(fields["content"]).path
            check(path.startswith("/louvre-ui/"), "Unexpected social preview URL")
            self.references.append(path[len("/louvre-ui/"):])


def main():
    page = Page()
    page.feed((SITE / "index.html").read_text(encoding="utf-8"))
    page.close()
    css = (SITE / "styles.css").read_text(encoding="utf-8")
    page.references.extend(re.findall(r'url\(["\x27]?([^)"\x27]+)', css))

    downloads = set()
    for reference in page.references:
        url = urlsplit(reference)
        if url.scheme == "https":
            if "/releases/download/" in url.path and "SHA256SUMS" not in url.path:
                downloads.add(url.path.rsplit("/", 1)[-1])
            continue
        check(not url.scheme and not url.netloc and not url.path.startswith("/"),
              f"Use a relative path or HTTPS: {reference}")
        if not url.path:
            check(url.fragment in page.ids, f"Broken reference: {reference}")
            continue
        file = SITE / url.path
        check(file.resolve().is_relative_to(SITE) and file.is_file() and file.stat().st_size,
              f"Missing site asset: {reference}")
        if url.fragment:
            ids = {el.get("id") for el in ElementTree.parse(file).iter()}
            check(url.fragment in ids, f"Missing SVG symbol: {reference}")

    check(page.demos and page.demos == {
        f"examples/{file.name}" for file in (SITE / "examples").glob("*.luau")
    }, "Demo list and Luau scripts differ")
    for platform in ("macos-arm64.tar.gz", "macos-x64.tar.gz", "windows-x64.zip", "linux-x64.tar.gz"):
        check(any(name.endswith("-" + platform) for name in downloads), f"Missing download: {platform}")
    for file in SITE.rglob("*"):
        check(not file.is_symlink(), f"Symlink in site: {file}")
    print(f"Verified {len(page.demos)} examples, {len(downloads)} downloads, "
          f"{len(page.references)} links and references.")


if __name__ == "__main__":
    main()
