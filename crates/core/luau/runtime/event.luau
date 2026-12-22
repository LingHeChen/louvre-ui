--!strict
-- In-memory events are local to a VM. Cross-plugin events stay on host.listen.
return function(scope: any)
    local topics: {[string]: {any}} = {}
    local events = {} :: any
    local function subscribe(name: string, callback: (any)->(), once: boolean)
        assert(type(name)=="string" and #name>0 and type(callback)=="function","invalid event subscription")
        local entries = topics[name] or {}
        topics[name] = entries
        local listener: any = {owner=scope.id(),callback=callback,once=once}
        local function clear()
            local at = table.find(entries,listener)
            if at then table.remove(entries,at) end
            if #entries==0 then topics[name]=nil end
        end
        local remove = scope.own(clear)
        local function off()
            if listener.disabled then return end
            listener.disabled=true
            scope.stage(function() remove(); clear() end,function() listener.disabled=false end)
        end
        listener.off=off
        table.insert(entries,listener)
        return off
    end
    function events.on(name: string, callback: (any)->())
        return subscribe(name,callback,false)
    end
    function events.once(name: string, callback: (any)->())
        return subscribe(name,callback,true)
    end
    function events.emit(name: string, value: any?): number
        local count=0
        for _,item in ipairs(table.clone(topics[name] or {})) do
            if not item.disabled and not scope.ending(item.owner) then
                if item.once then item.off() end
                scope.scoped(item.owner,function() item.callback(value) end)
                count+=1
            end
        end
        return count
    end
    return table.freeze(events)
end
