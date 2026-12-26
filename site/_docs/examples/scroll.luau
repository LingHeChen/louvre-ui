local ui = require("ui")
local rooms = {}
for i = 1, 24 do
    rooms[i] = ui.Text { string.format("展厅 %02d", i) }
end

return ui.app {
    title = "Scroll", width = 380, height = 250,
    root = ui.Scroll {
        id = "rooms", label = "展厅", gap = 12,
        style = { height = 154, margin = 22, padding = 12 },
        table.unpack(rooms),
    }
}
