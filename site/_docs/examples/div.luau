local ui = require("ui")

return ui.app {
    title = "Div", width = 380, height = 175,
    root = ui.Div {
        style = {
            padding = 24, margin = 24,
            background = "$soft", border_radius = 12,
            border_width = 1, border_color = "$border",
        },
        ui.Text { "今日展讯", style = { color = "$accent", font_weight = 600 } },
    }
}
