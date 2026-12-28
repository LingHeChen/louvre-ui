"""Component contracts shared by the documentation, the AI index and the gallery."""
from dataclasses import dataclass
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


@dataclass(frozen=True)
class Control:
    name: str
    label: str
    section: str
    summary: str
    fields: str
    advice: str
    related: str
    kind: str = "script"

    @property
    def slug(self):
        return re.sub(r"(?<!^)([A-Z])", r"-\1", self.name).lower()

    @property
    def path(self):
        return "components/" + self.slug

    @property
    def code(self):
        if self.kind == "rust":
            return HERE / "host/src" / (self.slug + ".luau")
        if self.kind == "project":
            return HERE / "image/src/main.luau"
        return HERE / "examples" / (self.slug + ".luau")

    def props(self):
        return [{**FIELDS[field], "name": field.split(":")[0]} for field in self.fields.split()]


FIELDS = {}


def prop(key, kind, description, required=False):
    FIELDS[key] = {"type": kind, "description": description, "required": required}


prop("id", "string", "稳定的控件标识。显式指定时须非空且在当前树中唯一，避免 @module/ 前缀。")
prop("id:slot", "string", "宿主挂载点的唯一名称，对应 Module 或项目的扩展点配置。", True)
prop("style", "Style", "布局、尺寸、间距、边框和颜色。使用逻辑像素，颜色可引用主题令牌。")
prop("label", "Prop<string>", "提供给辅助技术的名称，尤其适合没有可见文字的控件。")
prop("text", "Prop<string>", "显示文字。静态字符串也可作为第一个数组项传入，两种形式只选一种。")
prop("gap", "Prop<number>", "相邻子节点的间距，也可写为 style.gap。顶层 gap 优先。")
prop("gap:scroll", "Prop<number>", "相邻子节点的垂直间距。")
prop("disabled", "Prop<boolean>", "默认 false。设为 true 后降低不透明度并阻止交互。")
prop("autofocus", "boolean", "请求初始焦点。同一界面只指定一个可聚焦控件。")
prop("shortcut", "string", "同一帧内唯一的快捷键，如 mod+j。mod 在 macOS 上对应 Command，在 Windows 上对应 Ctrl。")
prop("src", "Prop<string>", "本地图片路径。打包时把每个可能用到的资源写入 [package].assets。", True)
prop("onClick", "() -> ()", "用户点击或用键盘触发时调用，直接传入函数。")
prop("checked", "Prop<boolean>", "是否选中。默认 false。点击后需自行写入所绑定的状态。")
prop("model:bool", "State<boolean>", "必须传可写的布尔状态。用户切换后先更新状态，再执行 onChange。", True)
prop("onChange:bool", "(boolean) -> ()", "参数为切换后的布尔值。")
prop("model:text", "State<string>", "可写字符串状态。需要双向同步时优先使用此字段。")
prop("value:text", "Prop<string>", "外部控制的文本。与 model 选用一种，按需在 onChange 中更新值。")
prop("placeholder", "string", "输入为空时显示的占位文字。")
prop("document", "string", "区分同一控件编辑的不同文稿，切换时可以恢复各自的选区和编辑历史。")
prop("onChange:text", "(string) -> ()", "文本提交到模型后收到完整字符串。输入法组合中的文字仍留在编辑器。")
prop("onSubmit", "(string) -> ()", "按回车提交当前文本。")
prop("onSubmit:multi", "(string) -> ()", "按 Command 或 Ctrl 加回车提交。单独回车插入换行。")
prop("model:num", "State<number>", "可写数字状态。拖动或键盘操作后同步更新。")
prop("value", "Prop<number>", "当前数值，默认 0。可直接传入状态、计算值或绑定。")
prop("min", "number", "范围下界，默认 0。")
prop("max", "number", "范围上界，默认 100。设置时应大于 min。")
prop("onChange:num", "(number) -> ()", "接收新的数值，绑定 model 时状态已经写入。")
prop("source", "Rows", "本例用 Host::register_rows 提供行源。Luau 项目可用 ui.rows 把一页数据转成 Rows。不能直接传 Luau 数组。", True)
prop("columns", "{Column}", "至少一列。每列含 title，可选 width（默认 150）和 tabular。上限 256 列。", True)
prop("columns:list", "{Column}", "省略时显示每行第一项。即使指定列也不显示表头。")
prop("rowHeight", "number", "固定行高，默认 38，允许 12 到 1000。")
prop("selected", "Prop<number>", "Luau 从 1 开始计数。0 表示无选择。更换行源后检查索引是否仍然有效。")
prop("empty", "string", "行源为空时显示的文本。")
prop("onRowClick", "(Row) -> ()", "收到 { index: number, key: string }。index 从 1 开始，key 是当前行的稳定业务键。")
prop("x", "Prop<number>", "局部坐标中的横坐标，默认 0。")
prop("y", "Prop<number>", "局部坐标中的纵坐标，默认 0。")
prop("width", "Prop<number>", "矩形的宽度，直接写在形状上。")
prop("height", "Prop<number>", "矩形的高度，直接写在形状上。")
prop("radius", "Prop<number>", "圆的半径，使用逻辑像素。")
prop("fill", "Prop<string>", "填充色，如 #2456C8。与描边色分开使用。")
prop("stroke", "Prop<string>", "线条颜色。需要描边时同时指定正的 stroke_width。")
prop("stroke_width", "number", "大于 0 时绘制轮廓，否则填充。默认 0。")
prop("alpha", "Prop<number>", "单个形状的透明度，0 为透明，1 为不透明。")
prop("points", "{{number}}", "按顺序排列的 {x, y} 数值对。每个坐标都必须是有限数。")
prop("closed", "boolean", "默认 true。折线通常设为 false，并指定 stroke_width。")
prop("animate", "Animation", "控件可使用 opacity 或 translate_y 动画，需显式指定 property。")
prop("animate:rotation", "Animation", "画布对象可使用 rotation，角度单位为度。设置分组原点可控制旋转中心。")

BOX = "id label style animate"
ACTION = "id text label onClick shortcut disabled autofocus style animate"
EDIT = "id label model:text value:text placeholder document onChange:text"
FOCUS = "disabled autofocus style animate"
CHECK = "id text label model:bool onChange:bool shortcut " + FOCUS
GRID = "rowHeight selected empty onRowClick " + FOCUS
PAINT = "fill stroke stroke_width alpha animate:rotation"

CONTROLS = [
    Control("Div", "容器", "布局", "为一组子节点设置背景、边框和布局。", BOX,
            "子节点写在属性表的数组部分。需要横排或竖排时，可直接使用 Row 或 Column。Div 不接收 onClick，点击动作请使用 Button。", "Column Row Button"),
    Control("Row", "水平布局", "布局", "让子节点沿水平方向排列。", "id label gap style animate",
            "Row 设置 flex_direction 为 row。垂直居中用 style.align_items，沿主轴分布用 style.justify_content。", "Column Spacer Div"),
    Control("Column", "垂直布局", "布局", "将标题、正文和控件按垂直顺序排列。", "id label gap style animate",
            "Column 设置 flex_direction 为 column。间距用 gap，容器内边距用 style.padding。内容超过窗口高度时改用 Scroll。", "Row Scroll Divider"),
    Control("Scroll", "滚动容器", "布局", "在有限的高度内浏览一列内容。", "id label gap:scroll style animate",
            "设置明确的高度，或在受约束的父容器里使用 style.grow。所有子节点都会创建，大量等高数据可配合 Rust 行源使用 VirtualList。", "Column VirtualList Table"),
    Control("Spacer", "弹性间隔", "布局", "占据主轴上的剩余空间，将两侧内容推开。", "",
            "直接调用 ui.Spacer()。父容器需要有剩余空间，这个辅助函数返回带 grow = true 的 Div。需要固定间距时使用父容器的 gap。", "Row Column Divider"),
    Control("Divider", "分隔线", "布局", "用主题边框色分隔两段垂直内容。", "",
            "使用 ui.Divider() 创建高度为 1 的横线。需要竖线或自定义厚度时改用显式设置宽高和背景色的 Div。", "Column Div Spacer"),
    Control("Text", "文本", "内容", "显示静态文字或随状态变化的字符串。", "id text label style animate",
            "固定文本用第一个字符串参数。动态文本绑定到 text 字段，数字先用 tostring 或 string.format 格式化。", "Input Column Button"),
    Control("Image", "图片", "内容", "从本地项目加载图片，并把资源随应用一起分发。", "id src label style animate",
            "示例工程包含 mark.svg 和 louvre.toml。src 相对项目根目录解析，打包声明要与路径一致。支持 PNG、JPEG、WebP、GIF、SVG、BMP 和 TIFF。", "Canvas Text Row", "project"),
    Control("Button", "按钮", "交互", "点击后执行动作，并把结果写入状态。", ACTION,
            "onClick 接收无参函数。使用键盘聚焦后按回车或空格也可以触发。示例用命名状态保留收藏次数，快捷键为 mod+j。", "Tab Toggle Text"),
    Control("Tab", "标签页", "交互", "在同一个窗口中切换选中的内容。", "checked " + ACTION,
            "标签共用一个状态值。每个 checked 绑定到是否选中当前键，onClick 负责更新它。切换有独立历史的页面时使用路由。", "Button Row Text"),
    Control("Input", "单行输入", "交互", "通过 model 同步文本，按回车提交当前值。", EDIT + " onSubmit " + FOCUS,
            "model 需要可写状态。输入法确认后再触发 onChange。需要区分编辑中与已提交的内容时，像示例一样保留两份状态。", "TextArea Button Text"),
    Control("TextArea", "多行输入", "交互", "编辑带换行的文本并保留文稿的光标与选区。", EDIT + " onSubmit:multi " + FOCUS,
            "TextArea 使用多行输入机制。document 用来区分同一编辑器中的文稿。示例的 utf8.len 统计 Unicode 码点，组合字符可能包含多个码点。", "Input Scroll Text"),
    Control("Toggle", "开关", "交互", "切换一个立即生效的布尔设置。", CHECK,
            "model 必须是 ui.state(true) 或 ui.state(false) 这类布尔状态。请用 onChange 接收新值，避免再次反转状态。", "Checkbox Button Text"),
    Control("Checkbox", "复选框", "交互", "为表单里的独立选项记录勾选状态。", CHECK,
            "每个选项绑定自己的布尔状态。需要互斥选项时可以改为用多个 Tab 共享一个选中键。", "Toggle Tab Button"),
    Control("Slider", "滑块", "交互", "用鼠标拖动或方向键调整连续数值。", "id label model:num value min max onChange:num " + FOCUS,
            "需要读写时绑定数字状态 model，外部控制时用 value 配合 onChange。Home 和 End 可直接移动到范围边界。", "Progress Text Row"),
    Control("Progress", "进度条", "交互", "展示当前值在给定范围中的进度。", "id label value min max style animate",
            "进度条只负责显示，状态通过 value 读取。例子按章节数计算进度，按钮写入状态后进度条随之更新。", "Slider Button Text"),
    Control("Table", "数据表格", "数据与扩展", "按需读取行源，只显示视口内的等高数据行。", "id label source columns " + GRID,
            "示例注册 50,000 行门票。Rust 按 0 起始的索引取行，Luau 事件从 1 开始。排序后要重新创建 Rows，并按稳定键恢复选择或清空 selected。", "VirtualList Scroll Slot", "rust"),
    Control("VirtualList", "虚拟列表", "数据与扩展", "用无表头的虚拟行浏览大列表。", "id label source columns:list " + GRID,
            "示例仅在访问对应行时生成展厅名称。行读取函数应快速且无副作用。桌面和 Web 应用也可以用 ui.rows 创建分页行源，参见 Table 的纯 Luau 示例。", "Table Scroll Column", "rust"),
    Control("Slot", "宿主插槽", "数据与扩展", "在宿主界面中为动态模块预留一个挂载位置。", "id:slot label style",
            "Slot 必须是宿主的空节点，不传子控件。Rust 用 Module::new 指定模块名和插槽 id。插件工程也可通过 louvre.toml 的 extensions 建立映射。", "Div Column VirtualList", "rust"),
    Control("Canvas", "画布", "图形", "在局部坐标系内叠放几何形状。", BOX,
            "通过 style 设置画布尺寸。形状坐标相对于画布左上角，x 向右、y 向下。按子节点顺序绘制，后面的形状覆盖前面的形状。", "Path Rect Circle Group"),
    Control("Group", "图形分组", "图形", "移动一组图形的局部原点，并围绕它旋转。", "id x y animate:rotation",
            "此例将原点移到画布中心。卫星的 x = 46 表示离中心 46 个逻辑像素。修改动画 key 可重启动画，running = false 可暂停。", "Canvas Circle Path"),
    Control("Circle", "圆形", "图形", "用圆心和半径绘制实心圆或圆环。", "id x y radius " + PAINT,
            "x 和 y 表示圆心。绘制圆环时设置 stroke 和正数 stroke_width，省略 fill。画布的 label 可用于描述整幅图。", "Canvas Group Rect"),
    Control("Rect", "矩形", "图形", "用左上角坐标和宽高绘制直角矩形。", "id x y width height " + PAINT,
            "width 和 height 属于图形本身，直接写在 Rect 上。图表中要让每根柱子的 y 与 height 之和保持相同，才能对齐底边。", "Canvas Path Circle"),
    Control("Path", "路径", "图形", "用一串坐标绘制折线或封闭多边形。", "id points closed " + PAINT,
            "先设置 points，再根据用途选择填充或描边。折线用 closed = false 和正数 stroke_width。需要填充面和轮廓时可以叠放两个 Path。", "Canvas Rect Group"),
]
BY_NAME = {item.name: item for item in CONTROLS}
