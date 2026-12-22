--!strict
local ui, state, window = require("ui"), require("state"), require("window")
local title, text = state.new("阅读预览"), state.new("")
window.onMessage(function(message, from)
    if from ~= "main" or type(message)~="table" then return end
    if type(message.name)=="string" and type(message.text)=="string" then
        title:set(message.name)
        text:set(message.text)
    end
end)
ui.theme({mode="dark", background="#173B3D", text="#F8F3E3"})
return ui.app{
    title="阅读预览 · 纸笺",width=520,height=560,
    root=ui.Column{style={grow=true,padding=34,gap=22,background="$background"},
        ui.Text{"纸 笺    /    实 时 预 览",style={font_size=12,font_weight=650,color="#ECB581"}},
        ui.Text{text=title,style={font_size=23,font_weight=650}},
        ui.Div{style={height=1,background="#476263"}},
        ui.Scroll{style={grow=true},
            ui.Text{text=text,style={font_size=17,color="#F5F2E8",wrap=true}}},
        ui.Text{"在编辑窗口输入，内容将同步到这里",style={font_size=12,color="#B6CEC8"}},
    },
}
