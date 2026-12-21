local ui, host = require("ui"), require("host")
local text = ui.state("设计讨论\n\n记录值得保留的想法。\n记录值得保留的想法。\n\n整理后，分享给团队。","text")
local speed = ui.state(320)
local count = ui.state(0)
local message = ui.state("正在统计…")
local function measure()
    message:set("正在统计…")
    host.task("current","text.measure",text:get(),function(n,err)
        if err then message:set(err) return end
        count:set(n)
        message:set("已排除空白字符")
    end)
end
local function load(name: string) host.action("panel.open",name) end
return ui.app{title="文本工具 · 阅读时长",width=768,height=576,root=ui.component{
    key="stats",
    onMount=function()
        host.action("panel.mounted",true)
        measure()
        return function() host.action("panel.mounted",false) end
    end,
    render=function()
        return ui.Column{style={padding=26,gap=16,grow=true,background="$background"},
            ui.Row{style={align_items="center",gap=10},
                ui.Text{"阅读时长",style={font_size=24,font_weight=700}},ui.Spacer(),
                ui.Button{"重新载入",id="reload",shortcut="mod+r",style={background="$surface",color="$text",hover_background="$soft"},
                    onClick=function() load("stats") end},
                ui.Button{"切换到文本整理",id="switch",onClick=function() load("clean") end}},
            ui.TextArea{id="source",label="原文",model=text,style={grow=true,padding=18,font_size=16},onChange=measure},
            ui.Row{style={background="$surface",padding=18,align_items="center",gap=24,border_radius=12},
                animate={property="opacity",from=0.2,to=1,duration_ms=280,repeat_forever=false},
                ui.Column{gap=4,
                    ui.Text{id="result",text=ui.binding(function() return tostring(count:get()).." 字" end),style={font_size=21,font_weight=600}},
                    ui.Text{text=message,style={font_size=13,color="$muted"}}},
                ui.Spacer(),
                ui.Column{gap=4,style={width=240},
                    ui.Text{text=ui.binding(function() return string.format("每分钟阅读 %d 字",math.round(speed:get())) end),style={font_size=13}},
                    ui.Slider{id="speed",label="阅读速度",min=100,max=800,model=speed}},
                ui.Text{id="estimate",text=ui.binding(function()
                    return string.format("约 %d 秒",math.ceil(count:get()/speed:get()*60))
                end),style={color="$accent",font_size=19,font_weight=600}}},
        }
    end,
}}
