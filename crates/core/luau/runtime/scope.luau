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
    local function clear(id: number)
        local set = owned[id]
        owned[id] = nil
        if set then
            for close in pairs(set) do close() end
        end
    end
    function scope.release(id: number)
        release(id)
        ending[id] = true
        if not changes then clear(id) end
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
    function scope.dispose()
        for id in pairs(owned) do clear(id) end
    end
    return scope
end
return make
