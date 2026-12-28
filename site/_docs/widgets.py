"""Shared, server-rendered documentation components. All links work without JavaScript."""
from html import escape as esc
import struct

from catalog import HERE, BASE, DOCS, GROUPS, KIND, download, screenshot
from release import REPO, RELEASE, VERSION
from indexes import grouped
from agent import START, SKILL, RECIPES, first_read

ICONS = {"guides": "book", "components": "components", "modules": "box", "reference": "file", "ai": "spark"}
SITE_ICONS = {"arrow", "out", "download", "github", "close", "copy", "check", "sun", "moon", "restart", "code"}


def icon(key):
    asset = "assets/icons.svg" if key in SITE_ICONS else "docs/symbols.svg"
    return f'<svg class="icon i-{key}" aria-hidden="true"><use href="{BASE}{asset}#{key}"/></svg>'


def a(page, label=None, cls=""):
    return f'<a class="{cls}" href="{page.url}">{label or esc(page.full_title)}</a>'


def copy_button(kind, label, cls=""):
    return f'<button type="button" class="copy {cls}" data-copy="{kind}" hidden>{icon("copy")}<span>{label}</span></button>'


def shot(page, small=False):
    path = HERE / "screens" / (page.slug + ".png")
    w, h = struct.unpack(">II", path.read_bytes()[16:24])
    extra = 'loading="lazy" alt=""' if small else f'alt="{esc(page.full_title)} 在 macOS 上的实际窗口"'
    return f'<img src="{screenshot(page.slug)}" width="{w // 2}" height="{h // 2}" {extra}>'


def preview(p):
    from studio import simulator
    switcher = '<span>macOS 原生截图</span>'
    demo = ""
    if p.mode == "script":
        switcher = """<div class="switcher">
          <button type="button" data-preview="native" aria-pressed="true" disabled>原生截图</button>
          <button type="button" data-preview="web" aria-pressed="false" hidden>运行示例</button>
        </div>"""
        demo = f"""<div class="web-demo" hidden>{simulator()}
          <small>Luau 实时运行 · 网页绘制，实际效果请在桌面验证</small></div>"""
    return f"""<div class="preview">
      <div class="preview-tools">{switcher}
        <a class="quiet" href="{screenshot(p.slug)}">{icon("expand")}查看原图</a></div>
      <div class="stage dots">{shot(p)}{demo}</div>
    </div>"""


def sidebar(page, pages):
    def link(p, label, cls="", extra=""):
        current = ' aria-current="page"' if p.path == page.path else ""
        return f'<a href="{p.url}" class="{cls}"{current}>{label}{extra}</a>'

    items = link(pages[""], icon("home") + "文档首页", "nav-root")
    items += link(pages["playground"], icon("play") + "在线试写", "nav-root lab-link")
    items += link(pages["ai"], icon("spark") + "给 AI 的文档", "nav-root ai-link")
    for group in ("guides", "components", "modules", "reference"):
        members = [p for p in pages.values() if p.path.startswith(group + "/")]
        expanded = page.group == group or (group == "guides" and page.path in ("", "ai"))
        count = f'<span class="nav-count">{len(members)}</span>'
        items += f'<details{" open" if expanded else ""}><summary>{icon(ICONS[group])}{GROUPS[group]}{count}{icon("chevron")}</summary>'
        items += '<div class="nav-links">'
        items += link(pages[group], GROUPS[group] + "总览")
        for section, parts in grouped(members).items():
            if len(grouped(members)) > 1:
                items += f'<span class="nav-section">{section}</span>'
            for p in parts:
                label = esc(p.name or p.title)
                subtitle = f"<small>{esc(p.title)}</small>" if p.name else ""
                items += link(p, label, extra=subtitle)
        items += "</div></details>"
    return f"""<aside class="left" id="contents">
    <div class="mobile-head"><strong>文档目录</strong><button type="button" aria-label="关闭目录" data-close>{icon('close')}</button></div>
    <nav aria-label="文档目录">{items}</nav>
    <a class="release-link" href="{RELEASE}">{icon("download")}下载 CLI{icon("out")}</a>
    </aside>"""


def toolbar(p):
    if p.path == "ai":
        size = len(first_read().encode("utf-8"))
        return f"""<div class="toolbar agent-tools">
          {copy_button("prompt", "复制提示词", "download")}
          {copy_button("start", "复制上手文档")}
          <a href="{SKILL}" download>{icon("download")}下载 Skill</a>
        </div>
        <div class="agent-meta"><a href="{START}">llms-quickstart.txt</a>
          <span>{size:,} 字节</span><a href="{p.markdown}" class="md-link">本页 Markdown</a></div>
        <div class="trial-intro">{icon("play")}<a href="{DOCS}playground/?example=tickets">试试 AI 写的票价计算器</a>
          <a href="#两次-ai-试用">查看试用记录 {icon("arrow")}</a></div>"""

    def asset(url, label, css="download"):
        return f'<a href="{url}" class="{css}" download>{icon("download")}{label}</a>'

    if p.path == "components/table":
        primary = ('<!--web-app:orders-->' + asset(download("orders", "script"), "订单脚本")
                   + asset(download(p.slug, p.mode), "Rust 工程", "script-download"))
    elif p.mode == "script":
        primary = (f'<a class="download" href="{DOCS}playground/?example={p.slug}">{icon("play")}在线试写</a>'
                   + asset(download(p.slug, p.mode), "下载脚本", "script-download"))
    elif p.mode:
        primary = asset(download(p.slug, p.mode), "下载工程")
    else:
        primary = ""
    action = copy_button("page", "复制给 AI")
    return f"""<div class="toolbar">{primary}
        {action}
        <a href="{p.markdown}" class="md-link">{icon("file")}Markdown</a>
    </div>"""


def toc(headings):
    if not headings:
        return ""
    links = "".join(f'<a href="#{esc(h["id"])}" class="level-{h["level"]}">{esc(h["title"])}</a>'
                    for h in headings if h["level"] <= 3)
    return f'<nav class="toc" aria-label="本页目录"><strong>本页目录</strong>{links}</nav>'


def header(pages):
    return f"""<header class="top"><div class="top-inner">
    <button class="menu icon-btn" type="button" data-menu aria-label="文档目录" aria-expanded="false" aria-controls="contents" hidden>{icon('menu-list')}</button>
    <div class="brand"><a href="{BASE}"><img width="34" height="30" src="{BASE}assets/mark.svg" alt="">Louvre UI</a>
      <span>/</span><a href="{DOCS}" class="docs-home">文档</a></div>
    <button type="button" id="open-search" aria-label="搜索文档" aria-keyshortcuts="Control+K Meta+K" hidden>{icon("search")}<span>搜索文档、组件或 API</span><kbd>⌘ K</kbd></button>
    <nav class="top-links" aria-label="站点导航">
      {a(pages["playground"], "在线试写", "top-play")}
      {a(pages["components"], "组件", "top-gallery")}
      {a(pages["ai"], icon('spark') + "AI 入口", "ai")}
      <a href="{REPO}" aria-label="GitHub 仓库" class="icon-btn">{icon('github')}</a>
      <button type="button" id="theme" class="icon-btn" aria-label="深色模式" aria-pressed="false" hidden>{icon('moon')}{icon('sun')}</button>
    </nav></div></header>"""


def overlays():
    return f"""<dialog id="menu-panel" aria-label="文档目录"></dialog>
    <dialog id="search" aria-label="搜索文档">
      <div class="search-bar">{icon("search")}<input type="search" autofocus autocomplete="off" aria-label="关键词" placeholder="输入组件、模块或关键词" role="combobox" aria-controls="results" aria-expanded="true" aria-autocomplete="list">
        <button type="button" data-close aria-label="关闭搜索">Esc</button>
      </div>
      <span id="search-status" role="status"></span>
      <div id="results" role="listbox" aria-label="搜索结果"></div>
      <div class="search-footer"><span>↑ ↓ 选择</span><span>↵ 打开</span><span>Esc 关闭</span></div>
    </dialog>
    <dialog id="clipboard" aria-label="复制内容"><div class="fallback"><strong>请手动复制以下内容</strong><button type="button" data-close>关闭</button></div><textarea readonly rows="12" aria-label="待复制文本"></textarea></dialog>
    <div id="toast" role="status"></div>"""


def page_title(p, pages):
    trail = a(pages[""], "文档") + icon("chevron")
    if "/" in p.path:
        trail += a(pages[p.group], GROUPS[p.group]) + icon("chevron") + f"<span>{esc(p.name or p.title)}</span>"
    else:
        trail += f"<span>{GROUPS[p.group]}</span>"
    mode = f'<span class="mode {p.mode}">{KIND[p.mode]}</span>' if p.mode else ""
    if p.path == "components/table":
        mode = '<span class="mode">Luau / Rust</span>'
    title = f'<span lang="en">{esc(p.name)}</span> <small>{esc(p.title)}</small>' if p.name else esc(p.title)
    return f"""<div class="trail">{trail}</div>
    <div class="title"><h1>{title}</h1>{mode}</div>
    <p class="intro">{esc(p.summary)}</p>{toolbar(p)}"""


def footer(pages):
    return f"""<footer>
      <div><strong>Louvre UI</strong><a href="{REPO}/blob/{VERSION}/LICENSE">MITNC-1.0</a></div>
      <div>{a(pages['ai'], "AI 入口")}<a href="{BASE}llms.txt">llms.txt</a><a href="{REPO}">GitHub {icon('out')}</a></div>
    </footer>"""


def file_link(p):
    src = p.markdown.split("/")[-1]
    return f'<a href="{p.markdown}">{icon("file")}{esc(src)}</a>'


def more(p, pages):
    if not p.related:
        return ""
    links = "".join(a(pages[key], esc(pages[key].full_title) + icon("arrow")) for key in p.related)
    return f'<h2 id="继续阅读">继续阅读</h2><div class="related">{links}</div>'


def component_card(p):
    return a(p, f"""<div class="miniature dots">{shot(p, True)}</div>
      <div class="mini-label"><strong>{esc(p.name)}</strong><span>{esc(p.title)}</span>{icon('arrow')}</div>""", "component-card")


def home(pages):
    from studio import editor
    cards = ""
    for key, title, desc in (
        ("guides", "使用指南", "通过 8 个可运行的例子学习框架。"),
        ("components", "组件总览", "查看 24 个组件的效果与源码。"),
        ("modules", "模块与扩展", "查阅模块、参数和权限要求。"),
    ):
        cards += a(pages[key], f"""<div>{icon(ICONS[key])}{icon('arrow')}</div>
            <strong>{title}</strong><span>{desc}</span>""", "door")
    features = "".join(component_card(pages["components/" + name]) for name in ("button", "input", "slider", "canvas", "table", "virtual-list"))
    links = "".join(a(pages[path], esc(pages[path].full_title) + icon("arrow"))
                    for path in ("guides/project", "guides/form", "reference/web", "reference/cli", "reference/packages", "reference/api"))
    return f"""<section class="hero">
        <div class="eyebrow">Documentation <a class="version-link" href="{RELEASE}">{VERSION}</a></div>
        <h1 lang="en">Louvre <em>UI</em> <span lang="zh-CN">文档</span></h1>
        <p>用 Luau 编写界面，<br>发布到桌面和 Web。</p>
        <div class="hero-actions">
          {a(pages["playground"], icon("play") + "在线试写", "primary")}
          {a(pages["guides/first-window"], "快速开始" + icon("arrow"), "secondary")}</div>
        <img width="870" height="580" class="museum" src="{BASE}assets/cour-napoleon-870.webp" alt="" fetchpriority="high">
    </section>
    <section class="ai-band"><div>{icon("spark")}<div><h2>用 AI 写第一个应用</h2>
      <p>复制提示词，再补充你的需求。也可以{a(pages["ai"], "选择文档")}或<a href="{SKILL}" download>下载 Skill</a>。</p></div></div>
      {copy_button("prompt", "复制提示词", "secondary")}</section>
    <section class="featured first-demo"><h2>从一扇窗口开始 {a(pages["playground"], "全部示例" + icon("arrow"))}</h2>{editor(pages, True)}</section>
    <div class="doors">{cards}</div>
    <section class="featured">
      <h2>组件示例 {a(pages["components"], "全部组件" + icon("arrow"))}</h2>
      <div class="mini-grid">{features}</div>
    </section>
    <section class="popular">
      <h2>常用文档 {a(pages["reference"], "参考手册" + icon("arrow"))}</h2>
      <div class="related">{links}</div>
    </section>
    <p class="foot-machine">其他格式
      {file_link(pages[""])}<a href="{BASE}llms-full.txt">llms-full.txt</a><a href="{DOCS}manifest.json">manifest.json</a>
    </p>"""


def category(p, pages):
    members = [doc for doc in pages.values() if doc.path.startswith(p.path + "/")]
    sections = grouped(members)
    html = ""
    if p.path in ("components", "modules"):
        buttons = "".join(f'<button type="button" aria-pressed="false">{esc(name)}</button>' for name in sections)
        html += f"""<div class="filters" hidden>
          <div class="categories" role="group" aria-label="按类别筛选"><button type="button" aria-pressed="true">全部</button>{buttons}</div>
          <label>{icon("search")}<input type="search" placeholder="当前页筛选" aria-label="当前页筛选"></label>
        </div><p class="empty" role="status" hidden>没有匹配的条目，请尝试其他关键词或分类。</p>"""
    for section, entries in sections.items():
        title = f"<h2>{section} <span>{len(entries)}</span></h2>" if len(sections) > 1 else ""
        html += f'<section class="group" data-group="{section}">{title}'
        gallery = p.path == "components"
        html += '<div class="mini-grid">' if gallery else '<div class="entries">'
        for i, entry in enumerate(entries):
            if gallery:
                html += component_card(entry)
                continue
            if p.group == "modules":
                tag = '<span class="mode">' + entry.keywords.split()[0] + "</span>"
            else:
                tag = f'<span class="number">{i + 1:02}</span>'
            html += a(entry, f'{tag}<div><strong>{esc(entry.full_title)}</strong><p>{esc(entry.summary)}</p></div>{icon("arrow")}', "entry")
        html += '</div></section>'
    return html


def picker():
    recipes = "".join(f'<button type="button" data-recipe="{key}" data-docs="{",".join(paths)}" '
                      f'title="{esc(task)}" aria-pressed="false">{esc(name)}</button>'
                      for key, name, task, paths in RECIPES)
    return f"""<section id="picker" hidden>
      <h2>{icon('spark')}按需组合文档</h2>
      <p>选择常见任务，或搜索并勾选需要的页面。内容只在浏览器中组合。</p>
      <div class="recipes" role="group" aria-label="按任务选择文档">{recipes}</div>
      <div class="task-example" hidden><span></span>
        <button type="button" id="copy-task">{icon("copy")}复制任务提示词</button>
      </div>
      <div class="picked" aria-label="已选文档" role="group" hidden></div>
      <div class="pick-controls"><span role="status" id="selection"></span>
        <button type="button" id="clear">清空</button>
        <button type="button" id="share-docs" class="secondary" title="复制所选文档的链接" aria-label="复制所选文档的链接">{icon("link")}</button>
        <button type="button" id="save" class="secondary">{icon('download')}下载</button>
        <button type="button" id="collect" class="primary">{icon("copy")}复制所选</button></div>
      <label class="picker-search">{icon('search')}<input type="search" placeholder="搜索组件、模块或教程" aria-label="筛选文档"></label>
      <div class="options"></div>
    </section>"""
