"""Descriptions and small call sites paired with the SDK's actual Luau definitions."""
from dataclasses import dataclass
from components import ROOT
from release import DOWNLOAD


@dataclass(frozen=True)
class Library:
    name: str
    label: str
    section: str
    summary: str
    example: str
    permission: str = ""
    source: str = ""
    install: str = ""

    @property
    def path(self):
        return "modules/" + self.name

    @property
    def group(self):
        if self.name == "web":
            return "仅 Web"
        if self.name == "globals":
            return "全局函数"
        return "项目依赖" if self.install else "内置模块"

    @property
    def definition(self):
        path = self.source or f"crates/cli/sdk/{self.name}.luau"
        data = (ROOT / path).read_text(encoding="utf-8").strip()
        if not path.endswith("/index.luau"):
            data = "\n".join(line for line in data.splitlines() if not line.startswith("--"))
        return data.replace('require("./', 'require("@sdk/')

    @property
    def snippet(self):
        prefix = "" if self.name == "globals" else f'local {self.name} = require("{self.name}")\n'
        return prefix + self.example


LIBRARIES = []


def add(name, label, summary, example, permission="", source="", install=""):
    LIBRARIES.append(Library(name, label, group, summary, example, permission, source, install))


group = "界面与任务"
add("ui", "界面", "构建控件树、组件与路由。入口可以直接返回节点或 ui.app。",
    'return ui.Text { "你好，Louvre" }')
add("web", "浏览器", "仅 Web 目标可导入。读取视口、安全区和片段路由，控制焦点、滚动与下载。",
    '''local ui = require("ui")
return ui.component{key="responsive", render=function()
    local view = web.viewport()
    return ui.Text{string.format("%d × %d", view.width, view.height)}
end}''')
add("state", "状态与订阅", "创建可写状态和惰性计算。effect 与 watch 的返回值可用于停止订阅。",
    '''local count = state.new(1)
local double = state.computed(function() return count:get() * 2 end)
count:set(3)
assert(double:get() == 6)''')
add("globals", "async 与 await", "运行时直接注入两个全局函数。async 启动任务，await 只能在异步任务内使用。不需要导入 globals。",
    '''local task = require("task")
async(function()
    await(task.sleep(200))
    require("log").info("完成")
end)''')
add("task", "异步任务", "组合、等待与取消任务。需要返回多个结果时注意静态类型只描述第一项。",
    '''async(function()
    local ready = async(function() return 42 end)
    local value = await(task.timeout(ready, 1000))
    assert(value == 42)
end)''')
add("timer", "定时器与防抖", "延时、定时、节流和防抖以毫秒为单位。重复任务可用 timer.cancel(handle) 停止。",
    '''local search = timer.debounce(250, function(query)
    require("log").info(query)
end)
search("展览")''')
add("event", "事件总线", "在同一个运行时中发布与订阅事件。保留取消函数，离开时解除订阅。",
    '''local stop = event.on("picked", function(id)
    require("log").info(id)
end)
event.emit("picked", 42)
stop()''')
add("router", "页面导航", "在配置了 routes 的应用中使用。模块用点号调用，页面上下文里的 ctx.router 用冒号调用。",
    '''-- 在定义了 room 路由的按钮事件内调用
router.go("room", { number = 7 })''')
add("host", "宿主桥接", "调用 Rust 显式注册的能力。下面的查询依赖 Table 示例中的 tickets.list 行源。",
    '''local rows = host.call("tickets.list", 50000)
assert(rows:len() == 50000)''')

group = "环境与文件"
add("app", "应用信息", "读取应用名称、标识、版本与框架版本。app.quit() 会请求退出整个应用。",
    'local version = app.name .. " " .. app.version')
add("env", "运行环境", "读取平台、架构、区域和运行模式。系统环境变量要在 louvre.toml 的 [env] 中明确允许。",
    '''local platform = env.platform .. " / " .. env.arch
local greeting = env.get("GREETING", "你好")''')
add("log", "日志", "把诊断信息写入开发日志。避免记录令牌、密码或用户文件内容。",
    'log.info("界面已准备好")')
add("dirs", "常用目录", "返回应用数据和用户目录路径。获取路径本身不会授予额外的文件读写权限。",
    'local data = dirs.appData()')
add("path", "路径处理", "拼接、拆分和规范化路径，不读取文件内容。",
    'local file = path.join("notes", "today.txt")')
add("fs", "文件读写", "相对路径从应用的数据目录开始。外部路径由文件选择器或显式权限授权。",
    '''async(function()
    if await(fs.exists("draft.txt")) then
        local text = await(fs.read("draft.txt"))
        require("log").info(#text)
    end
end)''')
add("store", "键值存储", "异步读写应用自己的偏好设置。get 的第二个参数是缺省值。",
    '''async(function()
    local theme = await(store.get("theme", "light"))
    require("ui").theme(theme)
end)''')
add("process", "子进程", "只允许显式授权的绝对路径。参数传数组，不经过 shell。示例适用于存在该程序的系统。",
    '''async(function()
    local result = await(process.exec("/usr/bin/whoami", {}, 3000))
    require("log").info(result.success)
end)''', 'process = ["/usr/bin/whoami"]')

group = "数据处理"
add("base64", "二进制编码", "在 Luau 字符串与 Base64 表示之间转换。",
    'assert(base64.decode(base64.encode("Louvre")) == "Louvre")')
add("collection", "集合操作", "对数组执行映射、过滤、分组、归并、去重与排序。",
    '''local prices = collection.map({ 1, 2, 3 }, function(n)
    return n * 12
end)''')
add("i18n", "国际化", "按地区注册消息。查找时使用当前地区、语言与后备语言。",
    '''i18n.add("zh-CN", { welcome = "欢迎参观" })
i18n.setLocale("zh-CN")
local title = i18n.t("welcome")''')
add("time", "日期与时间", "获取时间、格式化日期和解析时间戳。测量间隔使用单调时钟。",
    'local value = time.iso(time.now())')
add("toml", "TOML", "解析或序列化 TOML 文本，可用于应用自己的配置。",
    '''local config = toml.parse('name = "Louvre"')
assert(config.name == "Louvre")''')
add("url", "网址与查询串", "解析 URL、拼接相对路径或编码查询参数。",
    'local host = url.parse("https://example.com/rooms?id=7").host')
add("uuid", "唯一标识", "生成随机 UUID。作为稳定业务键时仅在创建记录时生成一次。",
    'local item = { id = uuid.v4(), title = "玻璃金字塔" }')

group = "桌面集成"
add("window", "窗口", "管理窗口、尺寸与消息。在桌面事件回调中调用，子窗口入口来自项目源码。",
    '''async(function()
    await(window.setTitle("展览日历"))
end)''')
add("system", "设备信息", "info 同步返回系统与硬件信息。电池、外观等查询返回任务。",
    'local cores = system.info().cpuCount')
add("screen", "显示器", "按当前窗口获取显示器及其尺寸。没有当前屏幕时返回 nil。",
    '''async(function()
    local display = await(screen.current())
    if display then require("log").info(display.width) end
end)''')
add("dialog", "系统对话框", "由用户选择文件。取消单选返回 nil，选中后可读取该文件。",
    '''async(function()
    local file = await(dialog.open({ label = "选择文本文件" }))
    if file then
        local text = await(require("fs").read(file))
        require("log").info(#text)
    end
end)''', "dialog = true")
add("clipboard", "系统剪贴板", "在用户触发的操作中读写剪贴板文本。调用返回任务。",
    '''async(function()
    await(clipboard.writeText("展厅 07"))
end)''', "clipboard = true")
add("notification", "系统通知", "向系统请求显示通知，实际可见性由用户的系统设置决定。",
    '''async(function()
    await(notification.show("完成", "三项记录已保存"))
end)''', "notification = true")
add("menu", "原生菜单", "显示菜单并读取用户选择的命令 ID。取消弹出菜单时得到 nil。",
    '''async(function()
    local id = await(menu.popup({ { id = "save", label = "保存" } }))
    if id == "save" then require("log").info(id) end
end)''')
add("shortcut", "快捷键", "register 注册应用内快捷键。只有系统级 global 另需在 [permissions] 设置 shortcut = true。注册任务完成后返回注销函数。",
    '''async(function()
    local stop = await(shortcut.register("mod+j", function()
        require("log").info("跳转")
    end))
    -- 在不再需要快捷键时调用 stop()
end)''')
add("shell", "打开外部资源", "通过默认浏览器打开网页或在系统中显示已授权的文件。不会替应用发起 HTTP 请求。",
    '''async(function()
    await(shell.openUrl("https://linghechen.github.io/louvre-ui/"))
end)''', "shell = true")

group = "可选包"
for name, label, summary, example in [
    ("json", "JSON", "把简单值和表与 JSON 字符串互相转换。", 'local data = json.decode(\'{"room":7}\')\nassert(data.room == 7)'),
    ("classic", "Lua 对象", "使用 classic 构造可扩展的 Lua 类型。", 'local Room = classic:extend()\nlocal room = Room()\nassert(room:is(Room))'),
]:
    add(name, label, summary, example, source=f"packages/{name}/types.luau", install=f"louvre add {name} --offline")
add("sqlite", "SQLite 数据库", "通过原生扩展操作本地数据库。示例使用内存库和参数化查询。",
    '''local db = sqlite.open(":memory:")
local rows = db:query("SELECT ? AS amount", { 42 })
db:close()
assert(rows[1].amount == 42)''', source="extensions/sqlite/index.luau", install="louvre add sqlite --native --offline")
add("regex", "正则表达式", "在原生工作进程里匹配正则表达式。",
    'assert(regex.find("[0-9]+", "A-0418") == "0418")',
    source="extensions/regex/index.luau", install="louvre add regex --native --offline")
add("csv", "CSV 表格", "从发行索引安装原生 CSV 解析器。表头会成为每行的字段名。",
    '''local rows = csv.parse("name,amount\\nLouvre,42\\n")
assert(rows[1].amount == "42")''',
    source="extensions/csv/package/src/index.luau",
    install=f"louvre add csv --native --registry {DOWNLOAD}/registry.toml")
add("http", "HTTP 请求", "请求来源需要显式授权。示例展示错误处理，替换网址时也要更新权限。",
    '''async(function()
    local ok, result = pcall(function()
        return await(http.get("https://example.com/", { timeout = 5000 }))
    end)
    if ok then
        require("log").info(result.status)
    else
        require("log").warn(tostring(result))
    end
end)''', 'network = ["https://example.com"]', "extensions/http/types.luau", "louvre add http --native --offline")
for name, label, origin in [("ws", "WebSocket", "wss://example.com"), ("tcp", "TCP 连接", "tcp://127.0.0.1:7000"), ("udp", "UDP 数据报", "udp://127.0.0.1:7000")]:
    add(name, label, "连接到已获准的服务端。请把地址与网络权限替换为实际服务。",
        f'''async(function()
    local socket = await({name}.connect("{origin}"))
    await(socket:send("hello"))
    await(socket:close())
end)''', f'network = ["{origin}"]', "extensions/streams/types.luau", f"louvre add {name} --native --offline")
add("sse", "服务器发送事件", "从事件流里读取一条消息。示例 URL 需要替换为提供事件流的服务。",
    '''async(function()
    local stream = await(sse.connect("https://example.com/events"))
    local message = await(stream:next())
    if message then require("log").info(message.data) end
    await(stream:close())
end)''', 'network = ["https://example.com"]', "extensions/streams/sse.luau", "louvre add sse --native --offline")
add("tray", "系统托盘", "创建托盘菜单。应用应保留返回的清理函数，并在不再需要时调用。",
    '''async(function()
    local remove = await(tray.create({
        tooltip = "Louvre", items = { { id = "show", label = "显示" } },
    }, function(id) require("log").info(id) end))
    -- 调用 remove() 移除托盘图标
end)''', "tray = true", "extensions/tray/types.luau", "louvre add tray --native --offline")
