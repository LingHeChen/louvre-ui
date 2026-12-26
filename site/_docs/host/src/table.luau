local ui, host = require("ui"), require("host")
local selected = ui.state(0)
local result = ui.state("选择一张票")

return ui.app {
    title = "Table", width = 440, height = 365,
    root = ui.Column {
        gap = 14, style = { padding = 20 },
        ui.Table {
            id = "tickets", label = "门票", source = host.call("tickets.list", 50000),
            columns = {
                { title = "编号", width = 220 },
                { title = "金额", width = 140, tabular = true },
            },
            rowHeight = 36, selected = selected, style = { height = 240, width = 380 },
            onRowClick = function(row)
                selected:set(row.index)
                result:set(row.key)
            end,
        },
        ui.Text { id = "selection", text = result },
    },
}
