local ui, host = require("ui"), require("host")
local result = ui.state("0")
return ui.Column {
    ui.Text { text = result },
    ui.Button {
        "Sum",
        id = "sum",
        onClick = function()
            result:set(tostring(host.call("math.sum", { 13, 29 })))
        end,
    },
}
