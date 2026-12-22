--!strict
local snapshot = require("./snapshot")
type Index = snapshot.Index
type Component = snapshot.Component
type Cleanup = () -> ()
type Entry = {component: Component, cleanup: Cleanup?, token: number, root: snapshot.Props}
type Entries = {[string]: Entry}

-- An instance owns its cleanup and async work. Reusing a key after unmount
-- never reuses the old token. Scope 0 is the non-routed application.
return function(scoped: (number,()->())->(), release: (number)->boolean, forget: (snapshot.Props)->())
    local active: Entries = {}
    local order: {string} = {}
    local handlers: {[string]: snapshot.Handler} = {}
    local scope, serial = 0, 0
    local empty: Index = {ids={}, components={}, order={}, roots={}, wrappers={}}
    local pending: Index = empty
    local wrappers: {[string]: snapshot.Props} = {}
    local nextScope = 0
    local working: Entries = {}
    local sequence: {string} = {}
    local updated: {[number]: boolean} = {}

    local function id(key: string, page: number): string
        return if page==0 then key else tostring(page).."/"..key
    end
    local function hook(token: number, name: string, key: string, fn: ()->(), errors: {string})
        local ok, err = pcall(scoped, token, fn)
        if not ok then table.insert(errors, name.." ["..key.."]: "..tostring(err)) end
    end
    local function mount(entry: Entry, errors: {string})
        local fn = entry.component.onMount
        if not fn then return end
        hook(entry.token, "onMount", entry.component.key, function()
            local cleanup = fn()
            assert(cleanup==nil or type(cleanup)=="function", "expected cleanup function or nil")
            entry.cleanup = cleanup
        end, errors)
    end
    local function unmount(entry: Entry, errors: {string})
        local cleanup, spec = entry.cleanup, entry.component
        if cleanup then hook(entry.token, "cleanup", spec.key, cleanup, errors) end
        if spec.onUnmount then hook(entry.token, "onUnmount", spec.key, spec.onUnmount, errors) end
        local ok,changed=pcall(release,entry.token)
        if not ok then table.insert(errors,"release ["..spec.key.."]: "..tostring(changed)) end
        return changed==true
    end
    local function advance(): boolean
        local errors: {string} = {}
        local changed = false
        for _,key in ipairs(pending.order) do
            local identity = id(key, nextScope)
            local entry, spec = working[identity], pending.components[key]
            if not entry then
                serial += 1
                local added: Entry = {component=spec, cleanup=nil, token=serial*2+1, root=pending.roots[key]}
                working[identity] = added
                table.insert(sequence,identity)
                mount(added, errors)
                if spec.onMount then changed=true end
            elseif entry == active[identity] and spec.onUpdate and entry.root ~= pending.roots[key]
                and not updated[entry.token] then
                updated[entry.token] = true
                hook(entry.token, "onUpdate", key, spec.onUpdate, errors)
                changed = true
            end
            if #errors>0 then error(table.concat(errors,"\n"),0) end
        end
        if changed then return true end
        -- Release children before their parents, after the new mounts stabilize.
        for i=#sequence,1,-1 do
            local identity = sequence[i]
            local entry = working[identity]
            local key = entry.component.key
            if identity ~= id(key,nextScope) or not pending.components[key] then
                working[identity] = nil
                table.remove(sequence, i)
                if unmount(entry, errors) then changed = true end
                if #errors>0 then error(table.concat(errors,"\n"),0) end
                if entry.cleanup or entry.component.onUnmount then changed=true end
            end
        end
        if not changed and scope~=nextScope then changed=release(scope*2) end
        return changed
    end
    local function rollback(restore: ()->()): string
        local errors: {string} = {}
        for i=#sequence,1,-1 do
            local key = sequence[i]
            if working[key]~=active[key] then unmount(working[key],errors) end
        end
        restore()
        for _,key in ipairs(order) do
            if working[key]~=active[key] then mount(active[key],errors) end
        end
        working,sequence,pending = {},{},empty
        return table.concat(errors,"\n")
    end
    return {
        stage=function(index: Index, page: number)
            pending,nextScope = index,page
        end,
        begin=function()
            working, sequence, updated = table.clone(active), table.clone(order), {}
        end,
        advance=advance, rollback=rollback,
        finish=function()
            local nextOrder: {string} = {}
            for i,key in ipairs(pending.order) do
                local identity = id(key,nextScope)
                local entry = working[identity]
                entry.component, entry.root = pending.components[key], pending.roots[key]
                nextOrder[i] = identity
            end
            -- Only discard the old memo after the whole transition succeeds.
            -- A failed transition must keep its prior component generation.
            for key,wrapper in pairs(wrappers) do
                if pending.wrappers[key] ~= wrapper then forget(wrapper) end
            end
            active,order,handlers,scope = working,nextOrder,pending.ids,nextScope
            wrappers = pending.wrappers
            working,sequence,pending = {},{},empty
        end,
        handler=function(key: string): (snapshot.Handler,number)
            local handler = assert(handlers[key],"unknown event id: "..key)
            local owner = handler.owner
            return handler, if owner then active[id(owner,scope)].token else scope*2
        end,
        dispose=function()
            local errors: {string} = {}
            for i=#order,1,-1 do unmount(active[order[i]],errors) end
            active,order,handlers,wrappers,pending = {},{},{},{},empty
            local ok,err=pcall(release,scope*2)
            if not ok then table.insert(errors,tostring(err)) end
            return table.concat(errors,"\n")
        end
    }
end
