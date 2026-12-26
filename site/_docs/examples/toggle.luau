local ui = require("ui")
local enabled = ui.state(true)
local status = ui.state("已开启")

return ui.app {
    title = "Toggle", width = 380, height = 164,
    root = ui.Column {
        gap = 14, style = { padding = 24 },
        ui.Toggle {
            "接收提醒", id = "alerts", model = enabled,
            onChange = function(on)
                status:set(if on then "已开启" else "已关闭")
            end,
        },
        ui.Text { text = status },
    }
}
