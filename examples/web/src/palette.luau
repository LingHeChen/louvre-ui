--!strict
-- One component tree, two small entry points. The catalogue is built once.
local ui = require("ui")
local colors: {ui.RowData} = {}
for index = 1, 1024 do
    local n = index - 1
    local function channel(offset: number): number
        local angle = (n % 64) * math.pi / 32 + offset * math.pi / 3
        return math.round(128 + 6 * (math.floor(n / 64) - 7.5) + 82 * math.cos(angle))
    end
    local hex = string.format("#%02X%02X%02X", channel(0),channel(4),channel(2))
    local name = string.format("P %04d", index)
    colors[index] = {key=name,cells={name, hex}}
end
local page = ui.rows(colors)
local current = ui.state(10, "color")
local spinning = ui.state(true, "spin")
local swatch = ui.computed(function() return colors[current:get()].cells[2] end)
local ink, paper = "#171717", "#F7F6F1"
local ring = ui.Canvas{id="print", label="Overlapping discs", style={width=216,height=216},
    ui.Group{x=108,y=108,animate={duration_ms=22000, running=spinning},
        ui.Circle{x=24,y=0,radius=74,fill=swatch},
        ui.Circle{x=-18,y=12,radius=74,fill=swatch,alpha=.62},
        ui.Circle{x=-19,y=-12,radius=74,stroke=ink,stroke_width=1}}}

return function(width: () -> number, save: ((string) -> ())?)
    local tableView = ui.Table{id="palette", label="Colors", source=page, selected=current,
        columns={{title="Index",width=98,tabular=true},{title="Hex",width=120}},
        rowHeight=36,style={height=396,grow=true,border_radius=7,border_width=1},
        web={style={min_height=396}},
        onRowClick=function(row) current:set(row.index) end}
    local preview = ui.Column{gap=12,style={align_items="center",justify_content="center",height=396,
        background="#FFFFFF",grow=true,border_radius=7},web={style={min_height=396}},
        ring,ui.Text{id="hex",text=swatch,style={font_size=26,font_weight=600,color=ink},web={tag="output",live="polite"}},
        ui.Toggle{id="motion",model=spinning,text="Rotate print"}}
    return ui.app{title="Pigment · Louvre UI",width=840,height=590,
        root=ui.Column{style={grow=true,background=paper,align_items="center",justify_content="center"},
            web={tag="main",style={padding_block="max(32px, env(safe-area-inset-top))"}},
            ui.component{key="layout",render=function()
                local w=math.min(744,math.max(1,width()-40))
                local compact=w<550
                local top:any={style={align_items="center"},
                    ui.Text{"Pigment",web={tag="h1"},style={font_size=if compact then 30 else 42,font_weight=660,color=ink}},
                    ui.Spacer()}
                if save then
                    local saveSwatch = save
                    table.insert(top,ui.Button{id="save",text="Save CSS",style={background=ink},
                        onClick=function() saveSwatch(swatch:get()) end})
                end
                local layout=if compact then ui.Column else ui.Row
                return ui.Column{gap=16,style={width=w},
                    ui.Row(top),
                    ui.Text{"1,024 colors   /   Select a row to preview",style={color="#65645F",font_size=14}},
                    layout{id="panes",gap=16,style={height=if compact then 808 else 396}, preview, tableView}}
            end}}}
end
