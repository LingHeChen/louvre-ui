# Louvre UI 文档站维护

仓库根目录的 [README](../../README.md#维护主页与文档站) 说明了预览命令。构建输出在 `target/site`，发布时只上传该目录。所有站内路径均兼容 GitHub Pages 的 `/louvre-ui/` 子目录。

## 内容来源

- [components.py](components.py) 定义组件、属性和使用提示。[examples](examples) 存放可直接运行的单文件，[image](image) 和 [project](project) 是资源与多文件示例。[host](host) 提供三个 Rust 宿主程序和无窗口测试。
- [guides.py](guides.py) 编排教程。[modules.py](modules.py) 存放调用片段、安装和授权说明，接口签名读取 SDK 与扩展源码。同步编辑版本说明时，核对 [catalog.py](catalog.py)、[indexes.py](indexes.py)、[guides.py](guides.py) 以及项目脚本。
- [catalog.py](catalog.py) 把以上内容和 [仓库文档](../../docs) 组装成独立页面。[build.py](build.py) 用同一组页面生成 HTML、原始 Markdown、可下载示例、搜索索引、AI 文档和站点地图。
- [screens](screens) 是示例运行时的 macOS 窗口截图。修改界面后，先运行相应脚本或 Cargo 示例，再截取单个窗口的初始状态，保存为同名的 2 倍尺寸 PNG。「运行示例」和[在线试写](studio.py)共享 [lab](lab) 中的浏览器适配层。
- 控件和教程的示例应包含可执行的完整入口。模块页可以使用片段，需要同时交代导入、安装、许可和宿主条件。

## 在线试写

- [lab_build.py](lab_build.py) 从 `crates/core/src/vm.rs` 提取加载顺序，拼接仓库内真实的 Luau 模块。试写和 CLI 共用[同一份 WebAssembly 运行时](../../crates/cli/web/vendor)，站点构建无需访问 npm。升级由维护者使用 [vendor_web.py](../../scripts/vendor_web.py) 校验上游归档、生成压缩包并保留许可。
- 每次运行使用独立 Luau VM，切换内置示例复用 Worker 中的 WebAssembly 加载器，编辑或分享的代码使用新 Worker。经 [host.luau](lab/host.luau) 生成有界快照，由 [render.js](lab/render.js) 更新 DOM。试写环境不提供原生文件、网络、资产或行源。原生效果以桌面窗口为准。
- 链接只带示例名时可直接运行仓库示例。用户代码在 URL 的 `#code=` 片段中，接收者必须手动运行。不要把私密数据放进分享链接。测试需覆盖超时、语法错误、还原、切换示例及未确认的分享代码。

## 完整 Web 示例

五万笔订单使用 `ui.rows` 和虚拟表格，需要 CLI 的 Web 渲染器。在仓库根目录执行 `python3 -B site/_docs/build.py --cli /path/to/louvre`，即可生成包含「试用订单表格」入口的完整站点。静态文档构建不带 `--cli` 时只展示代码和下载链接。

Pages 先构建静态文档。随后 `check.py --cli` 使用流水线编译的 CLI，把下载目录中的 `orders.luau` 导出为 `docs/examples/orders.html`，再插入入口并检查链接。重复执行会替换生成的示例。Selenium 会实际打开该应用，检查页内跳转、换页后重置选择及新订单号。此项独立于试写工具中的 28 个脚本。

## 助手首次使用

- [agent.py](agent.py) 从同一份表单和命令生成 `llms-quickstart.txt` 与 `louvre-ui.zip`。保持首次阅读在 4 KiB 以内，细节链接到具体主题。离线包只包含文本，`references` 下的跨页链接应指向本地 Markdown。
- `RECIPES` 同时生成页面预选、`docs/ai/tasks/*.txt` 和清单中的 `tasks`。页面组合按选择顺序保留原始 Markdown，显示的大小含 UTF-8 分隔符。稳定的任务文件另附任务要求和 CLI 提示。
- [trials](trials) 记录一次离线试用的两份初稿，不要随示例重写。评估新版本时记录实际资料、初稿、首次检查和打包结果，再验证操作行为。初始 `check` 不能代替交互回放。

## 自动检查

在仓库根目录构建网站后，可以检查导出内容、对下载文件实际运行 CLI，并测试宿主程序。

```sh
python3 -B site/_docs/check.py
cargo build --locked -p louvre-cli --bin louvre --no-default-features
python3 -B site/_docs/check.py --cli target/debug/louvre --replay
cargo test --locked --no-default-features --manifest-path site/_docs/host/Cargo.toml
```

`--replay` 使用 v0.6.0 或更新的 CLI 直接对下载包内的两个应用执行 25 步操作和断言，再检查待执行任务和定时器是否归零。使用不支持回放的 CLI 时去掉此参数。`host/tests/ai_trials.rs` 从 `trials` 加载原稿，测试计算、按钮禁用、暂停和组件卸载。宿主示例的下载包只带独立运行所需文件，不依赖仓库里的试用代码。

`check.py` 核对 SDK 中公开的组件和内置模块、HTML 与 Markdown 的代码一致性、站内链接和锚点、示例压缩包、搜索与 AI 清单。使用 Selenium 的浏览器测试见 [Pages 工作流](../../.github/workflows/pages.yml)。运行截图中的实际桌面窗口仍需对应的图形环境。

## 发布版本

在 [release.py](release.py) 设置当前正式版标签，同时更新[首页](../index.html)下载地址、文件大小和 [CLI 文档](../../docs/CLI.md)。Rust 示例需要把 [host/Cargo.toml](host/Cargo.toml) 中的 Git 依赖锁到正式版提交，同步锁文件和示例说明。重建站点后，运行上面的检查。首页、手册、下载示例、AI 文本和 JSON 清单应指向同一个发行版。

## 给助手的稳定地址

先读 [llms-quickstart.txt](https://linghechen.github.io/louvre-ui/llms-quickstart.txt)，访问 [llms.txt](https://linghechen.github.io/louvre-ui/llms.txt) 获取目录。工具可按 `docs/manifest.json` 的 `pages[].markdown` 继续读取。组件记录中的 `mode` 为 `script`、`project` 或 `rust`，分别对应单文件、需要完整 Luau 项目和需要宿主工程的示例。变更地址时保留已公开示例的路径，避免破坏原来的链接。
