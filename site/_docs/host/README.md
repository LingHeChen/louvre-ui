# Louvre UI · Rust 宿主示例

本工程固定使用 [Louvre UI b3e37b8](https://github.com/LingHeChen/louvre-ui/tree/b3e37b8)，首次运行由 Cargo 取得依赖。请先安装 Rust stable、本机编译工具链和 GPUI 所需的桌面库。各平台环境可参考[开发手册](https://linghechen.github.io/louvre-ui/docs/reference/development/)。

在解压出的工程目录执行任意一条命令。

```sh
cargo run --bin table
cargo run --bin virtual-list
cargo run --bin slot
```

如只需检查 5 万行行源、选中事件和模块装卸，执行 `cargo test --no-default-features`。
