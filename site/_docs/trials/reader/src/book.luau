local ui = require("ui")
local timer = require("timer")

return function(title)
    local page = ui.state(1)
    local running = ui.state(false)
    local handle = nil

    local function start()
        if handle ~= nil then return end
        handle = timer.interval(1000, function()
            page:set(page:get() + 1)
        end)
        running:set(true)
    end

    local function pause()
        if handle == nil then return end
        timer.cancel(handle)
        handle = nil
        running:set(false)
    end

    return ui.component {
        key = "book",
        onMount = function() return pause end,
        render = function()
            return ui.Column {
                gap = 12,
                ui.Text { title, style = { font_size = 20, font_weight = 600 } },
                ui.Text { "第 " .. page:get() .. " 页" },
                ui.Row {
                    gap = 12,
                    ui.Button {
                        "开始翻页", id = "start",
                        disabled = running:get(), onClick = start,
                    },
                    ui.Button {
                        "暂停", id = "pause",
                        disabled = not running:get(), onClick = pause,
                    },
                },
            }
        end,
    }
end
