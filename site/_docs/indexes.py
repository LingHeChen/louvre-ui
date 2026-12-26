"""Overview pages and plain-text entry points for assistants with different context limits."""
from collections import defaultdict

from catalog import (BASE, DOCS, REPO, STABLE, GROUPS, KIND, Page, ref, listing,
                     code, component, CONTROLS, library, LIBRARIES, reference, REFERENCES)
from guides import GUIDES
from release import RELEASE, VERSION

RULES = f"""{STABLE} 支持 GitHub 直装、`sync`、`analyze` 和 `--optimize`。使用预编译包和默认模式打包无需 Rust。编译原生扩展源码或定制运行时需要 Rust。

- 使用正式版时，按手册中的版本标注选择 API。`inspect --replay` 和 `ui.rows` 目前仅在 main 开发版提供。
- 单文件入口从 `local ui = require("ui")` 开始，返回控件、组件或 `ui.app`。相对导入、自定义脚本、外部资源或需要权限的依赖请使用 `louvre.toml` 项目。
- 使用 `ui.state` 保存可写状态。需要自动更新的属性直接传状态或 `ui.binding`。`render` 和绑定函数必须只读。保留 `ui.component {{ key, render }}` 返回的对象以便复用。
- `async` 和 `await` 是全局函数。写 `async(function() ... end)`，其他模块用 `require`。项目依赖要先安装，权限按需声明。
- 已注册的 Rust 行源提供 `Table` 与 `VirtualList` 的 `source`。示例的 `Slot` 内容由宿主挂载。不能把 Luau 数组当作行源。`Image` 示例包含声明过的 SVG 资源。
- 先阅读具体组件的属性表和示例，再写代码。请给出文件名、依赖、权限，以及 `louvre check`、`run`、`dev` 和 `build` 的适用命令。不要声称已执行没有实际运行的检查。"""

PROMPT = f"""请用 Louvre UI 和 Luau 实现下面的桌面应用。先读取 {BASE}llms.txt ，再按需读取相关组件、教程和模块的 .md 原文。
请以 Louvre UI {VERSION} 为默认版本，使用 louvre 命令。涉及 Rust 源码编译或 Rust 宿主时先说明。优先给出可运行的最小示例，列明文件路径、依赖与所需权限，最后给出校验、运行和打包命令。
我的需求是"""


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


def ai_text():
    return f"""## 选择读取方式

| 内容 | 适用场景 |
| --- | --- |
| [llms.txt]({BASE}llms.txt) | 文档目录。先读取它，再按链接获取需要的 Markdown。 |
| [llms-components.txt]({BASE}llms-components.txt) | 24 个组件的代码、属性、事件和运行条件。 |
| [llms-full.txt]({BASE}llms-full.txt) | 全站正文和示例。适合离线检索或长上下文。 |
| [manifest.json]({DOCS}manifest.json) | 结构化页面、属性、模块声明、代码和资源地址。 |

每页均可直接访问 Markdown。把网页地址结尾的 `/` 替换为 `.md`，例如 {ref("Button 按钮", "components/button")}。首页是 {ref("index.md", "")}。这些地址无需登录或运行 JavaScript。不会联网的助手可以直接接收复制的 Markdown 或上传的文本文件。

## 给助手的提示词

复制下面的内容，在最后补充你要实现的界面和交互。
{code("text", PROMPT)}
## 生成代码前先确认

{RULES}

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
        Page("reference", "参考手册", "从仓库同步的完整技术文档，包含 CLI、运行时、包管理和 Rust 集成。", listing(refs)),
        Page("ai", "给 AI 的文档", "复制所需的文档，或让编程助手直接读取 Markdown、纯文本和 JSON。", ai_text(),
             keywords="大模型 AI LLM llms.txt Markdown JSON 编程助手 agent 智能体 上下文 索引"),
    ]
    home = Page("", "Louvre UI 文档", "用 Luau 编写桌面界面，由 Rust 和 GPUI 渲染。", f"""## 开始使用

[下载 {VERSION} 桌面 CLI]({RELEASE})，使用 `louvre` 运行、热更新和打包 Luau 示例，无需安装 Rust。请先阅读{ref("第一个窗口", "guides/first-window")}。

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

> 用 Luau 编写桌面应用，Rust 宿主使用 GPUI 渲染。按任务选择下方的 Markdown 链接。所有示例均带文件名，完整示例附原生截图与下载地址。模块页是调用片段和接口声明。

{RULES}

## 入口

- {ref("首页", "")}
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
