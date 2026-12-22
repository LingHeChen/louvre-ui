--!strict
-- Each watcher is a computed node. Reads use the same dependency graph as
-- rendering, including conditional subscriptions and equality suppression.
type Fn = () -> ()
return function(scope: any, state: any)
    local watchers: {any} = {}
    local dirty = false
    local function observe(source: ()->any, run: (any,any)->(), immediate: boolean, cleanup: Fn?): Fn
        assert(type(source)=="function" and type(run)=="function","expected source and callback")
        local w: any = {source=state.computed(source),id=scope.id(),active=true}
        if not immediate then
            w.value=w.source:get()
            w.initialized=true
        end
        local detach: Fn?=if cleanup then scope.beforeRelease(cleanup) else nil
        local function remove()
            if w.active then
                w.active=false
                if detach then detach() end
                w.source:dispose()
                dirty=true
            end
        end
        w.remove=scope.own(remove)
        table.insert(watchers,w)
        local function update()
            local nextValue=w.source:get()
            if w.initialized and rawequal(w.value,nextValue) then return end
            local old,seen=w.value,w.initialized
            scope.stage(nil,function()
                w.value,w.initialized=old,seen
                if w.active then state.invalidate(w.source) end
            end)
            w.value,w.initialized=nextValue,true
            if seen or immediate then run(nextValue,old) end
        end
        w.update=update
        return function()
            if not w.active or w.stopping then return end
            w.stopping=true
            scope.stage(function() w.remove(); remove() end,function() w.stopping=false end)
            if cleanup then scope.scoped(w.id,cleanup) end
        end
    end
    function state.watch(input: any, fn: (any,any)->(), immediate: boolean?): Fn
        local getter: any = if type(input)=="function" then input else function() return input:get() end
        -- Capture the value at subscription time so a second write in the
        -- registering transaction is visible even for a non-immediate watch.
        return observe(getter,fn,immediate==true,nil)
    end
    function state.effect(fn: ()->...any): Fn
        local dispose: Fn?=nil
        local function cleanup()
            local previous=dispose
            if previous then
                dispose=nil
                scope.stage(nil,function() dispose=previous end)
                state.untrack(previous)
            end
        end
        return observe(function()
            cleanup()
            local nextCleanup=fn()
            assert(nextCleanup==nil or type(nextCleanup)=="function","effect must return a cleanup function or nil")
            dispose=nextCleanup
            scope.stage(nil,function() dispose=nil end)
            return {}
        end,function() end,true,cleanup)
    end
    local function flush(): boolean
        if dirty then
            local live={}
            for _,w in ipairs(watchers) do
                if w.active then table.insert(live,w) end
            end
            watchers=live
            dirty=false
        end
        local changed=false
        local count=#watchers
        for i=1,count do
            local w=watchers[i]
            if w.active and not w.stopping and not scope.ending(w.id) then
                local old,seen=w.value,w.initialized
                scope.scoped(w.id,w.update)
                if not seen or not rawequal(old,w.value) then changed=true end
            end
        end
        return changed or count~=#watchers
    end
    return flush
end
