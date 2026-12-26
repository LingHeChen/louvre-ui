# Louvre UI · 应用开发与 API

本文介绍 v0.5.0 的 Rust 宿主和 Luau 界面接口。核心库提供 `ui`、`state`、`task`、`timer`、`router`、`event` 和 `host`，并注入 `async`、`await`。使用 `require("state")` 或 `require("@sdk/state")` 导入模块。桌面 CLI 还接入文件、环境、系统服务及选装扩展，详见[标准库](STANDARD-LIBRARY.md)。自行嵌入时由宿主决定开放哪些能力。控件属性、动画、布局、输入与无障碍见[控件与原生交互](CONTROLS.md)。

## 加载与渲染

- `Runtime::load(source)` 加载普通应用。`Host::load(source)` 使用已注册的宿主能力。成功返回时第一帧已通过校验，挂载钩子也已稳定。
- `runtime.frame()` 借用当前快照，`Frame::clone` 共享不可变节点。`frame.find(id)`、`root.walk`、`focus_order()`、`shortcut(chord)` 和 `node.semantics()` 用于渲染与测试。虚拟行不展开到节点树中。
- 实现 `Renderer`，定义 `type Output` 与 `present(&mut self, frame: &Frame)`，即可通过 `runtime.render(&mut renderer)` 接收快照。示例见 [embedded.rs](../crates/core/examples/embedded.rs)。
- `runtime.dispatch(id, event)` 校验控件身份、禁用状态、事件种类和值域。`Event` 包含 `Press`、`Text(String)`、`Submit`、`Value(f32)`、`Row { index, key }`。`runtime.shortcut("mod+g")` 找不到可用目标时返回 `Ok(false)`。
- `frame.revision` 随成功提交递增。`frame.scope` 变化时要丢弃当前应用的视图、输入和动画状态。相同作用域内按 `Rc::ptr_eq` 跳过未变子树。把后端实例与一份运行时配对。
- `frame.stats` 中 `passes` 表示本次达到稳定状态需要几次求值，`rendered_components` 是期间显式组件的渲染函数执行次数。`nodes` 与 `reused` 描述最后一轮 Rust 快照，与原生绘制次数分别统计。
- 桌面入口为 `louvre_gpui::run(runtime)`。需要从宿主替换窗口内容时，先创建 `Desktop::new()` 并取出 `handle()`，再调用 `desktop.run(runtime)`。`handle.reload(source)` 成功表示请求已入队。实际加载在窗口线程执行，失败时显示错误并保留当前页面。

加载多个源文件时使用 `Host::load_bundle`。独立扩展用 `Host::load_project` 或 `Runtime::mount_module`。窗口中的批量替换可以用 `DesktopHandle::update` 将闭包交给 UI 线程。详见[开发工具](DEVELOPMENT.md)、[模块生命周期](MODULES.md)和[插件注册表](PLUGINS.md)。

## 状态与组件

脚本返回单个控件、单个组件，或 `ui.app{ title, width, height, root }`。窗口默认标题为 `Louvre UI`，默认尺寸为 800 × 600 逻辑像素。脚本重载保留已打开的窗口尺寸。

```luau
local ui = require("ui")
local amount = ui.state(1, "quantity")
local price = ui.computed(function() return amount:get() * 29 end)
local total = ui.component {
    key = "total",
    render = function()
        return ui.Text { id = "total", text = "合计 ¥" .. tostring(price:get()) }
    end,
}
return ui.Row {
    gap = 12, total,
    ui.Button {
        "增加数量", id = "add", shortcut = "mod+g",
        onClick = function() amount:set(amount:get() + 1) end,
    },
}
```

| 接口 | 约定 |
| --- | --- |
| `ui.state(value, key?)` | `:get()` 读取，`:set(next)` 更新。表用新引用替换，例如先 `table.clone` 再修改。命名状态在应用初始化阶段声明，键需唯一 |
| `ui.binding(fn)` | 属性或单个子节点绑定到函数结果。属性也可直接使用状态或计算值 |
| `ui.computed(fn)`、`ui.memo(fn)` | 惰性收集实际读取的依赖。分支变化会移除过期依赖，相同结果可跳过下游求值 |
| `ui.invalidate(value)`、`ui.dispose(value)` | 显式使计算值失效或永久解除订阅。销毁后不能再次读取 |
| `ui.batch(fn, ...)` | 合并多次写入。批内显式读取能看到先前写入。事件和任务完成回调自动进入批处理 |
| `ui.component{ key, render, cache?, onMount?, onUpdate?, onUnmount? }` | 返回可复用描述。同一页面内键唯一。`cache = false` 会关闭该组件的缓存，嵌套在缓存父组件内也有效 |

初始化时创建并保留子组件对象，让父组件重复返回这个对象。动态列表按业务键保存组件，删除后重新挂载会创建新实例。反复构造组件描述会失去相应的渲染缓存。`ui.component(fn)` 立即调用工厂函数，需要独立生命周期时用带 `key` 的形式。

控件 `id` 与组件 `key` 分别要求唯一。交互、自动化和可重排的元素应显式提供稳定的 `id`。自动标识依赖树路径或位置，不能作为跨排序的业务标识。事件总是查询已提交的处理器索引，视觉内容不变时也能替换回调。

### 生命周期与失败恢复

1. 每次事件先记录状态写入并暂存任务及宿主动作，再生成候选 Luau 描述和 Rust 快照。渲染与属性绑定须只读，写状态会触发回滚。
2. 首次出现时父组件先于子组件执行 `onMount`，它可返回清理函数。现有实例快照改变时执行 `onUpdate`，同一事务内每个实例最多一次。钩子可以更新状态。
3. 离开时按逆序释放。每个实例依次调用挂载返回的清理函数和 `onUnmount`，注销对应异步任务、定时器、事件监听和 Rust 资源。相同键再次挂载时有新的任务归属。
4. 校验、渲染或钩子失败时，恢复框架记录的状态与已提交帧，丢弃候选任务和暂存动作。任意 Luau 表的原地修改、外部 I/O 和 Rust 闭包自身的副作用不在回滚范围内。
5. `runtime.unmount()` 消费运行时并报告清理错误。直接丢弃运行时也会清理。一次事务最多尝试 16 轮稳定化，常规 UI 树限制 5,000 个节点，根深度为 0，最大深度为 48。

### 路由

多页面应用用 `routes` 取代 `root`，并指定 `initial`。`setup(ctx)` 返回根节点，可访问 `ctx.data`、`ctx.params`、`ctx.router`。路由参数支持 `"string"` 和 `"int"`。

```luau
local ui = require("ui")
return ui.app {
    initial = "list",
    routes = {
        ui.route {
            name = "list", path = "/",
            page = ui.page { setup = function(ctx)
                return ui.Button { "查看详情", onClick = function()
                    ctx.router:go("detail", { id = 7 })
                end }
            end },
        },
        ui.route {
            name = "detail", path = "/detail/:id", params = { id = "int" },
            page = ui.page { setup = function(ctx)
                return ui.Button { "返回 " .. tostring(ctx.params.id),
                    onClick = function() ctx.router:back() end }
            end },
        },
    },
}
```

`router:export()` 与 `router:restore(stack)` 处理导航历史，`router:mount(route)` 注册路由。每次进入新页面都会建立新作用域。旧页面任务即使迟到也不会发给同键的新页面。

## Rust 宿主能力

所有名称共享一个命名空间，空名和重复注册会报错。常规入参和返回值使用 Serde。窗口线程上的查询应短小，耗时工作交给后台任务。

| Rust 注册 | Luau 调用 | 执行方式 |
| --- | --- | --- |
| `register` | `host.call(name, arg?)` | 同步纯查询，可在渲染时读取 |
| `register_rows` | `host.call(name, arg?)` | 返回 Rust 只读行源，用 `:len()` 获取总条数 |
| `register_action` | `host.action(name, arg?)` | 准备函数先校验输入，返回的 `FnOnce()` 在事务提交后执行 |
| `register_task` | `host.task(key, name, arg, done)` | 在工作线程执行，通过 `done(value, err)` 把结果或错误送回 UI 线程 |
| `register_event` | `host.listen(key, topic, callback)` | Rust 调用 `runtime.emit(topic, value)`，接收方在 UI 线程处理 |
| `register_resource` | `host.acquire(key, name, arg?)` | 事务提交后创建 Rust 资源，替换、取消或卸载时释放 |
| `register_channel` | `host.call("name.read")`、`host.action("name.write", text)`、`host.listen(key, "name.changed", callback)` | 每个运行时一份字符串，三种能力独立授权 |
| — | `host.after(key, ms, callback)` | 单次计时，延迟为 1 到 86,400,000 之间的整数毫秒 |
| — | `host.cancel(key)` | 取消当前实例对应键的任务、定时器、监听或资源 |

```rust
let mut host = louvre_ui::Host::new();
host.register_task("text.length", |s: String, token| {
    if token.is_cancelled() {
        return Err(louvre_ui::Error::new("cancelled"));
    }
    Ok(s.chars().count())
})?;
```

```luau
local ui, host = require("ui"), require("host")
local result = ui.state("尚未计算")
return ui.Column {
    ui.Text { text = result },
    ui.Input {
        model = ui.state(""),
        onChange = function(value)
            host.task("length", "text.length", value, function(n, err)
                result:set(err or tostring(n))
            end)
        end,
    },
}
```

- 动作、启动与取消任务放在事件、生命周期或任务完成回调里。相同组件实例与相同任务键只保留最后一次请求。已有请求在新事务失败时继续有效。
- 每个运行时的根应用和全部模块共享最多 4 个并行工作线程。每个 VM 允许最多 64 个仍在使用的键，任务、定时器、订阅和资源共用名额。替换脚本沿用同一并发额度。Rust 任务应在昂贵步骤之间检查 `Cancellation::is_cancelled()`。取消会丢弃回调，已运行的线程需要自行退出。
- 自定义宿主在自己的事件循环中等候 `runtime.updates().changed().await`，然后在 UI 线程调用 `runtime.poll()` 并渲染最新帧。只使用一个唤醒接收方，通知会合并。测试也可以手动轮询。GPUI 后端已处理唤醒。
- `runtime.reload(source)` 先在新 VM 迁移键和类型匹配的字符串、布尔值与有限数字，构建有效首帧后清理旧实例。`Err` 表示未切换，`Ok(None)` 表示切换完成，`Ok(Some(error))` 表示已切换且旧实例清理有警告。两份脚本不共享全局变量。
