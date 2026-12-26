local ui = require("ui")
local dark = ui.state(false)

return ui.app {
    title = "主题与布局", width = 380, height = 190,
    root = ui.Column {
        style = { padding = 24, grow = true, background = "$background" }, gap = 12,
        ui.Row {
            style = { align_items = "center", grow = true },
            ui.Text { "展览日历", style = { font_size = 20, color = "$accent" } },
            ui.Spacer(),
            ui.Toggle { "深色", id = "theme", model = dark, onChange = function(on)
                ui.theme(if on then "dark" else "light")
            end },
        },
        ui.Divider(),
        ui.Text { "10:00 · 导览开始", style = { color = "$muted" } },
    }
}
