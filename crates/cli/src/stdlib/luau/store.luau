--!strict
local task=require("@sdk/task")
return table.freeze({
    get=function(key:string,default:any?)
        return async(function()
            local item=await(task.run("std.store",{op="get",key=key}))
            if item.found then return item.value end
            return default
        end)
    end,
    set=function(key:string,value:any)
        return task.run("std.store",{op="set",key=key,value=value})
    end,
    delete=function(key:string)
        return task.run("std.store",{op="delete",key=key})
    end,
})
