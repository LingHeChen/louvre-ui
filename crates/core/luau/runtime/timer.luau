--!strict
type Fn = () -> ()
return function(task: any, spawn: any, waitFor: any, now: () -> number, stage: (Fn?, Fn?) -> ())
    local timer = {} :: any
    function timer.after(ms: number, fn: ()->())
        return spawn(function()
            waitFor(task.sleep(ms))
            fn()
        end)
    end
    function timer.interval(ms: number, fn: ()->())
        local handle: any
        handle=spawn(function()
            repeat
                waitFor(task.sleep(ms))
                fn()
            until task.status(handle) ~= "pending"
        end)
        return handle
    end
    function timer.debounce(ms: number, fn: (...any)->())
        local last: any
        return function(...: any)
            local previous=last
            if last then task.cancel(last) end
            stage(nil,function() last=previous end)
            local args = table.pack(...)
            last = timer.after(ms,function() fn(table.unpack(args,1,args.n)) end)
            return last
        end
    end
    function timer.throttle(ms: number, fn: (...any)->())
        assert(ms>0 and ms<math.huge,"positive throttle interval required")
        local nextCall=0
        return function(...: any)
            local current=now()
            if current>=nextCall then
                local previous=nextCall
                stage(nil,function() nextCall=previous end)
                nextCall=current+ms
                fn(...)
                return true
            end
            return false
        end
    end
    timer.cancel=task.cancel
    return table.freeze(timer)
end
