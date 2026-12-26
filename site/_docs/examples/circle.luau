local ui = require("ui")

return ui.app {
    title = "Circle", width = 380, height = 216,
    root = ui.Canvas {
        label = "两枚相交的圆", style = { width = 300, height = 136, margin = 20 },
        ui.Circle { x = 124, y = 68, radius = 45, fill = "#2456C8" },
        ui.Circle { x = 176, y = 68, radius = 45, fill = "#F4AC4B", alpha = 0.82 },
    }
}
