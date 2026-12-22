--!strict
local host=require("@sdk/host")
local desktop=require("@sdk/desktop")
local task=require("@sdk/task")
return table.freeze({
    info=function() return host.call("std.system") end,
    theme=function() return desktop.request("system.theme") end,
    onTheme=function(fn:(string)->()) return desktop.on("theme",fn) end,
    batteries=function() return task.run("std.battery") end,
    battery=function()
        return async(function()
            local all=await(task.run("std.battery"))
            return all[1]
        end)
    end,
})
