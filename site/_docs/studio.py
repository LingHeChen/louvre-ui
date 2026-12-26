"""Server-rendered online editor and the same Luau preview on individual topic pages."""
from html import escape as esc
import json

from catalog import DOCS, HERE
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
    return f"""<section class="lab{' compact' if compact else ''}" aria-label="在线 Luau 编辑器">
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
          <div class="pane-tools"><span class="source-name"><i aria-hidden="true"></i>main.luau</span>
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
        <a href="{DOCS}guides/first-window/">打开原生窗口 {icon('arrow')}</a></div>
      <noscript>在线运行需要 JavaScript 和 WebAssembly。可以复制上方脚本，用桌面 CLI 运行。</noscript>
    </section>"""


def playground(pages):
    return f"""<div class="trail">{a(pages[''], '文档')}{icon('chevron')}在线试写</div>
      <div class="studio-title"><h1>在线试写</h1><span class="mode">Luau</span></div>
      <p class="intro">试试预览中的控件，再修改 Luau 代码，点击「运行」查看变化。</p>
      {editor(pages)}
      <div class="lab-help"><h2>从浏览器到桌面</h2>
        <p>下载 .luau 脚本后，用{a(pages['guides/first-window'], '桌面 CLI')}打开原生窗口。网页使用同一套 Louvre UI 的 Luau 模块，支持状态、事件、路由和定时器。字体、布局和绘制与 GPUI 可能有差异。</p>
        <p>在线试写仅支持 32 KiB 内的单个脚本。图片资源、文件、网络、系统服务、Rust 行源和扩展请使用本地项目。分享自定义代码前请移除敏感内容，打开分享链接后需手动运行。</p>
        <a href="{DOCS}lab/licenses.txt">查看运行时许可</a>
      </div>"""
