# 使用 Louvre UI CLI

## 下载与启动

[v0.6.0](https://github.com/LingHeChen/louvre-ui/releases/tag/v0.6.0) 使用 `louvre` 作为主命令，保留 `louvre-ui` 兼容入口。Windows 对应 `louvre.exe` 和 `louvre-ui.exe`。请将两个程序放在同一目录，兼容入口会调用旁边的主程序。已有 `louvre-ui install` 和 `[scripts]` 继续有效。

按操作系统和 CPU 架构下载下表中的压缩包，用 [SHA256SUMS](https://github.com/LingHeChen/louvre-ui/releases/download/v0.6.0/SHA256SUMS) 核对后完整解压。在解压目录运行 `./louvre --version`，应显示 `louvre 0.6.0`。Windows PowerShell 使用 `.\louvre.exe --version`。运行、热更新和默认打包无需安装 Rust、Node.js、Python 或系统 Luau。编译 Rust 源码扩展及定制 `size`、`speed` 运行时需要[本机开发工具](DEVELOPMENT.md#可选的源码安装)。

| 系统 | 下载包 | 在解压目录里运行 |
| --- | --- | --- |
| macOS Apple Silicon | [`louvre-ui-0.6.0-macos-arm64.tar.gz`](https://github.com/LingHeChen/louvre-ui/releases/download/v0.6.0/louvre-ui-0.6.0-macos-arm64.tar.gz) | `./louvre dev examples/hello.luau` |
| macOS Intel | [`louvre-ui-0.6.0-macos-x64.tar.gz`](https://github.com/LingHeChen/louvre-ui/releases/download/v0.6.0/louvre-ui-0.6.0-macos-x64.tar.gz) | `./louvre dev examples/hello.luau` |
| Windows x64 | [`louvre-ui-0.6.0-windows-x64.zip`](https://github.com/LingHeChen/louvre-ui/releases/download/v0.6.0/louvre-ui-0.6.0-windows-x64.zip) | `.\louvre.exe dev examples\hello.luau` |
| Linux x64 | [`louvre-ui-0.6.0-linux-x64.tar.gz`](https://github.com/LingHeChen/louvre-ui/releases/download/v0.6.0/louvre-ui-0.6.0-linux-x64.tar.gz) | `./louvre dev examples/hello.luau` |

macOS 可用 `shasum -a 256 文件名`，Linux 可用 `sha256sum 文件名`，PowerShell 可用 `Get-FileHash 文件名 -Algorithm SHA256`。解压目录中的 `THIRD_PARTY.txt` 按构建目标列出依赖及随库提供的许可文本。分发应用时请保留相关版权与许可声明。压缩包未做发行签名或公证，系统可能提示未知发布者。下载来源和校验值都应确认可信。

运行窗口需要桌面图形环境。macOS 使用 Metal，Windows 使用 Direct3D 11。Linux x64 构建于 Ubuntu 24.04，需要兼容的 glibc、字体、Vulkan 驱动及 X11 或 Wayland 桌面。Ubuntu 上可以用 `ldd ./louvre` 检查尚缺的动态库。无窗口的 `check`、`inspect` 和 `build` 不要求正在运行的图形会话。

**从 v0.4.0 升级**　更新主程序和兼容入口后，可在原项目中执行 `louvre sync --locked`。它会保留旧锁文件。所有协作者升级后，再用 `louvre lock` 迁移到格式 2 并提交变更，详细规则见[锁文件格式](PACKAGES.md#锁文件格式)。

以下示例假定 CLI 所在目录已在 PATH 中。也可以直接使用可执行文件的绝对路径。

## 查询标准库

```sh
louvre help stdlib
louvre help env
louvre help http
louvre help async
```

`help stdlib` 离线列出可直接导入的模块和按需安装的包。指定名称可以查看导入方式、安装命令、权限示例和接口。完整用法见[标准库与权限](STANDARD-LIBRARY.md)。

## 单文件与项目

```sh
louvre new counter.luau
louvre check counter.luau
louvre inspect counter.luau --json
louvre dev counter.luau
louvre build counter.luau
```

单文件只读取指定脚本和内嵌 SDK，不扫描同目录的脚本或项目配置。请返回 Louvre UI 控件或 `ui.app`。可以引用 `@sdk/ui` 和 `@sdk/host`。拆分相对导入模块、安装插件或声明项目命令时使用项目目录。

```sh
louvre new notes
cd notes
louvre run
louvre dev
louvre check
louvre inspect --json
louvre package
```

`run` 一次加载并打开应用。`dev` 开启文件监听、错误恢复和原生检查器。关闭窗口后继续下一条命令。`check` 会运行应用的首帧和清理逻辑，`inspect` 还会给出控件、焦点和布局。两者都不需要窗口。`check --types` 可另行调用 `luau-analyze`，参见[开发手册](DEVELOPMENT.md)。

## 项目依赖

```sh
louvre add json
louvre add sqlite --native
louvre tree
louvre list
louvre sync --locked --offline
```

`add` 会同时安装并更新 `louvre.toml`、`louvre.lock`。把这两个文件提交到版本库，忽略项目的 `.louvre/`。`run`、`dev`、`check` 和 `build` 只用已验证的本地快照。外部原生包需要显式信任，原生进程可以使用当前用户的系统权限。详见[包管理、外部 CSV 示例和扩展制作](PACKAGES.md)。

手动编辑清单后可运行 `louvre lock`，审查新的依赖和摘要，再执行 `louvre sync --locked`。普通 `louvre sync` 会保留兼容的锁定版本。需要主动刷新时运行 `louvre update json` 或 `louvre update`。给 `sync`、`lock` 加上 `--offline` 可禁止联网。各命令支持 `--help`。

```sh
louvre lock my-app
louvre tree my-app --json
louvre sync my-app --locked
```

### GitHub 包

运行 `louvre help github` 可离线查询用法。安装公开仓库的包时，默认下载 Release 的预编译归档。使用 `--source` 可下载指定提交或标签的源码，原生扩展会由本机 Cargo 编译。两种模式可在同一项目中混用。下面安装一个预编译的 Rust 扩展和一个纯 Lua 源码包。

```sh
louvre add csv --github LingHeChen/louvre-ui@v0.6.0 --native
louvre add github.com/LingHeChen/louvre-ui/packages/json@v0.6.0 --source
louvre list
```

同一个包切换模式时重新执行 `add`。需要审查原生程序和构建脚本，确认可信后再使用 `--native` 或 `sync --locked --allow-native`。访问[GitHub 安装指南](PACKAGES.md#从-github-安装)查看提交锁定、子目录、Cargo 功能选择与打包约定。

## louvre.toml

```toml
entry = "src/main.luau"

[package]
name = "Notes"
version = "1.2.0"
identifier = "org.example.notes"
# assets = ["assets/logo.png"]

[extensions]
panel = "panels"
footer = "footer"

[scripts]
dev = "louvre dev ."
check = "louvre check ."
prebuild = "louvre check ."
build = "louvre build ."
postbuild = "echo Done"
tree = ["louvre", "inspect", "."]
```

- `entry` 默认使用 `src/main.luau`。源码位于 `src/`，可以用 `require("./counter")` 引入同一个源码包中的模块。主程序与其全部依赖合计上限为 256 个源文件、4 MiB。项目会检查 `src/` 下全部 Luau 源文件。
- `[package]` 可以省略。文件名默认取脚本主名或项目目录名，应用版本默认 `0.1.0`。`identifier` 用作 macOS 应用的稳定标识。Luau 的 `ui.app.title` 控制窗口标题。
- `assets` 逐个声明图片，使用相对项目根目录的路径和正斜线。界面中使用相同的 `ui.Image { src = "assets/logo.png" }`。支持 PNG、JPEG、WebP、GIF、SVG、BMP、TIFF。最多 512 个文件，共 32 MiB。禁止符号链接、绝对路径和上级目录。单文件可用重复的 `--asset` 指定相对脚本目录的图片。
- `[dependencies]` 声明 Lua 或 Luau 模块，`[native-dependencies]` 声明原生扩展。应用依赖与界面插件分别管理。
- `[env]` 选择环境文件与允许读取的系统变量。`[permissions]` 声明目录、网络、进程和桌面权限。省略时不会加载项目的 `.env` 或允许任意系统访问。单文件可用内置模块，需要包、子窗口入口或额外权限时请创建项目。详见[标准库与权限](STANDARD-LIBRARY.md)。
- `[extensions]` 将插件声明的扩展点映射到应用中的插槽 ID。[插件清单及授权](PLUGINS.md) 仍分别由 `plugin.json` 和 `plugins.json` 管理。CLI 0.6.0 使用插件 API 0.1.0，兼容已有 `^0.1` 插件。

旧项目没有 `louvre.toml` 时，CLI 读取 `ui.json`。执行 `louvre migrate 路径` 可生成等价 TOML，原文件原样保留。两个文件同时存在时只读 TOML。配置有错会直接报错，避免悄悄切换到另一套配置。迁移命令拒绝覆盖已有文件。

## 自定义命令

```sh
louvre scripts
louvre run dev
louvre run tree -- --json
louvre run build -- --force
louvre run tree --project examples/workbench -- --json
```

最后一行在包含 `examples/` 的解压目录中执行。项目命令的工作目录始终是目标项目根目录。

`louvre tree` 是依赖树命令，`louvre run tree` 执行项目定义的同名脚本。`louvre run build` 按顺序运行已定义的 `prebuild`、`build`、`postbuild`。`--` 后的参数只传给主命令。某一步退出失败后停止并返回该步骤的退出状态。最多嵌套 16 层。`louvre build` 是内置打包命令，直接调用不会触发上述脚本。

- 字符串命令在 macOS 和 Linux 上使用 `/bin/sh`，在 Windows 上使用 `cmd.exe`。可以组合多个命令，透传参数追加在整条命令末尾。Windows 的字符串命令会拒绝传入含百分号、双引号和换行的参数。
- 数组按程序名和参数直接执行，适合跨平台命令、带空格的路径及特殊符号。第一个值为 `louvre` 或 `louvre-ui` 时调用当前 CLI。
- `LOUVRE_UI` 是当前 CLI 路径，`LOUVRE_SCRIPT` 是当前脚本名，`INIT_CWD` 是调用者工作目录。启动脚本不要求单独配置 Node.js。
- `run` 遇到现有文件、目录或明确的 `.luau` 路径时优先按路径处理。遇到重名，使用 `louvre script 名称` 强制执行指定脚本。
- 命令在当前系统账号下执行，拥有普通本机程序的权限。运行外部项目命令前，检查 `[scripts]` 和相关钩子。普通应用加载与插件 VM 不会自动执行这些命令。CLI 不读取同目录的 `package.json`。

## 导出 Web 应用

单文件和项目都可使用 Web 渲染器。先用 [Web 手册](WEB.md) 核对浏览器可用的模块和资源，再从解压目录试用以下命令。

```sh
./louvre check examples/web --web
./louvre dev examples/web --web
./louvre build examples/web --web
./louvre build examples/hello.luau --web --single-file -o hello.html
```

开发命令启动本机预览服务，按 Ctrl+C 停止。默认静态目录在项目的 dist/web 下。单文件可以双击打开。已有输出需显式加 --force。

## 打包与分发

`pack` 制作依赖库的 `.lvpk` 文件。`build` 和 `package` 制作可以独立运行的应用。

```sh
louvre build examples/hello.luau
louvre package examples/workbench --name Writer
louvre build notes --asset assets/logo.png
```

`build` 和 `package` 使用同一套打包流程。默认在脚本所在目录或项目根目录的 `dist/` 中生成当前平台的应用。`--name` 覆盖配置中的名字。`-o` 或 `--out` 指定相对当前终端目录的完整输出路径。默认不会覆盖旧文件。确认需要重建时加 `--force`。打包失败会保留现有成品。

| 目标平台 | 命令示例 | 产物 |
| --- | --- | --- |
| macOS | `louvre build notes -o Notes.app` | 可移动的应用包 |
| macOS | `louvre package notes --format dmg -o Notes.dmg` | 带 Applications 快捷方式的磁盘映像 |
| Windows | `louvre package notes --format exe -o Notes.exe` | 独立 GUI 可执行文件 |
| Linux | `louvre package notes --format bin -o Notes` | 独立 ELF 可执行文件 |

请在对应系统上打包，架构跟随所用 CLI。macOS 调用系统 `codesign` 做本地 ad-hoc 签名，制作 DMG 时调用 `hdiutil`。如需 Developer ID、Apple 公证或 Windows Authenticode，请在发行流程中另行配置。

默认 `louvre build` 使用 `--optimize=auto`，从 `core`、`light`、`files`、`http`、`base`、`network`、`tray` 和 `network+tray` 中选择能覆盖当前依赖的模板。开发者无须安装 Rust。可以保留清单里的开发依赖。遇到无法静态分析的路径，命令会解释哪些代码需要完整打包。

```sh
louvre analyze .                         # 查看依赖来源和裁剪前后大小
louvre analyze . --optimize=size --json  # 只分析，不执行项目或 Cargo
louvre build . --optimize=none           # 全量对照
louvre build . --optimize=size --name SmallApp
louvre build . --optimize=speed --name FastApp
louvre cache stats --json
louvre cache prune --max-mib 512 --dry-run
```

`auto` 直接使用预编译模板。`louvre analyze --json` 的 `output.template` 会显示具体选择，`linked_workers` 列出已链接的扩展。精简模板将内置扩展编入主程序，仍通过子进程调用。

`size` 和 `speed` 需要 Rust 和平台工具。两者都会按需编译原生控件，默认以独立进程运行兼容的扩展。可信第三方源码扩展可用 `--link-native 包名` 逐个指定，内置 SQLite、正则可显式选择 `--in-process sqlite --in-process regex`。详见[按需打包与包体分析](OPTIMIZATION.md)。

`cache prune` 会清理生成的构建缓存，省略 `--max-mib` 会选择所有可清理项。`--dry-run` 只显示计划。包归档、授权、用户数据和 Cargo 中间文件单独保存。

打包时会编译保留的应用、依赖与插件代码，嵌入需要的原生程序及许可，保留已解析的模块顺序、入口、插槽和获准的能力。主程序与插件代码按包去重，同一插件的多个入口共享一份代码。自定义命令、编辑器类型文件、停用插件和项目中的其他文件不会整体复制到应用。源码里实际使用的字符串和其他常量可能存在于字节码中，请勿嵌入机密。应用内的数据校验只用于发现损坏。

打包后可以单独移动应用，接收者无需安装 CLI 或 Rust。在 macOS 上需要保留完整的 `.app` 目录。输出也支持 `--louvre-check` 以无窗口方式加载首帧、`--louvre-inspect` 导出布局、`--louvre-licenses` 查看随附许可。macOS 可运行 `Notes.app/Contents/MacOS/LouvreRuntime --louvre-check`。

## 在无窗口模式下重放事件

v0.6.0 支持在无窗口环境中读取初始界面，或重放一组事件并检查结果。

开发版的 `inspect --json` 和独立应用的 `--louvre-inspect` 将标准输出留给单个 JSON 对象。脚本调用 `print` 产生的日志写入标准错误，包括启动、事件回放和卸载时的日志。自动化工具应分别收集两个输出流。应用代码应避免打印敏感字段。

以下示例在仓库根目录执行，保存为 `click.json` 后运行 `louvre inspect examples/hello.luau --replay click.json --json`。

```json
[
  {"op":"press","id":"increment"},
  {"op":"expect","id":"value","text":"已点击 1 次"}
]
```

- `press`、`submit` 使用控件 id。`input` 还需要完整的 text 字符串，`value` 需要滑块的数值 value，`row` 接收从 1 开始的 index 和稳定的 key。`shortcut` 使用 chord。
- `expect` 要求指定 id 存在，可以对 text、checked、disabled 或 value 作等值检查。指定 `present: false` 时仅检查控件已移除。默认立即检查，等待异步结果可加 `timeout_ms`，最长 30000 毫秒。
- 文件上限 1 MiB，支持 1 至 1024 步，累计等待预算 120 秒。断言失败会报告步骤和控件 id 并以非零状态退出。检查器不会输出文本值。脚本自己产生的错误和日志仍可能包含数据。
- 输入走 Luau 事件分发，使用与 inspect 相同的预览环境。这些事件会执行应用代码及已允许的原生扩展，只运行信任的项目和测试文件。真实系统输入法、窗口和 GPU 绘制仍需在桌面测试。
