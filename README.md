# Louvre UI

Louvre UI 是一个用 Rust 和 Luau 构建原生桌面应用的框架。用 Luau 编写界面和交互，用 Rust 提供数据、系统能力和后台任务。保存脚本即可预览更新，加载失败时窗口会保留上一版。

当前版本为 `0.1.0`，采用 [MITNC-1.0（MIT + NO CLAUDE）](LICENSE) 许可。桌面后端使用 GPUI，同一个应用也可以通过 Headless 后端做无窗口测试。Luau 随 Rust 构建，运行时无需 Node.js、浏览器或额外安装的解释器。

## 先体验带插件的写作台

第一次构建需要 Rust stable、Cargo 和本机原生编译工具链。已克隆仓库的读者可以直接在仓库根目录执行最后一行。

```sh
git clone https://github.com/LingHeChen/louvre-ui.git
cd louvre-ui
cargo run --locked -p louvre-cli --features desktop -- dev examples/workbench
```

编辑左侧正文，右侧的统计插件会重新计算字符和段落，再通知进度插件。试试选择 300 字目标，然后把[进度插件](examples/workbench/plugins/goal/src/progress.luau)里的 `option(500)` 改成 `option(600)` 并保存。新按钮出现时，当前正文与 300 字目标仍然保留。按 ⌘/Ctrl + Shift + I 可以查看组件、插槽、来源行号和实际布局。示例文稿只保存在当前窗口内。

macOS 也可以运行 `scripts/macos-demo.sh --release workbench`，再打开 `target/release/Louvre UI - Workbench.app`。这个本地开发包运行的是 `Contents/Resources/app` 下的副本。修改仓库示例时请使用上面的 `dev` 命令。

- [开发工具与热更新](docs/DEVELOPMENT.md) 介绍项目脚手架、Luau 类型提示、检查命令和调试器。
- [模块、权限与资源](docs/MODULES.md) 说明 Rust 宿主如何挂载独立脚本，处理事件、回滚和资源释放。
- [插件开发与管理](docs/PLUGINS.md) 给出可直接执行的安装、授权、停用和卸载流程。

## 用 CLI 新建应用

工具包 `louvre-cli` 生成可执行文件 `louvre-ui`。从仓库根目录执行下面的命令。为新应用选择一个尚未使用的目录。

```sh
cargo build --locked --release -p louvre-cli --features desktop
cli="$PWD/target/release/louvre-ui"
"$cli" --version
"$cli" new ../my-app
"$cli" check ../my-app
"$cli" dev ../my-app
```

编辑 `../my-app/src/counter.luau`，修改按钮文字并保存。运行 `"$cli" --help` 可以查看项目检查、插件管理和开发工具命令。

## 其他原生示例

需要 Rust stable、Cargo 和本机 C/C++ 工具链。桌面版还需要 GPUI 对应平台的图形开发环境。实测环境与平台范围见[最新验收记录](docs/VERIFICATION-P3-P5.md)。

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

## 第一份界面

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

将上面的代码保存为新应用的 `src/app.luau`。假设新应用与本仓库并排存放，在该应用的 `Cargo.toml` 中加入本地依赖。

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
| [crates/cli](crates/cli) | `louvre-cli` | 脚手架、类型文件、开发模式、布局检查与本地插件管理 |
| [crates/plugins](crates/plugins) | `louvre-plugins` | 插件清单、宿主授权、扩展点、版本和依赖解析 |
| [examples/workbench](examples/workbench) | 独立 Luau 应用 | 可独立运行的 Luau 写作台，包含统计和目标插件 |
| [demos](demos) | `louvre-demos` | 应用脚本、数据、分析任务和验收用例，业务逻辑留在宿主 |

核心包不依赖 GPUI、示例或其他业务仓库。增加后端时实现 `Renderer::present(&Frame)`，将输入映射成 `Event`。组件显式声明 `key` 后可独立缓存，Rust 侧能直接复用未变子树。

## 开发检查

```sh
cargo test --locked
scripts/check.sh --core
scripts/check.sh
cargo run --locked --release -p louvre-demos --bin benchmark -- 5
```

默认 `cargo test` 运行核心、插件、无窗口 CLI 和示例测试。`scripts/check.sh` 需要 Rustfmt、Clippy 和 POSIX shell，默认还检查原生后端。它会验证依赖边界、运行测试，并创建两个独立 Cargo 工作区检查核心与插件宿主的接入。指定 `LUAU_ANALYZE` 或在 PATH 中提供 `luau-analyze` 可附加检查 SDK 的严格类型。

- [应用开发与 API](docs/API.md) 覆盖事件、状态、控件、任务和后端约定。
- [控件与原生交互](docs/CONTROLS.md) 介绍样式、表格、动画、编辑器与无障碍。
- [P3–P5 验收记录](docs/VERIFICATION-P3-P5.md) 包含实际窗口、插件与权限验证、5 万条订单回归和可执行文件大小。
- [P0–P2 验收记录](docs/VERIFICATION.md) 保留原先的控件、输入、布局和渲染基线。

当前实现覆盖 P0–P5。插件从本地目录安装，各贡献运行在独立的进程内 Luau VM，适合由宿主管理和审核的扩展。轻办集成属于后续 P6。框架沿用了早期原型和轻办中的部分实现，构建与运行不依赖它们的仓库。

## 许可证

Louvre UI 采用 [MITNC-1.0（MIT + NO CLAUDE）](LICENSE)。许可允许符合条件的使用者商用、修改和分发。复制和再分发时须保留版权声明、许可声明及第 2 节的限制。具体条款见 [LICENSE](LICENSE)，第三方代码的来源与许可见 [NOTICE.md](NOTICE.md)。
