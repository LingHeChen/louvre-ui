# Louvre UI · 控件与原生交互

回到[框架 API](API.md)。

## 控件、布局与主题

常规控件接受一个属性表，`ui.Text{"标题"}` 与 `ui.Text{text = "标题"}` 等价。子元素写在同一个表的数组部分。可交互控件通用的属性包括 `id`、`label`、`disabled`、`autofocus` 和 `style`。仅给可按下的控件声明快捷键。

| 控件 | 用法 |
| --- | --- |
| `Div`、`Column`、`Row` | Flex 容器，`Column` 和 `Row` 也接受顶层 `gap` |
| `Slot` | 宿主提供的空容器。必须有唯一的 `id`，通过 `style` 控制尺寸、方向和间距。详见[独立模块](MODULES.md) |
| `Scroll`、`Spacer`、`Divider` | 纵向滚动、占据剩余空间、细分隔线。滚动区域需要高度或受约束的 `grow` |
| `Text`、`Image` | 文本和本地路径 `src`。为图片提供 `label`。路径由桌面宿主进程解析 |
| `Button`、`Tab` | `onClick()`，标签页选中状态用 `checked` 绑定 |
| `Toggle`、`Checkbox` | `model` 绑定布尔状态，可加 `onChange(bool)` |
| `Input`、`TextArea` | 单行 / 显式换行多行，支持 `model`、`placeholder`、`onChange(text)`、`onSubmit(text)`、`document` |
| `Slider`、`Progress` | `min`、`max` 默认 0 和 100。滑块可绑定 `model`，进度用 `value` |
| `Table`、`VirtualList` | 等高虚拟行，用 `source` 传入 Rust 行源，v0.6.0 起也支持 `ui.rows` 创建的页面，`selected` 使用 Luau 行号，0 表示无选择 |
| `Canvas`、`Group`、`Circle`、`Rect`、`Path` | 以逻辑像素绘制路径和形状。形状放在画布或分组内，支持 `x`、`y`、`fill`、`stroke`、`stroke_width`、`alpha`、`points` 等 |

事件更新受控状态后再调用 `onChange`。表格的 `onRowClick(row)` 同时提供当前行号 `row.index` 和稳定键 `row.key`。业务排序、筛选及选中记录的持久化由宿主或脚本决定。

### 从 Luau 构造表格

v0.6.0 的桌面端和 [Web 端](WEB.md) 都可以直接从 Luau 构造行源。Rust 宿主也可以注册行源，参见[数据表格示例](https://linghechen.github.io/louvre-ui/docs/components/table/)。

`ui.rows` 接收已加载的一页数据，在桌面端复制成不可变的 Rust 行源，在 Web 端由 Worker 生成只读快照。页面以外的数据仍由应用按需读取。表格只绘制视口内的行，绘制期间不会调用 Luau，也不会等待网络或文件。数据更新时替换行源，不要在每次绘制时重复构造。

```luau
local ui=require("ui")
local rows=ui.rows({
    {key="order-01",cells={"0001","茶叶","98.50"}},
    {key="order-02",cells={"0002","咖啡","72.00"}},
})
local selected=ui.state(0)
return ui.Table{
    id="orders",source=rows,selected=selected,
    columns={{title="编号"},{title="商品"},{title="金额"}},
    onRowClick=function(row) selected:set(row.index) end,
}
```

输入必须是连续数组。每个 key 是非空且页内唯一的 UTF-8 字符串，最长 1024 字节。cells 是 1 到 256 个 UTF-8 字符串组成的连续数组，每行列数一致。空页使用 `ui.rows({})`。每页最大 1024 行、2 MiB，桌面端单个 VM 的所有存活页面合计预算 16 MiB，含行和字符串结构开销。用 `rows:len()` 读取数量。筛选和翻页时，按照稳定键重建选择或清空。宿主自定义的 `register_rows` 依旧支持更大的惰性数据集。[纯 Luau 分页示例](https://linghechen.github.io/louvre-ui/docs/examples/orders.luau) 可以直接用 `louvre dev orders.luau --web` 运行。

### 只读取可见行

```rust
host.register_rows("items", |count: usize| {
    Ok(louvre_ui::Rows::new(count, |i| {
        let key = format!("item-{i}");
        louvre_ui::Row::new(key, [format!("第 {} 项", i + 1)])
    }))
})?;
```

```luau
local ui, host = require("ui"), require("host")
local selected = ui.state(0)
return ui.Table {
    id = "items", label = "项目",
    source = host.call("items", 50000),
    columns = { { title = "名称", width = 240 } },
    rowHeight = 38, selected = selected,
    onRowClick = function(row) selected:set(row.index) end,
}
```

Rust 使用从 0 开始的索引，Luau 从 1 开始。`Rows` 的读取函数应快速且无副作用，同一快照内按序号返回的记录必须稳定。排序、筛选或修改数据后创建新的 `Rows`，各行键在同一来源内必须唯一。新来源可能使当前选择失效，应同步更新或清空 `selected`。渲染器按需读取视口行，提交事件时再检查键是否仍与索引匹配。`VirtualList` 可省略表头与列配置，默认显示每行的第一项。

### 样式

- 布局使用逻辑像素。支持 `width`、`height`、`grow`、`auto_width`、`gap`、`padding`、`margin`、`wrap` 和 `flex_direction = "row"` 或 `"column"`。支持 `align_items = "center"`，`justify_content` 可用 `"center"`、`"end"`、`"space-between"`。绝对定位用 `position = "absolute"` 配合 `left` 和 `top`。
- 文字支持 `font_size`、`font_weight`、`color`。背景与边框包括 `background`、`border_radius`、`border_width`、`border_color`、`opacity`，还可指定 `gradient = { from, to, angle }` 和 `box_shadow = { { x, y, blur, spread, color } }`。
- `ui.theme("dark")` 或 `ui.theme{ mode = "light", accent = "#2456C8" }` 会更新订阅主题的视图。`ui.tokens()` 返回只读调色板。顶层样式颜色可写 `"#RRGGBB"` 或 `"$accent"`。可用颜色包括 `background`、`surface`、`text`、`muted`、`border`、`accent`、`hover`、`pressed`、`onAccent`、`soft` 和 `focus`。
- 控件可覆盖 `focus_color`、`hover_background` 和 `active_background`。禁用状态会降低不透明度，并阻止该控件响应事件。

### 动画

```luau
local ui = require("ui")
return ui.Text {
    "载入完成",
    animate = {
        key = "enter", property = "opacity",
        from = 0, to = 1, delay_ms = 60, duration_ms = 240,
        running = true, repeat_forever = false,
    },
}
```

普通控件支持 `opacity` 和 `translate_y`。画布形状与分组支持 `rotation`，角度单位为度。进度由后端独立维护，`running = false` 暂停，改变动画 `key` 会从头播放。单次动画使用三次缓出，重复动画按周期线性推进。动画帧不执行 Luau 事务。

## 输入与无障碍

- `mod` 在 macOS 对应 Command，在 Windows 对应 Ctrl。应用快捷键支持 `mod+字母`、`mod+数字`、`mod+enter`、`mod+space`，可插入 `shift+`。同一帧内不可重复。避免覆盖剪贴板和撤销等常用编辑键。
- Tab 和 Shift + Tab 移动焦点。按钮支持空格和回车。滑块支持方向键、Home、End。表格支持上下键、Home、End、空格和回车。设置 `label` 可给图标、输入框、表格和进度条提供可读名称。
- 编辑器使用 Unicode 字素边界移动光标与删除。系统输入法传入 UTF-16 范围。正在组合的文本只在本地编辑器中可见，确认后更新模型，取消恢复原选区。多行模式用回车换行，⌘/Ctrl + 回车提交。支持点击、拖选、双击选词、三击选行、剪贴板与撤销重做。
- 同一输入控件切换 `document` 时，保留最近 8 份文稿的编辑状态。撤销记录按单份文稿最多 64 步、4 MiB 历史文本控制。外部替换模型内容会重建该文稿的编辑状态。移除控件会释放其会话。
- 语义层提供角色、标签、值、选中状态与可用动作。macOS 和 Windows 通过 AccessKit 连接平台。表格额外暴露可见行。文本为每个硬换行生成文本段，提供字素边界、选区和可见字符坐标。超过 256 KiB、2,048 行或包含超过 255 字节的单个字素时，退回到基本值和操作。
- Headless 使用 `resize`、`bounds`、`focus`、`key`、`click`、`edit` 和虚拟剪贴板。`scroll_to(id, y)` 按逻辑像素滚动，`rows_in_view` 读取当前视口，`visible_rows(id, first)` 可单独检查指定窗口。`tick(Duration)` 推进动画。文字按 Unicode 列宽估算，原生字形、绘制与系统辅助功能需在相应平台验证。

## 运行边界

SDK 随运行时内嵌。开发时只加载 Luau 文本源码，独立应用读取自身携带的编译结果。每个 VM 设置 64 MiB 内存额度和每次执行 200 万次 Luau 中断检查的预算。它们不限制宿主闭包、图像解码或原生渲染分配。示例面向可信脚本，允许读取本地图片和宿主注册的能力。插件分别在独立的进程内 VM 中运行，由宿主审核清单和授权。同一进程内没有操作系统级的隔离，使用外部代码前请先审核来源、脚本及资源路径。
