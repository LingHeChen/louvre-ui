local ui = require("ui")

return ui.app {
    title = "Divider", width = 380, height = 170,
    root = ui.Column {
        style = { padding = 24, width = 340 }, gap = 14,
        ui.Text { "常设展览" },
        ui.Divider(),
        ui.Text { "临时展览" },
    }
}
