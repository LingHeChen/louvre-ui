local ui = require("ui")

return ui.app {
    title = "Text", width = 380, height = 166,
    root = ui.Column {
        style = { padding = 24 }, gap = 8,
        ui.Text { "玻璃金字塔", style = { font_size = 24, font_weight = 650 } },
        ui.Text { text = "巴黎 · 1989", style = { color = "$muted", font_size = 14 } },
    }
}
