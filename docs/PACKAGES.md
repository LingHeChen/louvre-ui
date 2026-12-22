# 项目包与原生扩展

Louvre UI v0.4.0 的[预编译 CLI](https://github.com/LingHeChen/louvre-ui/releases/tag/v0.4.0) 可以安装纯 Lua、Luau 库和带预编译程序的原生扩展。应用开发者只需要目标平台的 CLI。Rust 扩展作者负责在发布前编译各平台的程序。

## 先运行一个完整项目

从解压目录执行以下命令。macOS 和 Linux 用 `./louvre-ui`，PowerShell 用 `.\louvre-ui.exe`。关闭开发窗口后再打包。

```sh
./louvre-ui install examples/package-lab --locked --offline
./louvre-ui list examples/package-lab
./louvre-ui dev examples/package-lab
./louvre-ui build examples/package-lab
```

[春日花店](../examples/package-lab/src/main.luau) 首帧会断言 3 笔订单合计 412 元。点击某一行的“查看”可以核对订单。关闭后可以单独启动 `examples/package-lab/dist/` 中的应用。

| 包名 | 类型与来源 | 提供的接口 |
| --- | --- | --- |
| `json` | 内置 [rxi/json.lua 0.1.2](https://github.com/rxi/json.lua/tree/dbf4b2dd2eb7c23be2773c89eb059dadd6436f94) | `encode`、`decode` |
| `classic` | 内置 [rxi/classic](https://github.com/rxi/classic/tree/e5610756c98ac2f8facd7ab90c94e1a097ecd2c6) | `Object:extend()`、`:is()` |
| `regex` | 内置 [Rust regex 1.13.2](../extensions/regex) | `isMatch`、`find`、`findAsync` |
| `sqlite` | 内置 [rusqlite 0.32.1](../extensions/sqlite) 和 SQLite | `open`、`db:execute`、`db:query`、`db:queryAsync`、`db:close` |
| `csv` | 独立发布的 [Rust csv 1.4.0](../extensions/csv) | `parse`、`encode`、`parseAsync` |

Louvre 包版本描述其 Luau 接口和发布内容。例如 `csv@1.0.0` 使用 `csv` crate 1.4.0。各程序无需系统安装 SQLite 或 Lua。表中的原生扩展在独立进程里运行，只有首次调用时才启动。

## 网络和托盘

`http`、`ws`、`tcp`、`udp`、`sse` 和 `tray` 由桌面 CLI 提供预编译服务，安装时同样会记录来源、版本和摘要。这些服务在应用内运行，`sqlite`、`regex` 和 `csv` 使用独立的原生进程。网络来源和托盘权限仍需在 `louvre.toml` 中单独声明。

```sh
louvre-ui add http --native --offline
louvre-ui add tray --native --offline
```

参见[完整的网络项目](../examples/network/louvre.toml)和[标准库](STANDARD-LIBRARY.md)。已有 v0.3.0 项目的锁文件可以继续使用。为新增内置模块所用的名称与项目包重名时，请明确用 `@pkg/包名` 或 `@sdk/模块名` 区分。

## 创建自己的项目

以下命令假定 CLI 已在 PATH。单个 `.luau` 文件保持独立。需要第三方包时使用项目目录。

```sh
louvre-ui new orders
cd orders
louvre-ui add json
louvre-ui add sqlite --native
```

将 `src/main.luau` 改为下面的内容，执行 `louvre-ui check`、`louvre-ui run`、`louvre-ui build`。

```lua
--!strict
local ui = require("@sdk/ui")
local json = require("json")
local sqlite = require("sqlite")

local row = json.decode('{"name":"栀子花","amount":128}')
local db = sqlite.open(":memory:")
db:execute("CREATE TABLE orders (name TEXT, amount INTEGER)")
db:execute("INSERT INTO orders VALUES (?, ?)", {row.name, row.amount})
local result = db:query("SELECT name, amount FROM orders")[1]
db:close()
return ui.Text{result.name .. "  ¥" .. tostring(result.amount)}
```

`require("json")` 和 `require("@pkg/json")` 返回同一模块。后一种写法可直接使用支持 `.luaurc` 的编辑器补全。`louvre-ui check --types` 在临时工作区解析已声明包的字面量导入，需要另行提供 `luau-analyze`。普通的 `check`、`run`、`dev` 和 `build` 都不需要该工具。

### 试用独立发布的 CSV 扩展

先核对[本次发布](https://github.com/LingHeChen/louvre-ui/releases/tag/v0.4.0)的来源、[实现](../extensions/csv/src/main.rs)和 `SHA256SUMS`。`add --native` 会信任选中的外部扩展摘要。可在命令末尾附加 `--sha256` 和从可信渠道获取的 64 位小写十六进制摘要，在写入授权前验证。

```sh
louvre-ui add csv@1.0.0 --native --registry https://github.com/LingHeChen/louvre-ui/releases/download/v0.4.0/registry.toml
louvre-ui list
```

可以在上面示例的 `return` 前添加以下代码，保存后继续使用 `dev` 或 `build`。

```lua
local csv = require("csv")
local text = csv.encode({"sku", "note"}, {{"ORD-301", "中文, flower"}})
assert(csv.parse(text)[1].note == "中文, flower")
```

同一[索引](https://github.com/LingHeChen/louvre-ui/releases/download/v0.4.0/registry.toml)还提供 `json` 和 `classic` 的独立包。离线分发可把索引和相邻的 `.lvpk` 文件一起放进 `vendor/`，再用 `--registry vendor/registry.toml`。也可以直接执行 `louvre-ui add csv --native --path vendor/csv-1.0.0.lvpk`。

## 清单、锁文件和缓存

`add` 会编辑 `louvre.toml`，默认版本要求是所选版本的 `^` 范围。下面是一个项目的依赖表。

```toml
[dependencies]
json = "^0.1.2"
classic = "^1.0"

[native-dependencies]
sqlite = "^1.0"
regex = "^1.0"
csv = { version = "=1.0.0", registry = "https://github.com/LingHeChen/louvre-ui/releases/download/v0.4.0/registry.toml" }
```

| 目的 | 命令 |
| --- | --- |
| 安装并写入清单 | `louvre-ui add json` 或 `louvre-ui add sqlite --native` |
| 指定版本范围 | `louvre-ui add "json@^0.1.2"` 或 `louvre-ui add "json@=0.1.2"` |
| 按清单安装，优先重用已有锁定版本 | `louvre-ui install` |
| 严格复现，拒绝缺少或过期的锁文件 | `louvre-ui install --locked` |
| 禁止网络访问 | `louvre-ui install --locked --offline` |
| 审核通过后，在新设备上授权锁定的外部程序 | `louvre-ui install --locked --allow-native` |
| 刷新单个包或全部兼容版本 | `louvre-ui update json` 或 `louvre-ui update` |
| 查看精确版本、类型和摘要 | `louvre-ui list` |
| 撤销一个外部原生包在本机的授权 | `louvre-ui revoke csv` |
| 删除直接依赖并重算依赖图 | `louvre-ui remove json` |
| 指定项目位置 | `louvre-ui add json --project my-app` |
| 制作依赖包 | `louvre-ui pack ./my-lib -o my-lib-1.0.0.lvpk` |
| 制作当前系统和架构的独立应用 | `louvre-ui build` 或 `louvre-ui package` |

- 提交 `louvre.toml` 和 `louvre.lock`，忽略 `.louvre/`。`louvre.lock` 记录依赖声明的指纹、每个包的版本、来源、类型和 SHA-256。编辑窗口信息或脚本不会改变依赖指纹。
- 版本使用 SemVer 约束，每个名字解析一个版本。遇到冲突会回退查找兼容组合。循环依赖、来源冲突、未声明的原生依赖或没有可用版本时安装失败。只允许主项目显式选择原生能力。
- 未指定来源时查找 CLI 内置目录。`path` 指向包含 `package.toml` 的目录或 `.lvpk`。`registry` 指向本地或 HTTPS 索引，远程 URL 不接受凭据、查询和片段。相对路径以项目根目录为基准。来自索引的传递依赖默认沿用该索引，本地目录的传递依赖默认查内置目录。主项目可以用同名直接依赖指定来源。
- 首次安装将快照写入 `.louvre/packages/`，类型写入 `.louvre/types/`。`install` 不执行包内脚本、项目命令或原生程序。`check` 和 `build` 会执行应用首帧，运行第三方项目前须先审查代码。
- `run`、`dev`、`check`、`inspect` 和 `build` 只读取已锁定的本地内容并复核摘要。离线首次安装可使用内置包或已有的本地文件。远程包离线重装需要已验证的缓存。发现损坏时删除报错指出的 `.lvpk`，用可信来源执行 `install --locked`。更新本地源码包后需要 `update 包名`，避免把未确认的编辑带入构建。
- `dev` 监听锁文件、缓存和授权变化。普通 Luau 编辑会复用未变的扩展进程，重新载入失败会保留上一次成功的界面和扩展集合。已经执行的数据库写入等外部操作不会随界面回滚。
- 每个项目最多 64 个包，所有归档合计不超过 80 MiB。主程序与依赖源码共用 256 文件及 4 MiB 的运行时限制。一个 `.lvpk` 最大 48 MiB，每个目标的程序最大 16 MiB。

## 权限和数据

**原生扩展具备当前用户的系统权限。** 独立进程便于控制超时和崩溃，无法替代操作系统沙箱。只使用审核过的扩展。应用中的 Lua 库共享主程序的 VM 和宿主能力，包级导入范围只限制可访问的模块。需要独立 VM 和可撤销授权的 UI 扩展，使用[本地插件](PLUGINS.md)。CLI 不向这些插件开放 `native.call` 或 `native.task`。

外部包的锁定摘要覆盖整个归档，包括所有架构的程序。`add --native` 只授权添加的那个包。换设备或换摘要需重新审核，`install --allow-native` 和 `update --allow-native` 会授权本次解析出的所有外部程序。授权记录在 `~/.louvre-ui/approved/<摘要>`。执行 `louvre-ui revoke csv` 可撤销同一用户所有项目中这个摘要的开发授权。开发窗口会卸载未授权的进程，普通运行窗口在下次调用时检查。撤销不会修改已分发的成品。内置包锁定接口、许可和源码，内置原生程序随 CLI 一起校验。对照下载页的 `SHA256SUMS` 核对 CLI 本身。摘要可检查内容一致性，发布者身份需要另行确认。

`sqlite.open()` 和 `sqlite.open(":memory:")` 使用内存。`sqlite.open("orders.db")` 存入应用数据目录，文件名只允许英文字母、数字、下划线或短横线加 `.db`，禁止指定目录。请用参数绑定，使用完调用 `db:close()`。`query` 只接受只读语句，结果超过 10,000 行或消息上限时需要分页。

- `run` 和 `dev` 按规范化项目路径分配数据目录。成品以 `[package].identifier` 分配目录，跨版本需要保持这个值稳定。开发数据不会复制进成品。
- 默认根目录为 `~/.louvre-ui`。可设置绝对路径 `LOUVRE_HOME` 隔离不同环境。宿主给扩展传入独立的 `LOUVRE_DATA_DIR`。`check`、`inspect`、打包自检和 `--louvre-check` 使用临时数据目录。
- 外部扩展只把当前平台的程序装入成品，`--louvre-licenses` 可查看随附许可。最终用户启动应用时不需要项目、原 CLI、缓存、编译器或开发机授权文件。请按[分发说明](CLI.md#打包与分发)核对签名及平台要求。

## 发布一个 Lua 或 Luau 库

先创建 `my-lib/package.toml`、`my-lib/src/main.lua` 和 `my-lib/LICENSE`。清单如下。

```toml
name = "my-lib"
version = "1.0.0"
entry = "src/main.lua"

[dependencies]
json = "^0.1"
```

```lua
local json = require("json")
return {
    title = function(text)
        return json.decode(text).title
    end,
}
```

```sh
louvre-ui pack my-lib
louvre-ui add my-lib --path my-lib-1.0.0.lvpk --project .
```

源码位于 `src/`，只收录 `.lua` 与 `.luau`，二者都按 Luau 文本编译。相对导入写作 `require("./helper")`，每个包只看得到自己的模块和已声明的直接依赖。可选的 `types.luau` 放在包根目录，返回模块的类型定义。包名以小写英文字母开头，后续可用小写字母、数字、下划线或短横线，最长 64 字符。`ui`、`host` 以及系统设备名保留。

Lua 源需要兼容 Luau 和 Louvre 提供的受限标准库。依赖 `io`、`package.loadlib`、LuaJIT FFI、Lua C 模块或特殊运行时全局变量的库需要额外适配。CLI 读取 Louvre 的包格式，不直接安装任意 LuaRocks、Wally 或 crates.io 包。

`pack` 输出可复制的 `[[package]]` 记录。将 `format = 1` 作为 `registry.toml` 第一行，后面附上每个包的记录。归档必须和索引同目录，文件名只使用 ASCII 字母、数字、点、下划线及短横线，并以 `.lvpk` 结尾。索引和归档可以放在静态 HTTPS 站点。更新内容时请发布新版本并保留旧文件，以便锁定用户重装。

## 发布一个 Rust 扩展

可直接参考[完整 CSV 项目](../extensions/csv)的 [Rust 入口](../extensions/csv/src/main.rs)、[Luau 接口](../extensions/csv/package/src/index.luau)和[清单](../extensions/csv/package/package.toml)。将第三方 crate 链接到独立可执行程序，用 [louvre-native](../crates/native-sdk/src/lib.rs) 的 `serve` 接收带 `method` 和 `params` 的 Serde 枚举。下面是 CSV 的原生配置。

```toml
[native]
protocol = 1
methods = ["parse", "encode"]

[native.binaries]
macos-arm64 = "bin/macos-arm64/louvre-csv"
macos-x64 = "bin/macos-x64/louvre-csv"
windows-x64 = "bin/windows-x64/louvre-csv.exe"
linux-x64 = "bin/linux-x64/louvre-csv"
```

扩展作者或 CI 要为支持的每个目标生成可独立运行的程序，连同源码入口和许可交给 `louvre-ui pack`。缺少当前目标时安装会明确失败。Windows、Linux 和两个 macOS 架构可共用同一份归档和锁文件。[组装脚本](../scripts/assemble_registry.py)演示如何合并各平台的产物。

Luau 封装用 `host.call("native.call", {package="csv", method="parse", params={text=text}})` 请求清单内的方法。同步调用会等待结果，耗时工作应使用 `host.task(key, "native.task", request, done)`。内置封装提供 `db:queryAsync(key, sql, bindings, done)`、`regex.findAsync(key, pattern, text, done)` 和 `csv.parseAsync(key, text, done)`，回调参数为 `(result, error)`。

协议 1 使用标准输入和标准输出，每行一条 UTF-8 JSON，含换行最多 1 MiB。请求形如 `{"protocol":1,"id":1,"method":"parse","params":{"text":"a\n1\n"}}`。成功响应形如 `{"protocol":1,"id":1,"outcome":{"ok":[{"a":"1"}]}}`，业务错误使用 `{"error":"说明"}` 作为 `outcome`。标准输出仅用于协议。每个包的请求串行处理，单次通信超时 5 秒。异常退出、超时、已开始的请求被取消、响应编号或协议错误会关闭该进程，下次调用重新启动，内存数据和旧连接句柄随之失效。
