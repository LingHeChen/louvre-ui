--!strict
local ui = require("@sdk/ui")
local host = require("@sdk/host")
local measure = require("./metrics")
local coast = require("./coast")

local chars = ui.state(0)
local paragraphs = ui.state(0)
local function update(text: string)
    local size, count = measure(text)
    chars:set(size)
    paragraphs:set(count)
    host.action("workspace.result.write", tostring(size))
end

local function metric(name: string, id: string, value: number): ui.Node
    return ui.Column {style={grow=true,gap=1},
        ui.Text {id=id,text=tostring(value),style={font_size=32,font_weight=650,color="#FFFEF4"}},
        ui.Text {name,style={color="#C2DCD0",font_size=13}},
    }
end

return ui.component {
    key = "statistics",
    onMount = function()
        update(host.call("workspace.text.read"))
        host.listen("draft","workspace.text.changed",update)
    end,
    render = function()
        return ui.Column {style={padding=24,gap=14,background="#204D43",border_radius=20},
            ui.Row {style={align_items="center",gap=6},
                ui.Text {"文稿统计",style={font_size=17,font_weight=650,color="#F8F9EC"}},
                ui.Spacer(),
                ui.Div{style={width=6,height=6,background="#94E4AD",border_radius=3}},
                ui.Text {"实时",style={font_size=12,color="#C7E5D5"}},
            },
            ui.Row {style={gap=16},
                metric("非空白字符","characters",chars:get()),
                metric("自然段","paragraphs",paragraphs:get()),
            },
            coast,
        }
    end,
}
