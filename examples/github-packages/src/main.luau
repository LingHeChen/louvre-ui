--!strict
local ui = require("@sdk/ui")
local csv = require("csv")
local json = require("json")

-- Run the native worker and the Lua library before rendering any rows.
local text = csv.encode({"id", "item", "total", "note"}, {
    {"QB-101", "栀子花束", "128", "白色包装, 附手写卡片"},
    {"QB-102", "蓝雪花", "68", "送到一楼\n前台代收"},
    {"QB-103", "白色郁金香", "216", '卡片写上 "生日快乐"'},
})
local rows = json.decode(json.encode(csv.parse(text)))
assert(rows[1].note == "白色包装, 附手写卡片")
assert(rows[2].note == "送到一楼\n前台代收" and rows[3].note == '卡片写上 "生日快乐"')
local total = 0
for _, row in ipairs(rows) do
    total += assert(tonumber(row.total))
end
assert(#rows == 3 and total == 412)

local selected = ui.state(1, "selected")
local function order(i: number)
    local row = rows[i]
    return ui.Row {
        style = {align_items="center", background="#FFFFFF", border_radius=12, padding=16, gap=16},
        ui.Text {row.id, style={width=76, color="#66736C", font_size=13}},
        ui.Text {row.item, style={font_weight=550}},
        ui.Spacer(),
        ui.Text {"¥ "..row.total, style={width=72, font_size=17, font_weight=650}},
        ui.Button {
            id="select-"..tostring(i), style={width=84, height=32},
            text=ui.binding(function() return if selected:get()==i then "已选中" else "看备注" end),
            onClick=function() selected:set(i) end,
        },
    }
end

ui.theme({mode="light", accent="#25654F", hover="#19513C", pressed="#103827", text="#163B2F"})
return ui.app {
    title="Louvre CSV", width=620, height=460,
    root=ui.Column {
        style={grow=true, padding=30, gap=12, background="#F0F4ED"},
        ui.Row {
            style={align_items="center", gap=12},
            ui.Column {
                style={gap=6},
                ui.Text {"花店订单", style={font_size=26, font_weight=700}},
                ui.Text {"CSV  /  Rust     +     JSON  /  Lua", id="verified-csv",
                    style={color="#63746B", font_size=13}},
            },
            ui.Spacer(),
            ui.Text {"¥ "..tostring(total), id="verified-json", style={font_weight=700, font_size=32}},
        },
        ui.Div {style={height=6}},
        order(1), order(2), order(3),
        ui.Spacer(),
        ui.Text {id="detail", style={color="#3F6453", font_size=14},
            text=ui.binding(function()
                local row=rows[selected:get()]
                return row.id.."     "..string.gsub(row.note, "\n", " · ")
            end)},
    },
}
