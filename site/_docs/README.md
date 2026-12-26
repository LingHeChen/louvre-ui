# Louvre UI 文档站维护

仓库根目录的 [README](../../README.md#维护主页与文档站) 说明了预览命令。构建输出在 `target/site`，发布时只上传该目录。所有站内路径均兼容 GitHub Pages 的 `/louvre-ui/` 子目录。

## 内容来源

- [components.py](components.py) 定义组件、属性和使用提示。[examples](examples) 存放可直接运行的单文件，[image](image) 和 [project](project) 是资源与多文件示例。[host](host) 提供三个 Rust 宿主程序和无窗口测试。
- [guides.py](guides.py) 编排教程。[modules.py](modules.py) 存放调用片段、安装和授权说明，接口签名读取 SDK 与扩展源码。同步编辑版本说明时，核对 [catalog.py](catalog.py)、[indexes.py](indexes.py)、[guides.py](guides.py) 以及项目脚本。
- [catalog.py](catalog.py) 把以上内容和 [仓库文档](../../docs) 组装成独立页面。[build.py](build.py) 用同一组页面生成 HTML、原始 Markdown、可下载示例、搜索索引、AI 文档和站点地图。
- [screens](screens) 是示例运行时的 macOS 窗口截图。修改界面后，先运行相应脚本或 Cargo 示例，再截取单个窗口的初始状态，保存为同名的 2 倍尺寸 PNG。浏览器中的可交互演示是附加的网页模拟，由 [widgets.py](widgets.py) 与 [docs.js](docs.js) 维护。
- 控件和教程的示例应包含可执行的完整入口。模块页可以使用片段，需要同时交代导入、安装、许可和宿主条件。

## 自动检查

在仓库根目录构建网站后，可以检查导出内容、对下载文件实际运行 CLI，并测试宿主程序。

```sh
python3 -B site/_docs/check.py
cargo build --locked -p louvre-cli --bin louvre --no-default-features
python3 -B site/_docs/check.py --cli target/debug/louvre
cargo test --locked --no-default-features --manifest-path site/_docs/host/Cargo.toml
```

`check.py` 核对 SDK 中公开的组件和内置模块、HTML 与 Markdown 的代码一致性、站内链接和锚点、示例压缩包、搜索与 AI 清单。使用 Selenium 的浏览器测试见 [Pages 工作流](../../.github/workflows/pages.yml)。运行截图中的实际桌面窗口仍需对应的图形环境。

## 发布版本

在 [release.py](release.py) 设置当前正式版标签，同时更新[首页](../index.html)下载地址、文件大小和 [CLI 文档](../../docs/CLI.md)。Rust 示例需要把 [host/Cargo.toml](host/Cargo.toml) 中的 Git 依赖锁到正式版提交，同步锁文件和示例说明。重建站点后，运行上面的检查。首页、手册、下载示例、AI 文本和 JSON 清单应指向同一个发行版。

## 给助手的稳定地址

访问 [llms.txt](https://linghechen.github.io/louvre-ui/llms.txt) 获取目录。工具可按 `docs/manifest.json` 的 `pages[].markdown` 继续读取。组件记录中的 `mode` 为 `script`、`project` 或 `rust`，分别对应单文件、需要完整 Luau 项目和需要宿主工程的示例。变更地址时保留已公开示例的路径，避免破坏原来的链接。
