local ui, host = require("ui"), require("host")
local selected = ui.state(0)

return ui.app {
    title = "VirtualList", width = 380, height = 360,
    root = ui.Column {
        gap = 12, style = { padding = 24 },
        ui.VirtualList {
            id = "rooms", label = "展厅", source = host.call("rooms.list", 50000),
            rowHeight = 36, selected = selected, style = { width = 310, height = 216 },
            onRowClick = function(row) selected:set(row.index) end,
        },
        ui.Text { id = "selection", text = ui.binding(function()
            return if selected:get() == 0 then "请选择展厅" else "已选 " .. tostring(selected:get())
        end) },
    },
}
