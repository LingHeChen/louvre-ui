local ui = require("ui")

return function(name, floor)
    return ui.Row {
        style = { width = 300 },
        ui.Text { name, style = { font_weight = 600 } },
        ui.Spacer(),
        ui.Text { floor, style = { color = "$muted" } },
    }
end
