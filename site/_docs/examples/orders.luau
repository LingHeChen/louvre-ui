--!strict
-- 与桌面端共用的分页表格。运行 louvre dev orders.luau --web 预览。
local ui = require("ui")
local window = require("window")

local pageSize, pages = 1000, 50
local page = ui.state(1)
local selected = ui.state(0)
local width = ui.state(510)
local statuses = {"已发货", "待支付", "已签收", "已取消"}

window.on("resize", function(info)
    width:set(math.clamp(math.floor(info.width) - 28, 288, 510))
end)

local function key(n: number): string
    return string.format("LV-%05d", n)
end

-- 只在页码变化时生成一页数据，选行和调整窗口都可复用行源。
local source = ui.computed(function()
    local offset = (page:get() - 1) * pageSize
    local rows: {ui.RowData} = {}
    for i = 1, pageSize do
        local n = offset + i
        local amount = string.format("%.2f", (n * 53 % 97987) / 100)
        rows[i] = {key=key(n), cells={key(n), statuses[1 + n % 4], amount}}
    end
    return ui.rows(rows)
end)

local function nav(id: string, label: string, step: number)
    local limit = if step > 0 then pages else 1
    return ui.Button{
        id=id, text=label, disabled=ui.binding(function() return page:get() == limit end),
        style={width=72, height=44, background="#273DD6", border_radius=5},
        onClick=function()
            selected:set(0)
            page:set(math.clamp(page:get() + step, 1, pages))
        end,
    }
end

local function current(): string
    local row = selected:get()
    return if row == 0 then "未选择订单" else key((page:get() - 1) * pageSize + row)
end

local function caption(): string
    return string.format("%d / %d", page:get(), pages)
end

local panel = ui.component{key="panel", render=function()
    local w = width:get()
    local first, second = math.floor(w * .38), math.floor(w * .28)
    return ui.Column{gap=18, style={width=w},
        ui.Row{style={align_items="center"},
            ui.Text{"订单记录", style={font_size=24, font_weight=650}},
            ui.Spacer(),
            ui.Text{id="selected", text=ui.binding(current), style={font_size=16, color="#293DC4"}},
        },
        ui.Table{
            id="orders", label="订单明细", source=source:get(), selected=selected, rowHeight=34,
            style={width=w, height=330, border_width=1, border_color="#D1D5DE",
                border_radius=8, background="#FFFFFF"},
            columns={{title="订单号", width=first}, {title="状态", width=second},
                {title="金额（元）", width=w-first-second-2, tabular=true}},
            onRowClick=function(row)
                -- 稳定键标识整张订单表里的订单，行号在每页从 1 开始。
                if row.key == key((page:get() - 1) * pageSize + row.index) then
                    selected:set(row.index)
                end
            end,
        },
        ui.Row{gap=8, style={align_items="center"},
            ui.Text{id="page", text=ui.binding(caption)},
            ui.Spacer(), nav("back", "上一页", -1), nav("next", "下一页", 1),
        },
    }
end}

return ui.app{title="订单记录", width=596, height=544,
    root=ui.Column{style={align_items="center", justify_content="center", grow=true,
        background="#F7F6F1"}, web={tag="main"}, panel}}
