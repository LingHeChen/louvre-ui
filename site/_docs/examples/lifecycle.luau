local ui = require("ui")
local timer = require("timer")
local visible = ui.state(true)
local elapsed = ui.state(0)
local clock = ui.component {
    key = "clock",
    onMount = function()
        local handle = timer.interval(1000, function()
            elapsed:set(elapsed:get() + 1)
        end)
        return function() timer.cancel(handle) end
    end,
    render = function()
        return ui.Text { tostring(elapsed:get()) .. " 秒" }
    end,
}

return ui.app {
    title = "组件生命周期", width = 380, height = 195,
    root = ui.Column {
        gap = 16, style = { padding = 24 },
        ui.Toggle { "显示计时器", model = visible, id = "show" },
        ui.binding(function()
            return if visible:get() then clock else ui.Text { "计时器已卸载" }
        end),
    }
}
