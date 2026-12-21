--!strict
local ui = require("@sdk/ui")
local counter = require("./counter")

return ui.app {
    title = "Hello Luau", width = 620, height = 540,
    root = ui.Scroll {
        style = { padding = 32, gap = 18, grow = true, background = "$background" },
        ui.Text { "Luau UI", style = { font_size = 16, color = "$accent", font_weight = 650 } },
        counter(),
        ui.Slot { id = "panels", style = { gap = 12 } },
        ui.Slot { id = "footer" },
    },
}
