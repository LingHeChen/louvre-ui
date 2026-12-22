--!strict
local ui = require("@sdk/ui")
local count = ui.state(0, "count")

return ui.app {
    title = "你好，Louvre UI",
    width = 420,
    height = 280,
    root = ui.Column {
        style = { padding = 32, gap = 18, grow = true, background = "$background" },
        ui.Text { "我的第一个桌面应用", style = { font_size = 24, font_weight = 650 } },
        ui.Text {
            id = "value",
            text = ui.binding(function() return "已点击 " .. tostring(count:get()) .. " 次" end),
        },
        ui.Button {
            "点击计数", id = "increment", style = { width = 132, height = 40 },
            onClick = function() count:set(count:get() + 1) end,
        },
    },
}
