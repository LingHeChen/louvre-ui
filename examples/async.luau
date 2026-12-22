--!strict
local ui = require("ui")
local state = require("state")
local task = require("task")
local timer = require("timer")

local phase = state.new("等待开始")
local function read(label: string, ms: number)
    return async(function()
        await(task.sleep(ms))
        return label
    end)
end

local start = timer.debounce(150, function()
    async(function()
        phase:set("正在加载…")
        local replies = await(task.all({read("订单", 400), read("库存", 200)}))
        phase:set(table.concat(replies, "、") .. "已就绪")
    end)
end)

return ui.app {
    title = "Louvre · Async", width = 390, height = 210,
    root = ui.Column {
        style = {padding=28, gap=18},
        ui.Text {text=phase, style={font_size=20,font_weight=600}},
        ui.Button {"并行加载", id="go", onClick=function() start() end},
    },
}
