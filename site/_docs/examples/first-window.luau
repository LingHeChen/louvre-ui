local ui = require("ui")
local count = ui.state(0, "visited")

local function visit()
    count:set(count:get() + 1)
end

return ui.app {
    title = "我的第一个窗口",
    width = 380, height = 180,
    root = ui.Column {
        gap = 16, style = { padding = 24 },
        ui.Text { text = ui.binding(function()
            return `已参观 {count:get()} 个展厅`
        end) },
        ui.Button {
            "参观下一间", id = "next",
            onClick = visit,
        },
    },
}
