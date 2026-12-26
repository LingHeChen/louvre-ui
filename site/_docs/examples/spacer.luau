local ui = require("ui")

return ui.app {
    title = "Spacer", width = 380, height = 136,
    root = ui.Row {
        style = { width = 340, padding = 24, align_items = "center" },
        ui.Text { "门票" },
        ui.Spacer(),
        ui.Text { "€ 12", style = { color = "$accent", font_weight = 600 } },
    }
}
