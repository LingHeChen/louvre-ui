--!strict
local desktop=require("@sdk/desktop")
local dialog:any={}
for _,op in ipairs({"message","confirm"}) do
    dialog[op]=function(message:string,options:any?)
        local req=table.clone(options or {})
        req.message=message
        return desktop.request("dialog."..op,req)
    end
end
for _,op in ipairs({"open","save","directory","openMany"}) do
    dialog[op]=function(options:any?)
        return async(function()
            local result=await(desktop.request("dialog."..op,options))
            if type(result)=="string" or type(result)=="table" then return result end
            return nil
        end)
    end
end
return table.freeze(dialog)
