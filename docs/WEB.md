# 从 Luau 导出 Web 应用

从 [v0.6.0 下载页](https://github.com/LingHeChen/louvre-ui/releases/tag/v0.6.0) 选取本机架构，完整解压后运行 `louvre`。Windows 使用 `louvre.exe`。导出过程使用 CLI 自带的 Luau、WebAssembly 和浏览器渲染器，无需另装 Rust、Node.js 或 npm 包。

## 用一个文件开始

将以下内容存成 `counter.luau`，在同一目录中执行 `louvre build counter.luau --web --single-file -o counter.html`。双击生成的文件，单击按钮，数字会在本地更新。这个脚本也能作为桌面程序使用。

```luau
--!strict
local ui = require("ui")
local count = ui.state(0)

return ui.app{
    title = "Count",
    root = ui.Column{gap=16, style={padding=28},
        ui.Text{id="value", text=ui.binding(function()
            return tostring(count:get())
        end), web={tag="h1", live="polite"}},
        ui.Button{"Add one", id="increment", style={width=130},
            onClick=function() count:set(count:get()+1) end},
    },
}
```

| 目的 | 命令 |
| --- | --- |
| 检查语法、Web 入口、依赖与资源 | `louvre check counter.luau --web` |
| 保存修改后重载浏览器页面 | `louvre dev counter.luau --web` |
| 在指定本机端口运行一次构建 | `louvre run counter.luau --web --port 8080` |
| 导出静态站点 | `louvre build counter.luau --web -o public` |
| 导出单个 HTML 文件 | `louvre build counter.luau --web --single-file` |

`dev` 和 `run` 只监听 `127.0.0.1`。在浏览器里打开终端显示的 URL，按 Ctrl+C 关闭预览。开发模式监视源码、配置、依赖和声明的资源。构建失败时终端报告错误，页面继续使用上一次成功的输出。构建成功后整页刷新，内存状态重新初始化。浏览器执行期间的 Luau 错误显示在页面上。

### 试用分页表格

[下载 orders.luau](https://linghechen.github.io/louvre-ui/docs/examples/orders.luau) 并执行 `louvre dev orders.luau --web`。脚本按需生成 50,000 笔模拟订单，每次通过 `ui.rows` 交给表格 1,000 行。聚焦表格，用 `Home` 和 `End` 在页内跳转，再用「下一页」切换行源。`louvre run orders.luau` 在桌面运行同一份脚本。详见 [Table 示例](https://linghechen.github.io/louvre-ui/docs/components/table/)。

## 用完整项目开始

在 CLI 解压目录试用 [Pigment](../examples/web)。它包含 1,024 行颜色数据、SVG 动画和一个 CSS 下载按钮。[桌面入口](../examples/web/src/main.luau) 和 [Web 入口](../examples/web/src/browser.luau) 都调用 [同一份调色板组件](../examples/web/src/palette.luau)。

```sh
louvre dev examples/web --web
louvre build examples/web --web
louvre build examples/web --web --single-file -o Pigment.html
```

已有项目可以保留默认的 `entry`。如果桌面程序用到操作系统接口，增加 `[web].entry` 将平台代码放到两个入口里。入口最好只负责传递窗口宽度、下载等能力，让业务状态和控件使用普通 Luau 模块。

```toml
entry = "src/main.luau"

[scripts]
preview = ["louvre", "dev", ".", "--web"]
site = ["louvre", "build", ".", "--web", "--force"]
offline = ["louvre", "build", ".", "--web", "--single-file", "--force"]

[web]
entry = "src/browser.luau"
title = "我的展览"
description = "作品和展期"
lang = "zh-CN"
icon = "assets/mark.svg"
assets = ["assets/poster.webp"]

[web.files]
"readme.txt" = "public/readme.txt"
```

`[web]` 的配置项均可省略。项目有依赖时先执行 `louvre sync --locked`，然后在项目中运行 `louvre run preview` 或 `louvre run site`。`louvre check . --web --types` 还会调用单独安装的 `luau-analyze` 检查项目源码。静态检查能定位不支持的直接依赖，动态导入和具体控件的交互请在真实浏览器中验证。

## 交付与缓存

- `--web`、`--target web` 和 `--format web` 等价。`package` 和 `build` 共用参数。默认输出在脚本所在目录或项目根目录的 `dist/web/`，单文件模式为 `dist/web.html`。
- 静态站点使用相对 URL。发布整个输出目录，保留前导点文件、带摘要的资源和许可文件。服务器要通过 HTTP(S) 返回 JavaScript MIME 类型。不要仅复制 `index.html` 或双击目录里的入口。静态托管支持子目录，例如 GitHub Pages。先上传新资源，最后切换入口，旧资源待缓存过期后再清理。
- `--single-file` 把 VM、应用、图片和下载文件装入 HTML。离线打开需要支持 WebAssembly、Web Worker、Blob 和 gzip `DecompressionStream` 的现代浏览器。剪贴板仍受浏览器对来源和用户手势的限制。
- 重新构建需显式添加 `--force`。站点目录有未跟踪的文件或手动修改时会拒绝替换。单文件模式会替换指定的 HTML，请用专门的输出路径。
- `--optimize=auto` 从选定入口剪枝，静态分析不确定时保留完整脚本包。`--optimize=none` 用于诊断。Web 包含应用源码，发布前检查内容，切勿在脚本中保存私钥或服务端密钥。`[env].public` 明确列出可在浏览器分发的值。开发和生产读取各自的环境文件，均不会把整个系统环境发送给网页。

## 浏览器里的运行方式

专用 Worker 运行 Luau Web 及与桌面共用的状态、组件、定时器、作用域和路由代码。Luau 快照把未变化的子树和表格行源标为可复用。主线程负责 DOM、SVG、键盘输入、组合文本、焦点、虚拟滚动及 Web Animations。`ui.component` 的稳定键和控件 `id` 也用于保留状态与派发事件。

| 能力 | Web 范围 |
| --- | --- |
| `ui`、`state`、`router`、`event`、`timer`、`task` | 共享 Luau 逻辑。全局 `async`、`await` 可直接使用。支持 `ui.rows`、`Table`、`VirtualList` 和 SVG 画布 |
| `collection`、`env`、`i18n`、`log` | 浏览器内执行。`env.platform` 为 `"web"`，`env.arch` 为 `"wasm32"` |
| `web` | 浏览器专用接口。用 `louvre help web` 查看离线类型 |
| `clipboard` | `[permissions] clipboard = true` 后可调用读写任务。用 `pcall` 处理浏览器拒绝 |
| `window`、`screen`、`app` | 单页窗口信息、尺寸与焦点事件、标题和应用元数据。屏幕使用页面视口，窗口列表只有 `main` |
| 纯 Lua / Luau 包 | 与桌面共享包解析、锁文件和包边界，例如 `json`、`classic`、`prisme`。包自身仍须只使用浏览器可用接口 |
| 原生依赖与桌面能力 | 不在浏览器中启动 Rust worker、插件、进程、文件系统、系统托盘、多窗口或原生网络包。`host` 仅提供有限的内部桥接，桌面自定义操作需拆分入口 |

选用 Web 目标后，渲染代码不调用 GPUI。字体排版、控件测量、系统菜单和快捷键可能随浏览器不同。打包产物对动态代码执行、资源和连接设有限制，不支持直接注入 HTML 或 JavaScript。

### web 模块

```luau
local ui = require("ui")
local web = require("web")

return ui.component{key="screen", render=function()
    local view = web.viewport()
    local pad = math.max(16, view.safeArea.left, view.safeArea.right)
    return ui.Column{style={padding=pad}, web={tag="main"},
        ui.Text{if view.width < 640 then "单栏" else "双栏", web={tag="h1"}},
        ui.Button{"保存", id="save", onClick=function()
            web.download("note.txt", "来自 Louvre UI")
        end},
    }
end}
```

- `web.viewport()` 读取响应式 `width`、`height`、`scale`、`theme` 和 `safeArea`。边距按 CSS 像素提供 `top/right/bottom/left`。
- `web.location()` 读取 `hash` 和去掉查询与片段的 HTTP(S) `base`。本地文件的 `base` 为空。`web.navigate("#item", "push")` 写入历史，`"replace"` 替换当前项。`web.back()` 返回上一项。导航会同步更新响应式地址，外部片段变化通过 `hashchange` 订阅。
- `web.on(name, fn)` 支持 `resize`、`hashchange`、`section`、`theme`、`focus`，返回取消订阅函数。`web.section=true` 的可见节点需要稳定的 `id` 才能用来跟踪当前段落。
- `web.focus(id, select?)`、`web.scrollTo(id, smooth?)`、`web.setTitle(text)` 操作当前页面。`web.download(filename, text)` 下载文本。`web.licenses()` 返回随应用分发的声明。

### 节点语义和资源

使用 `ui.Text{"标题", web={tag="h1"}}` 设置标题，`ui.Column{web={tag="section"}}` 声明区域。`web.style` 接受有限的下划线格式 CSS 属性，例如 `grid_template_columns`、`position`、`max_width`、`padding_inline`。长度数字换算为 px，百分比和 CSS 函数传字符串。普通控件的主题和颜色继续使用 `style`。更多字段见 [WebProps](../crates/cli/sdk/ui.luau) 和 [渲染器](../crates/cli/web/render.js)。

图片从 `package.assets`、`web.assets`、`web.icon` 和重复的 `--asset` 读取，应用中用 `ui.Image{src="assets/poster.webp", label="展览海报"}`。`web.files` 显式列出可公开下载的文件，文件名可使用英文字母、数字、点、短横线和下划线，扩展名支持 txt、md、luau、lvpk、zip、csv、pdf。`ui.Button{"下载", web={asset="readme.txt"}}` 创建下载链接。要分发项目用到的纯脚本包，可将 `"prisme.lvpk" = "@pkg/prisme"` 写进 `[web.files]`，CLI 会使用锁文件校验过的包。图片和下载文件各自有 32 MiB 预算。

完整实例见 [Prisme 展示站](https://linghechen.github.io/louvre-prisme/) 和 [Luau 源码](https://github.com/LingHeChen/louvre-prisme/tree/main/examples/prisme/src/web)。整个页面及交互通过 Louvre UI 构建。
