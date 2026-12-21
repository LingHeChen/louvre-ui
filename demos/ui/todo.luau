local ui = require("ui")
local state, bind = ui.state, ui.binding

local function palette(dark: boolean)
    ui.theme(if dark then {mode="dark", accent="#247666", hover="#1F6559", soft="#28483F"}
        else {mode="light", background="#EFF3F0", accent="#19664F", hover="#11523F",
            soft="#DCEFE6", text="#162E27", muted="#536D63", border="#D6E2DB"})
end
palette(false)

local draft, filter, serial = state("", "draft"), state("all"), state(4)
local items = state({})
local function remove(id: number)
    local nextItems = {}
    for _,item in items:get() do
        if item.id ~= id then table.insert(nextItems, item) end
    end
    items:set(nextItems)
end

local function item(id: number, title: string, category: string, initial: boolean)
    local done = state(initial)
    local row = ui.component{
        key="task-"..id,
        render=function()
            return ui.Row{id="row-"..id,style={height=60,padding=9,align_items="center",
                background="$surface",border_radius=10,gap=12},
                ui.Checkbox{id="check-"..id, model=done, text=title,
                    style={font_size=15,font_weight=500,color=if done:get() then "$muted" else "$text"}},
                ui.Spacer(),
                ui.Text{category,style={font_size=12,color="$muted"}},
                ui.Button{"移除",id="delete-"..id,label="移除"..title,onClick=function() remove(id) end,
                    style={padding=7,font_size=12,background="$surface",color="$muted",hover_background="$soft"}},
            }
        end,
    }
    return {id=id, done=done, row=row}
end
items:set({
    item(1,"整理产品访谈笔记","研究",true),
    item(2,"确认原型里的键盘交互","设计",false),
    item(3,"补齐无障碍测试用例","开发",false),
    item(4,"约团队做一轮体验走查","协作",false),
})

local completed = ui.computed(function()
    local n = 0
    for _,task in items:get() do if task.done:get() then n += 1 end end
    return n
end)
local function add()
    local title = draft:get():match("^%s*(.-)%s*$")
    if title=="" then return end
    local rows = table.clone(items:get())
    serial:set(serial:get()+1)
    table.insert(rows, item(serial:get(),title,"待分类",false))
    items:set(rows)
    draft:set("")
    filter:set("all")
end

local function tab(id: string,label: string)
    return ui.Tab{label,id="filter-"..id,checked=bind(function() return filter:get()==id end),
        style={padding=7,font_size=13},onClick=function() filter:set(id) end}
end

local list = ui.component{ key="list", render=function()
    local which = filter:get()
    local rows = {}
    for _,task in items:get() do
        if which=="all" or (which=="done")==task.done:get() then table.insert(rows,task.row) end
    end
    if #rows==0 then table.insert(rows,ui.Text{"这里暂时没有任务",style={padding=20,color="$muted"}}) end
    return ui.Scroll{id="tasks",style={grow=true,gap=7},table.unpack(rows)}
end}

return ui.app{title="今天 · 任务清单",width=740,height=656,root=ui.Column{
    id="page",style={grow=true,padding=30,background="$background",gap=18},
    ui.Row{style={align_items="center",gap=14},
        ui.Div{style={width=43,height=43,background="$accent",border_radius=13},
            ui.Canvas{style={width=43,height=43},label="清单",
                ui.Path{points={{11,22},{18,29},{32,14}},stroke="#FFFFFF",stroke_width=3,closed=false}}},
        ui.Text{"今日清单",style={font_size=26,font_weight=700}},ui.Spacer(),
        ui.Button{id="theme",shortcut="mod+d",
            text=bind(function() return if ui.tokens().mode=="light" then "切换深色" else "切换浅色" end),
            style={background="$surface",color="$text",font_size=13,hover_background="$soft"},
            onClick=function() palette(ui.tokens().mode=="light") end},
    },
    ui.Column{style={padding=18,background="$surface",border_radius=14,gap=6},
        ui.Row{style={align_items="center"},
            ui.Text{"今日进度",style={font_size=14,font_weight=600}},ui.Spacer(),
            ui.Text{id="count",text=bind(function() return string.format("已完成 %d / %d",completed:get(),#items:get()) end),
                style={color="$muted",font_size=13}}},
        ui.Progress{id="progress",label="完成比例",value=bind(function()
            return 100*completed:get()/math.max(#items:get(),1)
        end),style={height=12}},
    },
    ui.Row{gap=10,
        ui.Input{id="draft",model=draft,placeholder="写下一件要做的事，按回车添加",label="新任务",
            onSubmit=add,autofocus=true,style={grow=true,height=44,padding=10,font_size=15}},
        ui.Button{"添加任务",id="add",onClick=add,style={width=102,height=44}},
    },
    ui.Row{style={gap=6,align_items="center"},
        tab("all","全部"),tab("open","待完成"),tab("done","已完成"),ui.Spacer(),
        ui.Text{id="left",text=bind(function() return tostring(#items:get()-completed:get()).." 件待完成" end),style={font_size=13,color="$muted"}}},
    list,
}}
