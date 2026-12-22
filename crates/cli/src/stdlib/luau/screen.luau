--!strict
local desktop=require("@sdk/desktop")
local screen={} :: any
function screen.list() return desktop.request("screen.list") end
function screen.current()
    return async(function()
        for _,s in ipairs(await(screen.list())) do if s.current then return s end end
        return nil
    end)
end
return table.freeze(screen)
