local ui = require("ui")

return ui.app {
    title = "Path", width = 380, height = 216,
    root = ui.Canvas {
        label = "参观人数变化", style = { width = 300, height = 136, margin = 20 },
        ui.Path {
            points = { {20,112}, {85,50}, {145,86}, {205,35}, {280,61} },
            closed = false, stroke = "#2456C8", stroke_width = 4,
        },
    }
}
