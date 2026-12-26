local ui = require("ui")
local count = ui.state(0, "favorites")

return ui.app {
    title = "Button", width = 380, height = 192,
    root = ui.Column {
        gap = 16, style = { padding = 28, align_items = "center" },
        ui.Text { text = ui.binding(function()
            return "已收藏 " .. tostring(count:get()) .. " 件作品"
        end) },
        ui.Button {
            "收藏作品", id = "save", shortcut = "mod+j",
            style = { width = 128, height = 40 },
            onClick = function() count:set(count:get() + 1) end,
        },
    }
}
