--!strict
local ui = require("@sdk/ui")
local report = require("./report")
local data = report.summarize()
local summary = data.summary
local selected = ui.state(3, "selected")
local ink, blue, muted = "#172840", "#235ACE", "#627185"

local function receipt(index: number)
    local row = data.rows[index]
    local ok = row.valid == 1
    return ui.Row {
        style = {align_items="center", gap=14, padding=15, background="#FFFFFF", border_radius=10},
        ui.Div {style={width=4, height=25, border_radius=2, background=if ok then "#259078" else "#D87836"}},
        ui.Text {row.code, style={width=81, color=muted, font_size=13}},
        ui.Text {row.item, style={font_size=15, font_weight=600}},
        ui.Spacer(),
        ui.Text {if ok then "已核对" else "编号有误", style={width=74, font_size=13, color=if ok then "#17715F" else "#AD501D"}},
        ui.Text {"¥ "..tostring(row.amount), style={width=70, font_size=16, font_weight=650}},
        ui.Button {id="receipt-"..tostring(index), style={width=70, height=30},
            text=ui.binding(function() return if selected:get()==index then "当前" else "查看" end),
            onClick=function() selected:set(index) end},
    }
end

ui.theme({mode="light", text=ink, accent=blue, hover="#1F4DB1", pressed="#173E94"})
return ui.app {
    title="票据核对", width=668, height=476,
    root=ui.Column {
        style={grow=true, padding=30, gap=11, background="#F0F4FA"},
        ui.Row {style={align_items="center"},
            ui.Column {style={gap=5},
                ui.Text {"票据核对", style={font_size=25, font_weight=700}},
                ui.Text {tostring(summary.checked).." / "..tostring(summary.n).." 笔通过编号检查", style={font_size=13, color=muted}},
            },
            ui.Spacer(),
            ui.Column {style={gap=2, align_items="center"},
                ui.Text {"已核对金额", style={font_size=12, color=muted}},
                ui.Text {id="total", text="¥ "..tostring(summary.total), style={font_size=28, color=blue, font_weight=700}},
            },
        },
        ui.Div {style={height=2}},
        receipt(1), receipt(2), receipt(3),
        ui.Div {style={height=2}},
        ui.Column {style={gap=6, padding=14, background="#E2EAF9", border_radius=10},
            ui.Text {text=ui.binding(function()
                local row=data.rows[selected:get()]
                return row.item.."   /   "..row.code
            end), style={font_weight=600}},
            ui.Text {id="detail", text=ui.binding(function()
                if data.rows[selected:get()].valid == 1 then return "编号格式正确，金额已计入本次合计。" end
                return "请核对编号末位的字母 O。RC- 后应为四位数字，这笔金额暂未计入。"
            end), style={font_size=13, color="#3A5479"}},
        },
    },
}
