--!strict
local host=require("@sdk/host")
local path: any={sep=if require("@sdk/env").platform=="windows" then "\\" else "/"}
function path.join(...: string): string
    return host.call("std.path",{op="join",parts={...}})
end
for _,op in ipairs({"dirname","basename","stem","extname","normalize","isAbsolute"}) do
    path[op]=function(value:string) return host.call("std.path",{op=op,path=value}) end
end
return table.freeze(path)
