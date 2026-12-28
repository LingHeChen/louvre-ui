# Louvre UI 来源与许可说明

Copyright (c) 2026 LingHeChen

除另有声明的部分外，Louvre UI 采用 [MITNC-1.0（MIT + NO CLAUDE）](LICENSE)。许可文本来自 [the-shop/mitnc](https://github.com/the-shop/mitnc)。

- Luau 响应式依赖图、路由、快照解析等代码沿用了 [LingHeChen/qingban](https://github.com/LingHeChen/qingban) 中的框架部分并作了改写。根目录的 [LICENSE](LICENSE) 保留了原项目的版权声明及 MITNC-1.0 全文，包括第 2 节。
- GPUI 视图、测量、文本缓存、虚拟表格等实现基于同一作者的本地 `mlua-gpui-demo` 原型重构，现以独立的 Rust 快照与事件接口连接宿主。构建和运行均不读取原型目录。
- 原生文本输入适配部分参考并改写了 Zed Industries 的 GPUI 0.2.2 `examples/input.rs`。保留 [Apache-2.0 声明和全文](docs/GPUI-APACHE-2.0.txt)。本项目将编辑状态抽到独立的 Rust 模型，并增加多行文本、分文档选区、组合输入及无障碍支持。
- 依赖版本与源记录在 [Cargo.lock](Cargo.lock) 中。各依赖保留其各自的版权与许可证。
- `packages/json` 收录 [rxi/json.lua 0.1.2](https://github.com/rxi/json.lua/tree/dbf4b2dd2eb7c23be2773c89eb059dadd6436f94) 的原版源码，保留 [MIT 许可](packages/json/LICENSE)。
- `packages/classic` 收录 [rxi/classic](https://github.com/rxi/classic/tree/e5610756c98ac2f8facd7ab90c94e1a097ecd2c6) 的原版源码，保留 [MIT 许可](packages/classic/LICENSE)。`1.0.0` 是 Louvre 包装版本。
- SQLite、正则和 CSV 扩展使用 `rusqlite`、`regex` 与 `csv`。扩展接口的版本独立于上游 crate 版本。发行包 `THIRD_PARTY.txt` 列出各目标的依赖与许可文本。
- CLI 的 Luau 静态分析使用 `tree-sitter`、`tree-sitter-language` 和 `tree-sitter-luau`（MIT）。应用运行时仍由 Luau 编译和执行字节码。
- GitHub 源码归档由 `zip` 读取。运行时压缩使用 `ruzstd` 与 `flate2` 等组件。网络和系统集成使用 `tokio`、`reqwest`、`tokio-tungstenite`、`cap-std`、`notify-rust`、`muda`、`global-hotkey` 以及目标平台的托盘实现。完整版本见 [Cargo.lock](Cargo.lock)，各平台的 `THIRD_PARTY.txt` 按实际构建的依赖生成。
- Web 导出内置 [Luau Web 1.5.1](https://github.com/xNasuni/luau-web) 的 Asyncify 版本和 Luau。CLI 将加载器适配为专用 Worker。相关 [MIT 许可与第三方声明](crates/cli/web/vendor/LICENSE.txt) 随 CLI 和 Web 应用分发。
