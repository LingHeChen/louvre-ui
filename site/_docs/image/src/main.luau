local ui = require("ui")

return ui.app {
    title = "Image", width = 340, height = 190,
    root = ui.Row {
        style = { padding = 32, align_items = "center" }, gap = 18,
        ui.Image {
            src = "mark.svg", label = "Louvre UI 标志",
            style = { width = 72, height = 60 },
        },
        ui.Text { "Louvre UI", style = { font_size = 24, font_weight = 650 } },
    },
}
