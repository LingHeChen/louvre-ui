local ui = require("ui")
local step = ui.state(2)

return ui.app {
    title = "Progress", width = 380, height = 187,
    root = ui.Column {
        gap = 14, style = { padding = 24 },
        ui.Progress { label = "阅读进度", min = 0, max = 5, value = step,
            style = { width = 285 } },
        ui.Button { "下一章", id = "next", onClick = function()
            step:set(step:get() % 5 + 1)
        end },
    }
}
