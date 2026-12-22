--!strict
-- Coroutines never escape the scheduler. An await suspends only Luau; work and
-- timers stay in the host's existing, transaction-aware resource queue.
type Record = any
type Fn = () -> ()
type Values = { [number]: any, n: number }
local function unpacked(values: Values)
    return table.unpack(values,1,values.n)
end
return function(scope: any, host: any, co: any)
    local tasks = {} :: any
    local records = setmetatable({}, {__mode="k"}) :: any
    local running: Record = nil
    local errors: {Record} = {}
    local serial = 0
    local function key(): string
        serial += 1
        return "\0louvre:"..tostring(serial)
    end
    local function record(handle: any): Record
        return assert(records[handle], "expected a task handle")
    end
    local function detach(job: Record)
        job.remove()
        if job.leaveGroup then (job.leaveGroup :: Fn)(); job.leaveGroup=nil end
        if job.beforeRelease then (job.beforeRelease :: Fn)();job.beforeRelease=nil end
        if job.parent then job.parent.children[job] = nil; job.parent = nil end
        if job.unsubscribe then (job.unsubscribe :: Fn)(); job.unsubscribe = nil end
        job.thread, job.stop, job.waiting = nil, nil, nil
    end
    local function create(): (any, Record)
        local handle = table.freeze({})
        local job: Record = {owner=scope.id(),status="pending",listeners={},children={}}
        if running and running.status=="pending" and running.owner == job.owner then
            job.parent = running
            running.children[job] = true
        end
        records[handle] = job
        job.remove = scope.own(function()
            job.status = "cancelled"
            job.error = "owner was released"
            job.listeners,job.children = {},{}
            detach(job)
        end)
        return handle, job
    end
    local function notify(job: Record)
        local listeners = job.listeners
        job.listeners = {}
        for _,entry in ipairs(listeners) do
            local done: ((Record)->())? = entry.done
            if done then done(job) end
        end
    end
    local cancel: (Record, string) -> boolean
    local function finish(job: Record, ok: boolean, values: Values)
        if job.status ~= "pending" then return end
        if ok then
            job.status,job.values = "fulfilled",values
        else
            job.status,job.error = "rejected",values[1] or "async task failed"
            table.insert(errors,job)
        end
        detach(job)
        for child in pairs(job.children) do
            if not ok then cancel(child,"parent task failed") end
            (child :: Record).parent=nil
        end
        job.children = {}
        notify(job)
    end
    local function subscribe(job: Record, waiter: Record, fn: (Record) -> ()): Fn
        job.observed = true
        if job.status ~= "pending" then fn(job); return function() end end
        local entry: any = {done=fn,waiter=waiter}
        table.insert(job.listeners,entry)
        return function() entry.done,entry.waiter=nil,nil end
    end
    local function checkOwner(job: Record)
        assert(job.status ~= "pending" or job.owner == scope.id(),
            "pending task belongs to another component")
    end
    cancel = function(job: Record, message: string): boolean
        if job.status ~= "pending" then return false end
        checkOwner(job)
        job.status,job.error="cancelled",message
        scope.stage(function() detach(job) end, function()
            job.status,job.error="pending",nil
        end)
        if job.stop then (job.stop :: Fn)() end
        for child in pairs(job.children) do cancel(child, message) end
        -- A cancelled wait should be catchable. Never resume suspended code in
        -- an event that might yet roll back its cancellation.
        -- A parent cancelling its own sleep cannot consume that result. Only
        -- schedule a wake for observers that can actually resume after commit.
        for _,entry in ipairs(job.listeners :: {Record}) do
            if entry.done and entry.waiter.status=="pending" then
                scope.start(function() host.after(key(),1,function() notify(job) end) end)
                break
            end
        end
        return true
    end
    function tasks.onCancel(cleanup: Fn)
        local job=assert(running,"onCancel must run inside async")
        assert(job.status=="pending" and type(cleanup)=="function","invalid cancellation handler")
        if not job.beforeRelease then
            job.beforeRelease=scope.beforeRelease(function()
                if job.status=="pending" and job.stop then (job.stop :: Fn)() end
            end)
        end
        local before=job.stop
        job.stop=function()
            if before then before() end
            cleanup()
        end
    end
    function tasks.cancel(handle: any): boolean return cancel(record(handle),"cancelled") end
    function tasks.cancelled(): boolean return running~=nil and running.status=="cancelled" end
    function tasks.status(handle: any): string return record(handle).status end
    local function await(handle: any): ...any
        local job = record(handle)
        assert(running and running.thread==co.running(),"await must run inside async(function() ... end)")
        checkOwner(job)
        local cursor = job
        while cursor do
            assert(cursor ~= running, "cyclic await")
            cursor = cursor.waiting
        end
        job.observed=true
        if job.status=="pending" then co.yield(job) end
        if job.status~="fulfilled" then error(job.error,0) end
        return unpacked(job.values)
    end
    local function step(job: Record)
        if job.status~="pending" then return end
        job.waiting,job.unsubscribe=nil,nil
        local previous = running
        running=job
        local outcome: any = table.pack(co.resume(job.thread))
        running=previous
        if job.status~="pending" then return end
        if not outcome[1] then
            finish(job,false,table.pack(outcome[2]))
        elseif co.status(job.thread)=="dead" then
            finish(job,true,table.pack(table.unpack(outcome,2,outcome.n)))
        else
            job.waiting=outcome[2]
            job.unsubscribe=subscribe(job.waiting,job,function() step(job) end)
        end
    end
    local function async(fn: (...any)->...any, ...: any): any
        assert(type(fn)=="function","async expects a function")
        local args: any = table.pack(...)
        local handle, job=create()
        job.thread=co.create(function() return fn(unpacked(args)) end)
        scope.start(function() step(job) end)
        return handle
    end
    function tasks.fromCallback(start: (string,(any?,string?)->())->()): any
        local handle,job=create()
        local resource = key()
        job.stop=function() host.cancel(resource) end
        scope.start(function()
            if job.status ~= "pending" then return end
            local ok, err = pcall(start,resource,function(value: any, failure: string?)
                if failure then finish(job,false,table.pack(failure))
                else finish(job,true,table.pack(value)) end
            end)
            if not ok then finish(job,false,table.pack(err)) end
        end)
        return handle
    end
    -- Adapt v0.3 functions of the form (key, ..., done) without repacking
    -- an existing dependency. Keep explicit nils, including the last argument.
    function tasks.wrap(start: (...any)->...any, receiver: any?)
        assert(type(start)=="function","task.wrap expects a function")
        return function(...: any)
            local args: any=table.pack(...)
            return tasks.fromCallback(function(id: string,done: any)
                args.n+=1
                args[args.n]=done
                if receiver~=nil then start(receiver,id,unpacked(args))
                else start(id,unpacked(args)) end
            end)
        end
    end
    function tasks.run(name: string, arg: any?): any
        return tasks.fromCallback(function(id: string,done: any) host.task(id,name,arg,done) end)
    end
    function tasks.sleep(ms: number): any
        return tasks.fromCallback(function(id: string,done: any)
            host.after(id,ms,function() done(nil,nil) end)
        end)
    end
    function tasks.defer(fn: ()->...any): any
        return async(function()
            await(tasks.sleep(1))
            return fn()
        end)
    end
    function tasks.nextTick(): any return tasks.sleep(1) end
    local function group(handles: {any}, race: boolean): any
        local inputs: {Record} = {}
        for i,h in ipairs(handles) do
            inputs[i]=record(h)
            checkOwner(inputs[i])
        end
        local left=#inputs
        assert(left>0 or not race, "task.race needs at least one task")
        local handle,job=create()
        local results: any = {n=left}
        local subscriptions: {Fn} = {}
        job.unsubscribe=function()
            for _,remove in ipairs(subscriptions) do remove() end
        end
        local function stopOthers()
            for _,child in ipairs(inputs) do cancel(child,"group cancelled") end
        end
        job.stop=stopOthers
        if left==0 then finish(job,true,table.pack(results)) end
        for _,input in ipairs(inputs) do input.observed=true end
        for i,input in ipairs(inputs) do
            if job.status ~= "pending" then break end
            local remove = subscribe(input,job,function(result)
                if job.status ~= "pending" then return end
                if result.status~="fulfilled" or race then
                    stopOthers()
                    if result.status=="fulfilled" then finish(job,true,result.values)
                    else finish(job,false,table.pack(result.error)) end
                else
                    results[i]=result.values[1]
                    left-=1
                    if left==0 then finish(job,true,table.pack(results)) end
                end
            end)
            table.insert(subscriptions,remove)
        end
        return handle
    end
    function tasks.all(handles: {any}): any return group(handles,false) end
    function tasks.race(handles: {any}): any return group(handles,true) end
    function tasks.timeout(handle: any, ms: number): any
        checkOwner(record(handle))
        local deadline=async(function()
            await(tasks.sleep(ms))
            error("task timed out",0)
        end)
        return tasks.race({handle,deadline})
    end
    function tasks.scope()
        local children: {[any]: boolean} = {}
        local closed=false
        local id=scope.id()
        return table.freeze({
            run=function(_: any,fn: ()->...any)
                assert(not closed and id==scope.id(),"task scope closed or owner changed")
                local child=async(fn)
                local entry=record(child)
                if entry.status=="pending" then
                    children[child]=true
                    entry.leaveGroup=function() children[child]=nil end
                end
                return child
            end,
            cancel=function()
                if closed then return end
                closed=true
                scope.stage(nil,function() closed=false end)
                for h in pairs(children) do tasks.cancel(h) end
            end,
        })
    end
    local function check()
        local failed=errors
        errors={}
        for _,job in ipairs(failed) do
            if not job.observed then error(job.error,0) end
        end
    end
    return table.freeze(tasks),async,await,check
end
