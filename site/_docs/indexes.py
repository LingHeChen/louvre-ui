"""Overview pages and plain-text entry points for assistants with different context limits."""
from collections import defaultdict

from catalog import (BASE, DOCS, REPO, STABLE, GROUPS, KIND, Page, ref, listing,
                     code, component, CONTROLS, library, LIBRARIES, reference, REFERENCES)
from guides import GUIDES
from release import RELEASE, VERSION
from agent import START, SKILL, EVALUATION, TRIALS, TICKETS, RECIPES, prompt, task_url

RULES = f"""{STABLE} 支持 GitHub 直装、`sync`、`analyze` 和 `--optimize`。使用预编译包和默认模式打包无需 Rust。编译原生扩展源码或定制运行时需要 Rust。

- 桌面用 `inspect --replay` 回放事件。Web 用 `louvre check . --web` 和浏览器验证，`build . --web` 导出站点，加 `--single-file` 导出离线 HTML。
- 单文件入口从 `local ui = require("ui")` 开始，返回控件、组件或 `ui.app`。相对导入、自定义脚本、外部资源或需要权限的依赖请使用 `louvre.toml` 项目。
- 使用 `ui.state` 保存可写状态。需要自动更新的属性直接传状态或 `ui.binding`。`render` 和绑定函数必须只读。保留 `ui.component {{ key, render }}` 返回的对象以便复用。
- `async` 和 `await` 是全局函数。写 `async(function() ... end)`，其他模块用 `require`。项目依赖要先安装，权限按需声明。
- `Table` 与 `VirtualList` 可用 `ui.rows`，宿主示例用 Rust 行源。示例的 `Slot` 内容由宿主挂载。不能把 Luau 数组当作行源。`Image` 示例包含声明过的 SVG 资源。
- 先阅读具体组件的属性表和示例，再写代码。请给出文件名、依赖、权限，以及 `louvre check`、`run`、`dev` 和 `build` 的适用命令。不要声称已执行没有实际运行的检查。"""

PROMPT = prompt()


def grouped(pages):
    groups = defaultdict(list)
    for p in pages:
        groups[p.section].append(p)
    return groups


def index_body(entries):
    result = ""
    for name, members in grouped(entries).items():
        result += f"## {name}\n\n" + listing(members) + "\n"
    return result


def task_links():
    return " · ".join(f"[{name}]({task_url(key)})" for key, name, _, _ in RECIPES)


def ai_text():
    return f"""## 选择读取方式

| 内容 | 适用场景 |
| --- | --- |
| [快速上手 · llms-quickstart.txt]({START}) | 一份可运行的表单、状态与事件约定、CLI 和按需查询入口。 |
| [下载 Louvre UI Skill]({SKILL}) | 解压后将 louvre-ui 文件夹导入支持 Agent Skills 的助手，按需要读取本地参考资料。 |
| [llms.txt]({BASE}llms.txt) | 文档目录。先读取它，再按链接获取需要的 Markdown。 |
| [llms-components.txt]({BASE}llms-components.txt) | 24 个组件的代码、属性、事件和运行条件。 |
| [llms-full.txt]({BASE}llms-full.txt) | 全站正文和示例。适合离线检索或长上下文。 |
| [manifest.json]({DOCS}manifest.json) | 结构化页面、属性、模块声明、代码和资源地址。 |

也可直接读取一项任务所需的资料，每个链接均为独立的纯文本文件。

{task_links()}

每页均可直接访问 Markdown。把网页地址结尾的 `/` 替换为 `.md`，例如 {ref("Button 按钮", "components/button")}。首页是 {ref("index.md", "")}。这些地址无需登录或运行 JavaScript。不会联网的助手可以直接接收复制的 Markdown 或上传的文本文件。

## 给助手的提示词

复制下面的内容，在最后补充你要实现的界面和交互。
{code("text", PROMPT)}
## 生成代码前先确认

{RULES}

## 两次 AI 试用

[在线运行票价计算器]({DOCS}playground/?example=tickets) · [直接读取 Luau 初稿]({TICKETS}) · [下载两份初稿和复查步骤]({TRIALS})

同一位编程助手在离线环境中依次完成了两个任务，未读取框架仓库。两份初稿均在 macOS 上通过了 v0.4.0 的 `check`、`inspect` 和 `build`。随后在开发环境中回放了交互。每次发布文档时，工作流还会运行[无窗口回归测试]({REPO}/blob/main/site/_docs/host/tests/ai_trials.rs)。

| 任务 | 查阅的资料 | 回放结果 |
| --- | --- | --- |
| 票价计算器 | 当时的上手文档，3,728 字节 | 12 步通过。加减票数、勾选导览，检查总价和按钮状态。 |
| 自动翻页阅读器 | 接着使用本地 Skill，按需查阅 8 篇参考 | 13 步通过。翻页、暂停、卸载与重开，检查页码及按钮状态。 |

从开始做题到首次打包完成，助手记录的用时分别约为 25 秒和 36 秒。CLI 已预装，第二项沿用第一项的对话，时间不含后续交互验证。两次试用无法代表其他模型或任务的表现。

## 测试你自己的编程助手

[打开试题和记录表]({EVALUATION})。在空目录里先给助手上手文档和一道题，保存初稿后再检查。记录它补读的资料、首次打包耗时和修改次数。最后按清单操作应用，单独记录交互是否符合要求。

[初稿压缩包]({TRIALS})附有第一项使用的 v0.4.0 上手文档。比较不同版本时，请保持模型、CLI 和工具权限一致。

## 示例任务

做一个预约表单，可以先读{ref("表单与输入", "guides/form")}、{ref("Input", "components/input")}、{ref("Checkbox", "components/checkbox")} 和 {ref("Button", "components/button")}。如果还需要把结果写入剪贴板，补读{ref("项目结构", "guides/project")}和{ref("clipboard 的授权与调用", "modules/clipboard")}。
"""


def make_pages():
    controls = [component(c) for c in CONTROLS]
    libs = [library(lib) for lib in LIBRARIES]
    refs = [reference(key) for key in REFERENCES]
    pages = [
        Page("guides", GROUPS["guides"], "八个完整的桌面示例，逐步学会 Luau 界面开发。", listing(GUIDES)),
        Page("components", "组件总览", "浏览 24 个组件的原生截图、完整代码、属性类型和事件。",
             "20 个单文件示例、1 个资源项目、3 个 Rust 宿主示例。每个示例都附有 macOS 实际窗口截图。\n\n" + index_body(controls),
             keywords="控件 组件库 组件示例 UI controls gallery"),
        Page("modules", "模块与扩展", "查阅内置模块、全局异步函数和可选依赖的用法与接口声明。",
             "先确认模块能否直接导入。可选包须在项目中安装，宿主授权以实际配置为准。\n\n" + index_body(libs),
             keywords="packages 扩展 函数 权限 模块 标准库 sdk"),
        Page("reference", "参考手册", "从仓库同步的完整技术文档，包含 CLI、Web 发布、运行时、包管理和 Rust 集成。", listing(refs)),
        Page("ai", "给 AI 的文档", "把提示词发给能联网的助手，在末尾写下需求。离线时可直接粘贴上手文档，或导入 Skill。", ai_text(),
             keywords="大模型 AI LLM llms.txt llms-quickstart Skill Markdown JSON 编程助手 agent 智能体 上下文 索引"),
    ]
    pages.append(Page("playground", "在线试写", "直接编辑和运行 Luau，体验状态、控件、路由和异步任务。",
        f"在[在线试写]({DOCS}playground/)选择下方示例。网页使用 WebAssembly 运行 Luau 并通过 DOM 显示界面。在线试写在受限环境中运行。正式发布时请用 CLI 在目标平台验证。\n\n"
        "点击「复制给 AI」会将当前脚本、文档链接和验证命令复制到剪贴板。粘贴后再写出具体需求。下载脚本后，在下载目录按文件名运行对应命令。"
        f"例如下载票价计算器后，执行 `louvre check tickets.luau`，再用 `louvre run tickets.luau` 打开窗口。如果需要离线网页，执行 `louvre build tickets.luau --web --single-file`。详见{ref('命令行手册', 'reference/cli')}和{ref('发布 Web 应用', 'reference/web')}。\n\n"
        + listing([p for p in GUIDES + controls if p.mode == "script"])
        + f"\n- [AI 初稿 · 票价计算器]({TICKETS}) · [在线运行]({DOCS}playground/?example=tickets)\n",
        keywords="playground 在线运行 试用 编辑器 预览 体验 代码 执行 演示 示例"))
    home = Page("", "Louvre UI 文档", "用 Luau 编写原生桌面应用、静态网站和离线 HTML。", f"""## 开始使用

[下载 {VERSION} 桌面 CLI]({RELEASE})，使用 `louvre` 运行、预览和打包 Luau 示例，无需安装 Rust。从{ref("第一个窗口", "guides/first-window")}开始，也可以直接{ref("发布 Web 应用", "reference/web")}。

[浏览用 Louvre UI 编写的 Prisme 组件图录](https://linghechen.github.io/louvre-prisme/) · [查看图录的 Luau 源码](https://github.com/LingHeChen/louvre-prisme/tree/main/examples/prisme/src/web)

{listing(pages)}
## 从一个示例开始

{listing(GUIDES)}
## 常用组件

{listing([p for p in controls if p.name in ('Button', 'Input', 'Column', 'Canvas', 'Table')])}
## 运行约定

{RULES}

[GitHub 仓库]({REPO}) · [许可证 MITNC-1.0]({REPO}/blob/{VERSION}/LICENSE)
""", keywords="文档 docs 首页")
    entries = [home] + pages + GUIDES + controls + libs + refs
    result = {p.path: p for p in entries}
    if len(result) != len(entries):
        raise ValueError("Duplicate documentation URL")
    return result


def llms(pages):
    text = f"""# Louvre UI

> 用 Luau 构建桌面和 Web 应用。写第一个程序请先读[最小上手文档]({START})。需要特定控件或模块时再读取下方 Markdown。可[下载离线 Skill]({SKILL})。

{RULES}

## 按任务阅读

{task_links()}

## 入口

- {ref("首页", "")}
- {ref("在线试写", "playground")}
- {ref("给 AI 的使用说明", "ai")}
- [全部组件原文]({BASE}llms-components.txt)
- [完整站点原文]({BASE}llms-full.txt)
- [JSON 清单和组件属性]({DOCS}manifest.json)
- [项目仓库]({REPO})

"""
    for group in ("guides", "components", "modules", "reference"):
        text += f"## {GROUPS[group]}\n\n"
        for page in pages.values():
            if page.path.startswith(group + "/"):
                mode = KIND[page.mode] + " · " if page.mode else ""
                text += f"- {ref(page.full_title, page.path)} — {mode}{page.summary}\n"
        text += "\n"
    return text


def collection(pages, group=None):
    texts = [p.export(pages) for p in pages.values() if not group or p.path.startswith(group + "/")]
    label = "组件示例" if group else "完整文档"
    return f"# Louvre UI · {label}\n\n{RULES}\n\n" + "\n---\n\n".join(texts)
