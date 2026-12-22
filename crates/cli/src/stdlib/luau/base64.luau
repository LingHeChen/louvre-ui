--!strict
local host=require("@sdk/host")
return table.freeze({
    encode=function(s:string):string return host.call("std.base64.encode",s) end,
    decode=function(s:string):string return host.call("std.base64.decode",s) end,
})
