# 项目包与原生扩展

Louvre UI v0.5.0 的[预编译 CLI](CLI.md#下载与启动) 可安装 Lua、Luau 库和原生扩展。从 [GitHub](#从-github-安装) 下载预编译包或纯脚本源码无需 Rust。选择从源码编译原生扩展时，CLI 会调用本机 Cargo。

## 先运行一个完整项目

从 v0.5.0 解压目录执行以下命令。macOS 和 Linux 用 `./louvre`，PowerShell 用 `.\louvre.exe`。关闭开发窗口后再打包。旧项目升级时请注意[锁文件格式](#锁文件格式)，v0.4.0 无法读取 `format = 2`。

```sh
./louvre sync examples/package-lab --locked --offline
./louvre list examples/package-lab
./louvre dev examples/package-lab
./louvre build examples/package-lab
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

## 安装 Louvre Packages 中的组件

[Louvre Packages](https://github.com/LingHeChen/louvre-packages) 提供桌面组件、图标、共享状态、表单、数据表格、Excel 和文件工具等 16 个包。下例从同一提交安装两个纯 Luau 包，无需 Rust。在含 `louvre.toml` 的项目目录执行。

```sh
louvre add github.com/LingHeChen/louvre-packages/packages/kit --source --rev 4cc837a5257cad17c3cfd3c53895798401415b6a
louvre add github.com/LingHeChen/louvre-packages/packages/icons --source --rev 4cc837a5257cad17c3cfd3c53895798401415b6a
louvre sync --locked --offline
```

参考[收件箱示例](https://github.com/LingHeChen/louvre-packages#装进自己的项目)编写入口。换电脑时请带上 `louvre.toml` 和 `louvre.lock`，联网运行 `louvre sync --locked`。只在本地已有缓存时使用 `--offline`。要在全新环境离线安装或免 Rust 使用原生包，请查看[开发包与本地索引](https://github.com/LingHeChen/louvre-packages/blob/main/docs/VERIFY.md)。这些开发包保存在 Actions 构件中。

### 跨页面共享状态

要让列表、详情页和工具栏使用同一份业务数据，可单独安装纯 Luau 包 [statekit](https://github.com/LingHeChen/louvre-packages/tree/4cc837a5257cad17c3cfd3c53895798401415b6a/packages/statekit)。

```sh
louvre add github.com/LingHeChen/louvre-packages/packages/statekit --source --rev 4cc837a5257cad17c3cfd3c53895798401415b6a
```

在[业务模块](https://github.com/LingHeChen/louvre-packages/blob/4cc837a5257cad17c3cfd3c53895798401415b6a/examples/shared/src/samples.luau)中用 `statekit.define` 定义响应式字段、派生值和操作。[两个页面](https://github.com/LingHeChen/louvre-packages/blob/4cc837a5257cad17c3cfd3c53895798401415b6a/examples/shared/src/main.luau)在同一作用域读取同一个实例。需要隔离多个工作区时，为每个工作区创建一个 `statekit.scope()`。不同窗口的 Luau 运行时各自独立。

## 网络和托盘

`http`、`ws`、`tcp`、`udp`、`sse` 和 `tray` 由桌面 CLI 提供预编译服务，安装时同样会记录来源、版本和摘要。这些服务在应用内运行，`sqlite`、`regex` 和 `csv` 使用独立的原生进程。网络来源和托盘权限仍需在 `louvre.toml` 中单独声明。

```sh
louvre add http --native --offline
louvre add tray --native --offline
```

参见[完整的网络项目](../examples/network/louvre.toml)和[标准库](STANDARD-LIBRARY.md)。已有 v0.3.0 项目的锁文件可以继续使用。为新增内置模块所用的名称与项目包重名时，请明确用 `@pkg/包名` 或 `@sdk/模块名` 区分。

## 创建自己的项目

以下命令假定 CLI 已在 PATH。单个 `.luau` 文件保持独立。需要第三方包时使用项目目录。

```sh
louvre new orders
cd orders
louvre add json
louvre add sqlite --native
```

将 `src/main.luau` 改为下面的内容，执行 `louvre check`、`louvre run`、`louvre build`。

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

`require("json")` 和 `require("@pkg/json")` 返回同一模块。后一种写法可直接使用支持 `.luaurc` 的编辑器补全。`louvre check --types` 在临时工作区解析已声明包的字面量导入，需要另行提供 `luau-analyze`。普通的 `check`、`run`、`dev` 和 `build` 都不需要该工具。

### 试用独立发布的 CSV 扩展

先核对[本次发布](https://github.com/LingHeChen/louvre-ui/releases/tag/v0.5.0)的来源、[对应的 CSV 实现](https://github.com/LingHeChen/louvre-ui/blob/v0.5.0/extensions/csv/src/lib.rs)和 `SHA256SUMS`。`add --native` 会信任选中的外部扩展摘要。可在命令末尾附加 `--sha256` 和从可信渠道获取的 64 位小写十六进制摘要，在写入授权前验证。

```sh
louvre add csv@1.0.0 --native --registry https://github.com/LingHeChen/louvre-ui/releases/download/v0.5.0/registry.toml
louvre list
```

可以在上面示例的 `return` 前添加以下代码，保存后继续使用 `dev` 或 `build`。

```lua
local csv = require("csv")
local text = csv.encode({"sku", "note"}, {{"ORD-301", "中文, flower"}})
assert(csv.parse(text)[1].note == "中文, flower")
```

同一[索引](https://github.com/LingHeChen/louvre-ui/releases/download/v0.5.0/registry.toml)还提供 `json` 和 `classic` 的独立包。离线分发可把索引和相邻的 `.lvpk` 文件一起放进 `vendor/`，再用 `--registry vendor/registry.toml`。也可以直接执行 `louvre add csv --native --path vendor/csv-1.0.0.lvpk`。

## 从 GitHub 安装

可用 `louvre help github` 查看命令。下文中新安装包的命令使用 `v0.5.0` 仓库标签。配套的花店订单项目保留了已核验的 `v0.4.0` 依赖和摘要，演示如何按锁文件复现旧项目。

[花店订单示例](../examples/github-packages/src/main.luau)默认使用预编译 CSV 扩展和 JSON 源码库。确认[锁定内容](../examples/github-packages/louvre.lock)和原生程序可信后，从仓库或解压目录运行以下命令。首次安装需要网络。窗口中可以查看三笔订单的备注。

```sh
louvre sync examples/github-packages --locked --allow-native
louvre run examples/github-packages
louvre build examples/github-packages
```

在自己的项目根目录选择一种方式安装 CSV。再次对同名依赖执行 `add` 可以切换模式，应用代码始终用 `require("csv")`。安装原生包前请检查作者、代码和摘要。

```sh
# 下载 Release 中的 .lvpk，不需要 Rust
louvre add csv --github LingHeChen/louvre-ui@v0.5.0 --native

# 或者下载同一版本的源代码，用本机 Cargo 构建扩展
louvre add github.com/LingHeChen/louvre-ui/extensions/csv@v0.5.0 --source --native
```

预编译包中的原生程序已经由发布者编译。纯 Lua 和 Luau 模块在两种模式下都由 CLI 内置的 Luau 处理，无需自行安装 Rust。下面的命令直接使用仓库里的 `packages/json`。

```sh
louvre add github.com/LingHeChen/louvre-ui/packages/json@v0.5.0 --source
louvre list
louvre check
louvre build
```

这些命令会在 `louvre.toml` 中写入依赖。下面是新项目混合使用两种来源的示例。

```toml
[dependencies]
json = { github = "LingHeChen/louvre-ui", tag = "v0.5.0", mode = "source", subdir = "packages/json", version = "^0.1.2" }

[native-dependencies]
csv = { github = "LingHeChen/louvre-ui", tag = "v0.5.0", mode = "prebuilt", version = "^1.0.0" }
```

### 选仓库、版本和包

- 支持公开的 `github.com` 仓库。`add github.com/作者/仓库@标签` 用仓库名推断包名，指定源码子目录时用最后一级目录名。名称不同或一个仓库发布多个包时，使用 `add 包名 --github 作者/仓库@标签`。`--tag` 与 `@标签` 等价。
- `csv@^1` 约束 Louvre 的包版本，`--github LingHeChen/louvre-ui@v0.5.0` 指定仓库标签，两者可独立设置。省略标签时，在 GitHub 返回的前 100 个 Release 或标签中按稳定版 SemVer 从新到旧查找，再对包本身应用版本约束。无标签的源码仓库可以用 `--source --rev` 加 40 位小写提交 SHA。固定提交时 `update` 不会追踪分支。
- `--prebuilt` 是默认值，`--mode prebuilt` 和 `--mode source` 可分别代替 `--prebuilt` 和 `--source`。没有兼容产物时预编译安装会失败，不会启动 Cargo。
- Release 中的间接 Luau 依赖默认取自同一 Release。源码包的间接 Luau 依赖默认在同一提交的 `packages/包名` 下查找。需要换来源或引入原生依赖时，在主项目直接声明。
- 远程归档只在依赖管理命令中下载。`sync --locked` 根据锁文件直接取固定的 Release 资产或提交，不必重新枚举标签。`sync --locked --offline` 需要已校验的本地快照，源码原生包还需当前平台上已获授权的构建产物。

### 预编译包的发布格式

首选用 `louvre pack` 生成 `.lvpk` 和 `registry.toml`，放在同一个 GitHub Release 下。安装时会核对索引中的 SHA-256 以及 GitHub 提供的资产摘要。也可以直接指定某个资产。

```sh
louvre add json --github LingHeChen/louvre-ui@v0.5.0 --asset json-0.1.2.lvpk
```

没有索引时，CLI 可以识别 `名称-版本.lvpk` 和 `名称.lvpk`，也支持在后缀前加 `-macos-arm64`、`-windows-x64`、`-linux-x64` 等平台标记。直接选择的资产会校验 GitHub 提供的 SHA-256。也可用 `--sha256` 额外指定来自可信渠道的归档摘要。若旧资产缺少摘要且未使用索引，则必须提供 `--sha256`。多平台项目优先发布一份含所有目标的 `.lvpk`。分平台资产会把具体文件名写进锁文件。

### 源码包的构建约定

仓库里应有符合下文规范的 `package.toml`、`src/` 和许可。CLI 依次查找仓库根目录、`package/`、`packages/包名/` 和 `extensions/包名/package/`。`--subdir DIR` 只检查 `DIR` 和 `DIR/package`。包目录缺少 `LICENSE` 时读取仓库根目录的同名文件。仅有 `Cargo.toml` 的普通 Rust crate 需要先提供 Louvre 封装和原生协议入口。

原生扩展的 `Cargo.toml` 与 `package.toml` 同目录，或放在 `package/` 的父目录。请提交 `Cargo.lock`，工作区可使用根目录的锁文件。源码模式忽略仓库中的预编译程序，并在临时目录调用 `cargo build --release --locked`，指定本 CLI 所在的目标平台。多个二进制入口可用 `--bin` 指定。可选功能直接传给 Cargo，例如以下假设的 Office 扩展。

```sh
louvre add office --github example/office@v1.0.0 --native --source --bin office-worker --no-default-features --features word,excel
```

对应字段为 `bin = "office-worker"`、`default-features = false` 和 `features = ["word", "excel"]`。这些开关影响原生程序，Luau 接口和各功能对应的 Rust 实现由扩展作者提供。

**只对审核过的仓库允许本机编译。** `add --native` 授权当前包，`sync --allow-native` 和 `update --allow-native` 授权本次解析的原生包。首次源码构建需要 Rust、Cargo、目标平台的本地工具链和依赖。Cargo 构建脚本和过程宏可使用当前用户权限。安装完成后，应用运行和打包无需 Cargo。撤销授权后需要重新审核并从锁定源码构建，CLI 不会直接信任未获授权的缓存程序。

`louvre.lock` 固定提交、源码树摘要、构建选项和可移植的 Luau 接口快照。不同平台的本机构建结果存放在 `.louvre/builds/`，授权同时绑定构建参数和可执行文件摘要。在另一台机器上按锁文件重新构建即可。锁定输入无法保证不同编译器生成逐字节相同的程序。

源码模式的 `--sha256` 校验 `list` 输出的 `tree` 值。去掉 ZIP 顶层目录后按相对路径排序，每个文件按顺序拼接路径字节数（8 字节大端）、UTF-8 路径和原始 32 字节文件 SHA-256，再对整体计算 SHA-256。覆盖整个仓库工作区，包括构建脚本。ZIP 压缩方式和时间戳不参与计算。源码 ZIP 上限 48 MiB，解压后最多 128 MiB、8192 项。禁止软链接、路径越界和同名冲突。单次解析从 GitHub 下载总计不超过 160 MiB。

## 清单、锁文件和缓存

`add` 会编辑 `louvre.toml`，默认版本要求是所选版本的 `^` 范围。下面是一个项目的依赖表。

```toml
[dependencies]
json = "^0.1.2"
classic = "^1.0"

[native-dependencies]
sqlite = "^1.0"
regex = "^1.0"
csv = { version = "=1.0.0", registry = "https://github.com/LingHeChen/louvre-ui/releases/download/v0.5.0/registry.toml" }
```

| 目的 | 命令 |
| --- | --- |
| 安装并写入清单 | `louvre add json` 或 `louvre add sqlite --native` |
| 指定版本范围 | `louvre add "json@^0.1.2"` 或 `louvre add "json@=0.1.2"` |
| 按清单安装，优先重用已有锁定版本 | `louvre sync` |
| 只解析并写锁文件，供审核 | `louvre lock` 或 `louvre lock --offline` |
| 查看已锁定的依赖关系 | `louvre tree` 或 `louvre tree --json` |
| 严格复现，拒绝缺少或过期的锁文件 | `louvre sync --locked` |
| 禁止网络访问，可单用也可与严格模式组合 | `louvre sync --offline` 或 `louvre sync --locked --offline` |
| 审核通过后，在新设备上授权锁定的外部程序 | `louvre sync --locked --allow-native` |
| 刷新单个包或全部兼容版本 | `louvre update json` 或 `louvre update` |
| 查看精确版本、类型和摘要 | `louvre list` |
| 撤销一个外部原生包在本机的授权 | `louvre revoke csv` |
| 删除直接依赖并重算依赖图 | `louvre remove json` |
| 指定项目位置 | `louvre add json --project my-app` |
| 制作依赖包 | `louvre pack ./my-lib -o my-lib-1.0.0.lvpk` |
| 制作当前系统和架构的独立应用 | `louvre build` 或 `louvre package` |

### 从清单到安装

手动修改清单后，运行 `louvre lock` 可以先审核变更。解析时可能下载包以验证摘要、读取传递依赖和检查语法。该命令只写 `louvre.lock`，不会安装、启动 Cargo 或授予原生权限。需要完全离线时加 `--offline`，本地材料缺失会报错。

运行 `louvre sync` 会完成解析和安装，`louvre install` 和 `louvre-ui install` 仍然有效。CI 推荐 `louvre sync --locked`，缺少锁文件、依赖清单过期或实际依赖图不一致时会失败。锁定版本和禁止联网是两个独立选项。新机器首次还原外部原生包时，先审核程序或源码和构建脚本，再决定是否加 `--allow-native`。

`louvre tree` 只读展示包名、版本、种类和来源，重复出现的子树用 `(*)` 标记。新版锁文件无需缓存即可查看。自动化工具可以读取 `louvre tree --json` 的 `roots` 直接依赖名列表和 `packages` 包记录数组，每条记录都有 `native` 和 `dependencies`。项目脚本 `louvre run tree` 属于独立命名空间。

### 锁文件格式

下例是[花店订单项目](../examples/github-packages/louvre.toml)的完整锁文件，保留了项目选定的 v0.4.0 仓库标签。包按名称排序，每个包一条 `[[package]]`。纯脚本省略 `native = false`，没有子依赖时省略 `dependencies`。

```toml
format = 2
manifest_sha256 = "19b9d8e540b2382b4812488706dc588d93a3540e989e6e14bb61a8b479c490ef"

[[package]]
name = "csv"
version = "1.0.0"
native = true
source = "github.com/LingHeChen/louvre-ui"
mode = "prebuilt"
tag = "v0.4.0"
artifact = "csv-1.0.0.lvpk"
sha256 = "6779c36d6fba468e47d861568b58fb18568e547bc541a4d333c376eec352723e"

[[package]]
name = "json"
version = "0.1.2"
source = "github.com/LingHeChen/louvre-ui"
mode = "source"
tag = "v0.4.0"
commit = "56ed924c6b07ee0e19b6e49d80fb52252e330071"
subdir = "packages/json"
sha256 = "3bccc372e5c271d82076834777b825bfe35c5f6e169884e26cd1fee1324ff57d"
tree_sha256 = "558d3f71e8e52228f6c9de1e64b01dfd05d08bf0cdac5e0fdc67a23ccf646fa4"
```

- `prebuilt` 用 `tag` 和 `artifact` 定位 Release 文件，`sha256` 校验下载的归档。自定义资产额外标记 `explicit_asset = true`。
- `source` 用 `commit` 固定源码，`tree_sha256` 校验完整源码树，`sha256` 校验提取出的包快照。有原生编译选项时才写入 `bin`、`features`、`default-features`。平台相关的可执行文件和本机授权保存在锁文件之外。
- 自动选择标签时保留 `auto_tag = true`，便于 `update` 区分自动选择和用户固定的标签。其他来源写为 `bundled`、`path+路径` 或 `registry+索引地址`。传递依赖只写名称，例如 `dependencies = ["json"]`。
- 新 CLI 可读旧版 `format = 1`。严格同步保留旧文件原文，`tree` 查看旧格式时需要本地包信息。运行 `louvre lock` 或普通 `louvre sync` 将其升级为 v2，建议团队先升级 CLI 再提交新锁文件。

### 本地缓存

- `.louvre/managed.json` 记录 CLI 生成的包、类型和本机编译产物。同步后只清理已记录、已无依赖引用且内容未变的旧文件。手工修改过的文件和其他本地文件会保留。
- 提交 `louvre.toml` 和 `louvre.lock`，忽略 `.louvre/`。`louvre.lock` 记录依赖声明的指纹、每个包的版本、来源、类型和 SHA-256。编辑窗口信息或脚本不会改变依赖指纹。
- 版本使用 SemVer 约束，每个名字解析一个版本。遇到冲突会回退查找兼容组合。循环依赖、来源冲突、未声明的原生依赖或没有可用版本时安装失败。只允许主项目显式选择原生能力。
- 未指定来源时查找 CLI 内置目录。`path` 指向包含 `package.toml` 的目录或 `.lvpk`。`registry` 指向本地或 HTTPS 索引，远程 URL 不接受凭据、查询和片段。相对路径以项目根目录为基准。来自索引的传递依赖默认沿用该索引，本地目录的传递依赖默认查内置目录。主项目可以用同名直接依赖指定来源。
- 首次安装将快照写入 `.louvre/packages/`，类型写入 `.louvre/types/`。安装预编译包时不会执行原生程序。安装获授权的源码原生包会调用 Cargo，可能运行构建脚本。所有模式均不会自动运行项目的 `[scripts]`。`check` 和 `build` 会执行应用首帧，运行第三方项目前须先审查代码。
- `run`、`dev`、`check`、`inspect` 和 `build` 只读取已锁定的本地内容并复核摘要。离线首次安装可使用内置包或已有的本地文件。远程包离线重装需要已验证的缓存。发现损坏时删除报错指出的 `.lvpk`，用可信来源执行 `sync --locked`。更新本地源码包后需要 `update 包名`，避免把未确认的编辑带入构建。
- `dev` 监听锁文件、缓存和授权变化。普通 Luau 编辑会复用未变的扩展进程，重新载入失败会保留上一次成功的界面和扩展集合。已经执行的数据库写入等外部操作不会随界面回滚。
- 每个项目最多 64 个包，所有归档及本地构建的原生程序合计不超过 80 MiB。主程序与依赖源码共用 256 文件及 4 MiB 的运行时限制。一个 `.lvpk` 最大 48 MiB，每个目标的程序最大 16 MiB。

## 权限和数据

**原生扩展具备当前用户的系统权限。** 独立进程便于控制超时和崩溃，无法替代操作系统沙箱。只使用审核过的扩展。应用中的 Lua 库共享主程序的 VM 和宿主能力，包级导入范围只限制可访问的模块。需要独立 VM 和可撤销授权的 UI 扩展，使用[本地插件](PLUGINS.md)。CLI 不向这些插件开放 `native.*`。

预编译包的锁定摘要覆盖整个归档，包括所有架构的程序。`add --native` 只授权添加的那个包。换设备或换摘要需重新审核，`sync --allow-native` 和 `update --allow-native` 会授权本次解析出的所有外部程序。授权记录在 `~/.louvre-ui/approved/<摘要>`。执行 `louvre revoke csv` 可撤销同一用户所有项目中这个摘要的开发授权。开发窗口会卸载未授权的进程，普通运行窗口在下次调用时检查。撤销不会修改已分发的成品。内置包锁定接口、许可和源码，内置原生程序随 CLI 一起校验。对照下载页的 `SHA256SUMS` 核对 CLI 本身。摘要可检查内容一致性，发布者身份需要另行确认。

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
louvre pack my-lib
louvre add my-lib --path my-lib-1.0.0.lvpk --project .
```

源码位于 `src/`，只收录 `.lua` 与 `.luau`，二者都按 Luau 文本编译。相对导入写作 `require("./helper")`，每个包只看得到自己的模块和已声明的直接依赖。可选的 `types.luau` 放在包根目录，返回模块的类型定义。包名以小写英文字母开头，后续可用小写字母、数字、下划线或短横线，最长 64 字符。`ui`、`host` 以及系统设备名保留。

Lua 源需要兼容 Luau 和 Louvre 提供的受限标准库。依赖 `io`、`package.loadlib`、LuaJIT FFI、Lua C 模块或特殊运行时全局变量的库需要额外适配。CLI 读取 Louvre 的包格式，不直接安装任意 LuaRocks、Wally 或 crates.io 包。

`pack` 输出可复制的 `[[package]]` 记录。将 `format = 1` 作为 `registry.toml` 第一行，后面附上每个包的记录。归档必须和索引同目录，文件名只使用 ASCII 字母、数字、点、下划线及短横线，并以 `.lvpk` 结尾。索引和归档可以放在静态 HTTPS 站点。更新内容时请发布新版本并保留旧文件，以便锁定用户重装。

## 原生扩展的按需打包

`louvre analyze` 和 `louvre build` 默认从入口追踪模块。开发依赖可以留在清单和锁文件里。未被使用的包和工作程序会从成品移除，完全相同的外部工作程序只嵌入一次。默认模式在匹配精简模板时会直接使用已链接的内置 SQLite 和正则。`--optimize=size` 和 `--optimize=speed` 按需编译并链接这两个内置库。两种方式默认均使用独立子进程。第三方源码包需要作者声明 `worker-v1`、应用开发者信任该源码并显式指定 `--link-native 包名`。预编译包仍可独立运行。参见[原生扩展怎样合并](OPTIMIZATION.md#原生扩展怎样合并)。

## 发布一个 Rust 扩展

可直接参考[完整 CSV 项目](../extensions/csv)的[独立入口](../extensions/csv/src/main.rs)、[可链接的 Rust 库](../extensions/csv/src/lib.rs)、[Luau 接口](../extensions/csv/package/src/index.luau)和[清单](../extensions/csv/package/package.toml)。将第三方 crate 链接到独立可执行程序，用 [louvre-native](../crates/native-sdk/src/lib.rs) 的 `serve` 接收带 `method` 和 `params` 的 Serde 枚举。下面是 CSV 的原生配置。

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

扩展作者或 CI 要为支持的每个目标生成可独立运行的程序，连同源码入口和许可交给 `louvre pack`。缺少当前目标时安装会明确失败。Windows、Linux 和两个 macOS 架构可共用同一份归档和锁文件。[组装脚本](../scripts/assemble_registry.py)演示如何合并各平台的产物。

Luau 封装用 `host.call("native.call", {package="csv", method="parse", params={text=text}})` 请求清单内的方法。同步调用会等待结果，耗时工作应使用 `host.task(key, "native.task", request, done)`。内置封装提供 `db:queryAsync(key, sql, bindings, done)`、`regex.findAsync(key, pattern, text, done)` 和 `csv.parseAsync(key, text, done)`，回调参数为 `(result, error)`。

### 预热与批量请求

客户端默认在首次调用时启动，按应用和包名隔离。内置正则扩展在每个客户端中只保留上一个成功编译的表达式，连续校验同一列数据时可以复用。需要用户点击后立即使用时，可在后台提前调用 `native.prewarm`。同一包的批量任务共用现有客户端，不改变扩展的行协议。以下示例需要 `louvre add regex --native --offline`。

```luau
local task = require("task")
async(function()
    await(task.run("native.prewarm", {package = "regex"}))
    local results = await(task.run("native.batchAsync", {
        package = "regex",
        calls = {
            {method = "is_match", params = {pattern = "^RC-", text = "RC-0418"}},
            {method = "find", params = {pattern = "[0-9]+", text = "RC-0418"}},
        },
    }))
    assert(results[1].ok == true and results[2].ok == "0418")
end)
```

同步版本为 `require("host").call("native.batch", request)`。每批只能访问一个包，包含 1 至 64 个方法调用。发送前先检查整批方法名。请求合计和返回结果各限 1 MiB，通信共享 5 秒超时。业务错误在对应位置返回 `{error = "说明"}`，其余结果按顺序返回 `{ok = 值}`。协议错误、超时或取消会中断请求并回收客户端。批量操作没有事务语义，数据库写入的原子性需要扩展自己保证。

v0.5.0 会按内容摘要复用已释放的程序文件，启动前逐字节核对。复用的只有可执行文件，应用之间不共享工作进程、连接或数据目录。开发模式下每次启动和发送都复核原生授权。`--in-process` 仅可用于实际需要的内置 `sqlite` 与 `regex`。此时调用在专用线程执行，仍有方法限制和超时，失去子进程级的崩溃隔离。取消是协作式的，SQLite 会主动检查中断信号。同步调用依然会阻塞发起它的线程。

协议 1 使用标准输入和标准输出，每行一条 UTF-8 JSON，含换行最多 1 MiB。请求形如 `{"protocol":1,"id":1,"method":"parse","params":{"text":"a\n1\n"}}`。成功响应形如 `{"protocol":1,"id":1,"outcome":{"ok":[{"a":"1"}]}}`，业务错误使用 `{"error":"说明"}` 作为 `outcome`。标准输出仅用于协议。每个包的请求串行处理，单次通信超时 5 秒。异常退出、超时、已开始的请求被取消、响应编号或协议错误会关闭该进程，下次调用重新启动，内存数据和旧连接句柄随之失效。
