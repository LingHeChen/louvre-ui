--!strict
local host=require("@sdk/host")
return table.freeze({
    info=function() return host.call("std.system") end,
})
