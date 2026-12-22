--!strict
local host=require("@sdk/host")
local task=require("@sdk/task")
local base64=require("@sdk/base64")
local uuid=require("@sdk/uuid")
return function(service:string)
    local function connect(url:string,options:any?)
        return async(function()
            local id=uuid.new()
            local key="stream/"..id
            local req=table.clone(options or {})
            req.service,req.id,req.op,req.url=service,id,"connect",url
            local timeout=req.timeout
            local function release() host.cancel(key) end
            task.onCancel(release)
            host.acquire(key,"std.connection",id)
            local ok,reason=pcall(function() await(task.run("std.net",req)) end)
            if not ok then release(); error(reason,0) end
            local socket: any={}
            local closed=false
            local function run(op:string,extra:any)
                assert(not closed,"connection closed")
                extra.op,extra.service,extra.id=op,service,id
                extra.timeout=extra.timeout or timeout
                return task.run("std.net",extra)
            end
            function socket:receive(limit:number?)
                return async(function()
                    local result=await(run("receive",{limit=limit}))
                    if result.eof then return nil end
                    if service=="sse" then return result end
                    return base64.decode(result.bytes),result.binary
                end)
            end
            if service=="sse" then
                socket.next=socket.receive
            else
                function socket:send(bytes:string,binary:boolean?)
                    return run("send",{bytes=base64.encode(bytes),binary=binary})
                end
                socket.read,socket.write=socket.receive,socket.send
            end
            function socket:close()
                return async(function()
                    if closed then return end
                    task.onCancel(release)
                    local pending=run("close",{timeout=2000})
                    closed=true
                    local success,err=pcall(function() await(pending) end)
                    release()
                    if not success then error(err,0) end
                end)
            end
            return table.freeze(socket)
        end)
    end
    return table.freeze({connect=connect})
end
