--!strict
local host=require("@sdk/host")
return table.freeze({
    now=function() return host.call("std.time",{op="now"}) end,
    monotonic=function() return host.call("std.clock") end,
    format=function(ms:number?,format:string?,utc:boolean?)
        return host.call("std.time",{op="format",ms=ms,format=format or "%Y-%m-%d %H:%M:%S",utc=utc})
    end,
    iso=function(ms:number?) return host.call("std.time",{op="iso",ms=ms}) end,
    parse=function(value:string) return host.call("std.time",{op="parse",value=value}) end,
})
