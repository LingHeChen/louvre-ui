--!strict
local desktop=require("@sdk/desktop")
local task=require("@sdk/task")
local menu:any={}
function menu.set(items:any,callback:(string)->())
    return desktop.bind("menu.set",{items=items},callback)
end
function menu.popup(items:any)
    return async(function()
        local selectItem:any=nil
        local selected=task.fromCallback(function(_,done) selectItem=done end)
        local remove=await(desktop.bind("menu.popup",{items=items},function(id)
            selectItem(if type(id)=="string" then id else nil,nil)
        end,true))
        task.onCancel(remove)
        return await(selected)
    end)
end
return table.freeze(menu)
