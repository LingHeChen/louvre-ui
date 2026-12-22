--!strict
local task=require("@sdk/task")
local base64=require("@sdk/base64")
local fs={} :: any
local function request(op: string,path: string,extra: any?)
    local arg=extra or {}
    arg.op, arg.path=op,path
    return task.run("std.fs",arg)
end
function fs.read(path:string)
    return async(function() return base64.decode(await(request("read",path))) end)
end
function fs.write(path:string,bytes:string)
    return request("write",path,{bytes=base64.encode(bytes)})
end
function fs.rename(path:string,to:string)
    return request("rename",path,{to=to})
end
for _,op in ipairs({"stat","list","mkdir","remove"}) do
    fs[op]=function(path:string) return request(op,path) end
end
function fs.exists(path:string)
    return async(function() return await(fs.stat(path)).exists end)
end
function fs.watch(path:string, callback:(string,any)->(), interval:number?)
    local ms=interval or 250
    assert(ms>=25,"watch interval must be at least 25ms")
    return async(function()
        local old=await(fs.stat(path))
        while not task.cancelled() do
            await(task.sleep(ms))
            local nextValue=await(fs.stat(path))
            if old.stamp~=nextValue.stamp then
                callback(if not nextValue.exists then "removed" elseif not old.exists then "created" else "changed",nextValue)
            end
            old=nextValue
        end
    end)
end
return table.freeze(fs)
