local ui = require("ui")
local volume = ui.state(65, "volume")

return ui.app {
    title = "Slider", width = 380, height = 168,
    root = ui.Column {
        gap = 18, style = { padding = 28 },
        ui.Text { text = ui.binding(function()
            return string.format("音量 %.0f%%", volume:get())
        end) },
        ui.Slider {
            id = "volume", label = "音量", model = volume,
            min = 0, max = 100, style = { width = 275 },
        },
    }
}
