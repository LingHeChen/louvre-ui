local ui = require("ui")
ui.theme{mode="light",accent="#5641B0",hover="#49379A",background="#F2F1F7",soft="#EAE6FA",
    border="#DEDCE9",focus="#9384D5",text="#25243B"}
local active = ui.state(1,"active")
local docs = {
    {name="项目笔记", text=ui.state("今天的工作\n\n先把最小示例跑起来，再给它加上交互。\n\n一条可靠的记录，应当能被反复修改，也能撤销。","project")},
    {name="会议记录", text=ui.state("会议记录\n\n议题\n· 键盘与鼠标操作一致性\n· 输入法候选框的位置\n\n后续安排\n","meeting")},
    {name="草稿", text=ui.state("","scratch")},
}
local function current() return docs[active:get()] end
local function tab(n: number)
    return ui.Tab{docs[n].name,id="tab-"..n,shortcut="mod+"..n,
        checked=ui.binding(function() return active:get()==n end),
        style={padding=10,font_size=14,width=122},
        onClick=function() active:set(n) end}
end

local body = ui.component{key="document",render=function()
    local doc = current()
    return ui.TextArea{id="body",label=doc.name,document=doc.name,model=doc.text,
        autofocus=true,placeholder="从这里开始记录…",
        style={grow=true,padding=24,font_size=17,border_radius=12}}
end}
local status = ui.component{key="status",render=function()
    local text = current().text:get()
    local _,breaks = string.gsub(text,"\n","")
    return ui.Row{style={align_items="center",gap=16},
        ui.Text{id="metrics",text=string.format("%d 行    %d 个字符",breaks+1,utf8.len(text)),
            style={font_size=13,font_weight=500,color="$muted"}},
        ui.Spacer(),
        ui.Text{"切换标签时保留光标、选区和撤销历史",style={font_size=13,color="$muted"}},
    }
end}
return ui.app{title="随手记 · 多标签编辑器",width=828,height=620,root=ui.Column{
    id="editor",style={padding=26,grow=true,background="$background",gap=16},
    ui.Row{style={align_items="center",gap=12},
        ui.Text{"随手记",style={font_size=25,font_weight=700}},
        ui.Text{"本次会话",style={font_size=12,padding=6,border_radius=6,color="$accent",background="$soft"}},
        ui.Spacer(),
        ui.Text{"⌘ 或 Ctrl + 1 / 2 / 3   切换笔记",style={font_size=13,color="$muted"}}},
    ui.Row{gap=8,tab(1),tab(2),tab(3)},
    body,status,
}}
