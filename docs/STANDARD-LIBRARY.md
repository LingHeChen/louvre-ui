# Louvre UI 标准库

以下接口适用于 v0.6.0 桌面 CLI。框架只额外注入 `async` 和 `await`。其余接口按职责导入，没有名为 `runtime` 的公共模块。31 个模块可以直接导入，另外 10 个通过包管理器添加。旧项目里的 `ui.state`、`ui.computed`、路由和 `host` 接口仍然有效。

浏览器应用另有 `require("web")`。平台差异、剪贴板和可用模块见 [Web 手册](WEB.md)。

## 先运行示例

在 [v0.6.0 CLI](CLI.md#下载与启动) 的解压目录执行。PowerShell 将 `./louvre` 换成 `.\louvre.exe`，关闭上一个窗口后再运行下一项。

```sh
./louvre dev examples/async.luau
./louvre dev examples/desktop
./louvre sync examples/network --locked --offline
./louvre dev examples/network
./louvre build examples/network
```

- [单文件示例](../examples/async.luau) 点击「并行加载」，两项任务按传入顺序返回。快速连点只触发最后一次。加载时再次点击可同时取消两项任务。
- [纸笺](../examples/desktop/src/main.luau) 编辑一段文字，打开独立预览窗口，试试右键菜单、复制和保存。草稿保存在当前应用的数据目录。
- [网络示例](../examples/network/src/main.luau) 点击「刷新」后访问 `https://httpbin.org/json`。再次点击可取消。安装时无需联网，实际请求需要网络。

单独的 `.luau` 文件可使用内置模块和应用私有目录。要声明外部访问、添加包或打开另一个脚本窗口，请使用 `louvre new my-app` 生成项目。以下命令假定 CLI 已在 PATH。

## 异步、状态和路由

`async` 是可调用的函数。`async(function() ... end)` 立即启动协程并返回任务句柄。需要重复调用时，把这段表达式放进普通函数。`async function()` 不是 Luau 语法。`await` 只能在异步任务内使用，等候期间窗口仍能处理输入。

```luau
--!strict
local ui = require("ui")
local state = require("state")
local task = require("task")
local timer = require("timer")

local text = state.new("准备就绪")
local start = timer.debounce(150, function()
    async(function()
        text:set("读取中…")
        local ok, result = pcall(function()
            local work = async(function()
                await(task.sleep(300))
                return "已完成"
            end)
            return await(task.timeout(work, 1000))
        end)
        text:set(if ok then result else tostring(result))
    end)
end)

return ui.Column {
    ui.Text {text = text},
    ui.Button {"开始", onClick = function() start() end},
}
```

| 内置模块 | 常用接口和行为 |
| --- | --- |
| `ui` | `app`、`Column`、`Row`、`Text`、`Button`、`binding`、组件与动画。见[控件手册](CONTROLS.md) |
| `state` | `new(value, key?)`、`computed`、`memo`、`batch`、`watch`、`effect`、`untrack`、`invalidate`、`dispose` |
| `task` | `sleep(ms)`、`nextTick()`、`defer(fn)`、`status`、`all`、`race`、`timeout`、`cancel`、`cancelled`、`onCancel`、`scope`、`run`、`fromCallback`、`wrap` |
| `timer` | `after(ms, fn)`、`interval(ms, fn)` 返回可取消的任务。`debounce` 在静默期结束后调用，`throttle` 在时间段开始时调用。`cancel(handle)` 取消计时 |
| `event` | `on(name, fn)`、`once(name, fn)` 返回退订函数。`emit(name, data)` 通知同一 VM 的订阅者，返回通知数。跨窗口用 `window.post` |
| `router` | `page`、`route`、`mount`、`go`、`back`、`current`、`export`、`restore`，沿用现有路由和历史记录格式 |
| `host` | Rust 宿主注册的查询、动作、资源、事件与任务。见[宿主接入](API.md) |

同一窗口中，`router` 管理页面切换，`state` 负责响应式更新，`store` 用于异步读写本地数据。如需把跨页共享的状态、派生值和操作放在一个模块中，可安装 [statekit](PACKAGES.md#跨页面共享状态)，按需选择要保存的字段。

`state.watch(source, fn, immediate?)` 可监听状态、计算属性或取值函数，回调收到新值与旧值。`state.effect(fn)` 跟踪执行时读取的状态。若 `fn` 返回清理函数，会在下次执行前和停止时调用。两者都返回停止函数。`state.untrack(fn)` 可临时读取状态而不订阅。组件卸载、脚本替换后，框架会清理该实例拥有的订阅、计时器、任务和系统注册。将需要保留的简单状态写成具名状态，例如 `state.new("", "draft")`。

- `task.status(handle)` 返回 `pending`、`fulfilled`、`rejected` 或 `cancelled`。等候失败的任务会抛错，把 `await` 放在 `pcall` 内处理。取消无法撤回已经提交的写入或已送达服务端的请求。
- `await(task.all({a, b}))` 按输入顺序给出每个任务的第一个结果，表的 `n` 字段记录总数。`task.race` 在最先完成的任务结束时取消其余任务。`task.timeout(handle, ms)` 超时会取消原任务。
- `local group = task.scope()` 后用 `group:run(fn)` 启动多项工作，`group:cancel()` 一并取消。`task.onCancel(fn)` 在当前任务取消时执行清理。`task.run(name, arg)` 调用异步宿主能力。
- `task.wrap(fn, self?)` 适配形如 `fn(key, ..., done)` 的旧接口。`done(result, error)` 的错误参数应为字符串或 `nil`。可选参数在回调前，省略时请显式传 `nil`。`task.fromCallback(function(key, done) ... end)` 适合自己编写适配器。
- 普通协程中的计算仍占用界面线程。文件、进程、网络等系统调用由宿主调度。不要在界面代码里忙等，较重的计算可以封装为[原生扩展](PACKAGES.md)。

## 运行环境和配置

`env` 与 `app` 可直接导入。`env.platform` 为 `macos`、`windows` 或 `linux`，`env.arch` 为 `arm64` 或 `x64`。`env.locale` 取系统语言。`app.name`、`app.version`、`app.identifier` 取应用信息，`app.louvreVersion` 为框架版本，`app.quit()` 请求退出整个应用。

```toml
# louvre.toml
[env]
public = ["API_URL"]
allow = ["APP_TOKEN"]

[env.defaults]
API_URL = "https://api.example.com"

[permissions]
network = ["https://api.example.com"]
```

```luau
local env = require("env")
local app = require("app")
local log = require("log")

local api = assert(env.get("API_URL"))
local port = env.get("PORT", "8080")
log.info(app.name, app.version, env.platform, env.arch, env.mode)
if env.has("APP_TOKEN") then
    log.debug("已配置访问凭据")
end
```

只有显式声明 `[env]` 才会读取项目根目录的环境文件。每行一个 `KEY=value`，可用引号和 `#` 注释，不执行命令或变量替换。各值均为字符串，判断布尔值请使用 `env.get("DEBUG") == "true"`。下面的加载顺序中后者覆盖前者。

| 场景 | 配置来源 |
| --- | --- |
| `dev` / `run` | `defaults` → `.env` → `.env.local` → `.env.development` → `.env.development.local`。`dev` 会监听变更 |
| `build` | `defaults` → `.env` → `.env.production`，只保留 `public` 列出的键。`.local` 文件不参与打包 |
| 实际启动 | 只读取 `allow` 列出的系统环境变量，若存在则覆盖配置。构建机的系统环境变量不会被自动写进成品 |

源码运行时 `env.mode == "development"` 且 `env.isDev` 为真，独立应用中 `env.mode == "production"` 且 `env.isPackaged` 为真。`check`、`inspect` 和打包预检会求值首帧，`env.isPreview` 可区分预检与实际运行。把联网、文件选择和启动子进程放到按钮回调里，或在启动时加上 `if not env.isPreview then ... end`。

`public` 中的值可被成品使用者读取。请勿把凭据写入公开配置、源码、日志或资源。开发文件中的值对应用及它引入的代码可见。应用使用第三方包前请核对来源，原生程序具有当前系统用户的权限。

## 本地文件、数据和子进程

| 内置模块 | 常用接口 |
| --- | --- |
| `path` | `join(...)`、`normalize`、`isAbsolute`、`dirname`、`basename`、`stem`、`extname`、`sep`。`extname("a.txt")` 返回 `".txt"` |
| `dirs` | `appData()`、`cache()`、`temp()` 都是应用专属目录。`home()`、`project()`、`documents()`、`desktop()`、`downloads()`、`pictures()` 可能返回 `nil`。取得路径不会增加权限 |
| `fs` | `read`、`write`、`exists`、`stat`、`list`、`mkdir`、`rename`、`remove` 均返回任务。读写支持二进制字符串。`watch` 返回可取消的监听任务 |
| `time` | `now()` 为 Unix 毫秒时间戳，`monotonic()` 用于计算间隔。`format(ms?, "%Y-%m-%d", utc?)` 默认本地时间。`iso(ms?)` 与 `parse(text)` 使用 RFC 3339 |
| `log` | `debug(...)`、`info(...)`、`warn(...)`、`error(...)` 带时间戳和级别写到标准错误，每条最多 16 KiB |
| `process` | `exec(program, args?, timeout?)` 返回任务。`spawn` 返回句柄，使用 `child.status()`、`await(child.wait())`、`child.kill()` |
| `store` | `get(key, default?)`、`set(key, value)`、`delete(key)` 返回任务，保存可用 JSON 表达的数据。同一应用的窗口共享存储 |

```luau
local fs, dirs, path = require("fs"), require("dirs"), require("path")
local store, log = require("store"), require("log")

async(function()
    local file = path.join(dirs.appData(), "note.txt")
    await(fs.write(file, "山间小记"))
    local text = await(fs.read(file))
    await(store.set("lastNote", {file = file, bytes = #text}))
    local note = await(store.get("lastNote"))
    log.info(note.file, note.bytes)
end)
```

- 相对路径以 `dirs.appData()` 为起点。文件读写上限为 8 MiB，`list` 最多列出 10,000 项。`write` 先写同目录临时文件再替换目标。`remove` 只删除普通文件。`rename` 拒绝覆盖已有目标。
- `fs.watch(file, function(kind, info) ... end, intervalMs?)` 按文件大小和修改时间轮询。事件为 `created`、`changed`、`removed`，间隔默认 250 毫秒，最少 25 毫秒。用 `task.cancel(handle)` 停止。它不递归跟踪目录树。
- 应用存储位于 `LOUVRE_HOME` 指向的目录下，默认 `~/.louvre-ui`。开发项目和成品分别保存数据，建议填写稳定、唯一的 `[package].identifier`。`store` 使用文件锁和原子替换保护单次操作，多个独立调用不构成事务。敏感凭据请交给专门的凭据存储。
- `process` 只启动获准的绝对路径，Windows 限定 `.exe`。参数为字符串数组，不经过 shell。工作目录是应用数据目录。超时单位为毫秒，默认 30 秒，上限 1 小时。结果有 `code`、`success`、`stdout` 和 `stderr`，每个输出流限制 1 MiB。子进程拥有系统用户权限，谨慎授权可执行任意命令的程序。

## 数据转换与查询

| 模块 | 安装方式 | 常用接口 |
| --- | --- | --- |
| `toml` | 内置 | `parse` / `decode`、`stringify` / `encode` |
| `url` | 内置 | `parse`、`join`、`encode`、`decode`、`params(table)`、`query(text)`。`parse` 返回 `origin`、`path`、`params` 等字段 |
| `base64` | 内置 | `encode(bytes)`、`decode(text)`，支持包含零字节的字符串 |
| `uuid` | 内置 | `v4()` 或 `new()` |
| `collection` | 内置 | `map`、`filter`、`groupBy`、`reduce`、`unique`、`sortBy` |
| `json` | `louvre add json --offline` | 原版 `rxi/json.lua` 的 `encode`、`decode` |
| `regex` | `louvre add regex --native --offline` | `isMatch`、`find`、`findAsync` |
| `sqlite` | `louvre add sqlite --native --offline` | `open`，数据库对象支持 `:execute`、`:query`、`:queryAsync`、`:close` |
| `csv` | [从发行索引安装](PACKAGES.md) | `parse`、`encode`、`parseAsync` |

v0.6.0 提供 `await(task.run("native.prewarm", {package = "regex"}))` 和 `await(task.run("native.batchAsync", request))`。只在需要提前启动或聚合同一包的多个操作时使用。直接使用 `regex` 或 `sqlite` 仍然会按需启动。请求格式、部分失败处理与进程隔离见[预热与批量请求](PACKAGES.md#预热与批量请求)。

```luau
local task, sqlite = require("task"), require("sqlite")
local db = sqlite.open(":memory:")
local query = task.wrap(db.queryAsync, db)
async(function()
    local rows = await(query("SELECT ? AS amount", {412}))
    db:close()
    assert(rows[1].amount == 412)
end)
```

## HTTP、WebSocket 与流

在项目目录中安装需要的服务。`add` 修改清单和锁文件。服务和类型定义随对应平台的 CLI 分发，网络访问必须另外声明。

```sh
louvre add http --native --offline
louvre add ws --native --offline
louvre add sse --native --offline
louvre add tcp --native --offline
louvre add udp --native --offline
```

```toml
# 合并到已有的 [permissions]，只保留实际访问的目标
[permissions]
network = ["https://httpbin.org", "wss://example.com", "tcp://127.0.0.1:7000", "udp://127.0.0.1:7001"]
```

```luau
local http, log = require("http"), require("log")
local function refresh()
    return async(function()
        local ok, result = pcall(function()
            local res = await(http.get("https://httpbin.org/json", {
                headers = {Accept = "application/json"}, timeout = 10000,
            }))
            assert(res.ok, "HTTP " .. tostring(res.status))
            return res.json().slideshow.title
        end)
        if ok then log.info(result) else log.error(result) end
    end)
end
```

将 `refresh` 绑定到按钮。请求失败可以用 `pcall` 处理，`task.cancel(refreshHandle)` 可以取消。HTTP 4xx、5xx 仍返回响应对象，需要检查 `res.ok` 或 `res.status`。`res.json()` 可直接解析响应，无需另加 `json` 包。

| 服务 | 操作 |
| --- | --- |
| `http` | `get`、`post`、`put`、`patch`、`delete`、`head`、`options`、`request(method, url, options?)`。可传 `headers`、`cookies`、`query`、`timeout`、`proxy`。请求体在 `json`、`form`、`body` 中选一种 |
| `http` 文件 | `upload(url, file, options?)` 默认 multipart，支持 `field`、`fields`、`filename`、`mime` 与 `raw`。`download(url, file, options?)` 只在 2xx 后写入文件。两者受 `fs` 目录权限限制 |
| `ws` | `await(ws.connect("wss://example.com/feed"))` 返回连接。`:send(data, binary?)`、`:receive()`、`:close()` 均返回任务。接收时第二个返回值表示二进制帧 |
| `tcp` / `udp` | `connect("tcp://127.0.0.1:7000")` 或 `connect("udp://127.0.0.1:7001")`。连接可用 `:write(bytes)`、`:read(limit?)` 或 `:send`、`:receive`，最后 `await(conn:close())` |
| `sse` | `connect(url, {lastEventId = "42"})` 使用 HTTP(S)。`await(stream:next())` 返回 `event`、`data`、`id`、`retry`。由应用决定是否重连，结束后 `await(stream:close())` |

```luau
local ws = require("ws")
local function exchange()
    return async(function()
        local socket = await(ws.connect("wss://example.com/feed", {timeout = 5000}))
        local ok, reply = pcall(function()
            await(socket:send("hello"))
            return await(socket:receive())
        end)
        await(socket:close())
        if not ok then error(reply) end
        return reply
    end)
end
```

请替换示例中的服务器和允许列表。`network` 按协议、主机、端口匹配，允许同一来源下的不同路径。配置不接受路径、查询、账号密码或片段。HTTP 不自动跟随重定向。HTTP 和 SSE 的显式代理也需要单独授权，可使用 HTTP(S)、SOCKS5 或 SOCKS5H。默认超时为每次操作 30 秒，可设为 1 到 3,600,000 毫秒。HTTP 请求体和响应体各限 8 MiB，流式消息上限 1 MiB。连接读到结尾时返回 `nil`。

响应含 `status`、`ok`、`headers`、`cookies`、`setCookies`、`size`、`body` 和 `text`。请求之间按需传递 Cookie。成功下载时内容写入 `path` 指向的文件，内存中的正文为空。

## 窗口与系统集成

除 `tray` 外，下表模块均可直接导入。部分操作还需要在 `louvre.toml` 里授权。传给 `window.open` 的脚本是独立入口，每个窗口有自己的状态和 VM。窗口间传输可序列化的数据，不要传函数、任务或连接。

| 模块 | 接口 |
| --- | --- |
| `window` | `id`、`list()`、`info(id?)`、`open(entry, options?)`、`setTitle(title, id?)`、`resize(w, h, id?)`、`focus`、`minimize`、`maximize(enabled?, id?)`、`fullscreen(enabled?, id?)`、`close` |
| `window` 消息 | `post(id, data)`、`onMessage(function(data, from) ... end)`、`on(kind, fn)`。事件有 `message`、`closed`、`focus`、`resize`、`theme` |
| `dialog` | `open`、`openMany`、`save`、`directory`、`message`、`confirm`。单选取消返回 `nil`，多选取消返回空列表 |
| `clipboard` | `readText()`、`writeText(text)`，也可写作 `read`、`write` |
| `notification` | `show(title, body?)`。实际显示取决于系统的通知策略 |
| `tray` | `louvre add tray --native --offline` 后使用 `create({items = items, tooltip = "纸笺"}, handler)`。可选 `icon` 为 PNG 字节串 |
| `menu` | `set(items, handler, title?)`、`bar(groups, handler)`、`context(items, handler)`。`await(menu.popup(items))` 返回选中项 ID 或 `nil` |
| `shortcut` | `register(chord, fn)` 注册应用内快捷键，`global(chord, fn)` 注册系统快捷键。`mod` 在 macOS 上为 ⌘，其他平台为 Ctrl |
| `shell` | `openUrl(url)` 打开 HTTP(S) 页面，`open(path)` 打开已授权的文档，`reveal(path)` 在文件管理器中显示 |
| `screen` | `list()`、`current()`，可读 `x`、`y`、`width`、`height`、`primary`、`current` 等字段和可用的缩放比例 |
| `system` | `info()` 同步获得操作系统、CPU 和内存信息。`battery()`、`batteries()`、`theme()` 返回任务，`onTheme(fn)` 订阅外观变化。没有电池时 `battery()` 的结果为 `nil` |
| `i18n` | `add(locale, messages)`、`locale()`、`setLocale`、`setFallback`、`t(key, values?)`。先查当前地区，再查语言和后备语言，缺失则返回键名 |

```luau
local window, dialog, fs = require("window"), require("dialog"), require("fs")

local function preview()
    async(function()
        local file = await(dialog.open({label = "选择文本文件"}))
        if not file then return end
        local content = await(fs.read(file))
        local id = await(window.open("src/reader.luau", {width = 520, height = 560}))
        await(window.post(id, {text = content}))
    end)
end

return require("ui").Button {"预览", onClick = preview}
```

```luau
-- src/reader.luau
local ui, state = require("ui"), require("state")
local window, i18n = require("window"), require("i18n")
i18n.add("zh", {empty = "等候{name}…"})
i18n.setFallback("zh")
local content = state.new("")
window.onMessage(function(data, _from) content:set(data.text) end)
return ui.Text {text = ui.binding(function()
    return if content:get() == "" then i18n.t("empty", {name = "正文"}) else content:get()
end)}
```

菜单、托盘和快捷键的注册任务成功后返回解绑函数。事件订阅则直接返回退订函数。`menu.bar` 使用一组 `{label = "文件", items = ...}`。macOS 主窗口和 Windows 使用系统菜单栏，Linux 及 macOS 子窗口在 GPUI 中渲染菜单。右键菜单支持键盘选择和取消。全局快捷键可能已被其他应用占用，Linux 全局热键依赖 X11，托盘需要桌面提供相应的服务。

```luau
local menu, shortcut, log = require("menu"), require("shortcut"), require("log")
local items = {{id = "refresh", label = "刷新"}}
local function refresh() log.info("刷新") end
if not require("env").isPreview then
    async(function()
        local _unbind = await(shortcut.register("mod+r", refresh))
        local _remove = await(menu.context(items, function(id)
            if id == "refresh" then refresh() end
        end))
        -- 需要提前释放时调用 _unbind() 和 _remove()
    end)
end
```

## 权限速查

以下为配置格式示意，请按实际需要选取。各项默认关闭。项目自身的设置与[插件授权](PLUGINS.md)相互独立，插件不能直接调用应用的系统能力。权限是框架接口上的访问控制，无法隔离开发者执行的项目脚本或第三方原生程序。

```toml
[permissions]
read = ["documents", "project"]
write = ["downloads"]
network = ["https://api.example.com"]
process = ["/usr/bin/whoami"]
dialog = true
clipboard = true
notification = true
shell = true
shortcut = true
tray = true
```

- `read` 和 `write` 支持 `desktop`、`documents`、`pictures`、`downloads`。`write` 也包含读取。`project` 只允许源码运行时读取。`home` 不可作为整目录授权。路径不得通过 `..` 或链接越出授权范围。
- 系统对话框为当前窗口授予所选文件或目录的读取权限。保存对话框允许写入用户选中的文件，不开放相邻文件。一般的文档编辑器可以只开 `dialog`，由用户选择要读写的文件。
- `shortcut` 仅控制全局快捷键，`tray` 还需安装同名包。`shell.openUrl` 使用系统浏览器，应用自己发起的 HTTP 请求受 `network` 控制。
- `process` 用目标机器的绝对路径，Windows 示例为 `process = ['C:\Windows\System32\whoami.exe']`。优先选择专用工具并限制传入参数。

## 类型和发布

`louvre check --types` 调用本机 `luau-analyze`。CLI 在临时副本中注入异步函数签名并解析 `require("state")`、`require("@sdk/state")` 和项目包名，不改动源文件。为编辑器运行 `louvre sdk .` 获取[内置接口定义](../crates/cli/sdk)。原生包的类型随安装写入 `.louvre/`。运行时的 `await` 支持多个返回值，静态类型 `Task<T>` 描述第一项。

v0.6.0 发行包内置 12 个运行时模板，其中 8 个包含完整控件，另 4 个用于仅需基础控件的应用，可按需链接内置正则或 SQLite。`build` 默认按入口可达的依赖选择一套，按需加入原生工作程序。`louvre analyze` 可以追踪每项依赖，`louvre build --optimize=size` 还可用 Rust 逐项编译所需的标准库和网络服务。模块之间的依赖会自动补齐，权限仍需显式授予。详见[按需打包](OPTIMIZATION.md)。给用户分发的是 `dist/` 下的应用，无需携带开发 CLI、包缓存或 Rust 工具链。详见[平台打包与签名](CLI.md#打包与分发)和[扩展包索引](PACKAGES.md)。
