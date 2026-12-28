"""Task-oriented tutorials. All complete code samples come from tested files."""
from catalog import HERE, Page, sample, ref, code
from release import DOWNLOAD, RELEASE, VERSION

GUIDES = []


def guide(slug, title, summary, expectation, body, keywords, related, prefix=""):
    mode = "project" if slug == "project" else "script"
    file = HERE / ("project/src/main.luau" if mode == "project" else f"examples/{slug}.luau")
    markdown = prefix + sample(slug, title, mode, file, expectation) + "\n" + body
    GUIDES.append(Page("guides/" + slug, title, summary, markdown.strip(), section="使用指南",
                       keywords=keywords, mode=mode, related=related))


guide("first-window", "第一个窗口", "从一个 Luau 文件开始，运行一个能点击、能计数的桌面窗口。",
      "首次打开显示「已参观 0 个展厅」。点击「参观下一间」，计数会加一。",
      f"""## 理解这段代码

1. `require("ui")` 取得框架提供的界面模块。入口可以直接返回一个控件，也可以返回 `ui.app` 来设置标题、宽、高和根节点。
2. `ui.Column` 按顺序排列两个子节点。将子节点写在 Luau 表的数组部分，属性用具名字段。`style.padding` 设置内边距，`gap` 设置子节点间距。
3. `ui.state(0, "visited")` 创建计数状态。`onClick` 只负责更新它，`ui.binding` 读取最新值并生成文字。
4. 用 `dev` 打开脚本，将按钮文案改为「下一站」后保存。兼容的命名状态可以随热更新保留。

## 在浏览器里打开同一份脚本

下载上方的示例后，执行 `louvre dev first-window.luau --web`，在浏览器里打开终端给出的网址。修改文案并保存，页面会重新加载，计数从零开始。用 `louvre build first-window.luau --web --single-file` 导出 `dist/web.html`，即可离线使用。

查看{ref("Web 打包手册", "reference/web")}了解静态部署和项目入口。可在 [Prisme 图录](https://linghechen.github.io/louvre-prisme/#collection) 试用实际打包的界面。

## 看不到窗口时

`check` 仅校验应用。请使用 `run` 或 `dev` 打开窗口。桌面程序需要图形环境，Linux 还需可用的 GPU 驱动和 X11 或 Wayland。排查命令、系统要求和发行包签名状态见{ref("CLI 手册", "reference/cli")}。
""", "开始 快速上手 入门 运行 热更新 打包 安装 下载 macOS Windows Linux Hello World tutorial starter check dev build",
      ("guides/project", "guides/state", "components/button"),
      f"""## 安装桌面 CLI

从 [GitHub Releases]({RELEASE}) 下载与你的系统和 CPU 匹配的 {VERSION} 压缩包，对照 [SHA256SUMS]({DOWNLOAD}/SHA256SUMS) 核对后完整解压。支持 Apple Silicon、Intel Mac、Windows x64 和 Linux x64。运行以下 Luau 示例无需另装 Rust 或 Luau。

将主程序 `louvre` 和兼容入口 `louvre-ui` 保留在同一目录，Windows 下两个文件均以 `.exe` 结尾。打开终端，在解压目录运行安装包内的示例。

| 平台 | 命令 |
| --- | --- |
| macOS / Linux | `./louvre dev examples/hello.luau` |
| Windows PowerShell | `.\\louvre.exe dev examples\\hello.luau` |

以下教程假设 `louvre` 已在 PATH 中。如果没有配置，可以用 CLI 的完整路径替换命令名。保留压缩包内的运行时和资源。

""")

guide("project", "从脚本到项目", "拆分多个文件，用 louvre.toml 组织入口、模块和自定义命令。",
      "两个展厅共用一套横排布局。名称靠左，楼层靠右。",
      f"""## 项目结构

`louvre new gallery` 可以创建项目骨架。上方示例已经包含完整文件，使用下载的工程时不必再创建。配置中的 `entry` 相对于项目根目录，`require("./exhibit")` 相对于当前脚本。同一工程只用一种入口方式，运行时把项目目录传给 CLI。

`exhibit` 是一个普通 Luau 函数，调用两次就创建两个布局。需要独立缓存和挂载钩子时，请用{ref("带键的组件", "guides/lifecycle")}。

## 自定义命令

在工程根目录执行下面的命令，会运行 `[scripts]` 内的 `verify`。示例配置使用 PATH 中的 `louvre`。也可以直接执行 `louvre check .`。
{code("sh", "louvre run verify")}
## 添加资源和依赖

图片需列入 `[package].assets`。外部包通过 CLI 加入项目后，使用 `require("包名")` 导入。保留项目的锁文件，确保其他开发者拿到相同依赖。单文件模式不读取旁边的项目配置。
""", "项目目录 louvre.toml require new scripts 自定义命令 模块 打包 多文件 assets config",
      ("components/image", "reference/packages", "reference/cli"))

guide("state", "状态与绑定", "用 state 保存数据，用 computed 计算票价，用 binding 刷新文字。",
      "每次点击「加一张」，票数增加一张，总价按每张 12 欧元重新计算。",
      """## 选择合适的写法

- 需要被事件写入的值交给 `ui.state`。用 `:get()` 读取，用 `:set(next)` 替换。
- 需要多处复用的计算交给 `ui.computed`。它会追踪计算函数实际读取的依赖。
- 在属性上直接传入状态，或用 `ui.binding(function() ... end)` 格式化。只在初始化时拼接一次的字符串不会跟随状态改变。
- 多个相关更新可以放进 `ui.batch`。事件回调已经自动批处理。不要在渲染、计算和绑定函数里修改状态。

## 更新表数据

表数据要替换引用。以下代码放在应用初始化阶段，调用 `addTicket` 的位置可以是一个按钮事件。
""" + code("luau", """local ui = require("ui")
local tickets = ui.state({ "成人票" })
local function addTicket(name)
    local nextTickets = table.clone(tickets:get())
    table.insert(nextTickets, name)
    tickets:set(nextTickets)
end""") + """
需要热更新时保留的命名状态，在初始化阶段使用唯一键声明。控件 `id` 标识事件目标，组件 `key` 标识实例，两者和状态键有各自的用途。
""", "ui.state state.new ui.binding ui.computed ui.batch memo 响应式 状态管理 派生 观察",
      ("guides/form", "modules/state", "guides/lifecycle"))

guide("form", "表单与输入", "绑定姓名和勾选状态，用一个校验条件同时控制提交和禁用。",
      "先填写姓名，再勾选参观须知。按钮变为可用。按回车或点击「预约」都能提交。",
      """## 输入、校验和提交

`model` 接收可写的 `State<string>` 或 `State<boolean>`，把状态对象传进去，保留读写能力。`disabled` 是只读属性，可使用绑定。`label` 为辅助技术提供控件名称。

校验逻辑放在 `ready` 里，拒绝空白姓名。提交函数会再次检查条件，避免输入框回车绕过按钮的禁用状态。

## 输入体验

为输入控件保留稳定的 `id`。需要记录输入完成的时机可以用 `onSubmit`，要跟踪文本变化可以用 `onChange`。多行内容用 `ui.TextArea`。实际编辑时可在桌面窗口中验证中文组合输入、选区和剪贴板操作。
""", "表单 校验 输入法 中文 IME model disabled onSubmit onChange 回车",
      ("components/input", "components/checkbox", "components/text-area"))

guide("theme", "布局与主题", "用 Row、Column 和 Spacer 对齐内容，切换浅色与深色主题。",
      "拨动「深色」开关，标题、背景和次要文字按主题令牌切换。",
      """## 布局从父容器开始

`ui.Column` 纵向排列标题栏、分割线和正文。`ui.Row` 横向排列标题、弹性间隔和开关，`ui.Spacer()` 占据剩余空间。`gap` 是子节点之间的间隔，`style.padding` 是容器内边距。

## 样式和颜色

样式字段使用 `font_size`、`align_items` 这样的名称。布局尺寸使用逻辑像素。`"$accent"`、`"$muted"` 和 `"$background"` 是主题令牌，在事件中调用 `ui.theme("dark")` 或 `ui.theme("light")` 切换。主题变化后，原来的状态仍可使用。
""", "样式 style padding 宽高 flex background font_size grow 主题 深色 light dark ui.theme",
      ("components/row", "components/column", "reference/controls"))

guide("lifecycle", "组件与生命周期", "挂载时启动计时器，卸载时释放，理解组件何时重新渲染。",
      "打开时秒数递增。关闭开关后计时器停止，再次打开会从保留的秒数继续。",
      """## 稳定的组件实例

在初始化阶段保留 `ui.component { key, render, ... }` 的返回值，让父节点复用它。`key` 在同一页面内唯一。每次渲染都构造新的描述对象会丢失相应缓存。`ui.component(fn)` 只是立即调用工厂函数。

`render` 可读取状态，禁止直接写入。`elapsed` 在组件外创建，所以关闭再打开仍有上一次的值。要在每次打开时重置，可在 `onMount` 中赋初值。

## 从挂载到清理

1. `onMount` 在组件首次出现时执行，可以返回清理函数。把订阅和计时器的建立放在这里。
2. 已有实例的快照改变后才会触发 `onUpdate`，同一事务内每个实例最多一次。
3. 离开时先执行挂载返回的清理函数，再执行 `onUnmount`。移除后再次挂载会创建新实例。

状态变化时，框架会跟踪依赖并复用未变化的快照。性能排查请区分 Luau 渲染次数、快照复用与实际桌面绘制次数。
""", "ui.component key render cache onMount onUpdate onUnmount timer 增量渲染 组件生命周期 清理 定时器",
      ("modules/timer", "guides/state", "reference/api"))

guide("async", "异步任务", "在点击事件中等待异步结果，避免重复触发和层层回调。",
      "点击「加载展讯」后按钮短暂禁用。约半秒后更新展讯并恢复按钮。示例使用本地计时器，不访问网络。",
      f"""## async 和 await 的位置

`async`、`await` 由运行时直接注入。写成 `async(function() ... end)`。Luau 没有 `async function()` 语法。其他能力按需导入，例如 `local task = require("task")`。

`task.sleep` 返回任务。`await` 在异步函数里等待任务完成。让事件函数发起工作，在异步函数中更新状态。不要在 `render` 或属性绑定里等待。

## 换成真实请求

{ref("http", "modules/http")} 需要安装原生扩展并在项目中声明网络权限。为实际请求处理失败、取消与恢复按钮的路径。任务的接口和错误处理见{ref("标准库", "reference/standard-library")}。
""", "async await task.sleep 异步 task callback 网络 回调",
      ("modules/globals", "modules/task", "modules/http"))

guide("routes", "页面与路由", "通过命名路由打开详情页，传入类型化参数并返回上一页。",
      "点击「前往 7 号展厅」，详情页显示「展厅 7」。点击「返回」回到展厅页。",
      """## 定义入口和参数

多页面应用给 `ui.app` 设置 `routes` 和 `initial`，省略 `root`。`ui.route` 将路由名称、路径和 `ui.page` 关联。`initial` 是初始路由名。

详情页的 `:number` 在 `params` 中声明为 `"int"`。`ctx.router:go("room", { number = 7 })` 使用路由名称和参数表，目标页从 `ctx.params.number` 取得整数。参数类型还支持 `"string"`。

## 页面上下文

`setup(ctx)` 返回该页的根节点。页面内可以使用 `ctx.router:back()`。需要在其他模块中访问路由时，查阅 `require("router")` 的函数签名。
""", "routes ui.route ui.page setup ctx.router 导航 页面 router.go 返回 路由参数",
      ("modules/router", "reference/api", "guides/lifecycle"))
