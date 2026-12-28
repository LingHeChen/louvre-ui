"""One content model for readable HTML, standalone Markdown and machine-readable indexes."""
from dataclasses import dataclass
from typing import Tuple
import re

from components import HERE, ROOT, CONTROLS, BY_NAME
from modules import LIBRARIES
from release import RELEASE, REPO, VERSION

BASE = "https://linghechen.github.io/louvre-ui/"
DOCS = BASE + "docs/"
GROUPS = {"guides": "使用指南", "components": "组件", "modules": "模块与扩展", "reference": "参考手册", "ai": "AI 入口"}
KIND = {"script": "单文件", "project": "Luau 项目", "rust": "Rust 宿主"}
STABLE = f"{VERSION} 的主命令是 `louvre`，旧脚本可继续使用 `louvre-ui`。"
EDITION = f"[Louvre UI {VERSION}]({RELEASE}) · 主命令 `louvre` · 兼容入口 `louvre-ui`"


def md_url(path):
    return DOCS + (path or "index") + ".md"


def ref(text, path):
    return f"[{text}]({md_url(path)})"


def code(lang, value):
    return f"\n```{lang}\n{value.rstrip()}\n```\n"


def source(path, lang=None):
    return code(lang or path.suffix[1:], path.read_text(encoding="utf-8"))


def src_url(path):
    relative = path.relative_to(ROOT)
    # The online manual and its samples can be published after the tagged SDK.
    ref = "main" if relative.parts[0] in ("site", "docs") else VERSION
    return f"{REPO}/{'tree' if path.is_dir() else 'blob'}/{ref}/{relative.as_posix()}"


def example_file(slug, mode):
    if mode == "rust":
        return "host.zip"
    return slug + (".zip" if mode == "project" else ".luau")


def download(slug, mode):
    return DOCS + "examples/" + example_file(slug, mode)


def screenshot(slug):
    return DOCS + f"screens/{slug}.png"


@dataclass(frozen=True)
class Page:
    path: str
    title: str
    summary: str
    body: str
    name: str = ""
    section: str = ""
    keywords: str = ""
    mode: str = ""
    related: Tuple[str, ...] = ()

    @property
    def group(self):
        return self.path.split("/")[0]

    @property
    def slug(self):
        return self.path.split("/")[-1]

    @property
    def url(self):
        return DOCS + (self.path + "/" if self.path else "")

    @property
    def markdown(self):
        return md_url(self.path)

    @property
    def full_title(self):
        return " ".join(filter(None, (self.name, self.title)))

    def export(self, pages):
        text = f"# Louvre UI · {self.full_title}\n\n{self.summary}\n\n[网页]({self.url}) · [文档索引]({BASE}llms.txt)\n\n"
        if self.path == "components/table":
            text += "本页包含桌面和 Web 通用的 Luau 分页脚本，以及 Rust 宿主示例。\n\n"
        elif self.mode:
            text += f"示例类型：{KIND[self.mode]}。"
            if self.mode == "rust":
                text += "需要 Rust 宿主与桌面环境。"
            else:
                text += STABLE
            text += "\n\n"
        text += self.body.strip() + "\n"
        if self.related:
            text += "\n## 继续阅读\n\n" + listing([pages[key] for key in self.related])
        return text


def listing(entries):
    return "".join(f"- {ref(p.full_title, p.path)} — {p.summary}\n" for p in entries)


def sample(slug, title, mode, file, expectation=""):
    label = "下载完整工程" if mode != "script" else "下载 Luau 脚本"
    filename = example_file(slug, mode)
    src = f"""## 原生效果

![{title} 在 macOS 上的窗口]({screenshot(slug)})

{expectation}

## 完整示例

[{label} · {filename}]({download(slug, mode)}) · [仓库源码]({src_url(file if mode == 'script' else file.parents[1])})

"""
    if mode == "rust":
        src += f"""需要 Rust 宿主，单独执行下面的 Luau 脚本无法得到完整效果。三个示例共用一个 Cargo 工程。工程锁定了 [Louvre UI {VERSION}]({REPO}/tree/{VERSION})。

### src/{slug}.luau
{source(file)}
### src/bin/{slug}.rs
{source(HERE / 'host/src/bin' / (slug + '.rs'), 'rust')}
### Cargo.toml
{source(HERE / 'host/Cargo.toml')}
## 运行与测试

安装 Rust stable 和本机桌面编译依赖。解压后进入 `host` 目录。第一条命令打开原生窗口，第二条在无窗口模式测试行事件与插槽。
{code('sh', f'cargo run --locked --bin {slug}' + chr(10) + 'cargo test --locked --no-default-features')}
详见{ref('开发手册', 'reference/development')}和{ref('Rust 宿主 API', 'reference/api')}。
"""
        return src
    if mode == "project":
        for name in (["louvre.toml", "src/main.luau", "src/exhibit.luau"] if slug == "project" else ["louvre.toml", "src/main.luau", "mark.svg"]):
            src += f"### {name}\n" + source(HERE / slug / name) + "\n"
        setup = f"解压后进入 `{slug}` 目录，确认当前目录包含 `louvre.toml`。"
        target = "."
    else:
        src += source(file) + "\n"
        setup = f"保存为 `{filename}`，在脚本所在目录运行。"
        target = filename
    commands = "\n".join([f"louvre {cmd} {target}" for cmd in ("check", "run", "dev", "build")])
    src += f"""## 运行与打包

{setup}下列命令假设已将[桌面 CLI]({RELEASE}) 所在目录加入 PATH。按需逐条执行。
{code("sh", commands)}
`check` 校验初始界面。`run` 打开窗口。`dev` 监听文件变化并热更新。退出桌面窗口后再用 `build` 为本机平台打包。详见{ref("安装与启动", "guides/first-window")}和{ref("命令行手册", "reference/cli")}。
"""
    return src


def component(c):
    text = sample(c.slug, c.name + " " + c.label, c.kind, c.code, c.advice)
    if c.slug == "table":
        script = HERE / "examples/orders.luau"
        text = f"""## 纯 Luau 分页表格

[下载 orders.luau]({download("orders", "script")}) · [查看源码]({src_url(script)})

只需[预编译 CLI]({RELEASE}) 即可生成模拟订单并在桌面或浏览器里翻页。每页 1,000 笔，共 50 页。选中一行后，标题旁会显示订单号。按下一页，选择会清空。在浏览器里聚焦表格，按 `Home` 和 `End` 可跳到当前页首尾。最后一页的末行是 `LV-50000`。
{code("sh", "louvre dev orders.luau --web" + chr(10) + "louvre build orders.luau --web --single-file -o orders.html" + chr(10) + "louvre run orders.luau")}
逐条运行，关闭预览后再执行下一条。`ui.computed` 仅在页码变化时生成新行源。选行和窗口伸缩都复用这一页。`row.index` 从 1 开始，`row.key` 跨页标识订单。替换行源时应清空选择，或用稳定键重新查找当前行号。

`ui.rows` 一页最多 1,024 行和 2 MiB。下方的 Rust 示例提供 50,000 行的连续滚动，适合已有原生数据源的桌面应用。

""" + text
        text += "\n## 分页脚本全文\n\n" + source(script)
    props = c.props()
    text += "\n## 属性与事件\n\n"
    if props:
        text += "| 名称 | 类型 | 必填 | 说明 |\n| --- | --- | --- | --- |\n"
        for prop in props:
            kind = prop["type"].replace("|", r"\|")
            description = prop["description"].replace("|", r"\|")
            text += f"| `{prop['name']}` | `{kind}` | {'是' if prop['required'] else '否'} | {description} |\n"
        text += f"""
`Prop<T>` 可以直接传 T 类型的值、对应状态、计算值或 `ui.binding(fn)`。`State<T>` 需要可写状态。详细类型见{ref("ui 声明", "modules/ui")}，间距、主题和动画见{ref("控件与原生交互", "reference/controls")}。
"""
    else:
        text += f"调用 `ui.{c.name}()`，不需要属性表。\n"
    related = tuple(BY_NAME[key].path for key in c.related.split())
    return Page(c.path, c.label, c.summary, text, c.name, c.section,
                "ui." + c.name + " " + " ".join(p["name"] for p in props), c.kind, related)


def library(lib):
    body = f"> {EDITION}\n\n"
    if lib.install:
        body += f"""## 安装

进入包含 `louvre.toml` 的项目目录执行。安装后通过 {ref("包管理", "reference/packages")}了解依赖锁定、平台和离线缓存。
{code('sh', lib.install)}
"""
    if lib.name == "env":
        body += """## 配置环境变量

将以下内容合并到项目的 `louvre.toml`。`public` 中的值可随应用分发，只填写公开信息。`allow` 列出可以读取的系统变量，敏感凭据不要写入配置或源码。
""" + code("toml", '[env]\npublic = ["GREETING"]\nallow = ["APP_TOKEN"]\n\n[env.defaults]\nGREETING = "你好"') + "\n"
    if lib.permission:
        body += f"""## 所需权限

把实际需要的条目合并到项目 `louvre.toml` 已有的 `[permissions]` 中。按应用需要缩小授权范围。
{code("toml", "[permissions]" + chr(10) + lib.permission)}
"""
    if lib.name == "globals":
        note = "`async` 和 `await` 由运行时注入。使用 `async(function() ... end)`，Luau 不支持 `async function()`。"
    elif lib.name == "web":
        note = f"将下面的代码保存为 `view.luau`，使用 `louvre dev view.luau --web`。需要桌面支持时请拆分入口，参见{ref('Web 打包手册', 'reference/web')}。"
    elif lib.name == "host":
        note = "示例中的宿主能力由应用注册。请先在 Rust 端实现相应名称。"
    else:
        note = "以下是调用片段。放入应用入口、事件回调或对应的宿主环境中使用。"
    path = ROOT / (lib.source or f"crates/cli/sdk/{lib.name}.luau")
    adapter = lib.source.endswith("/index.luau")
    body += f"""## 调用示例

{note}
{code("luau", lib.snippet)}
## {'包入口实现' if adapter else '接口声明'}

[查看源码]({src_url(path)})。{'以下是包提供的 Luau 适配层。' if adapter else '以下内容来自 SDK 类型文件，仅用于查阅参数和返回值。运行时直接导入模块即可。' }
{code("luau", lib.definition)}
"""
    name = "async / await" if lib.name == "globals" else lib.name
    related = {"ui": ("components", "reference/api"), "globals": ("guides/async", "modules/task"),
               "host": ("reference/api", "reference/modules"), "state": ("guides/state", "guides/lifecycle"),
               "router": ("guides/routes", "reference/api"), "web": ("reference/web", "guides/project")}
    more = ("reference/standard-library", "reference/packages" if lib.install else "reference/api")
    return Page(lib.path, lib.label, lib.summary, body, name, lib.section, lib.group + " " + lib.name,
                related=related.get(lib.name, more))


REFERENCES = {
    "CLI": ("命令行 CLI", "下载、热更新、运行脚本、自定义命令与跨平台打包。"),
    "WEB": ("发布 Web 应用", "从 Luau 脚本或项目导出静态站点、离线 HTML，了解浏览器 API 和平台限制。"),
    "API": ("框架与宿主 API", "组件、任务、路由、事务与 Rust 宿主的核心约定。"),
    "CONTROLS": ("控件与原生交互", "样式字段、主题令牌、动画、键盘、输入法与无障碍。"),
    "STANDARD-LIBRARY": ("标准库与权限", "导入内置模块、开通权限、读取文件、发起网络请求。"),
    "PACKAGES": ("包管理与原生扩展", "项目依赖、GitHub 安装、锁文件、原生扩展与按需启用。"),
    "OPTIMIZATION": ("按需打包与包体分析", "查看产物组成，分析保留原因，定制运行时。"),
    "DEVELOPMENT": ("开发环境与调试", "类型提示、热更新、源码编译与测试。"),
    "MODULES": ("模块生命周期", "在独立运行时装载、替换或移除界面模块。"),
    "PLUGINS": ("本地插件", "开发、登记、授权和卸载本地插件。"),
}


def reference(key):
    path = ROOT / "docs" / (key + ".md")
    title, summary = REFERENCES[key]
    source_text = path.read_text(encoding="utf-8").split("\n", 1)[1].strip()

    def replace(link):
        target, _, anchor = link[1].partition("#")
        suffix = "#" + anchor if anchor else ""
        if target.endswith(".md") and target[:-3] in REFERENCES:
            target = md_url("reference/" + target[:-3].lower())
        elif target.startswith("../"):
            resource = (path.parent / target).resolve()
            if not resource.exists():
                raise ValueError(f"Broken source link in {path}: {target}")
            target = src_url(resource)
        return f"]({target}{suffix})"

    body = re.sub(r"\]\(([^)\s]+)\)", replace, source_text)
    body = f"> {EDITION} [查看仓库原文]({src_url(path)})\n\n" + body + "\n"
    return Page("reference/" + key.lower(), title, summary, body, section="参考手册",
                keywords=key + (" 打包 下载 命令行 CLI check dev build inspect" if key == "CLI" else ""), related=("guides/first-window", "modules", "components"))
