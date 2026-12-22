--!strict
local ui = require("@sdk/ui")
local json = require("json")
local Object = require("classic")
local regex = require("regex")
local sqlite = require("sqlite")

local Order = Object:extend()
function Order:new(id: string, label: string, amount: number)
    assert(regex.isMatch("^ORD-[0-9]{3}$", id))
    self.id, self.label, self.amount = id, label, amount
end

local rows = json.decode([[
    [{"id":"ORD-101","label":"栀子花束","amount":128},
     {"id":"ORD-102","label":"晨露手捧花","amount":238},
     {"id":"ORD-103","label":"薄荷盆栽","amount":46}]
]])
assert(json.decode(json.encode(rows))[1].label == "栀子花束")
local db = sqlite.open(":memory:")
db:execute("CREATE TABLE orders (id TEXT PRIMARY KEY, label TEXT, amount INTEGER)")
for _, row in ipairs(rows) do
    local order = Order(row.id, row.label, row.amount)
    db:execute("INSERT INTO orders VALUES (?, ?, ?)", {order.id, order.label, order.amount})
end
local total = db:query("SELECT sum(amount) AS n FROM orders")[1].n
local items = db:query("SELECT * FROM orders ORDER BY id")
assert(total == 412 and #items == 3 and regex.find("[0-9]+", items[2].id) == "102")
db:close()

local selected = ui.state(0, "selected")
local function line(index: number)
    local item = items[index]
    return ui.Row {
        style={align_items="center",padding=16,gap=18,background="#FFFFFF",border_radius=12},
        ui.Text {item.id,style={font_size=13,color="#66736C",width=92}},
        ui.Text {item.label,style={font_weight=550}},
        ui.Spacer(),
        ui.Text {"¥ "..tostring(item.amount),style={font_weight=650,font_size=18,width=84}},
        ui.Button {id="select-"..tostring(index),
            text=ui.binding(function() return if selected:get()==index then "已选中" else "查看" end),
            onClick=function() selected:set(index) end, style={width=82,height=32}},
    }
end
ui.theme({mode="light",accent="#20664C",hover="#12503B",pressed="#103827",text="#163B2F"})
return ui.app {
    title="Louvre Orders 412", width=660, height=470,
    root=ui.Column {
        style={grow=true,padding=32,gap=12,background="#F0F4ED"},
        ui.Row {style={align_items="center",gap=12},
            ui.Column {style={gap=6},
                ui.Text {"春日花店",style={font_size=26,font_weight=700}},
                ui.Text {"今日订单   /   3 笔",style={color="#63746B",font_size=14}},
            },
            ui.Spacer(),
            ui.Text {"¥ "..tostring(total),id="total",style={font_weight=700,font_size=32}},
        },
        ui.Div{style={height=8}},
        line(1), line(2), line(3),
        ui.Spacer(),
        ui.Text {id="detail",style={color="#3F6453",font_size=13},
            text=ui.binding(function()
                local i=selected:get()
                if i==0 then return "订单已通过校验，点击查看订单明细。" end
                return items[i].id.."   /   "..items[i].label.."   /   ¥ "..tostring(items[i].amount)
            end)},
    },
}
