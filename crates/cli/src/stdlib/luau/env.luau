--!strict
local data=require("@sdk/host").call("std.env")
local values=data.values
data.values=nil
function data.get(name: string, fallback: string?): string?
    local value=values[name]
    if value==nil then return fallback end
    return value
end
function data.has(name: string): boolean return values[name]~=nil end
return table.freeze(data)
