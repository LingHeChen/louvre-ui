local ui = require("ui")

local quantity = ui.state(1)
local guided = ui.state(false)
local total = ui.computed(function()
    return quantity:get() * 15 + (guided:get() and 6 or 0)
end)

return ui.app {
    title = "票价计算器",
    width = 380,
    height = 270,
    root = ui.Column {
        gap = 16,
        style = { padding = 24 },
        ui.Text { text = "参观门票 · 15 元/张" },
        ui.Row {
            gap = 12,
            ui.Button {
                "−", id = "decrease",
                disabled = ui.binding(function() return quantity:get() <= 1 end),
                onClick = function()
                    if quantity:get() > 1 then
                        quantity:set(quantity:get() - 1)
                    end
                end,
            },
            ui.Text {
                text = ui.binding(function() return quantity:get() .. " 张" end),
            },
            ui.Button {
                "+", id = "increase",
                onClick = function() quantity:set(quantity:get() + 1) end,
            },
        },
        ui.Checkbox { "加购导览（每单 6 元）", id = "guided", model = guided },
        ui.Text {
            text = ui.binding(function() return "总价 " .. total:get() .. " 元" end),
            style = { font_size = 22 },
        },
    },
}
