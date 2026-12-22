# Louvre UI · 本地插件开发与管理

宿主在界面里放置插槽，对外公布扩展点。插件在 `plugin.json` 中声明要往哪里放控件、需要哪些能力和依赖。宿主用单独的 `plugins.json` 决定安装哪些插件以及如何授权。仅放入一个目录不会执行其中的脚本。

复用 Lua 库、SQLite 或 Rust CSV 扩展时使用[项目包管理器](PACKAGES.md)。`plugin add` 负责 UI 插件。`add` 负责应用依赖。应用的包和 `native.call`、`native.task` 权限不会传给 CLI 管理的插件。

## 创建第一个插件

将下载的 CLI 放入 PATH 后，在解压目录或仓库根目录运行。脚手架需要空闲的目录名，已有目录不会被覆盖。

```sh
louvre-ui new my-app
louvre-ui new notes --plugin
louvre-ui check notes
louvre-ui plugin add notes --project my-app
louvre-ui plugin list --project my-app
louvre-ui dev my-app
```

`notes` 贡献一个面板，挂载半秒后显示“已加载”。点击“试一下”会更新面板文字。修改 `my-app/plugins/notes/src/main.luau` 可以热更新。安装时复制了清单和源码并生成 SDK 类型文件，原来的 `notes/` 和应用里的副本各自独立。

把下面几条命令放在同一目录下的另一个终端中执行，可以在窗口里观察插件消失和重新出现。省略 `--project` 时使用当前目录。

```sh
louvre-ui plugin disable notes --project my-app
louvre-ui plugin enable notes --project my-app
louvre-ui plugin remove notes --project my-app
louvre-ui plugin add my-app/plugins/notes --project my-app
louvre-ui check my-app --types
```

`disable` 保留授权，`remove` 解除注册并移除授权，两者都保留插件源码。已有目录中的清单或源码与待安装版本不同时，`add` 会拒绝覆盖。重新注册现有副本即可保留改动。最后一条命令需要 `luau-analyze`，参见[开发工具](DEVELOPMENT.md)。

## 写作台如何连接两个插件

[写作台的 louvre.toml](../examples/workbench/louvre.toml) 把公开的 `panel` 和 `footer` 分别映射到 [应用](../examples/workbench/src/main.luau) 中的 `ui.Slot { id = "panels" }` 和 `ui.Slot { id = "readout" }`。宿主可以移动这些插槽，插件只引用扩展点名称。

[统计插件](../examples/workbench/plugins/statistics/plugin.json) 同时提供 `statistics.summary` 与 `statistics.reading`。两者共用源码包和获准能力，各有独立 VM 和组件状态。[目标插件](../examples/workbench/plugins/goal/plugin.json) 依赖统计插件，只能看到结果通道的数据。它的清单如下。

```json
{
  "id": "goal",
  "name": "篇幅目标",
  "version": "1.0.0",
  "api": "^0.1",
  "dependencies": { "statistics": "^1.0" },
  "permissions": ["workspace.result.read", "workspace.result.changed"],
  "contributes": [
    { "id": "progress", "point": "panel", "entry": "src/progress.luau" }
  ]
}
```

- CLI 使用小写插件 ID。以 ASCII 字母或数字开头，可含 `-`、`_` 和 `.`，末尾不能是点。每个插件至少提供一个入口。入口 ID 在插件内唯一且不能含点。拼出的模块 ID 如 `goal.progress`，最长 80 字节。
- `version` 是插件自身的语义版本。`api` 匹配宿主插件 API，当前默认版本为 `0.1.0`。例如 `^0.1` 匹配 `0.1.x` 正式版，`^1.0` 接受兼容的 `1.x`，精确匹配写作 `=1.0.0`。
- `dependencies` 和 `permissions` 可省略。解析器按 ID 遍历，先加载依赖，公共依赖只处理一次。一个插件的多个入口按清单顺序排列。没有兼容版本、依赖缺失或停用、出现循环、扩展点未知、缺少授权时，当前方案无法激活。每个插件 ID 只能注册一个版本。
- CLI 的 [plugins.json](../examples/workbench/plugins.json) 由宿主管理。插件必须获得所有申请的权限才能启用。未申请的额外授权不会传进 VM。依赖关系不会赋予访问另一个插件的变量、文件或权限的能力。

| CLI 宿主能力 | 用法 |
| --- | --- |
| `app.info` | `host.call("app.info")` 返回插件 API 版本与操作系统名 |
| `workspace.text` | 应用发布正文，统计插件读取并订阅 |
| `workspace.result` | 统计面板发布非空白字符数，目标面板读取并订阅 |

两个文本通道各自有 `.read`、`.write`、`.changed` 三项独立权限。数据由窗口持有。处理首次挂载时先取当前值，再订阅变化。可对照[统计面板](../examples/workbench/plugins/statistics/src/summary.luau)与[目标面板](../examples/workbench/plugins/goal/src/progress.luau)的 `onMount`。Rust 宿主可以注册自己的通道和类型化能力，详见[模块与资源](MODULES.md)。

## 实际授权与撤销

下面在另一个新项目里演示安装顺序、授权和撤销。默认应用只提供插槽，未发布正文，所以初始统计为零。完整体验可运行 `louvre-ui dev examples/workbench`。

```sh
louvre-ui new grants
louvre-ui plugin add examples/workbench/plugins/statistics --project grants \
    --grant workspace.text.read --grant workspace.text.changed --grant workspace.result.write
louvre-ui plugin add examples/workbench/plugins/goal --project grants \
    --grant workspace.result.read --grant workspace.result.changed
louvre-ui plugin list --project grants
louvre-ui plugin revoke goal workspace.result.read --project grants
louvre-ui plugin grant goal workspace.result.read --project grants
louvre-ui plugin enable goal --project grants
louvre-ui check grants
```

撤销权限会同时停用该插件。重新授权后需要显式启用。若要停用、撤权或移除 `statistics`，先停用依赖它的 `goal`。CLI 会在写入授权表前检查候选应用、启动首帧、轮询和清理，验证失败时保留原表。修改成功后以临时文件替换授权表。开发窗口异步加载新方案，注意查看窗口中的报错。若热更新失败，上一个成功版本会继续运行，包含其原有权限。需要立即终止插件时应关闭对应窗口。

只安装已审核的本地源码。CLI 没有联网下载、远程包索引、依赖自动安装或签名校验。受限 Luau VM 与宿主仍在同一进程中。项目源码和授权表的写入权应由宿主控制。

## 嵌入 Rust 应用

[完整示例](../crates/plugins/examples/plugin_host.rs) 演示注册扩展点、注册插件、发送事件，以及卸载插件同时保留独立宿主控件。

```sh
cargo run --locked -p louvre-plugins --example plugin_host
```

1. 用 `Plugin::from_json` 传入清单与文件内容，用 `Registry::point` 绑定扩展点。`Registry::register` 单独接收 `Access::enabled().grant(...)`。
2. `Registry::resolve` 生成有序计划，可通过 `order()` 和 `modules()` 检查。`Registry::start` 将根应用和插件一起挂载。
3. 对已启动的宿主，优先用 `Registry::update` 在闭包中执行注册、替换、停用、移除或批量变更。解析或准备失败时，已提交的注册表和界面均保留。提交后清理旧资源的警告单独返回。宿主直接挂载的其他模块会保留。
4. `Plan::apply` 把计划作为整份模块清单提交，会移除清单以外的模块。只在调用方管理全部模块时使用。
