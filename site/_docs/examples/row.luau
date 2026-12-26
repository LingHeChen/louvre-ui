local ui = require("ui")

return ui.app {
    title = "Row", width = 380, height = 165,
    root = ui.Row {
        gap = 12, style = { padding = 28, align_items = "center" },
        ui.Text { "A", style = { padding = 10, background = "$soft", color = "$accent" } },
        ui.Text { "德农馆" },
        ui.Text { "一层", style = { color = "$muted" } },
    }
}
