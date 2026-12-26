local ui = require("ui")
local tickets = ui.state(1, "tickets")
local total = ui.computed(function()
    return tickets:get() * 12
end)

return ui.app {
    title = "派生状态", width = 380, height = 188,
    root = ui.Column {
        gap = 16, style = { padding = 24 },
        ui.Text { text = ui.binding(function()
            return string.format("%d 张票 · € %d", tickets:get(), total:get())
        end) },
        ui.Button { "加一张", id = "more", onClick = function()
            tickets:set(tickets:get() + 1)
        end },
    }
}
