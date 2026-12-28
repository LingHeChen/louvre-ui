"""Convert Markdown to static docs. Browser behavior only enhances existing content."""
from html import escape as esc, unescape
import re

import markdown
from markdown.extensions.toc import slugify_unicode
from pygments import highlight
from pygments.formatters import HtmlFormatter
from pygments.lexers import get_lexer_by_name
from pygments.util import ClassNotFound

from catalog import BASE, DOCS, STABLE
from indexes import PROMPT
from studio import playground
from widgets import (header, sidebar, overlays, page_title, footer, toc, more, copy_button,
                     home, category, picker, preview, icon)

LABEL = {"sh": "Shell", "luau": "Luau", "toml": "TOML", "rs": "Rust", "svg": "SVG",
         "text": "提示词", "json": "JSON", "lua": "Lua", "rust": "Rust"}


def code_block(m):
    lang = m[1] or "text"
    original = unescape(m[2]).rstrip("\n")
    try:
        lexer = get_lexer_by_name({"luau": "lua", "svg": "xml"}.get(lang, lang), stripnl=False)
        formatted = highlight(original, lexer, HtmlFormatter(nowrap=True)).rstrip("\n")
    except ClassNotFound:
        formatted = esc(original)
    label = esc(LABEL.get(lang, lang))
    return f"""<div class="snippet">
      <div class="code-tools"><span>{icon('terminal' if lang == 'sh' else 'code')}{label}</span>
        {copy_button('code', '复制')}</div>
      <pre tabindex="0" aria-label="{label}"><code class="language-{esc(lang)}">{formatted}</code></pre>
    </div>"""


def ref_to_html(match):
    pre = match[1]
    path = match[2]
    # Machine exports link to Markdown. Body links in the reading view lead to HTML.
    return pre + DOCS + (path + "/" if path != "index" else "")


def md_html(p):
    engine = markdown.Markdown(extensions=["tables", "toc", "fenced_code", "sane_lists"],
                               extension_configs={"toc": {"slugify": slugify_unicode}}, output_format="html5")
    body = engine.convert(p.body)
    body = re.sub(r'(<a href=")' + re.escape(DOCS) + r'([\w/-]+)\.md(?=[#"])', ref_to_html, body)
    if p.mode:
        body, count = re.subn(r'<p><img [^>]*src="[^"]+/screens/[^"]+\.png"[^>]*></p>',
                              lambda _: preview(p), body, count=1)
        if not count:
            raise ValueError("missing screenshot for " + p.path)
        if p.mode != "rust":
            body += '<p class="version">' + STABLE.replace("`", "") + "</p>"
    body = re.sub(r'<pre><code(?: class="language-([\w-]+)")?>(.*?)</code></pre>', code_block, body, flags=re.S)
    def table_label(m):
        names = re.findall(r"<th[^>]*>(.+?)</th>", m[1])
        label = "表格 · " + " / ".join(re.sub(r"<[^>]*>", "", s) for s in names)
        return f'<div class="table-scroll" tabindex="0" role="group" aria-label="{esc(unescape(label))}">{m[0]}'

    body = re.sub(r"<table>\s*<thead>(.*?)</thead>", table_label, body, flags=re.S)
    body = body.replace("</table>", "</table></div>")
    return body


def with_headings(body):
    headings = []

    def attach(m):
        label = unescape(re.sub(r"<[^>]+>", "", m[3]))
        headings.append({"id": m[2], "title": label, "level": int(m[1])})
        link = f'<a class="permalink" href="#{m[2]}" aria-label="{esc(label)}的永久链接">{icon("hash")}</a>'
        return f'<h{m[1]} id="{m[2]}">{m[3]}{link}</h{m[1]}>'

    body = re.sub(r'<h([23]) id="([^"]+)">(.*?)</h\1>', attach, body)
    return body, headings


def relative_links(content, prefix):
    # Preserve canonical URLs inside examples and in the link metadata.
    return re.sub(r'((?:href|src)=")' + re.escape(BASE), lambda m: m[1] + prefix + "../", content)


def render_page(p, pages, cache):
    root = "../" * len(p.path.split("/")) if p.path else "./"
    title = esc(p.full_title + (" · Louvre UI 文档" if p.path else " · Luau 桌面和 Web 框架"))
    headings = []
    content = ""
    if not p.path:
        content = home(pages)
    elif p.path == "playground":
        content = playground(pages)
    elif p.path in ("guides", "components", "modules", "reference"):
        content = page_title(p, pages) + category(p, pages)
    else:
        body = md_html(p)
        if p.path == "ai":
            body = picker() + body
        body, headings = with_headings(body + more(p, pages))
        content = page_title(p, pages) + '<article class="prose">' + body + '</article>'
    context = '<template id="prompt">' + esc(PROMPT) + '</template>' if p.path in ("", "ai") else ""
    layout = f"""<a class="skip" href="#main">跳到正文</a>
    {header(pages)}
    <div class="shell{' article-layout' if headings else ''}">
      {sidebar(p, pages)}
      <main id="main" tabindex="-1" class="{p.group or 'overview'}">{content}{footer(pages)}</main>
      {toc(headings)}
    </div>
    {overlays()}{context}"""
    return f"""<!doctype html>
<html lang="zh-CN" data-root="{root}" data-page="{p.path}" data-cache="{cache}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <title>{title}</title>
  <meta name="description" content="{esc(p.summary)}">
  <meta name="theme-color" content="#fbfbf8">
  <link rel="canonical" href="{p.url}">
  <link rel="alternate" type="text/markdown" href="{root}{p.path or 'index'}.md" title="Markdown">
  <link rel="alternate" type="application/json" href="{root}manifest.json" title="API 与示例">
  <link rel="alternate" type="text/plain" href="{root}../llms.txt" title="Louvre UI for LLMs">
  <link rel="alternate" type="text/plain" href="{root}../llms-quickstart.txt" title="Louvre UI AI quickstart">
  <meta name="twitter:card" content="summary_large_image">
  <meta property="og:locale" content="zh_CN">
  <meta property="og:site_name" content="Louvre UI">
  <meta property="og:title" content="{title}">
  <meta property="og:description" content="{esc(p.summary)}">
  <meta property="og:image" content="{BASE}assets/preview.png">
  <meta property="og:url" content="{p.url}">
  <meta property="og:type" content="article">
  <link rel="icon" href="{root}../assets/mark.svg" type="image/svg+xml">
  <link rel="stylesheet" href="{root}docs.css?v={cache}">
  <link rel="stylesheet" href="{root}lab/play.css?v={cache}">
  <script>try{{document.documentElement.dataset.theme=localStorage.getItem('louvre-theme')==='dark'?'dark':'light'}}catch{{}}</script>
  <script defer src="{root}docs.js?v={cache}"></script>
</head>
<body>
  {relative_links(layout, root)}
</body>
</html>""", headings
