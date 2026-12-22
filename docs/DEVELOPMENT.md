# Louvre UI · 项目、类型提示与调试

按 [CLI 手册](CLI.md) 下载对应平台的压缩包，把可执行文件所在目录加入 PATH。也可以在解压目录直接运行 `./louvre-ui`，Windows PowerShell 使用 `.\louvre-ui.exe`。

```sh
louvre-ui new my-app
louvre-ui check my-app
louvre-ui inspect my-app --json
louvre-ui dev my-app
```

`new` 接受未使用的目录名或单个 `.luau` 文件名。已有文件不会被覆盖。`run` 直接运行应用，`dev` 额外启用源码定位、文件监听和原生检查器。省略项目路径时默认使用当前目录。单文件的调试、检查和打包也使用相同命令。

### 可选的源码安装

修改框架本身时，在仓库根目录使用 Rust stable、Cargo 和本机原生编译工具链安装桌面 CLI。只需要检查和无窗口测试时可省略 `--features desktop`。

```sh
cargo build --locked --release -p louvre-regex -p louvre-sqlite
export LOUVRE_NATIVE_DIR="$PWD/target/release"
cargo install --locked --path crates/cli --features desktop
louvre-ui --version
louvre-ui --help
```

`LOUVRE_NATIVE_DIR` 仅在编译 CLI 时指定，PowerShell 使用 `$env:LOUVRE_NATIVE_DIR = (Resolve-Path target/release).Path`。省略后仍可使用纯脚本和兼容本平台的外部包，`sqlite` 与 `regex` 两个内置原生包需要带对应程序的 CLI。官方预编译版已包含它们。

需要复现发行 CLI 的精简运行时，在仓库根目录执行以下命令。脚本用本机 Cargo 构建四种能力组合，优先使用 zstd 压缩，未安装时使用 zlib。构建过程中会更新 `target/release/louvre-ui`，最后一条 Cargo 命令负责生成完整 CLI。

```sh
cargo build --release --locked -p louvre-sqlite -p louvre-regex
python3 -B scripts/build_runtimes.py target/release/runners.bin
export LOUVRE_NATIVE_DIR="$PWD/target/release"
export LOUVRE_RUNTIME_ARCHIVE="$PWD/target/release/runners.bin"
cargo build --release --locked -p louvre-cli --features desktop
```

省略 `LOUVRE_RUNTIME_ARCHIVE` 时使用当前 CLI 作为可执行模板，生成的应用会更大。安装预编译版无需执行这些步骤。

## 文件和类型

| 文件 | 用途 |
| --- | --- |
| `louvre.toml` | 指定入口、依赖、环境配置、权限、扩展点、应用元数据、资源和自定义命令 |
| `.env`、`.env.development`、`.env.production` | 声明 `[env]` 后加载，优先级和本机配置见[标准库](STANDARD-LIBRARY.md) |
| `src/main.luau` | 返回根控件或 `ui.app`，可以相对导入其他文件 |
| `src/counter.luau` | 演示具名状态和独立组件 |
| `.luaurc`、`.louvre-ui/` | 将 `@sdk` 解析到生成的类型定义，供 Luau 编辑器和静态分析器使用 |
| `louvre.lock` | 提交到版本库，锁定应用依赖、来源和内容摘要 |
| `.louvre/` | 项目本地包缓存和 `@pkg` 类型定义，由 `install` 重建 |
| `plugins.json`、`plugins/` | 可选的宿主授权表与插件代码，详见[插件管理](PLUGINS.md) |

`check --types` 在隔离的副本中为 `async`、`await` 添加类型，识别直接导入、`@sdk` 和 `@pkg`。项目声明的同名包优先于内置模块，`@sdk/state` 总是指向内置状态库。编辑器对全局函数的提示取决于所用的 Luau 插件。

编辑器需要支持 Luau 与 `.luaurc` 别名。启用 `--!strict`，用 `require("@sdk/ui")` 和 `require("@sdk/host")` 获得状态泛型、控件属性、样式、事件和宿主 API 提示。可以用 `louvre-ui sdk my-app` 刷新生成的定义。命令会拒绝覆盖手写文件或已有的不同别名配置。运行时始终使用二进制内嵌的 SDK，生成的文件只用于分析。

```luau
--!strict
local ui = require("@sdk/ui")
local count: ui.State<number> = ui.state(0, "counter")
return ui.Button {
    id = "increment",
    text = ui.binding(function() return tostring(count:get()) end),
    onClick = function() count:set(count:get() + 1) end,
}
```

`check` 会编译源文件，包括启动时未导入的文件。应用目录还会解析已启用插件、挂载首帧、轮询一次并执行清理。独立插件目录只做清单、API 版本和语法检查。`--types` 可额外调用 `luau-analyze`，从 PATH 查找，或用 `LUAU_ANALYZE` 指向可执行文件。分析器与嵌入式 Luau 版本建议保持一致。脚手架验证过 Luau 0.748。

```sh
louvre-ui check my-app --types
louvre-ui check examples/workbench --types
louvre-ui check examples/workbench/plugins/goal --types
```

## 已有工程如何更新

已有 `ui.json` 的工程可以直接使用，也可执行 `louvre-ui migrate my-app` 生成等价的 `louvre.toml`。两者同时存在时优先使用 TOML。`plugins.json`、`require("@sdk/ui")` 和 `require("@sdk/host")` 沿用原格式。先执行 `louvre-ui check my-app`，再执行 `louvre-ui sdk my-app` 刷新类型文件。独立插件有自己的 `.luaurc` 时，可在对应目录上单独运行 `sdk`。

对于旧版脚手架生成且未改动的默认配置，命令会写好 `.louvre-ui/` 下的类型文件，再将 `.luaurc` 的 `aliases.sdk` 指向 `./.louvre-ui`。旧目录保留。若使用自定义路径，命令会保留原配置并提示调整。应用源码、插件授权和窗口标题仍由项目自身维护。

## 热更新如何工作

1. 监听线程约每 180 毫秒检查一次已知源码、目录和配置的元数据，空闲时约每 4 秒重新比对内容。连续两次读取一致才把变化放入窗口队列。
2. 宿主重新解析整个插件计划。只有内容、挂载位置或授权发生变化的部分需要新 VM。一个插件中的多个入口共用源码包，修改该包里的文件可能重建这个插件的所有入口。
3. 初次打开的代码有错时，开发窗口显示错误并等待保存。已有界面遇到新代码报错时继续使用上一个成功版本。诊断包含模块名、文件行号和可用的源码片段，修复后自动消失，也可以手动关闭。
4. 模块身份和权限不变时，匹配同名且类型相同的字符串、数字和布尔状态。把需要迁移的 `ui.state` 放在入口或启动时就会执行的文件顶层。闭包、普通表、正在进行的异步任务和被替换实例的编辑选区不会迁移。未变的兄弟实例保留焦点、编辑器和动画。
5. 主窗口提交新脚本后，已打开的子窗口按各自入口重新加载。主窗口关闭后停止监听。宿主嵌入时可自行接入文件系统或其他来源，调用 `DesktopHandle::update` 提交 `Send` 闭包。入队成功后仍需在 UI 线程上完成验证和提交。

## 调试两种场景

**窗口实际布局**　开发模式下按 ⌘/Ctrl + Shift + I。点击节点查看高亮、来源行号、角色与原生布局范围。切换到组件和插槽视图，观察加载、卸载后模块与订阅数量是否变化。未绘制的图形或离屏节点可能没有独立范围。列表最多显示 512 项，完整树可用 CLI 导出。

**无窗口排查**　`inspect` 打印层级、模块、组件、逻辑像素坐标与源码位置。`--json` 还提供焦点顺序、语义动作、授权、资源计数和 VM 堆用量。输出省略正文、输入值、虚拟表格单元格与宿主数据。标识符和源码路径仍是可见的。Headless 使用确定性文本度量，和操作系统字体实际像素可能不同。

开发时可直接修改[写作台](../examples/workbench)。⌘/Ctrl + J 切换文稿，⌘/Ctrl + E 隐藏或重新挂载侧栏。运行 `scripts/macos-demo.sh --release workbench` 得到的本地应用会使用包内的独立副本。重复生成会刷新构建目录中的示例文件，请在仓库示例或自己的应用目录中开发。

## 包管理与跨平台验证

应用直接用 `require("json")`，需要编辑器补全时可以用 `require("@pkg/json")`。更新默认配置可执行 `louvre-ui sdk`。手动配置的 `.luaurc` 可以在 `aliases` 下添加 `"pkg": "./.louvre/types"`。`check --types` 在临时目录按已锁定的模块图分析项目，保留原始源码。手写的编辑器别名不会向运行时注册新模块。

制作者可在仓库根目录运行下面的命令生成本机测试索引。先按上文构建内置扩展并设置 `LOUVRE_NATIVE_DIR`。Windows 把可执行文件路径替换为对应的 `.exe`。

```sh
cargo build --release --locked -p louvre-csv
cargo build --release --locked -p louvre-cli --features desktop
python3 -B scripts/assemble_registry.py target/release/louvre-ui target/release target/local-registry --single --fixture
python3 -B scripts/smoke_packages.py target/release/louvre-ui target/local-registry --desktop
python3 -B scripts/smoke_stdlib.py target/release/louvre-ui --desktop
# 下行需要使用上文构建的四套运行时
python3 -B scripts/smoke_profiles.py target/release/louvre-ui --desktop
```

[构建流水线](../.github/workflows/cli.yml) 汇总四个目标的 CSV 程序，只在 Linux 生成一次跨平台测试项目和锁文件。每端都用移除 Cargo、rustc 和已有 CLI 的 PATH 重新安装、测试缓存与授权、打包，再删除源目录和旧用户配置，运行移动后的独立应用。Windows 读取原生窗口，Linux 用 Xvfb 和软件渲染。托管 Mac 测试首帧和签名，已登录的 Mac 另用 `--desktop` 检查窗口。

包管理器验收还会将全部 41 个标准模块装入同一个应用，删除开发目录后验证配置隔离。`--desktop` 模式下会启动独立进程，并发执行 SQLite、CSV 和正则查询，验证八项未获授权的操作都被拦截。可以单独执行 `python3 -B scripts/smoke_modules.py target/release/louvre-ui target/local-registry --desktop`。

标准库验收脚本检查环境配置、异步请求、应用存储、进程授权、菜单、子窗口重载以及独立成品。`--ci-clipboard` 会实际写入系统剪贴板，`--keys` 会发送按键和鼠标事件，两者仅供隔离的桌面测试环境使用。Linux 流水线还运行 `scripts/smoke_portal.py`，通过独立会话总线和 Xvfb 验证打包应用收到的文件授权、取消、托盘点击和通知内容。桌面服务端由测试程序提供。

发布后可手动运行[下载验收](../.github/workflows/verify-release.yml)，传入已核对的 `SHA256SUMS` 文件自身的 SHA-256。它使用公开地址下载成品和索引。相同的本机命令是 `python3 -B scripts/verify_release.py <摘要> --desktop`。在支持 Rosetta 的 Apple Silicon 上附加 `--arch x64` 可检查 Intel 包。应用开发者只用下载 CLI，以上制作者脚本不参与日常运行。
