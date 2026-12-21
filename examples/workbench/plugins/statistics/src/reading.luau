--!strict
local ui = require("@sdk/ui")
local host = require("@sdk/host")
local measure = require("./metrics")
local duration = ui.state("")

local function update(text: string)
    local chars = measure(text)
    duration:set(if chars == 0 then "空白文稿" else "约 " .. tostring(math.ceil(chars/300)) .. " 分钟读完")
end

return ui.component {
    key="reading",
    onMount=function()
        update(host.call("workspace.text.read"))
        host.listen("draft","workspace.text.changed",update)
    end,
    render=function() return ui.Text{id="duration",text=duration,style={font_size=13,color="#63786B"}} end,
}
