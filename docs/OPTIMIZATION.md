# Louvre UI · 按需打包与包体分析

[Louvre UI v0.6.0](CLI.md#下载与启动) 提供 `analyze` 和四种构建模式。运行 `louvre help analyze` 查看本机用法。默认的 `auto` 和全量对照 `none` 都可以直接用预编译 CLI。

| 命令 | 成品内容 | 开发机需要 Rust |
| --- | --- | --- |
| `louvre build` 或 `--optimize=auto` | 保留入口能够访问的代码与扩展，选择预编译运行时 | 否 |
| `louvre build --optimize=size` | 同样裁剪脚本，再用 Cargo 为当前平台编译所需能力，合并可兼容的原生代码 | 是 |
| `louvre build --optimize=speed` | 按需编译，Rust 优先优化执行效率，可单独选择可信的内置扩展在进程内执行 | 是 |
| `louvre build --optimize=none` | 保留收集到的全部脚本、已安装依赖及工作程序，按已安装服务选择模板，用于排查差异 | 否 |

四种成品都能脱离 CLI、Rust 和项目目录运行。表中假设依赖已经就绪。安装 GitHub 源码形式的 Rust 扩展时仍需要 Cargo。`sync`、`dev`、`run` 和类型检查保留完整工程。裁剪不会修改源文件、`louvre.toml`、`louvre.lock` 或包缓存里的安装内容。

## 实测一个项目

在仓库或 v0.6.0 CLI 的解压目录中运行以下命令。把 CLI 加到 PATH，或给命令加上 `./` 前缀。

```sh
louvre sync examples/optimizer --locked --offline
louvre analyze examples/optimizer
louvre analyze examples/optimizer --optimize=size --json > receipts-plan.json
louvre build examples/optimizer --optimize=none --name Receipts-Full
louvre build examples/optimizer --name Receipts-Fast
louvre build examples/optimizer --optimize=size --name Receipts-Small
louvre build examples/optimizer --optimize=speed --in-process sqlite --in-process regex --name Receipts-Inline
```

[票据核对示例](../examples/optimizer)使用 SQLite 汇总金额，用正则检查编号。四种构建都应显示两笔核对通过，合计 ¥ 920。默认打包时，两条未调用的导出路径不再需要 JSON、HTTP、托盘和 `src/sync.luau`。可以在入口加上 `print(report.exportJson(data.summary))`，再运行 `analyze`，观察 `json` 被保留的原因。用 `--force` 可以覆盖已有的同类应用。

单文件也适用，例如 `louvre analyze examples/hello.luau`。省略路径时使用当前目录。应用版本、名称、资源和签名设置会影响成品大小，做精确比较时请固定这些设置，给每次打包指定不同目录下同名的 `-o` 输出路径。

### 一组实测结果

#### v0.6.0 正式包实测

在 Apple M4、macOS 27.0.1 上使用[正式版 Apple Silicon CLI](https://github.com/LingHeChen/louvre-ui/releases/download/v0.6.0/louvre-ui-0.6.0-macos-arm64.tar.gz)。所有构建采用默认的 `auto` 模式。体积统计磁盘上常规文件的字节数，耗时取一次预热后 9 次测量的中位数。[下载原始数据、文件摘要和复测命令](https://linghechen.github.io/louvre-ui/assets/benchmarks/v0.6.0.json)。

**Web 导出**　单文件内含浏览器运行时、Luau 源码、声明的图片和下载文件。静态目录按各文件原始大小相加，实际传输量受服务器压缩和浏览器缓存影响。计时包含命令行进程启动和写文件，浏览器打开页面的时间另计。

| 导出对象 | 字节数 | 构建中位数 |
| --- | ---: | ---: |
| Hello 单文件 | 641,240 | 20.45 ms |
| Pigment 单文件 | 643,067 | 19.46 ms |
| Prisme 单文件 | 3,099,322 | 34.08 ms |
| Prisme 静态目录 | 3,474,798 | 71.16 ms |

在 CLI 解压目录中复测前两项。Prisme 使用[本次图录的源码](https://github.com/LingHeChen/louvre-prisme/tree/9b7c3baa97c4c9bcdf4e7d9bde0554bc95289285)，在该仓库根目录执行后三行，先将 CLI 加入 PATH。

```sh
louvre build examples/hello.luau --web --force --single-file -o Hello.html
louvre build examples/web --web --force --single-file -o Pigment.html

louvre sync examples/prisme --locked --offline
louvre build examples/prisme --web --force --single-file -o Prisme.html
louvre build examples/prisme --web --force -o prisme-site
```

**桌面应用**　Hello 为 4.69 MiB，票据核对为 6.37 MiB，计入本地签名。新建项目原子替换入口到终端输出 `Reloaded` 的中位数为 24.29 ms。每轮修改票据核对项目的 `src/report.luau` 后，重新打包的中位数为 158.05 ms。可用下方同一组桌面测试脚本复测。

#### v0.5.0 正式包实测

在 Apple M4、macOS 27.0.1 上使用[正式版 Apple Silicon CLI](https://github.com/LingHeChen/louvre-ui/releases/download/v0.5.0/louvre-ui-0.5.0-macos-arm64.tar.gz)，按默认的 `auto` 模式打包。Hello 应用为 4.66 MiB，票据核对应用为 6.34 MiB。体积统计本地签名后 `.app` 中常规文件的总字节数，1 MiB 为 1,048,576 B。

预热后取 9 次中位数。新建项目原子替换入口文件至输出 `Reloaded` 日志为 20.52 ms。修改票据核对项目的 `src/report.luau` 后重新打包为 86.04 ms，包含进程启动和计时工具开销。结果会随机器和系统负载变化。[下载每次采样值及压缩包摘要](https://linghechen.github.io/louvre-ui/assets/benchmarks/v0.5.0.json)。

以下测试使用解压目录自带的脚本，需要 Python 3。输出目录 `bench` 应为新目录。热更新测试会打开本机窗口。

```sh
python3 -B scripts/bench_optimize.py ./louvre --rounds 9 --output bench
python3 -B scripts/bench_reload.py ./louvre --rounds 9
```

#### 发布前的开发版对比

2026 年 12 月在 Apple M4、macOS 27.0.1、Rust 1.97.0 上对比两份本地开发版。基线取自已支持按需打包的 P0–P5 本地构建。包体按本地签名后 `.app` 内所有常规文件的字节数相加。1 MiB 为 1,048,576 B。计时含进程启动和 `/usr/bin/time -l` 包装开销。下表采用首轮之后 9 次独立进程的中位数。

**日常开发建议先用 `auto`。** 在相同的票据核对项目中，默认应用从 13.52 MiB 降到 6.31 MiB，减少 53.3%。单文件 Hello 从 11.14 MiB 降到 4.65 MiB。增加预编译模板会占用开发机空间，本次主 CLI 从 36.08 MiB 变为 39.18 MiB，成品只携带选中的一个运行时。

| 票据核对构建 | 原生扩展执行方式 | 应用大小，MiB | 无窗口检查，ms |
| --- | --- | ---: | ---: |
| 旧版 `auto` | 两个独立程序 | 13.52 | 298.45 |
| `none` | 两个独立程序 | 10.09 | 56.19 |
| `auto` | 预链接，两个子进程 | 6.31 | 31.37 |
| `auto` 显式保留全部渲染器 | 两个独立程序 | 7.64 | 53.23 |
| `size` | 按需链接，两个子进程 | 6.31 | 30.71 |
| `size` 加两项 `--in-process` | 两个进程内处理线程 | 6.30 | 16.12 |
| `speed` | 按需链接，两个子进程 | 9.80 | 29.31 |
| `speed` 加两项 `--in-process` | 两个进程内处理线程 | 9.75 | 15.16 |

全量版本保留 8 个文件、5 个包和 16,373 B 字节码，其余版本保留 4 个文件、2 个包和 6,307 B 字节码。裁剪移除了 5 个函数和 1 个导出别名。删除源码后，8 个成品的 38 个节点、3 个焦点项、窗口初始像素均一致。再依次按下三行按钮，每次选中状态、详情与对应画面都一致，合计始终为 ¥ 920。

| 默认模式下的操作 | 旧版，ms | 新版，ms | 旧版峰值 RSS，MiB | 新版峰值 RSS，MiB |
| --- | ---: | ---: | ---: | ---: |
| Hello 分析 | 212.65 | 9.99 | 224.95 | 10.94 |
| Hello 打包 | 242.31 | 57.79 | 230.44 | 22.00 |
| 票据分析 | 319.24 | 11.69 | 239.12 | 12.66 |
| 票据重复打包 | 644.42 | 84.93 | 259.53 | 27.47 |
| 修改模块后打包 | 628.65 | 88.89 | 259.45 | 27.70 |

重打包每轮修改一个被导入模块的金额，计时结束后运行新成品核对修改值。首次分析票据示例耗时 17.07 ms，首次打包为 277.95 ms。打包前已执行分析。真实桌面项目普通保存至 `Reloaded` 从 367.03 ms 变为 16.61 ms，原子替换从 365.93 ms 变为 16.33 ms。热更新不计屏幕合成延迟。

**启动数据需要区分首次启动和重复启动。** 同一按钮在初始化时调用正则、SQLite、两者时，旧版中位数为 122.21、135.46、473.61 ms，新版为 21.68、21.53、29.09 ms。首次执行这三个新程序分别录得 388.93、361.15、666.05 ms，包含系统首次执行开销。这里测的是 `--louvre-check`，不包含创建真实窗口、GPU 绘制或用户输入。首次执行仍可能明显超过 50 ms。

在已经运行过的票据应用上，每轮换一个空的 `LOUVRE_HOME`。预链接模板检查耗时 30.39 ms，没有写出工作程序。保留全部渲染器的模板第一次释放程序为 259.87 ms，复用后为 57.57 ms，关闭缓存为 470.91 ms。操作系统的文件缓存没有清空。

[对比脚本](../scripts/bench_optimize.py)的 `--startup` 另测 512 次编号匹配。逐条调用为 31.49 ms，分 8 批为 35.51 ms，均包含应用初始化及逐项断言。不同调用成本、机器负载和部署方式都会影响结果。[验证脚本](../scripts/smoke_optimize.py)直接解包字节码与原生程序，验证动态导入回退、缓存损坏恢复和独立运行。复现命令见[开发手册](DEVELOPMENT.md#对比性能和成品)。

## 怎样读报告

`analyze` 读取当前项目与已经安装的依赖，用同一份构建计划编译 Luau 字节码并测量数据。它不启动应用、不求值首帧、不执行工作程序、不调用 Cargo，也不自动联网补包。缺少依赖时先检查并执行 `louvre sync --locked`。`build` 会额外验证工程并执行首帧预检。

`--json` 输出以字节为单位，`format` 为 `1`。

| 字段 | 用途 |
| --- | --- |
| `totals` | 文件、包、未压缩字节码与独立原生程序的前后总量，分开统计移除的函数、导出别名和常量 |
| `files` | 应用或插件的路径、保留状态、编译前后大小、删除的函数、别名和常量。整文件省略计入文件统计，不逐个累加其内部函数 |
| `packages`、`package_bytecode` | 包版本、声明依赖、保留原因 `required_by`、交付方式 `delivery`、原生程序和字节码大小 |
| `edges` | 按 `app` 或 `plugin:名称` 分组的依赖边，包括起点行号、模块导入、窗口入口、SDK 与原生调用 |
| `profile`、`capabilities` | 运行时类别和分析得到的可选能力。预编译模板可能覆盖更多能力，授权仍由项目和宿主控制 |
| `renderers` | 实际编入的可选 GPUI 渲染功能，可选值为 `image`、`grid`、`canvas` |
| `cache` | 按分析、字节码、工作程序、压缩数据与包体测量分组的命中和未命中次数，按操作计数，同一文件可有多次请求 |
| `in_process` | 显式选择在应用进程内运行的内置扩展，是 `linked_workers` 的子集 |
| `linked_workers`、`linked_libraries`、`shared_workers` | 合并到主程序的工作程序、显式链接的第三方库、复用相同可执行字节的包 |
| `fallbacks` | 无法静态证明安全时保留完整作用域的原因。该作用域不再提供精确的依赖边 |
| `output` | 桌面 CLI 测得的模板大小、压缩数据、资源和许可等。无桌面后端的 CLI 返回 `null` |

`output.runner_source` 为 `prebuilt` 时，`output.template` 指定模板名，`runner_bytes` 是封装和平台签名前的模板大小。自行编译的 CLI 未嵌入模板时，`development-cli` 表示使用当前可执行文件。`size` 与 `speed` 返回 `cargo` 和 `runner_bytes: null`，编译完成后由 `build` 输出实际运行时大小。`payload_bytes` 包括压缩后的应用数据和校验尾部。已链接的扩展会增加运行时大小，独立工作程序字节数的减少不能直接当作成品节省量。最终以同平台成品的实际文件大小为准。

## 哪些代码会留下

1. 从应用入口、可确定路径的 `window.open("src/detail.luau")` 和每个已启用插件的所有贡献入口出发。按运行时相同的相对路径和包边界解析 `require`，跟踪 `@pkg/`、`@sdk/`、传递依赖以及多个调用方对同一模块的需求。
2. 解析 Luau 语法树。模块用普通表、私有局部表或可识别的 `table.freeze` 返回时，按调用处对 `m.total`、`m["total"]` 等成员的读取保留函数及其引用。能确认无副作用的闭包定义、导出别名和标量常量可以移除。直接返回其他模块时，继续追踪调用方对成员的需求。顶层函数调用、初始化和 `require` 可能有副作用，会继续执行。
3. 对动态索引、表别名、遍历、方法调用或整体传递的导出表保留全部成员。遇到无法确定范围的 `require`、无法确定的窗口入口、无法分析的宿主分发或不支持的语法时，保留对应应用或插件的完整代码。识别到指定工作程序的原生调用会保留该程序，包名动态时扩大到所有候选工作程序。开发时仍可使用这些写法。
4. 只带上保留的包及相关许可。显式声明的图像资源会全部打包，运行时可能拼接资源名。相同的外部可执行文件只存储一次，包名、方法表和子进程仍各自独立。

把重依赖放在只在特定功能中调用的函数里更容易裁剪。下例中仅访问 `report.total` 时，可以同时移除 `encode` 与它独占的 `json` 导入。

```luau
return {
    total = function(a: number, b: number) return a + b end,
    encode = function(value: any) return require("json").encode(value) end,
}
```

### 可推断与动态导入

`local path = "./report"` 后的 `require(path)`、`require("./" .. "report")`、静态成员下标、不可变局部别名 `local fetch = require` 和 `pcall(require, path)` 都能参与分析。条件表达式和 `flag and "./a" or "./b"` 保留每个可能的分支。分析器不执行脚本，不根据当前分支猜测其他分支永远不会运行。重新赋值、遮蔽、任意函数返回值或超出分析预算会放弃推断。每个表达式最多枚举 32 个路径，单个路径最多 4,096 字节。

例如入口中执行 `require("./screens/" .. name)`，其中 `name` 来自用户输入，可以显式列出所有可能的目标。

```toml
[package.dynamic-imports]
"src/main.luau" = ["./screens/list", "./screens/detail"]
```

键是项目里的调用文件，值按该文件的 `require` 路径解析。每项允许 1 至 64 个不同的有效目标，覆盖这个文件中所有无法求值的直接导入。**开发者需保证清单完整**，漏写的模块可能在成品中无法加载。参数逃逸、动态宿主调用和不明窗口入口仍会触发保守处理。插件与依赖包无法借此增加授权。

### 运行时选择

默认构建只需要预编译 CLI。它内置 12 个模板，`analyze` 只读索引，首次打包按需解压模板和最多两份共享字典。可复用的模板会按摘要校验。

- 8 个模板提供全套控件。`core` 包含核心界面，`light` 增加环境、路径、时间和日志等能力，`files` 增加文件、配置和存储，`http` 在 `files` 上增加 HTTP。`base`、`network`、`tray`、`network+tray` 分别提供完整基础库、完整网络、托盘和两者组合。
- 4 个精简模板面向只用基础控件的核心界面。`compact` 不含内置扩展，`compact+regex`、`compact+sqlite`、`compact+regex+sqlite` 分别只链接需要的内置库。它们通过同一个可执行文件启动独立工作进程，首次运行无需释放扩展程序。内置扩展的链接资格由已验证的程序身份决定，同名第三方包不会获得这些能力。

v0.5.0 的 `auto` 只在以下条件都满足时选择精简模板。静态分析确认应用无需可选渲染器或额外标准库，成品中没有插件或第三方包，且内置扩展完全匹配。分析遇到动态导入回退，或归档缺少对应模板时保留完整控件。动态界面也可能从数据库直接读出节点，`build` 首帧预检发现未预料的控件时会改用完整控件和独立程序，不重复执行项目。此时实际交付方式和大小可能与静态 `analyze` 预测不同。若控件在后续交互才由数据生成，请在项目清单中显式保留。

**v0.6.0 的变化。** 纯 Lua 和 Luau 包与本地模块使用同一套可达性分析。只调用基础控件且可静态验证的脚本包也可以使用精简模板。无法确定的导入或控件、可选渲染器、插件和外部原生程序仍会使用完整模板。

`size` 和 `speed` 进一步按所需标准库、网络协议、原生扩展和 GPUI 控件定制当前平台的运行时。`image` 包括图片和 SVG，`grid` 包括 Table 和 VirtualList，`canvas` 包括绘图控件。分析会合并主窗口、其他窗口和插件的需求。声明图片资源会保留图片支持，动态访问 UI 表、手写 `kind` 和无法分析的代码会扩大保留范围。通过外部数据在运行时生成原始节点时，在现有 `[package]` 下用 `keep-renderers = ["image", "grid", "canvas"]` 指定所需功能。此设置只增加保留项。共享的 Luau VM、基础 GPUI 控件和平台无障碍支持始终保留。原生 AccessKit 适配器适用于 macOS 和 Windows。

`size` 使用 Rust `opt-level=z`，`speed` 使用 `opt-level=3`，两者都使用完整 LTO、单个代码生成单元和符号剥离。不同项目的结果受运行时、外部程序压缩率和目标架构影响。`speed` 可能明显增大体积，启动速度需单独测量。

### 增量缓存

`LOUVRE_HOME` 默认是 `~/.louvre-ui`。`cache-v1` 保存按内容寻址的语法树分析结果、导入与改写计划、Luau 字节码、工作程序、较大的压缩数据和运行时镜像。缓存记录包含框架和编译输入指纹，分析结果还区分调用方读取的成员及显式导入清单。每次仍会检查当前文件集合、重解依赖边和授权，缺失文件重新出现也能正确生效。原始解析树指针不会写入磁盘。

应用数据仍使用单个 zlib 流。打包时对较大的 Base64 数据分块压缩，复用已验证的压缩块。只修改一个 Luau 文件时，不必重新压缩无变化的原生程序或图片。`cache.payload_hits` 和 `cache.payload_misses` 按大块计数。

使用独立内置扩展时，`analyze` 用完整的部署配置、裁剪后的字节码、资源和内置程序摘要标识上次的精确尺寸记录。命中后不读取或展开工作程序。此时 `cache.measurement_hits` 为 1，工作程序和压缩块的请求次数可能为 0。`build` 仍会生成并验证实际字节，不会把尺寸记录用作应用内容。

构建数据使用本机密钥校验，独立运行时按内置摘要核对，工作程序按获准内容核对。缓存损坏或无法安全访问时自动重新生成，`LOUVRE_CACHE=off` 可关闭这层复用。密钥和用户缓存都只应由当前用户管理。缓存可能包含源码片段、资源和字节码，不应随项目发布。

```sh
louvre cache stats --json
louvre cache prune --max-mib 512 --dry-run
louvre cache prune --max-mib 512
```

清理按文件修改时间从旧到新选择，省略 `--max-mib` 会选择所有可清理项。只处理识别出的生成文件，不清理项目、依赖包、用户数据、授权、本机密钥或 Cargo 的构建目录。

## 编译定制运行时

使用 Rust stable 和本机的 C/C++ 工具链、SDK 及 GPUI 开发依赖。仓库流水线配置使用 Rust 1.97.0，平台依赖见 [Native CLI](../.github/workflows/cli.yml)。macOS 需要 Xcode 及 Metal 工具，Windows 使用 MSVC 与 Windows SDK，Linux 需要对应图形、字体及桌面开发库。CLI 在临时目录展开与自身一致的运行时源码和 Cargo.lock。第一次构建可能需要下载依赖和较大的磁盘缓存。准备好依赖后可用 `CARGO_NET_OFFLINE=true` 限制 Cargo 联网。

应用镜像的复用键包括工具链版本、框架源码、目标平台、启用能力、优化级别与链接扩展的身份。只改 Luau 界面且能力不变时通常可以复用。Cargo 中间文件位于 `LOUVRE_HOME/compiler/<目标平台>/`。退出构建进程后可按需删除相应平台的中间目录。普通应用启动不依赖这些文件。

## 原生扩展怎样合并

`size` 与 `speed` 自动合并用到的内置 SQLite 和正则扩展。默认每个扩展继续在单独子进程中按原有协议工作，多个程序共用同一个可执行映像。Cargo 有机会统一兼容依赖及其 Features，链接器可以移除未引用的代码。不同版本、不同链接约束或已编译二进制中的重复依赖仍可能存在。

对内置库可用 `--in-process sqlite` 或 `--in-process regex` 显式启用进程内线程。选择须与项目实际使用的包一致。这样可省去启动子进程的等待，也会失去进程隔离。`speed` 不会自动改变隔离方式。外部包、名称相同的第三方替代包和服务均不能启用该选项。提前启动和批量调用见[原生请求示例](PACKAGES.md#预热与批量请求)。

第三方扩展默认保留独立工作程序。只有可信任的 GitHub 源码包同时满足以下条件，才适合显式链接。

- 保留可独立构建的工作程序、适配层、固定版本的 `Cargo.lock` 和原生扩展协议。用 [GitHub 源码模式](PACKAGES.md) 安装并在本机授权。
- 作者在扩展自己的 `Cargo.toml` 中声明下方元数据。`src/lib.rs` 提供 `pub fn serve() -> std::io::Result<()>`，负责完整的标准输入输出协议。`src/main.rs` 仍可调用同一函数。仓库的 CSV 扩展提供了[元数据](../extensions/csv/Cargo.toml)、[可链接的库](../extensions/csv/src/lib.rs)和[独立程序](../extensions/csv/src/main.rs)。可用 `louvre add github.com/LingHeChen/louvre-ui/extensions/csv@v0.5.0 --source --native` 安装支持链接的源码包。预编译的 CSV 包仍以独立程序运行。
- 应用作者在每次构建时用 `--link-native` 点名需要合并的包。可重复指定不同包。仅有 Release 预编译包、缺少声明、未被项目引用或未授权的扩展不能通过此选项链接。

```toml
[package.metadata.louvre]
link = "worker-v1"
```

假设项目已经装有符合约定且实际引用的 `office` 包，并在源码依赖里设置 `default-features = false`、`features = ["word", "excel"]`，可按下列方式构建。

```sh
louvre analyze --optimize=size --link-native office --json
louvre build --optimize=size --link-native office
```

**v0.6.0** 支持同仓库多个扩展共享路径依赖。例如安装 [Louvre Packages](https://github.com/LingHeChen/louvre-packages) 中同一提交的 `docx` 和 `pptx` 源码后，可以执行 `louvre build --optimize=size --link-native docx --link-native pptx`。仓库、固定提交和源码树摘要都匹配时，两个扩展在一次构建中使用同一份临时源码，Cargo 能将共用的 OOXML 库识别为一个依赖。每个扩展仍分别核验授权和包摘要，继续在各自的子进程中运行。

如果扩展直接通过路径引用同一份 `louvre-native` SDK，构建器会核对 SDK 清单、实现文件、继承的版本、Rust Edition 及 Serde 依赖。只有匹配且无额外构建脚本时，才会在临时工作区复用框架自带的 SDK。这个过程不会改动缓存的源码归档。

链接会复核已授权工作程序、固定提交、源码树及包摘要，沿用安装时选择的 Cargo Features。临时工作区只允许使用框架和扩展锁文件已经记录的外部依赖，解析冲突会中止构建。此时可去掉 `--link-native` 保留独立扩展。第三方 Rust 构建脚本和链接进应用的本机代码具有本机执行权限。进程分离不提供操作系统沙箱，启用前请先审阅来源和代码。
