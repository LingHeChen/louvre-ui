local ui = require("ui")

return ui.app {
    title = "Column", width = 380, height = 195,
    root = ui.Column {
        gap = 10, style = { padding = 28 },
        ui.Text { "版画与书籍", style = { font_size = 22, font_weight = 600 } },
        ui.Text { "黎塞留馆 · 二层", style = { color = "$muted" } },
        ui.Text { "10:00 – 18:00" },
    }
}
