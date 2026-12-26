"""Static checks use stdlib. Add --browser chrome or firefox with Selenium installed."""

import argparse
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


def check_browser(name):
    """Serve the site in its production subdirectory and use a fresh profile."""
    from functools import partial
    from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
    from shutil import copytree
    from tempfile import TemporaryDirectory
    from threading import Thread
    from selenium import webdriver
    from selenium.webdriver.common.by import By
    from selenium.webdriver.common.keys import Keys
    from selenium.webdriver.support.ui import WebDriverWait

    options = webdriver.ChromeOptions() if name == "chrome" else webdriver.FirefoxOptions()
    options.add_argument("--headless")
    launch = webdriver.Chrome if name == "chrome" else webdriver.Firefox
    with TemporaryDirectory() as root, launch(options=options) as browser:
        copytree(SITE, Path(root) / "louvre-ui")
        handler = partial(SimpleHTTPRequestHandler, directory=root)
        with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
            Thread(target=server.serve_forever, daemon=True).start()
            try:
                url = f"http://127.0.0.1:{server.server_port}/louvre-ui/"
                browser.set_window_size(1366, 900)
                browser.get(url)
                wait = WebDriverWait(browser, 10)

                def find(selector):
                    return browser.find_element(By.CSS_SELECTOR, selector)

                def center(section):
                    browser.execute_script(
                        "arguments[0].scrollIntoView({block:'center', behavior:'instant'})", find(section)
                    )

                def fits():
                    return browser.execute_script(
                        "return document.documentElement.scrollWidth <= window.innerWidth"
                    )

                wait.until(lambda _: find("#source .line").is_displayed())
                check(fits() and find(".illustration img").get_property("naturalWidth"),
                      "Landing page overflow or missing illustration")
                find("#language").click()
                check(find("html").get_attribute("lang") == "en", "Language did not change")
                find("#theme").click()
                check(find("html").get_attribute("data-theme") == "dark", "Theme did not change")
                find("[data-download]").click()
                wait.until(lambda _: find("#downloads").is_displayed(), "Download dialog did not open")
                browser.switch_to.active_element.send_keys(Keys.ESCAPE)
                wait.until(lambda _: not find("#downloads").is_displayed())

                center(".studio")
                for demo in sorted((SITE / "examples").glob("*.luau")):
                    find(f'[data-demo="{demo.stem}"]').click()
                    code = demo.read_text(encoding="utf-8").rstrip()
                    wait.until(lambda _: find("#source").get_property("textContent") == code)
                    check(find("#script-download").get_attribute("href") == url + "examples/" + demo.name,
                          f"Wrong download for {demo.name}")
                    wait.until(lambda _: find("#" + demo.stem).is_displayed())
                    if demo.stem == "counter":
                        find("#increment").click()
                        check(find("#count").text == "1", "Counter did not increment")
                        find("#restart").click()
                        check(find("#count").text == "0", "Counter did not reset")
                    elif demo.stem == "greeting":
                        find("#name").send_keys(" UI")
                        check(find("#message").text == "Bonjour, Louvre UI!", "Text binding failed")
                    elif demo.stem == "slider":
                        find("#volume").send_keys(Keys.END)
                        check("100%" in find("#percent").text, "Slider binding failed")
                center(".commands")
                for system, suffix in (("windows", ".exe"), ("linux", "hello"), ("macos", ".app")):
                    find(f'[data-os="{system}"]').click()
                    check(find("#output").text.endswith(suffix), f"Wrong output for {system}")
                    executable = r".\louvre.exe" if system == "windows" else "./louvre"
                    script = r".\examples\hello.luau" if system == "windows" else "examples/hello.luau"
                    for action in ("dev", "build"):
                        check(find("#" + action).get_property("textContent") == f"{executable} {action} {script}",
                              f"Wrong {action} command for {system}")
                browser.set_window_size(500, 860)
                center("header")
                wait.until(lambda _: find("#menu").is_displayed())
                find("#menu").click()
                check(fits() and find("#nav").is_displayed(), "Mobile navigation failed")
                print(f"{name} {browser.capabilities['browserVersion']}: desktop and narrow layouts passed")
            finally:
                server.shutdown()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", action="append", choices=("chrome", "firefox"), default=[])
    args = parser.parse_args()
    page = Page()
    html = (SITE / "index.html").read_text(encoding="utf-8")
    page.feed(html)
    page.close()
    css = (SITE / "styles.css").read_text(encoding="utf-8")
    page.references.extend(re.findall(r'url\(["\x27]?([^)"\x27]+)', css))

    downloads = set()
    for reference in page.references:
        url = urlsplit(reference)
        if url.scheme == "https":
            if "/releases/download/" in url.path and "SHA256SUMS" not in url.path:
                downloads.add(reference)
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
    repo = "https://github.com/LingHeChen/louvre-ui"
    versions = set(re.findall(r'/releases/tag/v(\d+\.\d+\.\d+)', html))
    check(len(versions) == 1, f"Inconsistent release tags: {versions}")
    version = versions.pop()
    base = f"{repo}/releases/download/v{version}"
    platforms = ("macos-arm64.tar.gz", "macos-x64.tar.gz", "windows-x64.zip", "linux-x64.tar.gz")
    expected = {f"{base}/louvre-ui-{version}-{platform}" for platform in platforms}
    check(expected == downloads, f"Wrong downloads: {expected ^ downloads}")
    check(f"{base}/SHA256SUMS" in page.references, "Missing release checksums")
    check(f"{repo}/blob/v{version}/docs/CLI.md" in page.references, "Wrong CLI reference version")
    for action in ("dev", "build"):
        check(f'<code id="{action}">./louvre {action} examples/hello.luau</code>' in html,
              f"Wrong default {action} command")
    for file in SITE.rglob("*"):
        check(not file.is_symlink(), f"Symlink in site: {file}")
    print(f"Verified {len(page.demos)} examples, {len(downloads)} downloads, "
          f"{len(page.references)} links and references.")
    for name in args.browser:
        check_browser(name)


if __name__ == "__main__":
    main()
