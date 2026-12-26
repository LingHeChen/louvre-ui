local ui = require("ui")

return ui.app {
    title = "Canvas", width = 380, height = 218,
    root = ui.Canvas {
        label = "蓝色山峰与太阳", style = { width = 300, height = 136, margin = 22 },
        ui.Rect { x = 0, y = 0, width = 300, height = 136, fill = "#EAF1FF" },
        ui.Circle { x = 220, y = 40, radius = 19, fill = "#F4AC4B" },
        ui.Path { points = { {0,136}, {98,28}, {200,136} }, fill = "#2456C8" },
        ui.Path { points = { {115,136}, {212,64}, {300,136} }, fill = "#7194F7" },
    }
}
