local ui = require("ui")
local book = require("./book")

local visible = ui.state(true)
local reader = book("《山间札记》")

return ui.app {
    title = "自动翻页",
    width = 380,
    height = 270,
    root = ui.Column {
        gap = 16,
        style = { padding = 24 },
        ui.Button {
            id = "visibility",
            text = ui.binding(function()
                return if visible:get() then "卸载阅读器" else "重新打开"
            end),
            onClick = function() visible:set(not visible:get()) end,
        },
        ui.binding(function()
            return if visible:get() then reader else ui.Text { "阅读器已卸载" }
        end),
    },
}
