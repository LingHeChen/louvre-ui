local ui = require("ui")
local level = ui.state(60, "level")

return ui.app {
  title = "Volume", width = 340, height = 210,
  root = ui.Column {
    style = { padding = 32, gap = 20 },
    ui.Text {
      style = { font_size = 24, font_weight = 600 },
      text = ui.binding(function()
        return string.format("Volume  %.0f%%", level:get())
      end),
    },
    ui.Slider {
      id = "volume", label = "Volume", model = level,
      min = 0, max = 100,
    },
  },
}
