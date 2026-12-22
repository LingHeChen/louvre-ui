--!strict
local host=require("@sdk/host")
local function parse(text:string) return host.call("std.toml.parse",text) end
local function stringify(value:any) return host.call("std.toml.stringify",value) end
return table.freeze({parse=parse,decode=parse,stringify=stringify,encode=stringify})
