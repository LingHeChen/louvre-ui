local ui, host = require("ui"), require("host")
ui.theme{mode="light", accent="#1554AA",hover="#12468B",soft="#E5EFFC",text="#142E49",background="#F2F5FA"}
local status, search, descending = ui.state(""), ui.state(""), ui.state(false)
local selected, selectedKey = ui.state(0), ui.state("")
local source = ui.computed(function()
    return host.call("orders.find", {status=status:get(),search=search:get(),descending=descending:get()})
end)
local function clearSelection()
    selected:set(0)
    selectedKey:set("")
end
local summary = host.call("orders.summary")
local function metric(key: string,title: string,value: number,color: string)
    return ui.component{key=key,render=function()
        return ui.Row{style={grow=true,gap=14,padding=15,height=90,background="$surface",border_radius=12,align_items="center"},
            ui.Div{style={height=44,width=4,background=color,border_radius=2}},
            ui.Column{ui.Text{title,style={font_size=13,color="$muted"}},
                ui.Text{tostring(value),id=key,style={font_size=24,font_weight=700}}},
        }
    end}
end

local function tab(id: string, title: string, choice: string)
    return ui.Tab{title,id=id,checked=ui.binding(function() return status:get()==choice end),
        onClick=function() status:set(choice) clearSelection() end,style={font_size=13}}
end
local tableView = ui.component{key="table",render=function()
    return ui.Table{id="orders",label="订单明细",source=source:get(),rowHeight=38,selected=selected,
        empty="没有符合条件的订单",style={grow=true,border_radius=10,height=390,font_size=14},
        columns={
            {title="订单编号",width=148},{title="客户",width=180},{title="地区",width=108},
            {title="金额",width=148},{title="履约状态",width=146},{title="下单日期",width=110},
        },
        onRowClick=function(row)
            selected:set(row.index)
            selectedKey:set(row.key)
        end}
end}
local selection = ui.component{key="selection",render=function()
    return ui.Text{id="selection",text=if selected:get()==0 then "点击一行查看订单编号"
        else string.format("已选中 %s   ·   第 %d 行",selectedKey:get(),selected:get()),
        style={font_size=13,color="$accent",font_weight=600}}
end}
local footer = ui.component{key="footer",render=function()
    return ui.Row{style={gap=12,align_items="center",height=24},
        ui.Text{id="matches",text=string.format("共 %d 条",source:get():len()),style={font_size=13,color="$muted"}},
        ui.Spacer(),selection}
end}

return ui.app{title="订单工作台 · 示例数据",width=1016,height=760,root=ui.Column{
    id="page",style={grow=true,padding=28,background="$background",gap=16},
    ui.Row{style={align_items="center",gap=14},
        ui.Text{"订单工作台",style={font_size=26,font_weight=700}},
        ui.Text{"示例数据",style={font_size=12,padding=5,border_radius=5,color="$accent",background="$soft"}},
        ui.Spacer(),
        ui.Input{id="search",model=search,label="搜索订单",placeholder="订单编号、客户或地区",
            style={width=268,padding=9},onChange=clearSelection}},
    ui.Row{gap=14,metric("total","全部订单",summary.total,"#336FC3"),
        metric("ready","待发货",summary.ready,"#DF8734"),metric("completed","已完成",summary.completed,"#24966E")},
    ui.Row{style={align_items="center",gap=6},tab("all","全部",""),tab("pending","待发货","待发货"),
        tab("delivery","运输中","运输中"),tab("closed","已完成","已完成"),tab("returned","已退款","已退款"),ui.Spacer(),
        ui.Button{id="sort",text=ui.binding(function() return if descending:get() then "编号 ↓" else "编号 ↑" end),
            style={font_size=13,background="$surface",color="$text",hover_background="$soft"},
            onClick=function() descending:set(not descending:get()) clearSelection() end}},
    tableView,footer,
}}
