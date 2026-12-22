--!strict
local desktop=require("@sdk/desktop")
local uuid=require("@sdk/uuid")
local window:any={id=require("@sdk/host").call("std.windowId"),on=desktop.on}
function window.open(entry:string, options:any?)
    local req=table.clone(options or {})
    req.entry,req.id=entry,req.id or uuid.new()
    return desktop.request("window.open",req)
end
function window.setTitle(title:string,target:string?)
    return desktop.request("window.title",{title=title,target=target})
end
function window.resize(width:number,height:number,target:string?)
    return desktop.request("window.resize",{width=width,height=height,target=target})
end
function window.post(target:string,value:any)
    return desktop.request("window.post",{data=value,target=target})
end
function window.onMessage(fn:(any,string)->())
    return desktop.on("message",fn)
end
for _,op in ipairs({"focus","minimize","close","list","info"}) do
    window[op]=function(target:string?) return desktop.request("window."..op,{target=target}) end
end
for _,op in ipairs({"maximize","fullscreen"}) do
    window[op]=function(enabled:boolean?,target:string?)
        return desktop.request("window."..op,{enabled=enabled,target=target})
    end
end
return table.freeze(window)
