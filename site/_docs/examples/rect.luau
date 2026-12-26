local ui = require("ui")

return ui.app {
    title = "Rect", width = 380, height = 216,
    root = ui.Canvas {
        label = "按月参观人数", style = { width = 300, height = 136, margin = 20 },
        ui.Rect { x = 60, y = 78, width = 48, height = 42, fill = "#A6BAF5" },
        ui.Rect { x = 126, y = 48, width = 48, height = 72, fill = "#7194F7" },
        ui.Rect { x = 192, y = 16, width = 48, height = 104, fill = "#2456C8" },
    }
}
