--!strict
local ui = require("ui")
local state = require("state")
local task = require("task")
local timer = require("timer")

local phase = state.new("等待开始")
local loading = state.new(false)
local active: task.Scope? = nil
local function read(label: string, ms: number)
    return async(function()
        await(task.sleep(ms))
        return label
    end)
end

local start = timer.debounce(150, function()
    local group = task.scope()
    active = group
    group:run(function()
        loading:set(true)
        phase:set("正在加载…")
        local replies = await(task.all({read("订单", 900), read("库存", 400)}))
        phase:set(table.concat(replies, "、") .. "已就绪")
        active = nil
        loading:set(false)
    end)
end)

local function toggle()
    local group = active
    if group then
        group:cancel()
        active = nil
        loading:set(false)
        phase:set("已取消加载")
    else
        start()
    end
end

return ui.app {
    title = "Louvre · Async", width = 390, height = 210,
    root = ui.Column {
        style = {padding=28, gap=18},
        ui.Text {id="phase", text=phase, style={font_size=20,font_weight=600}},
        ui.Button {
            id="go", onClick=toggle,
            text=ui.binding(function() return if loading:get() then "取消" else "并行加载" end),
        },
    },
}
