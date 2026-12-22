--!strict
-- One lifetime per page or mounted instance. Token 1 belongs to the VM, including
-- effects registered by initializers before the first UI transaction.
type Fn = () -> ()
type Set = {[Fn]: boolean}
type Action = {commit: Fn?, undo: Fn?}
local function make(release: (number) -> ())
    local current: number? = nil
    local boot: {Fn}? = {}
    local owned: {[number]: Set} = {}
    local cleanup: {[number]: Set} = {}
    local ending: {[number]: boolean} = {}
    local changes: {Action}? = nil
    local scope = {} :: any
    function scope.id(): number
        if boot or current == 0 then return 1 end
        return assert(current, "effects require an event, a task callback or a lifecycle hook")
    end
    function scope.scoped(id: number, fn: Fn)
        local before = current
        current = id
        local ok, err = pcall(fn)
        current = before
        if not ok then error(err, 0) end
    end
    function scope.start(fn: Fn)
        if boot then table.insert(boot, fn) else fn() end
    end
    function scope.stage(commit: Fn?, undo: Fn?)
        if changes then
            table.insert(changes, {commit=commit,undo=undo})
        elseif commit then commit() end
    end
    function scope.own(close: Fn): Fn
        local id = scope.id()
        local set = owned[id] or {}
        owned[id] = set
        set[close] = true
        local function remove()
            set[close] = nil
        end
        scope.stage(nil, function()
            if set[close] then remove(); close() end
        end)
        return remove
    end
    -- User cleanup runs while the owner can still stage effects. Internal
    -- ownership tables are cleared only after the transaction has succeeded.
    function scope.beforeRelease(fn: Fn): Fn
        local id=scope.id()
        local set=cleanup[id] or {}
        cleanup[id]=set
        set[fn]=true
        local function detach() set[fn]=nil end
        scope.stage(nil,detach)
        return detach
    end
    local function clear(id: number)
        cleanup[id]=nil
        local set = owned[id]
        owned[id] = nil
        if set then
            for close in pairs(set) do close() end
        end
    end
    function scope.release(id: number): boolean
        if ending[id] then return false end
        ending[id] = true
        local set=cleanup[id]
        local changed=false
        local errors: {string}={}
        if set then
            for fn in pairs(table.clone(set)) do
                if set[fn] then
                    changed=true
                    local ok,err=pcall(scope.scoped,id,fn)
                    if not ok then table.insert(errors,tostring(err)) end
                end
            end
        end
        release(id)
        if not changes then clear(id) end
        if #errors>0 then error(table.concat(errors,"\n"),0) end
        return changed
    end
    function scope.ending(id: number): boolean return ending[id] == true end
    function scope.begin()
        changes = {}
        if boot then
            local ready = boot
            boot = nil
            scope.scoped(1, function()
                for _,fn in ipairs(ready) do fn() end
            end)
        end
    end
    function scope.finish()
        local list = assert(changes)
        changes = nil
        for _,action in ipairs(list) do
            if action.commit then action.commit() end
        end
        for id in pairs(ending) do clear(id) end
        ending = {}
    end
    function scope.rollback()
        local list: {Action} = changes or {}
        changes = nil
        for i=#list,1,-1 do
            local undo = list[i].undo
            if undo then undo() end
        end
        ending = {}
    end
    function scope.dispose(): string
        local errors: {string}={}
        for id in pairs(table.clone(owned)) do
            local ok,err=pcall(scope.release,id)
            if not ok then table.insert(errors,tostring(err)) end
        end
        return table.concat(errors,"\n")
    end
    return scope
end
return make
