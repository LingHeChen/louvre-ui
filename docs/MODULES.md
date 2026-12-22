# Louvre UI · 动态模块、权限与资源

## 两种加载方式

同一份应用的普通代码可以按文件拆分，使用 `require("./counter")` 或 `require("../common/text")`。这些文件处于同一 VM，同一路径只求值一次。需要独立重载、撤销权限或卸载一组控件时，宿主应把它们作为独立模块挂载到 `ui.Slot`。

[项目依赖](PACKAGES.md) 由 CLI 在启动前解析。`Bundle::with_imports` 绑定每个包可见的直接依赖，`require("json")` 与 `require("@pkg/json")` 指向同一缓存。模块通过相对路径只能访问自己的源码。主程序与依赖共享 VM 和宿主能力。独立 UI 插件有各自的 VM 和授权表。

`Bundle::new(entry, files)` 只接收宿主交付的 UTF-8 文本。路径是以 `/` 分隔的相对 `.luau` 路径。普通导入可省略扩展名。目录越界、绝对路径、循环依赖、重复文件、未返回值以及访问内部 SDK 模块会失败。脚本没有磁盘加载器。CLI 只把各自 `src/` 下的普通文件放入包中，拒绝目录树中的符号链接。每个源码包最多 256 个文件、合计 4 MiB，主程序与依赖合并计算，最大导入深度 32。

## 最小 Rust 宿主

只依赖 `louvre-ui` 核心即可运行下面的代码。应用不需要了解模块的内部组件结构。

```rust
use louvre_ui::{Bundle, Event, Host, Module, Result};

fn main() -> Result<()> {
    let mut host = Host::new();
    host.register("answer", |_: ()| Ok(42))?;
    let mut runtime = host.load(r#"return require("ui").Slot{id="main"}"#)?;
    let script = r#"
        local ui, host = require("ui"), require("host")
        local n = ui.state(0, "count")
        return ui.Button {
            id="read", text=ui.binding(function() return tostring(n:get()) end),
            onClick=function() n:set(host.call("answer")) end,
        }
    "#;
    let panel = Module::new("counter", "main", Bundle::single(script)?).grant("answer");
    runtime.mount_module(panel)?;
    runtime.dispatch_module("counter", "read", Event::Press)?;
    let id = runtime.module_id("counter", "read").unwrap();
    assert_eq!(runtime.frame().find(&id).unwrap().text, "42");
    runtime.reload_module("counter", Bundle::single(script)?)?;
    assert!(runtime.frame().find(&id).is_none());
    runtime.unmount_module("counter")?;
    runtime.unmount()
}
```

每个模块都有独立的 VM、组件树、命名状态、事件处理器和资源表。挂载点是宿主里的空容器，必须有 `id`，样式写在 `style` 里。同一个插槽可按顺序放入多个模块。模块里不能再声明宿主插槽。窗口标题、大小、全局快捷键和默认焦点归宿主控制。

- `module_id(name, local_id)` 返回当前实例的完整 ID。渲染器使用这个 ID 派发事件。重载、更换页面或重新挂载后要重新获取。`@module/` 是框架保留前缀。`node.local_id()` 和 `node.module_name()` 方便定位来源。
- `runtime.modules()` 包括暂时隐藏的声明，`runtime.is_mounted(name)` 表示实例是否正在运行。当前页移除插槽后会逆序清理实例，重新出现时冷启动。需跨卸载保留的数据由宿主保存。
- `Host::load_project` 同时准备根应用与初始贡献。`runtime.reconcile(root, modules)` 接收完整目标清单，省略根源码表示只更新模块。未变化的实例保持原样。`reload_module` 则显式要求替换一个实例，即使传入的源码完全相同。
- 全部候选首帧、权限和资源配额验证通过后才提交动作。任何候选失败会保留上一版。成功后旧实例的清理警告通过 `Ok(Some(error))` 单独返回，调用方不应重放已经提交的更新。查询和准备函数须无副作用。
- 模块更新只替换相关插槽到根路径上的快照。外部渲染器在同一 `frame.scope` 内可用 `Rc::ptr_eq` 跳过相同子树。`frame.stats` 统计各 VM 的快照解析与组件求值，不包含合并路径的额外复制和 GPU 绘制。

## 资源归属

事件、组件钩子、定时器、订阅与任务回调中创建的资源归当前组件所有。页面级事件归当前页面所有。键在同一所有者内共用，重复使用会替换原资源。`host.cancel(key)` 可提前释放。事务失败则保留先前提交的资源。

| 能力 | 注册和释放方式 |
| --- | --- |
| 后台任务 | `Host::register_task` 配合 `host.task`。每个运行时的所有 VM 和旧代工作线程合计最多 4 个并发工作。取消后不会再调用旧回调，Rust 任务仍须检查取消令牌 |
| 定时器 | `host.after("timer", 500, callback)` 触发一次。计时线程按最近截止时间唤醒 UI，不占用后台任务名额 |
| 事件 | `Host::register_event("topic")` 后用 `runtime.emit("topic", payload)` 分发。获准模块通过 `host.listen(key, "topic", callback)` 订阅。各 VM 的事件事务相互独立 |
| Rust 资源 | `register_resource` 的准备阶段只校验参数并返回工厂。提交时工厂创建资源，取消、替换或卸载时 Rust 调用 `Drop` |
| 文本通道 | `Host::register_channel("draft", "")` 提供 `draft.read`、`draft.write`、`draft.changed` 三个独立权限。值是最大 64 KiB 的 UTF-8 字符串，归当前窗口所有 |

通道写入使用 `host.action("draft.write", text)`，读取使用 `host.call("draft.read")`，变化通知使用 `host.listen("feed", "draft.changed", callback)`。同一次轮询前的多次写入会合并为最终值。相同值不会触发新的通知。反馈链在 16 轮内没有稳定时报告错误并停止继续派发，本轮已提交的其他 VM 不会回滚。

自定义宿主可等待 `runtime.updates().changed().await`，或在已有同步事件循环里使用 `try_changed()`。收到通知后在 UI 线程调用 `runtime.poll()` 并显示最新快照。`runtime.resources()` 分列后台任务、定时器、订阅和资源句柄。`pending_tasks()` 还包含待广播的通道变化。GPUI 后端自动处理这些步骤。

## 信任边界

- 根应用默认是受信任的。可用 `Host::restricted(["name"])` 缩减注册表。模块默认没有宿主权限，使用 `Module::grant` 显式开放。插件清单还须与宿主的插件授权表匹配。授权集合变化会冷启动对应 VM。
- 受限脚本看不到系统文件、网络、调试库、动态编译或打印入口。每次生成快照都会检查本地图片、自动聚焦和全局快捷键。控件仍支持用户主动编辑、粘贴和键盘输入。把授予模块的数据视为模块可读。
- 每个窗口最多同时声明 24 个模块。每个受限 VM 的 Luau 堆上限为 16 MiB，普通 VM 为 64 MiB。执行预算按 Luau 中断回调计数，默认 200 万次。每个 VM 最多 64 个已提交的资源键，单次事务限制 512 条普通命令。UI 节点与稳定化限制见[应用 API](API.md)。
- 这是进程内权限隔离。Rust 回调耗时、外部资源、原生库内存、主动授权带来的副作用都超出 Luau 堆和中断预算。使用前要审核宿主能力、项目目录和插件来源。面对不可信第三方代码，还需要独立进程、操作系统限制和分发校验。
