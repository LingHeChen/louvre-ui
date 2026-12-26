local ui = require("ui")
local task = require("task")
local status = ui.state("等待操作")
local busy = ui.state(false)

return ui.app {
    title = "异步任务", width = 380, height = 180,
    root = ui.Column {
        gap = 16, style = { padding = 24 },
        ui.Text { text = status },
        ui.Button { "加载展讯", id = "load", disabled = busy, onClick = function()
            busy:set(true)
            status:set("载入中…")
            async(function()
                await(task.sleep(500))
                status:set("本周开放 8 个展厅")
                busy:set(false)
            end)
        end },
    }
}
