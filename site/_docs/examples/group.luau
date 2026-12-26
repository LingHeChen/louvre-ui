local ui = require("ui")

return ui.app {
    title = "Group", width = 380, height = 216,
    root = ui.Canvas {
        label = "旋转的卫星", style = { width = 300, height = 136, margin = 20 },
        ui.Group {
            x = 150, y = 68,
            animate = {
                property = "rotation", key = "orbit", from = 0, to = 360,
                duration_ms = 6000, repeat_forever = true,
            },
            ui.Circle { radius = 46, stroke = "#AFC1F7", stroke_width = 2 },
            ui.Circle { radius = 16, fill = "#2456C8" },
            ui.Circle { x = 46, radius = 8, fill = "#F4AC4B" },
        },
    }
}
