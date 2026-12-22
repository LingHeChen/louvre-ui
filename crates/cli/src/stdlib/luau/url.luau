--!strict
local host=require("@sdk/host")
local url: any={}
for _,op in ipairs({"parse","encode","decode","query","join"}) do
    url[op]=function(text:string,path:string?) return host.call("std.url",{op=op,text=text,path=path}) end
end
function url.params(values:{[string]:any})
    local out={}
    for k,v in pairs(values) do table.insert(out,url.encode(k).."="..url.encode(tostring(v))) end
    table.sort(out)
    return table.concat(out,"&")
end
return table.freeze(url)
