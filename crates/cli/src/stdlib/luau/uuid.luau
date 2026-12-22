--!strict
local host=require("@sdk/host")
local function v4():string return host.call("std.uuid") end
return table.freeze({v4=v4,new=v4})
