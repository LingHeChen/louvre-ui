local ui = require("ui")
local name = ui.state("", "name")
local saved = ui.state("")

return ui.app {
    title = "Input", width = 380, height = 185,
    root = ui.Column {
        gap = 12, style = { padding = 24 },
        ui.Input {
            id = "name", label = "姓名", placeholder = "输入姓名后按回车",
            model = name, style = { width = 292 },
            onSubmit = function(text) saved:set(text) end,
        },
        ui.Text { text = ui.binding(function()
            return if saved:get() == "" then "等待提交" else "你好，" .. saved:get()
        end) },
    }
}
