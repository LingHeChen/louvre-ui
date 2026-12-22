--!strict
local desktop=require("@sdk/desktop")
local base64=require("@sdk/base64")
return table.freeze({
    create=function(options:any,fn:(string)->())
        local req=table.clone(options)
        if req.icon then req.icon=base64.encode(req.icon) end
        return desktop.bind("tray.create",req,fn)
    end,
})
