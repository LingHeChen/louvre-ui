--!strict
local ui = require("@sdk/ui")
local function stroke(points: {{number}}, color: string): ui.Node
    return ui.Path {points=points,closed=false,stroke=color,stroke_width=1.5}
end

return ui.Canvas {
    label="日落与帆船", style={width=244,height=90},
    ui.Circle{x=166,y=32,radius=24,fill="#F4C57D"},
    ui.Path{points={{0,31},{26,21},{44,28},{58,27},{95,41},{130,47},{166,57},{0,58}},fill="#3B7563"},
    ui.Path{points={{130,56},{170,43},{186,43},{210,31},{232,26},{244,28},{244,60}},fill="#598770"},
    ui.Path{points={{0,37},{24,42},{49,38},{78,42},{104,51},{143,62},{0,70}},fill="#70A58A"},
    ui.Rect{x=0,y=51,width=244,height=35,fill="#2C675D"},
    ui.Path{points={{0,53},{39,55},{98,54},{152,59},{197,55},{244,58},{244,64},{98,61},{0,64}},fill="#488575"},
    ui.Path{points={{0,75},{40,70},{120,72},{196,66},{244,67},{244,74},{135,76},{47,74},{0,80}},fill="#468273"},
    stroke({{135,53},{187,53}},"#F2C98A"),stroke({{149,57},{178,57}},"#E1B875"),
    stroke({{158,62},{188,62}},"#D9BC80"),stroke({{148,68},{167,68}},"#C9BC85"),
    stroke({{20,65},{43,65}},"#94C8AD"),stroke({{92,79},{128,79}},"#7AB69B"),
    stroke({{202,80},{231,80}},"#78B496"),
    ui.Path{points={{66,64},{95,64},{89,70},{71,70}},fill="#FFFAE9"},
    ui.Path{points={{69,61},{81,39},{81,61}},fill="#FFFAE9"},
    ui.Path{points={{84,61},{84,46},{94,61}},fill="#C5DFCC"},
    stroke({{96,17},{102,20},{107,15}},"#C0DDD1"),stroke({{110,24},{114,26},{118,23}},"#C0DDD1"),
}
