local ui = require("ui")

return ui.app {
    title = "Slot", width = 380, height = 208,
    root = ui.Column {
        style = { padding = 24 }, gap = 14,
        ui.Text { "讲解面板" },
        ui.Slot { id = "details", style = { width = 300, height = 86 } },
    },
}
