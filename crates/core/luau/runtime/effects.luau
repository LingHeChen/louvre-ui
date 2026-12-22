--!strict
-- Each watcher is a computed node. Reads use the same dependency graph as
-- rendering, including conditional subscriptions and equality suppression.
type Fn = () -> ()
return function(scope: any, state: any)
    local watchers: {any} = {}
    local dirty = false
    local function observe(source: ()->any, run: (any,any)->(), immediate: boolean): Fn
        assert(type(source)=="function" and type(run)=="function","expected source and callback")
        local w: any = {source=state.computed(source),id=scope.id(),active=true}
        local function remove()
            if w.active then
                w.active=false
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
        end
    end
    function state.watch(input: any, fn: (any,any)->(), immediate: boolean?): Fn
        local getter: any = if type(input)=="function" then input else function() return input:get() end
        -- Capture the value at subscription time so a second write in the
        -- registering transaction is visible even for a non-immediate watch.
        if not immediate then
            local initial=getter()
            local off=observe(getter,fn,false)
            local w=watchers[#watchers]
            w.value, w.initialized = initial,true
            return off
        end
        return observe(getter,fn,true)
    end
    function state.effect(fn: Fn): Fn
        return observe(function()
            fn()
            return {}
        end,function() end,true)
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
