local ui = require("ui")
local guide = ui.state(false)

return ui.app {
    title = "Checkbox", width = 380, height = 161,
    root = ui.Column {
        gap = 14, style = { padding = 24 },
        ui.Checkbox { "语音导览", id = "guide", model = guide },
        ui.Text { text = ui.binding(function()
            return if guide:get() then "总计 € 17" else "总计 € 12"
        end) },
    }
}
