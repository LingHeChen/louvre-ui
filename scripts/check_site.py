"""Static checks use stdlib. Add --browser chrome or firefox with Selenium installed."""

import argparse
import json
from html.parser import HTMLParser
from pathlib import Path
import re
from urllib.parse import quote, urlsplit
from xml.etree import ElementTree

SITE = Path(__file__).resolve().parents[1] / "target" / "site"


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


def check_playground(browser, url, find, wait):
    """Exercise the actual Luau worker, not just the server-rendered source pane."""
    from selenium.webdriver.support.ui import Select

    def state(expected="running"):
        wait.until(lambda _: find(".sim").get_attribute("data-state") in (expected, "error"))
        check(find(".sim").get_attribute("data-state") == expected,
              f"Expected {expected}: {find('.sim-warning').get_property('textContent')}")

    browser.get(url + "docs/playground/")
    state()
    menu = Select(find(".lab-select select"))
    samples = {file.stem: file for file in (SITE / "docs/examples").glob("*.luau")}
    # The paged table uses ui.rows in the full Web runtime. It has its own
    # browser test below. Every other single-script download belongs in the editor.
    check("orders" in samples and samples.pop("orders").stat().st_size > 0, "Missing standalone table source")
    samples["tickets"] = SITE / "docs/ai/tickets.luau"
    actual = {item.get_attribute("value") for item in menu.options}
    check(actual == set(samples), f"Unexpected playground entries: {sorted(actual ^ set(samples))}")
    for key, sample in sorted(samples.items()):
        menu.select_by_value(key)
        state()
        check(find(".code-input").get_property("value") == sample.read_text(encoding="utf-8").rstrip(),
              "Playground differs from downloaded script: " + key)
        check(find(".sim-body > [data-kind]").is_displayed(), "No actual frame in " + key)
        check(find(".source-name [data-script-name]").text == key + ".luau", "Wrong script name: " + key)
        commands = [e.text for e in browser.find_elements("css selector", ".desktop-command code")]
        desktop = [f"louvre {action} {key}.luau" for action in ("check", "run", "dev", "build")]
        web = [f"louvre dev {key}.luau --web", f"louvre build {key}.luau --web", f"louvre build {key}.luau --web --single-file"]
        check(commands == desktop + web, "Wrong desktop or Web commands: " + key)

    menu.select_by_value("tickets")
    state()
    check(not find('[data-control="decrease"]').is_enabled(), "Cannot buy fewer than one ticket")
    find('[data-control="increase"]').click()
    wait.until(lambda _: "总价 30 元" in find(".sim-body").text)
    find('[data-control="guided"] input').click()
    wait.until(lambda _: "总价 36 元" in find(".sim-body").text)

    menu.select_by_value("form")
    state()
    find('.sim-body [data-control="guest"]').send_keys("Lin")
    submit = '.sim-body [data-control="confirm"]'
    check(not find(submit).is_enabled(), "Missing consent should prevent submission")
    find('.sim-body [data-control="consent"] input').click()
    wait.until(lambda _: find(submit).is_enabled())
    find(submit).click()
    wait.until(lambda _: "Lin，已登记" in find(".sim-body").text)

    # Shared code must be inert until the visitor explicitly runs it.
    custom = 'local ui = require("ui")\nreturn ui.Text { "review first" }'
    browser.get(url + "docs/playground/?example=button#code=" + quote(custom))
    state("review")
    check(find(".code-input").get_property("value") == custom, "Shared source was not preserved")
    # Exercise the fallback, including a review-only shared script, without accessing the OS clipboard.
    browser.execute_script("Object.defineProperty(navigator, 'clipboard', {value:undefined, configurable:true})")
    find('[data-action="assistant"]').click()
    wait.until(lambda _: find("#clipboard").is_displayed())
    message = find("#clipboard textarea").get_property("value")
    check(custom in message and "llms-quickstart.txt" in message and "components/button.md" in message
          and "louvre inspect button.luau --json" in message and "louvre build button.luau --web" in message, "Incomplete prompt for the current script")
    find("#clipboard [data-close]").click()
    find(".lab-next a").click()
    check("#code=" in browser.current_url, "Desktop instructions discarded the shared source")
    state("review")
    browser.execute_script("arguments[0].scrollIntoView({block:'center'})", find('[data-action="run"]'))
    find('[data-action="run"]').click()
    state()
    check("review first" in find(".sim-body").text, "Failed to run shared code")
    editor = find(".code-input")
    editor.clear()
    editor.send_keys("return )")
    find('[data-action="run"]').click()
    state("error")
    check("button.luau" in find(".sim-warning").text, "Missing filename in syntax error")
    find('[data-action="reset"]').click()
    state()
    find(".sim-body button").click()
    wait.until(lambda _: "已收藏 1" in find(".sim-body").text)
    print(f"Playground: {len(samples)} scripts, desktop and Web commands, AI prompt, form, link review and error recovery passed.")


def check_orders(browser, url, find, wait):
    """Run the real CLI output and check selection, paging and the row source."""
    from selenium.webdriver.common.keys import Keys

    browser.get(url + "docs/components/table/")
    check(find(".toolbar .download").get_attribute("href") == url + "docs/examples/orders.luau",
          "Wrong table source")
    find(".toolbar .web-app").click()
    wait.until(lambda _: find("#louvre").get_attribute("aria-busy") == "false")
    check(browser.current_url == url + "docs/examples/orders.html", "Wrong orders preview")

    def field(name):
        return find(f'[data-control="{name}"]')

    check(field("orders").get_attribute("aria-rowcount") == "1001", "Table needs a header and 1,000 rows")
    check(not field("back").is_enabled(), "Going back on the first page should be disabled")
    field("orders").send_keys(Keys.END)
    wait.until(lambda _: field("selected").text == "LV-01000")
    field("next").click()
    wait.until(lambda _: field("page").text == "2 / 50" and field("selected").text == "未选择订单")
    field("orders").send_keys(Keys.HOME)
    wait.until(lambda _: field("selected").text == "LV-01001")
    print("Full Web export: orders preview, two data pages, keyboard navigation and selection passed.")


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
                    check(find("#build-web").get_property("textContent") == f"{executable} build {script} --web --single-file",
                          f"Wrong single-file export command for {system}")
                    check(find("#web-output").text.replace("\\", "/") == "examples/dist/web.html", "Wrong HTML path")
                browser.set_window_size(500, 860)
                center("header")
                wait.until(lambda _: find("#menu").is_displayed())
                find("#menu").click()
                check(fits() and find("#nav").is_displayed(), "Mobile navigation failed")
                find('#nav a[href="docs/"]').click()
                wait.until(lambda _: browser.current_url == url + "docs/")
                wait.until(lambda _: find("[data-menu]").is_displayed())
                check(fits() and find(".hero").is_displayed(), "Mobile docs navigation failed")
                check(find("html").get_attribute("data-theme") == "dark", "Theme was lost on navigation")
                find("[data-menu]").click()
                wait.until(lambda _: find("#menu-panel").is_displayed())
                find("#menu-panel .ai-link").click()
                wait.until(lambda _: find("#picker").is_displayed())
                check(fits(), "AI page overflow")
                center(".recipes")
                find('[data-recipe="form"]').click()
                check("4 篇" in find("#selection").text and "字节" in find("#selection").text,
                      "Form task is missing pages or context size")
                check(find("#copy-task").is_displayed(), "No link to copy a task prompt")
                find("#clear").click()
                find(".picker-search input").send_keys("Button")
                find('.options input[value="components/button"]').click()
                check(find("#collect").is_enabled() and "1" in find("#selection").text,
                      "Failed to select component Markdown")
                find("#clear").click()
                check(not find("#save").is_enabled(), "Selection did not clear")
                browser.set_window_size(1366, 900)
                wait.until(lambda _: find(".top-gallery").is_displayed())
                find(".top-gallery").click()
                wait.until(lambda _: find(".filters input").is_displayed())
                find(".filters input").send_keys("ui.Button")
                cards = browser.find_elements(By.CSS_SELECTOR, ".component-card")
                check(len([c for c in cards if c.is_displayed() and "Button" in c.text]) == 1
                      and sum(c.is_displayed() for c in cards) == 1, "Gallery filter")
                find(".filters input").send_keys(Keys.CONTROL, "k", Keys.NULL)
                wait.until(lambda _: find("#search input").is_displayed())
                find("#search input").send_keys("ui.Button")
                wait.until(lambda _: find("#results a").get_attribute("href") == url + "docs/components/button/")
                find("#search input").send_keys(Keys.ENTER)
                wait.until(lambda _: find(".stage img").get_property("naturalWidth"))
                check(fits() and find(".md-link").get_attribute("href") == url + "docs/components/button.md",
                      "Incorrect component page")
                code = (SITE / "docs/examples/button.luau").read_text(encoding="utf-8").rstrip()
                check(find(".language-luau").get_property("textContent") == code, "Changed component source")
                find('[data-preview="web"]').click()
                wait.until(lambda _: find(".sim-body button").is_displayed())
                find(".sim-body button").click()
                wait.until(lambda _: "已收藏 1" in find(".sim-body").text, "Component demo did not respond")
                find('[data-preview="native"]').click()
                check(find(".stage img").is_displayed(), "Native image did not return")
                lab_wait = WebDriverWait(browser, 20, poll_frequency=0.08)
                check_playground(browser, url, find, lab_wait)
                check_orders(browser, url, find, lab_wait)
                print(f"{name} {browser.capabilities['browserVersion']}: homepage and docs passed")
            finally:
                server.shutdown()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", action="append", choices=("chrome", "firefox"), default=[])
    args = parser.parse_args()
    check((SITE / "docs/index.html").is_file(), "First run python3 -B site/_docs/build.py")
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
        if file.is_dir():
            file = file / "index.html"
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
    check("docs/reference/cli/" in page.references, "Missing link to the CLI manual")
    check("docs/reference/web/" in page.references, "Missing Web guide link")
    check("--web --single-file" in (SITE / "docs/reference/web.md").read_text(encoding="utf-8"), "Missing offline export")
    manual = (SITE / "docs/reference/cli.md").read_text(encoding="utf-8")
    manifest = json.loads((SITE / "docs/manifest.json").read_text(encoding="utf-8"))
    tag = f"v{version}"
    check(manifest["version"] == tag and manifest["release"] == f"{repo}/releases/tag/{tag}",
          "Landing page and documentation use different releases")
    check(manifest["checksums"] == f"{base}/SHA256SUMS" and manifest["checksums"] in manual,
          "Wrong release checksums in the docs")
    check(all(link in manual for link in downloads), "Missing platform downloads in CLI docs")
    command_guide = (SITE / "docs/guides/first-window.md").read_text(encoding="utf-8")
    for cmd in ("./louvre dev examples/hello.luau", r".\louvre.exe dev examples\hello.luau"):
        check(cmd in command_guide, f"Wrong quick start command: {cmd}")
    check(tag in (SITE / "llms.txt").read_text(encoding="utf-8"), "Wrong release in llms.txt")
    for action in ("dev", "build"):
        check(f'<code id="{action}">./louvre {action} examples/hello.luau</code>' in html,
              f"Wrong default {action} command")
    for file in SITE.rglob("*"):
        check(not file.is_symlink(), f"Symlink in site: {file}")
    print(f"Verified {len(page.demos)} examples, {len(downloads)} downloads, "
          f"{len(page.references)} links and references.")
    if args.browser:
        check((SITE / "docs/examples/orders.html").is_file(),
              "Browser checks need the full Web demos. Run site/_docs/build.py --cli PATH_TO_LOUVRE first.")
    for name in args.browser:
        check_browser(name)


if __name__ == "__main__":
    main()
