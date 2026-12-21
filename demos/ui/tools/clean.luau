local ui, host = require("ui"), require("host")
ui.theme{mode="light",accent="#206855",hover="#185340",background="#F0F5F2",soft="#DCEFE8"}
local text = ui.state("","text")
local unique = ui.state(true)
local function clean()
    local seen, lines = {}, {}
    for line in string.gmatch(text:get(),"[^\n]+") do
        local trimmed = line:match("^%s*(.-)%s*$")
        if trimmed~="" and (not unique:get() or not seen[trimmed]) then
            table.insert(lines,trimmed)
            seen[trimmed] = true
        end
    end
    text:set(table.concat(lines,"\n"))
end
local function load(name: string) host.action("panel.open", name) end
return ui.app{title="文本工具 · 文本整理",width=768,height=576,root=ui.component{
    key="clean",
    onMount=function()
        host.action("panel.mounted",true)
        return function() host.action("panel.mounted",false) end
    end,
    render=function()
        return ui.Column{style={padding=26,gap=16,grow=true,background="$background"},
            ui.Row{style={align_items="center",gap=10},
                ui.Text{"文本整理",style={font_size=24,font_weight=700}},ui.Spacer(),
                ui.Button{"重新载入",id="reload",shortcut="mod+r",style={background="$surface",color="$text",hover_background="$soft"},
                    onClick=function() load("clean") end},
                ui.Button{"切换到阅读时长",id="switch",onClick=function() load("stats") end}},
            ui.TextArea{id="source",label="待整理文本",model=text,style={grow=true,padding=18,font_size=16}},
            ui.Row{style={background="$surface",padding=16,align_items="center",gap=16,border_radius=12},
                ui.Toggle{"合并重复行",model=unique,id="unique"},
                ui.Text{"自动去除空行和首尾空格",style={color="$muted",font_size=13}},ui.Spacer(),
                ui.Button{"应用整理",id="apply",onClick=clean}},
        }
    end,
}}
