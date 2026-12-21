--!strict
local ui = require("@sdk/ui")
local host = require("@sdk/host")

local goal = ui.state(200, "target")
local count = ui.state(0)
local function update(text: string)
    count:set(tonumber(text) or 0)
end
local function option(n: number): ui.Node
    local selected = goal:get() == n
    return ui.Tab {
        tostring(n), id="target-"..n, checked=selected, label="目标 "..n.." 字符",
        style={grow=true,height=36,padding=6,font_size=14,border_radius=9,
            background=if selected then "#236851" else "#EFF2EB",
            color=if selected then "#FFFFFF" else "#465E51",
            hover_background=if selected then "#1E5B46" else "#E1EAE1",active_background="#659A79"},
        onClick=function() goal:set(n) end,
    }
end

return ui.component {
    key = "goal",
    onMount = function()
        update(host.call("workspace.result.read"))
        host.listen("size","workspace.result.changed",update)
    end,
    render = function()
        local n, target = count:get(), goal:get()
        local ratio = math.min(n / target,1)
        local hint = if n >= target then "已达到篇幅目标" else "再写 "..tostring(target-n).." 个字符就达标"
        return ui.Column {style={padding=24,gap=16,background="#FFFEFA",border_radius=20,border_color="#E3E8DE",border_width=1},
            ui.Row{style={align_items="center"},
                ui.Text {"篇幅目标",style={font_size=17,font_weight=650,color="#1C342E"}},
                ui.Spacer(),
                ui.Text {id="percent",text=string.format("%d%%",math.floor(100*ratio)),style={font_size=18,font_weight=650,color="#236851"}},
            },
            ui.Column {gap=7,
                ui.Progress {id="progress",label="写作进度",value=ratio,max=1,
                    style={height=12,color="#3A8B69",border_color="#E3EBE3"}},
                ui.Text {id="hint",text=hint,style={font_size=13,color="#63786B"}},
            },
            ui.Row {gap=8,option(200),option(300),option(500)},
        }
    end,
}
