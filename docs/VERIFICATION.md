# Louvre UI · P0–P2 验收记录

以下保留早期版本的测试数据，复现命令使用当前包名。当前版本的插件、热更新、回归基准和可执行文件体积见 [P3–P5 验收记录](VERIFICATION-P3-P5.md)。

本轮验证使用 Apple M4、macOS 27.0.1、Rust 1.97.0、GPUI 0.2.2、mlua 0.12.3 和 Luau 0.748。示例数据均由本地宿主生成。

## 复现

```sh
scripts/check.sh --core
scripts/check.sh
cargo run --locked --release -p louvre-demos --bin benchmark -- 5
cargo build --locked --release -p louvre-ui --example embedded
cargo build --locked --release -p louvre-demos --features desktop --bin louvre-demos
```

在 macOS 可以运行 `scripts/macos-demo.sh --release orders`，然后打开它打印的 `.app` 路径。其余参数为 `todo`、`editor`、`tools`。这些是本地开发启动器，没有进行 Developer ID 分发签名或 Apple 公证。

### 自动化检查

`cargo test --locked --workspace --all-features` 通过 41 项，含 1 项文档测试。`cargo fmt --all -- --check`、全目标 Clippy `-D warnings` 和 Luau SDK 严格类型检查通过。Cargo 另有上游依赖 `block 0.1.6` 和 `proc-macro-error2 2.0.1` 的未来兼容性提示。

| 范围 | 项数 | 关键断言 |
| --- | ---: | --- |
| [核心运行时](../crates/core/tests/runtime.rs) | 12 | 自动标识、依赖剪枝、嵌套组件缓存、重排、事件换绑、挂载与卸载顺序、失败回滚、脚本预算、路由及重载隔离 |
| [任务](../crates/core/tests/tasks.rs) | 5 | 同键替换、主动取消、丢弃旧回调、失败回滚、回调串联、跨重载并发上限 |
| [输入模型](../crates/core/tests/editing.rs) | 4 | 预编辑、上下文变更、UTF-16 范围、组合字符、反向选区、跨行移动和撤销 |
| [Headless](../crates/core/tests/headless.rs) | 7 | 自适应布局、边距、绝对定位、重测、滚动裁剪、局部可见行、键盘、主题和动画 |
| [GPUI 窗口](../crates/gpui/src/tests.rs) | 5 | 实际调用平台输入处理器、测试剪贴板、窗口尺寸变化、键控重排、静态兄弟绘制次数、动画与错误重载 |
| [AccessKit](../crates/gpui/src/accessibility/tests.rs) | 2 | 可见行和旧事件、缩放坐标、按键重排后的标识、中文和 emoji 反向选区 |
| [宿主验收](../demos/tests/acceptance.rs) | 5 | 四个应用流程和磁盘脚本的修改、破损、恢复 |
| [公共接口](../crates/core/src/lib.rs) | 1 | 仅用公开接口加载 Luau、派发事件、检查快照 |

`scripts/check.sh` 还创建独立 Cargo 工作区，只依赖核心包，运行 `embedded.rs` 后输出 `42`。用 `cargo tree` 检查了核心包的正常依赖与构建依赖。核心无需 GPUI、AccessKit、示例或业务项目。README 桌面入口在独立应用中编译通过，示例计数器实际响应点击，开发文档内的 5 段 Luau 代码均通过加载。

## 5 万条订单基准

[基准程序](../demos/src/bin/benchmark.rs) 对同一份[订单界面](../demos/ui/orders.luau)进行两组测试。基线仅关闭显式组件缓存，两组都保留虚拟列表、计算值、Rust 行源和快照复用。每轮每组预热 100 次，再按固定步长分散选中 2,000 条记录，逐项核对所选订单号。共 5 轮，组间交替执行。表内为每项指标跨 5 轮的中位数。

| 组件缓存 | P50 | P95 | P99 | 每次执行的组件渲染函数 | 每帧复用的 Rust 节点 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 关闭 | 286.21 µs | 352.83 µs | 380.50 µs | 6 | 13 / 35 |
| 开启 | 124.21 µs | 157.79 µs | 171.33 µs | 1 | 31 / 35 |

计时从 `Runtime::dispatch` 进入到不可变帧提交返回。P50 减少约 56.6%，P95 减少约 55.3%。两组每轮都只执行 1 次查询，初始视口读取 11 行，每个选择事件重新读取目标行以核验稳定键。这个区间不包含数据生成、GPUI 布局、GPU 绘制、操作系统输入队列或屏幕显示延迟。

| 轮次 | 关闭 P50 / P95 / P99，µs | 开启 P50 / P95 / P99，µs |
| --- | --- | --- |
| 1 | 287.92 / 361.62 / 444.00 | 123.42 / 160.92 / 188.50 |
| 2 | 287.62 / 354.62 / 380.50 | 124.21 / 156.83 / 167.62 |
| 3 | 286.21 / 352.83 / 371.96 | 126.08 / 157.79 / 172.96 |
| 4 | 284.33 / 350.62 / 387.75 | 122.96 / 156.50 / 168.50 |
| 5 | 282.62 / 348.25 / 367.46 | 124.62 / 158.29 / 171.33 |

可以加 `LOUVRE_UI_TRACE=1` 启动示例，观察 GPUI 的布局、测量、渲染和复用记录。自动化窗口测试还验证了动画自行推进时 Luau 版本号不变，计数变化时静态兄弟的绘制次数不增加，改变回调时点击命中新处理器。

### 可执行文件大小

同一台机器以 arm64、`strip = true`、Thin LTO 构建，按可执行文件字节数统计。只用核心的示例含 Headless 与自定义渲染器。桌面程序通过参数选择示例，四套示例共享同一份代码。

| 文件 | 字节 | MiB |
| --- | ---: | ---: |
| `target/release/examples/embedded` | 2,450,384 | 2.34 |
| `target/release/louvre-demos` | 10,505,968 | 10.02 |

两个示例覆盖的功能不同，大小差值不能直接作为 GPUI 的净体积。未计构建缓存、系统库或分发容器。

## 实际窗口验证

| 示例 | 在 macOS 窗口中的操作与结果 |
| --- | --- |
| 今日清单 | 粘贴中文，回车添加第 5 项，进度从 25% 变为 20%。完成新任务后变为 40%。切换过滤与深色模式时记录保持 |
| 订单工作台 | 鼠标点击与辅助功能选行都能更新底部订单号。End 跳到 `OD-050000`，倒序后第 49,992 行是 `OD-000009`。搜索 `050000` 只剩 1 行。首页和末页均仅暴露 11 个可见行辅助节点 |
| 随手记 | 系统剪贴板粘贴两行中文与组合 emoji。通过系统辅助功能选中“甲”“乙”之间的跨行文本，替换为“中”得到“甲中乙”。撤销恢复原文和原选区，切换文稿再返回仍保留选区。Shift + 左键按单个字素选中 `👩🏽‍🚀` |
| 文本工具 | 载入阅读统计，切换到整理面板合并重复行，再切回保留整理结果。统计由 34 字更新为 24 字，估算从 7 秒变成 5 秒。重载后具名文本保留，局部滑块恢复默认值 |

以上四个 Release 启动器都已打开检查。更细的交互还在开发版窗口与测试窗口重复验证。测试窗口通过 GPUI 的 `EntityInputHandler` 依次送入拼音预编辑、中文候选和确认文本，检查标记范围、选区、候选位置、模型提交时机、复制、剪切及多行粘贴。

## 尚未覆盖的范围

- 没有在系统拼音输入法的真实候选弹窗中完成选词。实际验证了 macOS 中文粘贴、原生辅助功能树与文本选区，未做 VoiceOver 全流程语音验收。
- Windows x64 GNU 目标通过 `cargo check --locked --target x86_64-pc-windows-gnu --workspace --all-features --all-targets`，本机使用 Zig 作为跨平台 C/C++ 工具链。未在 Windows 上链接、运行或验证 UI Automation 和中文输入法。
- Linux 原生窗口未实测，当前没有接入 Linux 系统无障碍适配器。核心语义与 Headless 无需桌面环境。
- 编辑器支持显式换行与滚动，尚未提供软换行或富文本。工具面板重载整个 VM，只接受受信任的示例脚本。
