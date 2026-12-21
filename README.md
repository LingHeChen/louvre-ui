# Rust + Luau 原生界面框架

`luau-ui` 是暂用的目录名和 Cargo 包名前缀。项目已有独立的 Git 仓库、依赖锁文件和测试入口，当前版本为本地开发版 `0.1.0`。

用 Luau 写界面和交互，用 Rust 提供系统能力、数据和后台任务。应用把代码交给同一个运行时，再选择 GPUI 原生窗口或无窗口的 Headless 后端。Luau 随 Rust 构建，运行时无需 Node.js、浏览器或额外安装的解释器。

## 先跑一个例子

需要 Rust stable、Cargo 和本机 C/C++ 工具链。桌面版还需要 GPUI 对应平台的图形开发环境。实测环境与平台范围见[验收记录](docs/VERIFICATION.md)。

```sh
cargo run --locked -p ui-demos --features desktop -- todo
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
cargo run --locked -p ui-demos --features desktop -- tools demos/ui/tools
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
luau-ui = { path = "../luau-ui/crates/core" }
luau-ui-gpui = { path = "../luau-ui/crates/gpui" }
```

`src/main.rs` 只负责选择后端和加载入口。

```rust
fn main() -> luau_ui::Result<()> {
    let app = luau_ui::Runtime::load(include_str!("app.luau"))?;
    luau_ui_gpui::run(app)
}
```

只用核心包也可以运行[独立宿主示例](crates/core/examples/embedded.rs)。它通过 `Host::register` 暴露求和函数，向按钮发送事件，交给 Headless 和自定义文本渲染器处理，预期输出为 `42`。

```sh
cargo run --locked -p luau-ui --example embedded
```

## 项目结构

| 目录 | 职责 |
| --- | --- |
| [crates/core](crates/core) | 公开的 Rust 接口、Luau VM、任务调度、不可变快照、输入模型、语义和 Headless |
| [crates/core/luau](crates/core/luau) | 内嵌 SDK，提供组件、响应式状态、主题、路由与生命周期 |
| [crates/gpui](crates/gpui) | GPUI 桌面后端、独立组件视图、缓存、动画、输入法、剪贴板、无障碍适配 |
| [demos](demos) | 应用脚本、数据、分析任务和验收用例，业务逻辑留在宿主 |

核心包不依赖 GPUI、示例或其他业务仓库。增加后端时实现 `Renderer::present(&Frame)`，将输入映射成 `Event`。组件显式声明 `key` 后可独立缓存，Rust 侧能直接复用未变子树。

## 开发检查

```sh
cargo test --locked
scripts/check.sh --core
scripts/check.sh
cargo run --locked --release -p ui-demos --bin benchmark -- 5
```

默认 `cargo test` 只构建核心和无窗口示例。`scripts/check.sh` 需要 Rustfmt、Clippy 和 POSIX shell，默认还检查原生后端。它会验证依赖边界、运行测试，并创建一个独立 Cargo 工作区以检查应用端接入。指定 `LUAU_ANALYZE` 或在 PATH 中提供 `luau-analyze` 可附加检查 SDK 的严格类型。

- [应用开发与 API](docs/API.md) 覆盖事件、状态、控件、任务和后端约定。
- [控件与原生交互](docs/CONTROLS.md) 介绍样式、表格、动画、编辑器与无障碍。
- [验收记录](docs/VERIFICATION.md) 包含基准口径、复现步骤与尚未覆盖的平台。
- [来源与许可证](NOTICE.md) 记录沿用部分的来源与声明。

当前目标是让独立应用能够使用 P0–P2 的框架能力。工具面板演示的是宿主控制的整份脚本替换。第三方插件权限、独立模块容器、开发工具链和办公项目集成仍在后续阶段。
