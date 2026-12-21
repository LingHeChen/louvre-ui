--!strict
local ui = require("@sdk/ui")
local host = require("@sdk/host")
local text = ui.state("准备就绪")

return ui.component {
    key = "sample",
    onMount = function()
        host.after("welcome", 500, function() text:set("已加载") end)
    end,
    render = function()
        return ui.Row {
            style = { padding = 16, background = "$surface", border_radius = 12, align_items = "center" },
            ui.Column {
                gap = 6,
                ui.Text { "我的插件", style = { font_size = 17, font_weight = 600 } },
                ui.Text { id = "status", text = text, style = { color = "$muted" } },
            },
            ui.Spacer(),
            ui.Button { "试一下", id = "run", onClick = function() text:set("收到了点击") end },
        }
    end,
}
