local ui = require("ui")

return ui.app {
    width = 380, height = 190, initial = "rooms",
    routes = {
        ui.route {
            name = "rooms", path = "/",
            page = ui.page { title = "展厅", setup = function(ctx)
                return ui.Column {
                    gap = 14, style = { padding = 24 },
                    ui.Text { "请选择下一站" },
                    ui.Button { "前往 7 号展厅", id = "enter", onClick = function()
                        ctx.router:go("room", { number = 7 })
                    end },
                }
            end },
        },
        ui.route {
            name = "room", path = "/room/:number", params = { number = "int" },
            page = ui.page { title = "展厅详情", setup = function(ctx)
                return ui.Column {
                    gap = 12, style = { padding = 24 },
                    ui.Text { "展厅 " .. tostring(ctx.params.number) },
                    ui.Button { "返回", id = "back", onClick = function()
                        ctx.router:back()
                    end },
                }
            end },
        },
    },
}
