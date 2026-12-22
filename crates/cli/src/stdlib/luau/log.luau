--!strict
local host=require("@sdk/host")
local log: any={}
for _,level in ipairs({"info","debug","warn","error"}) do
    log[level]=function(...:any)
        local parts={}
        for i=1,select("#",...) do table.insert(parts,tostring((select(i,...)))) end
        host.action("std.log",{level,table.concat(parts," ")})
    end
end
return table.freeze(log)
