# Louvre UI · 项目、类型提示与调试

从 `louvre-ui` 仓库根目录构建 `louvre-cli`，生成的 `louvre-ui` 命令可以运行不同的本地 Luau 项目。下面的命令使用 POSIX shell。Windows 上可把 `"$cli"` 替换为 `.\target\release\louvre-ui.exe`。

```sh
cargo build --locked --release -p louvre-cli --features desktop
cli="$PWD/target/release/louvre-ui"
"$cli" --help
"$cli" new my-app
"$cli" check my-app
"$cli" inspect my-app --json
"$cli" dev my-app
```

只需要检查和无窗口测试时，省略 `--features desktop` 即可。`new` 使用新目录，已有目录不会被覆盖。`run` 直接运行应用。`dev` 额外启用源码定位、文件监听和原生检查器。省略项目路径时默认使用当前目录。

### 安装到本机

也可以从仓库根目录安装桌面版 CLI。将 Cargo 的可执行文件目录加入 PATH 后，就可以在任意目录运行 `louvre-ui`。

```sh
cargo install --locked --path crates/cli --features desktop
louvre-ui --version
louvre-ui --help
```

## 文件和类型

| 文件 | 用途 |
| --- | --- |
| `ui.json` | 指定 `entry` 源文件与 `extensions` 扩展点映射 |
| `src/main.luau` | 返回根控件或 `ui.app`，可以相对导入其他文件 |
| `src/counter.luau` | 演示具名状态和独立组件 |
| `.luaurc`、`.louvre-ui/` | 将 `@sdk` 解析到生成的类型定义，供 Luau 编辑器和静态分析器使用 |
| `plugins.json`、`plugins/` | 可选的宿主授权表与插件代码，详见[插件管理](PLUGINS.md) |

编辑器需要支持 Luau 与 `.luaurc` 别名。启用 `--!strict`，用 `require("@sdk/ui")` 和 `require("@sdk/host")` 获得状态泛型、控件属性、样式、事件和宿主 API 提示。可以用 `"$cli" sdk my-app` 刷新生成的定义。命令会拒绝覆盖手写文件或已有的不同别名配置。运行时始终使用二进制内嵌的 SDK，生成的文件只用于分析。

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
"$cli" check my-app --types
"$cli" check examples/workbench --types
"$cli" check examples/workbench/plugins/goal --types
```

## 已有工程如何更新

现有工程的 `ui.json`、`plugins.json`、`require("@sdk/ui")` 和 `require("@sdk/host")` 沿用原格式。先执行 `"$cli" check my-app`，再执行 `"$cli" sdk my-app` 刷新类型文件。独立插件有自己的 `.luaurc` 时，可在对应目录上单独运行 `sdk`。

对于旧版脚手架生成且未改动的默认配置，命令会写好 `.louvre-ui/` 下的类型文件，再将 `.luaurc` 的 `aliases.sdk` 指向 `./.louvre-ui`。旧目录保留。若使用自定义路径，命令会保留原配置并提示调整。应用源码、插件授权和窗口标题仍由项目自身维护。

## 热更新如何工作

1. 监听线程约每 180 毫秒检查一次已知源码、目录和配置的元数据，空闲时约每 4 秒重新比对内容。连续两次读取一致才把变化放入窗口队列。
2. 宿主重新解析整个插件计划。只有内容、挂载位置或授权发生变化的部分需要新 VM。一个插件中的多个入口共用源码包，修改该包里的文件可能重建这个插件的所有入口。
3. 初次打开的代码有错时，开发窗口显示错误并等待保存。已有界面遇到新代码报错时继续使用上一个成功版本。诊断包含模块名、文件行号和可用的源码片段，修复后自动消失，也可以手动关闭。
4. 模块身份和权限不变时，匹配同名且类型相同的字符串、数字和布尔状态。把需要迁移的 `ui.state` 放在入口或启动时就会执行的文件顶层。闭包、普通表、正在进行的异步任务和被替换实例的编辑选区不会迁移。未变的兄弟实例保留焦点、编辑器和动画。
5. 关闭最后一个窗口后结束监听。宿主嵌入时可自行接入文件系统或其他来源，调用 `DesktopHandle::update` 提交 `Send` 闭包。入队成功后仍需在 UI 线程上完成验证和提交。

## 调试两种场景

**窗口实际布局**　开发模式下按 ⌘/Ctrl + Shift + I。点击节点查看高亮、来源行号、角色与原生布局范围。切换到组件和插槽视图，观察加载、卸载后模块与订阅数量是否变化。未绘制的图形或离屏节点可能没有独立范围。列表最多显示 512 项，完整树可用 CLI 导出。

**无窗口排查**　`inspect` 打印层级、模块、组件、逻辑像素坐标与源码位置。`--json` 还提供焦点顺序、语义动作、授权、资源计数和 VM 堆用量。输出省略正文、输入值、虚拟表格单元格与宿主数据。标识符和源码路径仍是可见的。Headless 使用确定性文本度量，和操作系统字体实际像素可能不同。

开发时可直接修改[写作台](../examples/workbench)。⌘/Ctrl + J 切换文稿，⌘/Ctrl + E 隐藏或重新挂载侧栏。运行 `scripts/macos-demo.sh --release workbench` 得到的本地应用会使用包内的独立副本。重复生成会刷新构建目录中的示例文件，请在仓库示例或自己的应用目录中开发。
