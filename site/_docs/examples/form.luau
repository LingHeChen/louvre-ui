local ui = require("ui")
local guest, consent = ui.state(""), ui.state(false)
local result = ui.state("请先填写姓名，并勾选须知")
local ready = ui.computed(function()
    return guest:get():find("%S") ~= nil and consent:get()
end)
local function reserve()
    if ready:get() then result:set(guest:get() .. "，已登记") end
end

return ui.app {
    title = "预约参观", width = 380, height = 268,
    root = ui.Column {
        gap = 14, style = { padding = 24 },
        ui.Input { id = "guest", label = "姓名", model = guest,
            placeholder = "请输入姓名", onSubmit = reserve },
        ui.Checkbox { "我已阅读参观须知", id = "consent", model = consent },
        ui.Button { "预约", id = "confirm", onClick = reserve,
            disabled = ui.binding(function() return not ready:get() end) },
        ui.Text { text = result },
    }
}
