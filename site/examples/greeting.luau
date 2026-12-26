local ui = require("ui")
local name = ui.state("Louvre", "name")

return ui.app {
  title = "Greeting", width = 340, height = 210,
  root = ui.Column {
    style = { padding = 32, gap = 20 },
    ui.Text {
      style = { font_size = 24, font_weight = 600 },
      text = ui.binding(function()
        return "Bonjour, " .. name:get() .. "!"
      end),
    },
    ui.Input {
      id = "name", model = name, label = "Name",
      placeholder = "Your name", style = { height = 38 },
    },
  },
}
