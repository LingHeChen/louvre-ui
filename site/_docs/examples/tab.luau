local ui = require("ui")
local page = ui.state("works")
local function tab(title, key)
    return ui.Tab {
        title, id = key,
        checked = ui.binding(function() return page:get() == key end),
        onClick = function() page:set(key) end,
    }
end

return ui.app {
    title = "Tab", width = 380, height = 195,
    root = ui.Column {
        gap = 18, style = { padding = 24 },
        ui.Row { gap = 6, tab("作品", "works"), tab("作者", "artists") },
        ui.Text { text = ui.binding(function()
            return if page:get() == "works" then "戴珍珠耳环的少女" else "约翰内斯·维米尔"
        end) },
    }
}
