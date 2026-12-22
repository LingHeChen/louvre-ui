--!strict
local host=require("@sdk/host")
local task=require("@sdk/task")
local uuid=require("@sdk/uuid")
local desktop={} :: any
function desktop.request(op:string,options:any?)
    local req=table.clone(options or {})
    req.op=op
    return task.run("std.ui",req)
end
function desktop.on(kind:string,fn:(any,string?)->())
    local key="event/"..uuid.new()
    host.listen(key,"std.desktop",function(event)
        if event.kind==kind and not event.key then fn(event.value,event.from) end
    end)
    return function() host.cancel(key) end
end
-- Each registration has its own guard and event listener. Both are released
-- on rejection, explicit removal, cancellation, reload or component unmount.
function desktop.bind(op:string,options:any,callback:(any)->(),once:boolean?)
    return async(function()
        local key=uuid.new()
        local listener="listen/"..key
        local req=table.clone(options)
        req.key=key
        local function remove()
            host.cancel(listener)
            host.cancel(key)
        end
        task.onCancel(remove)
        host.acquire(key,"std.binding",key)
        host.listen(listener,"std.desktop",function(e)
            if e.key==key then
                if once then remove() end
                callback(e.value)
            end
        end)
        local ok,err=pcall(function() await(desktop.request(op,req)) end)
        if not ok then remove();error(err,0) end
        return remove
    end)
end
return table.freeze(desktop)
