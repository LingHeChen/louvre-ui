--!strict
local ui = require("@sdk/ui")
local host = require("@sdk/host")
local samples = require("./articles")

ui.theme({ mode="light", accent="#236851", hover="#18563F", pressed="#114532",
    text="#1C342E", background="#EEF1EB", muted="#65756D", soft="#DFEAE2", focus="#87AC94" })

local drafts = {ui.state(samples[1].body,"draft.1"), ui.state(samples[2].body,"draft.2")}
local current = ui.state(1,"active")
local focus = ui.state(false)
local function publish(text: string)
    host.action("workspace.text.write",text)
end

local logo = ui.Div { style={width=38,height=38,background="#236851",border_radius=12},
    ui.Canvas{label="手稿",style={width=38,height=38},
        ui.Path{points={{10,9},{20,12},{20,30},{10,27}},fill="#F5F5E6"},
        ui.Path{points={{22,12},{30,9},{30,26},{22,30}},fill="#B9DBBB"},
        ui.Path{points={{12,14},{18,16}},closed=false,stroke="#34694E",stroke_width=1.5},
        ui.Path{points={{12,18},{18,20}},closed=false,stroke="#34694E",stroke_width=1.5},
    },
}

local editor = ui.component {
    key="document",
    onMount=function() publish(drafts[current:get()]:get()) end,
    render=function()
        local index=current:get()
        local item=samples[index]
        return ui.Column {
            id="paper", style={grow=true,padding=32,border_radius=20,background="#FFFEFA",gap=18,
                border_color="#E3E8DE",border_width=1},
            ui.Row {style={align_items="center", gap=9},
                ui.Div{style={width=6,height=6,border_radius=3,background="#D69A53"}},
                ui.Text{item.category,style={font_size=13,color="#69796E",font_weight=550}},
                ui.Spacer(),
                ui.Slot{id="readout"},
            },
            ui.Text {item.title,id="title",style={font_size=30,font_weight=700}},
            ui.Div {style={height=1,background="#E1E5DC"}},
            ui.TextArea {
                id="draft",label="正文",document="sample-"..index,model=drafts[index],
                placeholder="写下你的第一句话…",onChange=publish,
                style={grow=true,padding=0,font_size=17,color="#35453E",border_width=0,background="#FFFEFA"},
            },
            ui.Row{style={align_items="center",gap=10},
                ui.Text{"本次编辑仅保留在当前窗口",style={font_size=12,color="$muted"}},
                ui.Spacer(),
                ui.Button{"切换文稿",id="switch",shortcut="mod+j",
                    style={background="$soft",color="$accent",hover_background="#CFE2D5",font_size=13},
                    onClick=function()
                        local nextDoc=3-current:get()
                        current:set(nextDoc)
                        publish(drafts[nextDoc]:get())
                    end},
            },
        }
    end,
}

return ui.app {
    title="写作台 · Louvre UI",width=1032,height=680,
    root=ui.Column {style={grow=true,background="$background",padding=28,gap=22},
        ui.Row {style={align_items="center",gap=12},
            logo,
            ui.Text{"写作台",style={font_size=23,font_weight=700}},
            ui.Spacer(),
            ui.Button {id="focus",shortcut="mod+e",
                text=ui.binding(function() return if focus:get() then "显示侧栏" else "专注写作" end),
                style={width=100,height=38,font_size=13,border_radius=10},
                onClick=function() focus:set(not focus:get()) end},
        },
        ui.Row {style={grow=true,gap=20},
            editor,
            ui.binding(function()
                return if focus:get() then ui.Div{style={width=0}} else
                    ui.Slot{id="panels",style={width=292,gap=16,overflow="scroll"}}
            end),
        },
    },
}
