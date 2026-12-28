"""Publish a small, self-contained first read and a portable skill from the same sources."""
from pathlib import PurePosixPath
from posixpath import relpath
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED
import re

from catalog import BASE, DOCS, HERE, ROOT, STABLE, code
from release import RELEASE, VERSION

CLI = "louvre"
START = BASE + "llms-quickstart.txt"
SKILL = DOCS + "ai/louvre-ui.zip"
EVALUATION = DOCS + "ai/evaluate.txt"
TRIALS = DOCS + "ai/first-drafts.zip"
TICKETS = DOCS + "ai/tickets.luau"
TRIAL_FILES = ("README.md", "evaluate.txt", "quickstart-v0.4.0.txt", "tickets/main.luau", "reader/louvre.toml", "reader/src/main.luau",
               "reader/src/book.luau", "tickets-events.json", "reader-events.json")
# Every preset includes just enough context to write and verify the corresponding app.
RECIPES = [
    ("form", "表单校验", "做一个支持输入、勾选和提交的预约表单。",
     ["guides/form", "components/input", "components/checkbox", "components/button"]),
    ("async", "异步加载", "点击按钮后异步加载内容，等待期间禁用按钮，结束后恢复。",
     ["guides/async", "modules/task", "components/progress"]),
    ("canvas", "图表绘制", "用 Canvas 画一张柱状图，并允许通过滑块改变柱高。",
     ["components/canvas", "components/rect", "components/slider", "guides/state"]),
    ("project", "多文件项目", "将桌面应用拆成入口和子模块，并添加复制结果的功能。",
     ["guides/project", "modules/clipboard", "guides/async"]),
    ("web", "发布 Web 应用", "将一份 Luau 界面打包成静态站点和可离线打开的 HTML。",
     ["reference/web", "modules/web"]),
    ("table", "虚拟表格", "用 Rust 行源显示五万行数据，点击行后显示稳定的业务键。",
     ["components/table", "components/virtual-list", "reference/api"]),
]


def task_url(key):
    return f"{DOCS}ai/tasks/{key}.txt"


def task_context(task, paths, pages):
    sections = [pages[path].export(pages).rstrip() + "\n" for path in paths]
    intro = f"""# Louvre UI {VERSION} · {task}

以下是按任务选取的参考资料。按需调整示例，给出完整文件、依赖和验证步骤。
桌面脚本用 `{CLI} check` 和 `{CLI} inspect` 检查。Web 目标用 `{CLI} check . --web` 并实测浏览器交互。Rust 宿主按示例使用 Cargo。
"""
    return "\n---\n\n".join([intro, *sections])


def essentials():
    """No external lookup required for common single-file apps."""
    example = code("luau", (HERE / "examples/form.luau").read_text(encoding="utf-8"))
    commands = "\n".join(f"{CLI} {cmd}" for cmd in (
        "check main.luau", "inspect main.luau --json", "dev main.luau", "build main.luau"))
    return f"""# Louvre UI {VERSION} · 第一个 Luau 应用

桌面由 GPUI 渲染，Web 用 DOM 和 SVG。{STABLE} [下载 CLI]({RELEASE}) 后完整解压，以下假设命令已在 PATH 中。普通 Luau 应用无需另装 Rust。

## 单文件 main.luau

{example}
## 验证与运行

桌面用 `check` 校验首帧，`inspect --json` 查看节点，`inspect --replay` 回放事件。`dev` 热更新，关窗后用 `build` 打包。
{code("sh", commands)}
Web 用 `louvre dev main.luau --web` 预览。`louvre build main.luau --web` 导出站点，追加 `--single-file` 导出离线 HTML。浏览器无法启动原生扩展。

## 改写时的约定

- 入口返回一个节点，或 `ui.app {{ title, width, height, root }}`。多页面使用 `routes` 和 `initial` 取代 `root`。横排用 `ui.Row`，纵排用 `ui.Column`，子节点按顺序放在属性表中。
- `gap` 表示子项间距。`style` 使用 `padding`、`width`、`height`、`grow = true`、`font_size`、`border_radius` 和 `background = "#2456C8"` 等。尺寸使用逻辑像素。
- `ui.state(initial, key?)` 用 `:get()`、`:set(value)`。表值改用新引用。可写的 `model` 传状态本身。显示属性直接传状态或 `ui.binding(function() return ... end)`，派生计算用 `ui.computed`。绑定和渲染只读。
- `ui.Button` 用 `onClick`，输入框用 `onChange(text)`、`onSubmit(text)`，勾选和开关用布尔状态，滑块用数字状态。事件名区分大小写。显式 `id` 唯一。复用组件时保留 `ui.component {{ key = "...", render = function() ... end }}` 返回值。
- `async` 与 `await` 已注入。`local task = require("task")` 后可在事件中写 `async(function() await(task.sleep(300)) end)`。Luau 没有 `async function` 语法。桌面 HTTP 包需要网络权限。
- 多文件、依赖与权限用 `louvre.toml`。`Image` 需声明资源。`Table` 和 `VirtualList` 用 `ui.rows` 或 Rust 行源。`Slot` 由宿主填充。
"""


def first_read():
    return essentials() + f"""
## 只在需要时继续读取

- [多文件与 louvre.toml]({DOCS}guides/project.md) · [异步]({DOCS}guides/async.md) · [路由]({DOCS}guides/routes.md) · [定时器]({DOCS}modules/timer.md) · [生命周期]({DOCS}guides/lifecycle.md)
- [组件与事件]({DOCS}components.md) · [模块和权限]({DOCS}modules.md) · [CLI]({DOCS}reference/cli.md) · [Web]({DOCS}reference/web.md)
- [结构化 API]({DOCS}manifest.json) · [全部链接]({BASE}llms.txt)
"""


def prompt():
    return f"""请用 Louvre UI {VERSION} 和 Luau 开发应用，按需求选择桌面或 Web 目标。
先读 {START} 。如果需要额外接口，再按其中的链接查阅具体组件或模块。
先做可运行的最小版本。请给出完整文件、依赖、权限和 {CLI} 校验、运行、打包命令。可实际使用 CLI 时报告验证结果，并注明仍需手动验证的交互。
需求："""


def skill():
    return """---
name: louvre-ui
description: Build, update and check desktop and Web apps in Luau with Louvre UI. 用于 Louvre UI 桌面与 Web 界面、组件、工程配置和打包。
---

""" + essentials() + """
## 按任务查阅本地资料

用户有现成工程时，先核对其 CLI 版本、入口和依赖，再按当前工程调整。优先复用已有代码。需要新增权限或 Rust 宿主时说明原因。

- 查具体控件的参数与完整脚本，打开[组件目录](references/components.md)。例如 [Button](references/components/button.md)、[TextArea](references/components/text-area.md) 或 [Table](references/components/table.md)。
- 要处理异步、路由、缓存与清理，按需阅读[异步任务](references/guides/async.md)、[页面导航](references/guides/routes.md)、[定时器](references/modules/timer.md) 或[组件生命周期](references/guides/lifecycle.md)。
- 使用多文件、外部资源或系统服务，查[项目结构](references/guides/project.md)、[模块目录](references/modules.md) 及对应模块的权限与签名。
- 做网站或离线 HTML，读 [Web 打包](references/reference/web.md)和 [web 模块](references/modules/web.md)。用 `louvre check . --web` 检查资源和依赖，再用浏览器实测。
- 管理依赖或打包，查[包管理](references/reference/packages.md)或 [CLI](references/reference/cli.md)。编译原生源码需要 Rust。
- 修改后报告实际执行的校验、运行结果及仍未验证的交互。没有桌面环境时可用无窗口检查。
"""


def skill_archive(path, pages):
    """Point documentation links at local references. Keep the upstream source URLs online."""
    def add(z, name, data):
        info = ZipInfo("louvre-ui/" + name)
        info.external_attr = 0o100644 << 16
        z.writestr(info, data, compress_type=ZIP_DEFLATED, compresslevel=9)

    with ZipFile(path, "w") as z:
        add(z, "SKILL.md", skill())
        add(z, "agents/openai.yaml", (HERE / "openai.yaml").read_bytes())
        add(z, "LICENSE", (ROOT / "LICENSE").read_bytes())
        for p in pages.values():
            if p.group not in ("guides", "components", "modules", "reference"):
                continue
            location = PurePosixPath("references/" + p.path + ".md")

            def local_link(m):
                return "](" + relpath("references/" + m[1], str(location.parent))

            # Keep the archive text-only. The source code is already embedded in each page.
            text = p.export(pages)
            text = re.sub(r"!\[[^\]]*\]\([^)]+\)\n+", "", text)
            text = re.sub(r"\]\(" + re.escape(DOCS) + r"([\w/-]+\.md)(?=[#)])", local_link, text)
            add(z, str(location), text)


def write_assistant_files(stage, pages):
    (stage / "llms-quickstart.txt").write_text(first_read(), encoding="utf-8")
    skill_archive(stage / "docs/ai/louvre-ui.zip", pages)
    (stage / "docs/ai/evaluate.txt").write_bytes((HERE / "trials/evaluate.txt").read_bytes())
    (stage / "docs/ai/tickets.luau").write_bytes((HERE / "trials/tickets/main.luau").read_bytes())
    tasks = stage / "docs/ai/tasks"
    tasks.mkdir()
    for key, _, task, paths in RECIPES:
        (tasks / (key + ".txt")).write_text(task_context(task, paths, pages), encoding="utf-8")
