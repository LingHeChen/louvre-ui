--!strict
local desktop=require("@sdk/desktop")
local task=require("@sdk/task")
local menu:any={}
function menu.bar(groups:any,callback:(string)->())
    return desktop.bind("menu.set",{groups=groups},callback)
end
function menu.set(items:any,callback:(string)->(),title:string?)
    return menu.bar({{label=title or "操作",items=items}},callback)
end
function menu.context(items:any,callback:(string)->())
    return desktop.bind("menu.context",{items=items},callback)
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
