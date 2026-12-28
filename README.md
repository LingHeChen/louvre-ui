# Louvre UI

用 Luau 写原生桌面应用和 Web 应用。桌面端由 GPUI 绘制，浏览器端在 Web Worker 中运行 Luau，用 DOM 和 SVG 呈现同一套组件。预编译 CLI 自带两套运行环境，默认打包无需安装 Rust、Node.js 或 Luau 解释器。需要接入本地引擎时，可以在 Rust 宿主中注册数据、系统能力和后台任务。

[项目主页](https://linghechen.github.io/louvre-ui/) · [交互示例](https://linghechen.github.io/louvre-ui/#examples) · [文档站](https://linghechen.github.io/louvre-ui/docs/) · [在线试写](https://linghechen.github.io/louvre-ui/docs/playground/) · [组件示例](https://linghechen.github.io/louvre-ui/docs/components/) · [给 AI 的文档](https://linghechen.github.io/louvre-ui/docs/ai/) · [下载 v0.6.0](https://github.com/LingHeChen/louvre-ui/releases/tag/v0.6.0) · [CLI 手册](docs/CLI.md) · [按需打包与包体分析](docs/OPTIMIZATION.md) · [标准库与权限](docs/STANDARD-LIBRARY.md) · [包管理和原生扩展](docs/PACKAGES.md) · [控件与事件](docs/API.md) · [MITNC-1.0](LICENSE)

## 先在浏览器里试试

打开[预约表单](https://linghechen.github.io/louvre-ui/docs/playground/?example=form)，输入姓名并勾选须知，看看提交按钮何时变为可用。把按钮文案改成自己喜欢的文字，点击「运行」即可查看变化。网页在本机用 WebAssembly 执行 Luau，通过网页控件显示结果。要看 GPUI 的原生效果，可以下载脚本，用 CLI 打开。

## 打包 Web 应用

解压 [v0.6.0 CLI](docs/CLI.md#下载与启动) 后，打开终端进入解压目录。以下命令都可独立运行。

```sh
./louvre build examples/hello.luau --web --single-file -o hello.html
./louvre dev examples/web --web
./louvre build examples/web --web -o dist/web
```

双击 `hello.html` 即可离线运行。开发时打开终端打印的本机地址，保存代码后浏览器自动重载。发布时将 `dist/web` 的全部内容部署到静态站点。[Web 手册](docs/WEB.md) · [Pigment 源码](examples/web/src/palette.luau) · [Prisme 组件图录](https://linghechen.github.io/louvre-prisme/) · [图录的 Luau 源码](https://github.com/LingHeChen/louvre-prisme/tree/main/examples/prisme/src/web)

## 在编程助手中使用

把下面这段发给能联网的助手，换掉最后一句就能用于自己的项目。

> 先读 https://linghechen.github.io/louvre-ui/llms-quickstart.txt ，用 Louvre UI 和 Luau 给出完整脚本、运行命令和验证步骤。做一个票价计算器，每张票 15 元，至少买一张，勾选导览每单加 6 元。

- 离线时可[下载 Skill](https://linghechen.github.io/louvre-ui/docs/ai/louvre-ui.zip)，解压并把 `louvre-ui` 文件夹导入支持 Agent Skills 的助手。也可以[按任务选文档并复制](https://linghechen.github.io/louvre-ui/docs/ai/)。
- [llms.txt](https://linghechen.github.io/louvre-ui/llms.txt) 按主题列出 Markdown，[Button 示例](https://linghechen.github.io/louvre-ui/docs/components/button.md) 提供完整脚本、属性和事件。批量检索可使用 [JSON 清单](https://linghechen.github.io/louvre-ui/docs/manifest.json)、[组件合集](https://linghechen.github.io/louvre-ui/llms-components.txt)或[全文](https://linghechen.github.io/louvre-ui/llms-full.txt)。
- [直接试用 AI 生成的计算器](https://linghechen.github.io/louvre-ui/docs/playground/?example=tickets)。[两份 AI 初稿与复查步骤](https://linghechen.github.io/louvre-ui/docs/ai/first-drafts.zip) 涵盖单文件计算器和多文件阅读器。对应的[运行时测试](site/_docs/host/tests/ai_trials.rs)会检查金额、翻页和组件卸载。

## 两分钟打开一个窗口

按[平台和架构](docs/CLI.md#下载与启动)下载并完整解压 v0.6.0。主命令是 `louvre`，兼容入口 `louvre-ui` 需要和它放在同一目录。macOS 和 Linux 在解压目录运行以下命令，Windows PowerShell 把 `./louvre` 换成 `.\louvre.exe`。

从 v0.4.0 升级时，已有脚本里的 `louvre-ui install` 仍然有效。新版提供 GitHub 依赖、`sync`、`lock`、`tree` 和按需打包。旧项目迁移前请先阅读[锁文件格式](docs/PACKAGES.md#锁文件格式)。

```sh
./louvre --version
./louvre help stdlib
./louvre dev examples/hello.luau
```

点击几次按钮，修改 [hello.luau](examples/hello.luau) 的按钮文案并保存。计数会保留。保存的代码有错时，窗口继续显示上一个有效界面和错误提示。修复后自动恢复。用 ⌘/Ctrl + Shift + I 打开原生检查器。

关闭窗口后，试试打包独立应用。

```sh
./louvre build examples/hello.luau
```

成品在 `examples/dist/`。macOS 生成 `hello.app`，Windows 生成 `hello.exe`，Linux 生成 `hello`。程序包含当前平台的运行时与 Luau 字节码，可以单独移动和启动。详细平台要求、签名状态和 DMG 命令见[打包说明](docs/CLI.md#打包与分发)。

## 查看包体和精简应用

默认打包从程序入口追踪 Luau 依赖，裁剪未使用的模块、可安全删除的函数及原生扩展。用[票据核对](examples/optimizer)试一下。这个项目声明 5 个依赖，只需要 SQLite 和正则就能完成核对。

```sh
./louvre sync examples/optimizer --locked --offline
./louvre analyze examples/optimizer
./louvre build examples/optimizer --name Receipts-Fast
# 已安装 Rust 和本机桌面开发工具时可进一步精简
./louvre build examples/optimizer --optimize=size --name Receipts-Small
./louvre build examples/optimizer --optimize=speed --in-process sqlite --in-process regex --name Receipts-Inline
```

普通构建从 12 个预编译模板中选择。只用基础控件时，纯界面、仅正则、仅 SQLite 和两者同时使用都可以直接交付，无需 Rust。`size` 优先缩小体积，`speed` 优先执行效率，两者都需要本机 Rust 工具链。默认原生扩展按需启动独立进程，`--in-process` 只允许内置 SQLite 和正则。

用 `louvre analyze --json` 检查依赖来源、保留的控件、完整保留原因和缓存命中数，`--optimize=none` 可生成全量对照。用 `louvre cache stats` 查看缓存。动态导入、插件、扩展和实测方法见[按需打包与包体分析](docs/OPTIMIZATION.md)。

## 体验异步任务、桌面窗口和 HTTP

```sh
./louvre dev examples/async.luau
./louvre dev examples/desktop
./louvre sync examples/network --locked --offline
./louvre dev examples/network
```

每次关闭窗口后再运行下一条命令。[并行加载](examples/async.luau) 演示全局 `async` 和 `await` 以及 `task.all`。[纸笺](examples/desktop) 支持文件选择、草稿、右键菜单和跨窗口预览。[网络示例](examples/network) 可在运行时发起和取消 HTTPS 请求。

在自己的项目中，`require("env")`、`require("state")`、`require("fs")` 等 31 个模块可以直接使用，另有 10 个库按需添加。例如 `louvre add http --native --offline` 后在 `[permissions].network` 声明目标。独立应用默认按入口可达的依赖选择运行时。详见[标准库手册](docs/STANDARD-LIBRARY.md)。

## 在订单应用里试用 Lua 和 Rust 包

在解压目录中运行下面三条命令。查看订单后关闭窗口，再执行打包。全程可以断网。

```sh
./louvre sync examples/package-lab --locked --offline
./louvre dev examples/package-lab
./louvre build examples/package-lab
```

[春日花店](examples/package-lab/src/main.luau) 用原版 `rxi/json.lua` 读取订单，`rxi/classic` 创建对象，Rust `regex` 校验单号，`rusqlite` 统计 3 笔订单合计 412 元。成品位于 `examples/package-lab/dist/`。

在自己的项目目录执行 `louvre add json`、`louvre add sqlite --native`，随后就可以用 `require("json")` 和 `require("sqlite")`。v0.6.0 支持直接从 [GitHub 安装包](docs/PACKAGES.md#从-github-安装)。可用 `louvre help github` 查看用法。[花店订单示例](examples/github-packages)混合使用预编译 CSV 扩展和 JSON 源码库。在自己的项目中，以下两条命令任选其一，都使用同一个 `require("csv")` 接口。

```sh
# 使用 GitHub Release 里的预编译包，无需 Rust
louvre add csv --github LingHeChen/louvre-ui@v0.6.0 --native

# 使用 GitHub 源码，通过本机 Cargo 编译
louvre add github.com/LingHeChen/louvre-ui/extensions/csv@v0.6.0 --source --native
```

外部原生程序和 Cargo 构建脚本拥有本机用户权限，授权前请核对来源与摘要。这里的 `v0.6.0` 是仓库标签，CSV 扩展自身的版本是 `1.0.0`。也可以通过[索引安装](docs/PACKAGES.md#试用独立发布的-csv-扩展)。

在 [Louvre Packages](https://github.com/LingHeChen/louvre-packages) 可以找到常用组件、数据表格和 Office 文件工具。[打样复核](https://github.com/LingHeChen/louvre-packages/tree/main/examples/shared) 演示如何结合内置路由和 [statekit](docs/PACKAGES.md#跨页面共享状态)，在列表和详情页之间保留筛选、备注和复核进度。

## 同步项目依赖

将 `louvre.toml` 和 `louvre.lock` 一起提交，忽略 `.louvre/`。在项目目录选择相应命令。

```sh
louvre sync                    # 按清单安装，优先沿用兼容的锁定版本
louvre lock                    # 只解析并写入锁文件，可先审查再安装
louvre tree                    # 离线查看依赖来源、版本与安装模式
louvre sync --locked           # 严格按锁文件恢复，适合 CI
louvre sync --locked --offline # 已有缓存时禁止下载
louvre update json             # 刷新指定包，省略包名刷新全部
```

新版用扁平的 `[[package]]` 记录依赖，详见[锁文件示例](docs/PACKAGES.md#锁文件格式)。`louvre install` 和 `louvre-ui install` 都可继续使用。

## 从单文件到完整项目

把 CLI 所在目录加入 PATH 后，可以在任意目录执行下面的命令。`new` 接受尚未使用的文件名或目录名。

```sh
louvre new counter.luau
louvre run counter.luau

louvre new my-app
cd my-app
louvre check
louvre dev
```

新项目用 `louvre.toml` 配置入口、依赖、插件插槽、包名和自定义命令。`louvre scripts` 列出命令，`louvre run build` 执行名为 `build` 的脚本。旧项目可以继续读取 `ui.json`，也可以用 `louvre migrate` 生成 TOML。

```toml
entry = "src/main.luau"

[package]
name = "笔记"
version = "1.0.0"
identifier = "org.example.notes"

[scripts]
dev = "louvre dev ."
prebuild = "louvre check ."
build = "louvre build ."
tree = ["louvre", "inspect", "."]
```

这里的 `louvre run tree -- --json` 执行项目脚本，导出界面节点。`louvre tree --json` 查看包依赖。脚本可执行本机命令，请先审阅来自他人的 `[scripts]`。直接运行 `louvre build` 只执行内置打包流程。

## 体验带插件的写作台

```sh
./louvre dev examples/workbench
```

编辑左侧正文，右侧统计插件会重新计算字符和段落，再通知进度插件。选择 300 字目标，把[进度插件](examples/workbench/plugins/goal/src/progress.luau)里的 `option(500)` 改成 `option(600)` 并保存。新按钮出现时，正文与 300 字目标仍会保留。示例文稿只保存在当前窗口内。

- [开发工具与热更新](docs/DEVELOPMENT.md) 介绍脚手架、类型提示、检查与调试。
- [插件开发与管理](docs/PLUGINS.md) 演示安装、授权、停用与卸载。
- [模块、权限与资源](docs/MODULES.md) 说明 Rust 宿主如何挂载脚本，处理事件、回滚和资源释放。

## 从源码构建和运行 Rust 示例

```sh
git clone https://github.com/LingHeChen/louvre-ui.git
cd louvre-ui
cargo build --locked --release -p louvre-regex -p louvre-sqlite
export LOUVRE_NATIVE_DIR="$PWD/target/release"
cargo build --locked --release -p louvre-cli --features desktop
```

以上示例使用 POSIX shell。PowerShell 中将 `export` 那一行换成 `$env:LOUVRE_NATIVE_DIR = (Resolve-Path target/release).Path`。需要 Rust stable、Cargo 和本机 C/C++ 工具链。桌面版还需要 GPUI 对应平台的图形开发环境。打包及三平台验收步骤见[开发手册](docs/DEVELOPMENT.md)。

```sh
cargo run --locked -p louvre-demos --features desktop -- todo
```

把末尾的 `todo` 换成下表的参数即可切换示例。示例使用本地生成的数据，退出窗口后不保存文稿。

| 参数 | 示例 | 可以试试 |
| --- | --- | --- |
| [todo](demos/ui/todo.luau) | 今日清单 | 回车新增任务，勾选、过滤和删除。用 ⌘/Ctrl + D 切换明暗主题 |
| [orders](demos/ui/orders.luau) | 5 万条订单 | 点一行后按 End，再倒序、搜索和筛选。底部显示当前行号和订单号 |
| [editor](demos/ui/editor.luau) | 多标签笔记 | 用 ⌘/Ctrl + 1、2、3 切换，试试中文、跨行选区、粘贴、撤销和重做 |
| [tools](demos/ui/tools) | 动态文本工具 | 在阅读统计与去重整理之间来回切换，保留输入，重置各自的局部状态 |

macOS 下也可以执行 `scripts/macos-demo.sh --release todo`，双击生成的本地开发版 `.app`。其他示例替换最后一个参数即可。

要验证修改脚本后立即运行，请从项目根目录执行下面的命令。修改 [stats.luau](demos/ui/tools/stats.luau) 里的标题或计算逻辑，保存后按 ⌘/Ctrl + R。加载失败会保留原界面，修复后可再次载入。请只加载可信目录。

```sh
cargo run --locked -p louvre-demos --features desktop -- tools demos/ui/tools
```

## 在 Rust 宿主中嵌入界面

```luau
local ui = require("ui")
local count = ui.state(0)

return ui.Column {
    gap = 12,
    style = { padding = 24 },
    ui.Text {
        text = ui.binding(function()
            return "已点击 " .. tostring(count:get()) .. " 次"
        end),
    },
    ui.Button {
        "加一",
        onClick = function()
            count:set(count:get() + 1)
        end,
    },
}
```

将上面的代码保存为新应用的 `src/app.luau`。假设新应用与本仓库并排存放，在该应用的 `Cargo.toml` 中加入本地依赖。Linux 平台还要在宿主工作区根目录沿用本仓库的 `[patch.crates-io]` 设置，把 `xattr` 的路径设为 `../louvre-ui/compat/xattr`。

```toml
[dependencies]
louvre-ui = { path = "../louvre-ui/crates/core" }
louvre-gpui = { path = "../louvre-ui/crates/gpui" }
```

`src/main.rs` 只负责选择后端和加载入口。

```rust
fn main() -> louvre_ui::Result<()> {
    let app = louvre_ui::Runtime::load(include_str!("app.luau"))?;
    louvre_gpui::run(app)
}
```

只用核心包也可以运行[独立宿主示例](crates/core/examples/embedded.rs)。它通过 `Host::register` 暴露求和函数，向按钮发送事件，交给 Headless 和自定义文本渲染器处理，预期输出为 `42`。

```sh
cargo run --locked -p louvre-ui --example embedded
```

## 项目结构

| 目录 | Cargo 包 | 职责 |
| --- | --- | --- |
| [crates/core](crates/core) | `louvre-ui` | 公开的 Rust 接口、Luau VM、任务调度、不可变快照、输入模型、语义和 Headless |
| [crates/core/luau](crates/core/luau) | 随 `louvre-ui` 内嵌 | 内嵌 SDK，提供组件、响应式状态、主题、路由与生命周期 |
| [crates/gpui](crates/gpui) | `louvre-gpui` | GPUI 桌面后端、独立组件视图、缓存、动画、输入法、剪贴板、无障碍适配 |
| [crates/cli](crates/cli) | `louvre-cli` | 单文件和项目开发、脚本命令、热更新、布局检查、包与插件管理、原生打包 |
| [crates/native-sdk](crates/native-sdk) | `louvre-native` | 原生扩展进程的请求、响应和类型化分发 |
| [extensions](extensions) | `louvre-csv`、`louvre-regex`、`louvre-sqlite` | 独立可执行扩展与 Luau 接口 |
| [examples/package-lab](examples/package-lab) | 独立 Luau 应用 | 同时使用 Lua 模块、Rust 扩展和跨平台锁文件的订单示例 |
| [crates/plugins](crates/plugins) | `louvre-plugins` | 插件清单、宿主授权、扩展点、版本和依赖解析 |
| [examples/workbench](examples/workbench) | 独立 Luau 应用 | 可独立运行的 Luau 写作台，包含统计和目标插件 |
| [demos](demos) | `louvre-demos` | 应用脚本、数据、分析任务和验收用例，业务逻辑留在宿主 |
| [site](site) | 静态网站 | [项目主页](https://linghechen.github.io/louvre-ui/)、中英文快速入门和可下载的 Luau 示例 |

核心包不依赖 GPUI、示例或其他业务仓库。增加后端时实现 `Renderer::present(&Frame)`，将输入映射成 `Event`。组件显式声明 `key` 后可独立缓存，Rust 侧能直接复用未变子树。

## 开发检查

```sh
cargo test --locked
scripts/check.sh --core
scripts/check.sh
cargo run --locked --release -p louvre-demos --bin benchmark -- 5
```

默认 `cargo test` 运行核心、插件、原生协议、无窗口 CLI 和示例测试。`scripts/check.sh` 需要 Rustfmt、Clippy 和 POSIX shell，默认还检查原生后端。它会验证依赖边界、运行测试，并创建两个独立 Cargo 工作区检查核心与插件宿主的接入。指定 `LUAU_ANALYZE` 或在 PATH 中提供 `luau-analyze` 可附加检查 SDK 的严格类型。

- [应用开发与 API](docs/API.md) 覆盖事件、状态、控件、任务和后端约定。
- [控件与原生交互](docs/CONTROLS.md) 介绍样式、表格、动画、编辑器与无障碍。
- [打包优化实测](docs/OPTIMIZATION.md#一组实测结果) 对比默认打包、定制运行时、原生扩展和热更新，附复现命令和测量范围。
- [P3–P5 验收记录](docs/VERIFICATION-P3-P5.md) 包含实际窗口、插件与权限验证、5 万条订单回归和可执行文件大小。
- [P0–P2 验收记录](docs/VERIFICATION.md) 保留原先的控件、输入、布局和渲染基线。

插件从本地目录安装，各贡献运行在独立的进程内 Luau VM，适合由宿主管理和审核的扩展。框架沿用了早期原型和轻办中的部分实现，构建与运行不依赖它们的仓库。上面的 P0–P5 验收记录沿用控件和插件开发阶段的编号，打包优化另见实测文档。

## 维护主页与文档站

在仓库根目录运行以下命令。预览 [主页](http://127.0.0.1:8000/) 或[文档站](http://127.0.0.1:8000/docs/)。Python 仅用于生成文档。

```sh
python3 -m venv target/site-tools
target/site-tools/bin/python -m pip install -r site/_docs/requirements.txt
target/site-tools/bin/python -B site/_docs/build.py
python3 -B scripts/check_site.py
python3 -B site/_docs/check.py
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/site
```

Windows 上的虚拟环境解释器位于 `target\site-tools\Scripts\python.exe`。在 `build.py` 后加 `--cli /path/to/louvre` 可同时构建订单表格的完整 Web 预览。构建时仅重建 `target/site`。在线试写与 Web 打包使用仓库内同一个预编译 Luau Web 运行时，生成页面无需访问 npm。文档原文、示例与截屏的维护方式见 [site/_docs/README.md](site/_docs/README.md)。[网站工作流](.github/workflows/pages.yml) 校验页面与示例，在 Chrome、Firefox 中测试后部署。更新发行版时同步核对 [下载页面](site/index.html)、[平台命令](site/site.js) 和文档中的版本提示。

## 许可证

Louvre UI 采用 [MITNC-1.0（MIT + NO CLAUDE）](LICENSE)。许可允许符合条件的使用者商用、修改和分发。复制和再分发时须保留版权声明、许可声明及第 2 节的限制。具体条款见 [LICENSE](LICENSE)，第三方代码的来源与许可见 [NOTICE.md](NOTICE.md)。
