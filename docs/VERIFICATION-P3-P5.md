# Louvre UI · P3–P5 验收记录

本轮在 Apple M4、macOS 27.0.1、Rust 1.97.0 上验证。框架使用 GPUI 0.2.2、mlua 0.12.3、Luau 0.748。上轮的[控件、输入和渲染基线](VERIFICATION.md)保留供对照。

## 更名后的复测

下文的命令与包名使用 Louvre UI 的当前名称。P3–P5 的历史测试数、性能和文件体积保留当时的实测值。

- 在 `louvre-ui` 目录运行完整检查，通过 75 项，含新增的 CLI 与脚手架命名测试和 SDK 配置迁移测试。无窗口检查通过 65 项。Windows x64 GNU 的全目标编译检查通过，未在 Windows 上运行。
- 在独立目录构建 README 桌面应用，执行模块文档的 Rust 示例。通过 `cargo install` 将 `louvre-cli` 安装到临时目录，`louvre-ui --version` 输出 `louvre-ui 0.1.0`。
- 新命令成功加载旧版脚手架生成的应用和插件。使用 `sdk` 切换默认类型目录后，启用插件时检查到 14 个节点，停用后 8 个，重新启用后恢复 14 个。自定义配置和手写文件的保护测试通过。
- 五个 macOS 示例均重新构建并通过包信息校验。打开 `Louvre UI - Workbench.app`，窗口标题显示“写作台 · Louvre UI”。选中 300 字目标后进度从 79% 变为 52%。

## 复现

以下命令在仓库根目录执行。准备好 `luau-analyze` 0.748 并加入 PATH，或者指定 `LUAU_ANALYZE`。未提供分析器时，脚本会明确报告跳过静态类型检查。

```sh
scripts/check.sh --core
scripts/check.sh
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --all-features --no-deps
cargo run --locked --release -p louvre-demos --bin benchmark -- 5
cargo build --locked --release -p louvre-ui --example embedded
cargo build --locked --release -p louvre-demos --features desktop --bin louvre-demos
cargo build --locked --release -p louvre-cli --features desktop
target/release/louvre-ui check examples/workbench --types
target/release/louvre-ui inspect examples/workbench --json
```

P3–P5 初次验收通过 73 项，含文档测试。Rustfmt、Clippy 全目标 `-D warnings`、Rustdoc、Luau SDK、生成的脚手架和示例严格类型检查均通过。Cargo 提示上游 `block 0.1.6` 和 `proc-macro-error2 2.0.1` 存在未来兼容性问题。

| 范围 | 项数 | 重点 |
| --- | ---: | --- |
| [核心](../crates/core/tests) | 45 | 导入、错误行号、组件、编辑、无窗口布局、异步取消、通道、模块与资源 |
| [命令行](../crates/cli/tests/commands.rs)与[写作台](../crates/cli/src/project/tests.rs) | 8 | 新建项目、类型错误、检查器、文件监听、授权表、热更新、双插件联动 |
| [GPUI 后端](../crates/gpui/src/tests.rs) | 9 | 原生布局、绘制、焦点、输入、无障碍、动画、点击路由与错误恢复 |
| [注册表](../crates/plugins/tests/registry.rs) | 5 | 多个扩展点、共享依赖、循环和版本冲突、越权、失败回滚、独立模块保留 |
| [原有示例](../demos/tests/acceptance.rs) | 5 | 清单、订单、编辑器和动态工具 |
| [公共接口](../crates/core/src/lib.rs) | 1 | 独立加载、事件、快照 |

检查脚本另建两个独立 Cargo 工作区，核心宿主输出 `42`，插件宿主输出 `Plugin released, host widget retained`。`cargo tree` 验证核心的正常与构建依赖不包含桌面后端、插件管理器、CLI 或示例。CLI 默认功能也不引入 GPUI。[模块文档](MODULES.md)中的 Rust 宿主在第三个独立目录中编译运行通过。

## 独立构建和运行

从 Git 导出源码，指定空的 `CARGO_TARGET_DIR`，设置 `CARGO_NET_OFFLINE=true`，使用本机已缓存的依赖。先运行 `scripts/check.sh --core`，63 项通过。再从同一份源码编译 GPUI，执行 `scripts/check.sh --desktop`，73 项通过，0 项失败、0 项忽略。两次检查均运行了类型分析器和独立宿主示例。验证不需要轻办或原型工程参与编译。

另外将 Release CLI 和类型分析器复制到工作区以外的临时目录，在带空格的中文路径中创建应用。安装 `notebook` 插件并移除原始副本后，应用仍能通过类型检查，加载 14 个节点和一个定时器。把插件 API 要求改为 `^99.0` 后检查失败，授权表保持不变。停用后宿主保留 8 个节点，修复并启用后恢复 14 个节点。

## macOS 实际窗口

通过 `scripts/macos-demo.sh --release workbench` 生成本地开发包。在单独的测试副本上修改脚本，避免留下故意损坏的插件。窗口操作在原生应用中完成，和自动化断言分开记录。

| 操作 | 实际结果 |
| --- | --- |
| 启动写作台 | 默认稿件显示 158 个非空白字符、3 段，200 字目标为 79%。CLI 检查到 72 个节点、3 个模块实例和 3 个订阅 |
| 选中 300 字目标，粘贴两段中文和 🌅 | 进度从 52% 变为 3%，统计变为 9 个非空白字符、2 段。⌘J 切换文稿再返回，修改仍在 |
| 保存进度插件，将 500 字按钮改为 600 | 窗口中出现 600，选中的 300 和现有正文保留。新按钮可点击。⌘⇧I 可打开检查器 |
| 在该插件末尾追加一行错误语句 | Release 窗口和 CLI 都定位到 `src/progress.luau:48`。原来的 600 仍可见，点击 200、300 后进度继续变化。还原文件后错误栏消失，500 恢复，正文焦点、光标和 300 字选择保留 |
| 正在运行时移除统计插件 | 被目标插件的依赖约束拦截，旧授权表保留 |
| 移除目标插件再重新注册 | 面板消失，统计和正文继续工作。缺少授权时注册失败，补齐两项授权后面板冷启动，重新采用 200 字目标 |

[插件管理](PLUGINS.md)中的独立工程另行实测了 `add`、`list`、`disable`、`enable`、`remove`、`revoke` 和 `grant`。撤销 `workspace.result.read` 后插件停用，直接启用被拒绝。重新授权并启用后，包含统计和目标插件的应用通过 `check --types`。

## 模块缓存与生命周期

- [模块测试](../crates/core/tests/modules.rs)改变插槽高度后，后续节点下移 28 个逻辑像素。GPUI 的另一组布局测试中下移 50 个逻辑像素，点击重新布局后的按钮命中新回调，旧 ID 失效，未改动的编辑器保留焦点。
- 替换模块后，其动画时钟重新从零开始，兄弟模块从 0.25 秒继续到 0.50 秒。未变子树保持 Rust 指针相同。静态组件绘制、回调切换和独立动画也通过原生后端测试。
- 写作台隐藏侧栏后订阅由 3 减到 1，显示时恢复为 3。重载模块 50 次再卸载，51 代行源的弱引用均失效，订阅清空。
- 测试还覆盖候选失败时丢弃未提交的动作、逆序清理、旧任务取消、定时器唤醒、跨 VM 共享并发上限、未授权读取被拒绝以及权限变化时清除旧私有状态。

## 5 万条订单回归

沿用[同一基准](../demos/src/bin/benchmark.rs)，交替执行 5 轮。每组预热 100 次、计时 2,000 次，每次核对订单号。下表为各指标的 5 轮中位数。每组每轮仅执行一次查询，初始视口读取 11 行。

| 组件缓存 | P50 | P95 | P99 | 每次执行的组件渲染函数 | 每帧复用节点 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 关闭 | 295.58 µs | 365.62 µs | 397.04 µs | 6 | 13 / 35 |
| 开启 | 126.62 µs | 160.25 µs | 174.17 µs | 1 | 31 / 35 |

本轮开启缓存后，P50 降低 57.2%，P95 降低 56.2%。开启缓存时上轮的 P50 为 124.21 µs，本轮增加 2.41 µs，约 1.9%。两次独立运行受机器负载影响，不能据此确定变化原因。计时区间为 `Runtime::dispatch` 到不可变帧提交，不包含原生布局、GPU 绘制和显示延迟。订单页没有安装插件，这一项用于检查既有路径。

## 可执行文件体积

同平台 arm64 Release，Thin LTO、去符号。统计可执行文件本身，不含系统库、构建缓存、包内资源和分发容器。

| 目标 | P0–P2 字节 | P3–P5 字节 | 当前 MiB | 变化 |
| --- | ---: | ---: | ---: | ---: |
| 只依赖核心的 `embedded` 示例 | 2,450,384 | 2,800,672 | 2.67 | +14.30% |
| 四个原生示例共用的 `louvre-demos` | 10,505,968 | 10,789,552 | 10.29 | +2.70% |
| 含桌面后端的 `louvre-ui` CLI | — | 11,258,384 | 10.74 | 新增 |

## 验证边界

- Windows x64 GNU 使用 Zig 作为跨平台 C/C++ 工具链，通过 `cargo check --locked --target x86_64-pc-windows-gnu --workspace --all-features --all-targets`。未在 Windows 链接或运行。Linux 原生窗口未实测。
- macOS 验证了中文粘贴、编辑焦点、快捷键、原生辅助功能树与脚本更新。拼音预编辑有 GPUI 输入接口测试，系统输入法的实际候选弹窗选词仍未验证。
- 写作台是本地示例，文稿仅在窗口存续期间保留。该开发包未做 Developer ID 分发签名或 Apple 公证。
- 插件以本地受审源码运行，使用进程内 Luau VM 和显式宿主授权。没有远程插件市场、包分发验证或操作系统进程隔离。尚未接入轻办。
