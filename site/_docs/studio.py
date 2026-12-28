"""Server-rendered online editor and the same Luau preview on individual topic pages."""
from html import escape as esc
import json

from agent import CLI, START
from catalog import DOCS, HERE
from release import VERSION
from widgets import a, icon


def source_for(p):
    return (HERE / "examples" / f"{p.slug}.luau").read_text(encoding="utf-8").rstrip()


def simulator():
    return """<div class="sim" data-state="initial">
      <div class="sim-view">
        <div class="sim-area" hidden>
          <div class="sim-window">
            <div class="sim-bar"><span aria-hidden="true"><i></i><i></i><i></i></span><span class="sim-title"></span></div>
            <div class="sim-body"></div>
          </div>
        </div>
        <p class="sim-warning" role="alert" hidden></p>
      </div>
      <div class="sim-log" hidden></div>
      <div class="sim-info"><span class="sim-status" role="status">准备中</span><span>Luau · WebAssembly</span></div>
    </div>"""


def examples(pages, compact):
    if compact:
        return [pages[k] for k in ("guides/first-window", "guides/form", "guides/async", "components/canvas")]
    return [p for p in pages.values() if p.mode == "script"]


def editor(pages, compact=False):
    items = examples(pages, compact)
    samples = {p.slug: {"title": p.full_title, "path": p.path, "code": source_for(p)} for p in items}
    if not compact:
        samples["tickets"] = {
            "title": "AI 初稿 · 票价计算器", "path": "ai",
            "code": (HERE / "trials/tickets/main.luau").read_text(encoding="utf-8").rstrip(),
        }
    options = "".join(f'<option value="{slug}">{esc(item["title"])}</option>' for slug, item in samples.items())
    data = json.dumps(samples, ensure_ascii=False, separators=(",", ":")).replace("<", "\\u003c")
    first = items[0]
    if compact:
        actions = f'<a class="lab-open" href="{pages["playground"].url}">{icon("expand")}完整试写</a>'
    else:
        actions = f"""<button data-action="save">{icon("download")}下载<span>脚本</span></button>
          <button data-action="share" title="分享链接会包含当前代码">{icon("link")}分享</button>"""
    return f"""<section class="lab{' compact' if compact else ''}" aria-label="在线 Luau 编辑器"
      data-guide="{START}" data-docs="{DOCS}" data-version="{VERSION}" data-cli="{CLI}">
      <script type="application/json" class="samples">{data}</script>
      <div class="lab-bar">
        <label class="lab-select">{icon("code")}
          <select aria-label="选择示例">{options}</select>{icon("chevron")}</label>
        <div class="pane-switch" role="group" aria-label="切换试写视图">
          <button data-pane="source" aria-pressed="false">代码</button>
          <button data-pane="preview" aria-pressed="true">预览</button>
        </div>
        <div class="lab-actions">{actions}<button class="primary run" data-action="run">{icon("play")}运行<kbd>⌘ ↵</kbd></button></div>
      </div>
      <div class="lab-panes">
        <div class="source-pane">
          <div class="pane-tools"><span class="source-name"><i aria-hidden="true"></i><span data-script-name>{first.slug}.luau</span></span>
            <button data-action="reset" title="恢复此示例的原始代码" aria-label="还原代码">{icon("restart")}</button>
            <button data-action="copy" title="复制代码" aria-label="复制编辑器代码">{icon("copy")}</button>
          </div>
          <div class="lab-editor">
            <div class="gutter" aria-hidden="true"></div>
            <div class="editable">
              <div class="colored" aria-hidden="true"></div>
              <textarea class="code-input" aria-label="Luau 源代码" spellcheck="false" autocomplete="off"
                autocapitalize="off" autocorrect="off" wrap="off">{esc(source_for(first))}</textarea>
            </div>
          </div>
        </div>
        <div class="render-pane">
          <div class="pane-tools"><span>网页预览</span>
            <a class="source-ref" href="{first.url}">示例说明 {icon("arrow")}</a>
          </div>
          <div class="runtime dots">{simulator()}</div>
        </div>
      </div>
      <div class="lab-note"><span>在浏览器本地运行 Luau，使用网页绘制界面。</span>
        <div class="lab-next">
          <button data-action="assistant" title="复制当前源码、文档链接和 CLI 命令到剪贴板">{icon('spark')}复制给 AI</button>
          <a href="{DOCS + 'guides/first-window/' if compact else '#desktop'}">{'安装桌面 CLI' if compact else '运行与打包'} {icon('arrow')}</a>
        </div></div>
      <noscript>在线运行需要 JavaScript 和 WebAssembly。可以复制上方脚本，用桌面 CLI 运行。</noscript>
    </section>"""


def playground(pages):
    commands = (("check", "校验脚本", ""), ("run", "打开窗口", ""),
                ("dev", "桌面热更新", ""), ("build", "打包桌面应用", ""),
                ("dev", "Web 预览", " --web"), ("build", "导出站点", " --web"),
                ("build", "导出离线 HTML", " --web --single-file"))
    rows = "".join(
        f'<button class="desktop-command" title="复制命令"><span>{label}</span>'
        f'<code>{CLI} {cmd} <span data-script-name>first-window.luau</span>{flags}</code>{icon("copy")}</button>'
        for cmd, label, flags in commands)
    return f"""<div class="trail">{a(pages[''], '文档')}{icon('chevron')}在线试写</div>
      <div class="studio-title"><h1>在线试写</h1><span class="mode">Luau</span></div>
      <p class="intro">试试预览中的控件，再修改 Luau 代码，点击「运行」查看变化。</p>
      {editor(pages)}
      <div class="lab-help"><h2 id="desktop" tabindex="-1">运行与打包</h2>
        <p>{a(pages['guides/first-window'], '安装桌面 CLI')} 后，点击「下载脚本」。在下载目录打开终端，点击下方命令即可复制。若浏览器改了文件名，请替换命令中的文件名。关闭窗口后再执行下一条命令。</p>
        <div class="desktop-commands">{rows}</div>
        <p>Web 预览会在终端显示本机网址。静态站点输出到 <code>dist/web/</code>，离线文件为 <code>dist/web.html</code>。参见{a(pages['reference/web'], 'Web 打包手册')}。</p>
        <p>点击「复制给 AI」可复制当前代码、文档链接和验证命令。粘贴到助手后，在末尾写下你的需求。网页不会把代码发给模型。</p>
        <p>网页使用同一套 Louvre UI 的 Luau 模块，支持状态、事件、路由和定时器。字体、布局和绘制与 GPUI 可能有差异。</p>
        <p>在线试写仅支持 32 KiB 内的单个脚本。图片资源、文件、网络、系统服务、Rust 行源和扩展请使用本地项目。分享自定义代码前请移除敏感内容，打开分享链接后需手动运行。</p>
        <a href="{DOCS}lab/licenses.txt">查看运行时许可</a>
      </div>"""
