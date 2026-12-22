--!strict
local task=require("@sdk/task")
local function exec(program:string,args:{string}?,timeout:number?)
    return task.run("std.process",{program=program,args=if args and #args>0 then args else nil,timeout=timeout})
end
return table.freeze({
    exec=exec,
    spawn=function(program:string,args:{string}?,timeout:number?)
        local handle=exec(program,args,timeout)
        return table.freeze({
            wait=function() return handle end,
            kill=function() return task.cancel(handle) end,
            status=function() return task.status(handle) end,
        })
    end,
})
