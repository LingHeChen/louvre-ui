local ui = require("ui")
local note = ui.state("光从玻璃落下。", "note")

return ui.app {
    title = "TextArea", width = 380, height = 242,
    root = ui.Column {
        gap = 12, style = { padding = 24 },
        ui.TextArea {
            id = "notes", label = "笔记", document = "visit-1", model = note,
            placeholder = "记录参观感受", style = { width = 300, height = 108 },
        },
        ui.Text { text = ui.binding(function()
            return tostring(utf8.len(note:get())) .. " 个码点"
        end) },
    }
}
