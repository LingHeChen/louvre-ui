local ui = require("ui")
local count = ui.state(0, "count")

return ui.app {
  title = "Counter", width = 340, height = 210,
  root = ui.Column {
    style = { padding = 32, gap = 20, align_items = "center" },
    ui.Text {
      style = { font_size = 40, font_weight = 600 },
      text = ui.binding(function()
        return tostring(count:get())
      end),
    },
    ui.Button {
      "+ 1", id = "add", style = { width = 116, height = 38 },
      onClick = function() count:set(count:get() + 1) end,
    },
  },
}
