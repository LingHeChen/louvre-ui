--!strict
local ui = require("@sdk/ui")
local count = ui.state(0, "counter")

return function(): ui.Node
    return ui.component {
        key = "counter",
        render = function()
            return ui.Column {
                gap = 14,
                ui.Text { "你好，桌面！", style = { font_size = 28, font_weight = 650 } },
                ui.Text { id = "value", text = "已点击 " .. tostring(count:get()) .. " 次" },
                ui.Button {
                    "再点一次", id = "increment", style = { width = 144, height = 40 },
                    onClick = function() count:set(count:get() + 1) end,
                },
            }
        end,
    }
end
