local ui = require("ui")
local exhibit = require("./exhibit")

return ui.app {
    title = "Gallery", width = 380, height = 186,
    root = ui.Column {
        gap = 12, style = { padding = 24 },
        exhibit("德农馆", "一层"),
        exhibit("黎塞留馆", "二层"),
    },
}
