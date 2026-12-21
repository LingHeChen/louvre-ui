--!strict
-- Mixed property bags contain styles, bindings, handlers and numeric child slots.
-- Resolve them to read-only detached tables before exposing them to Rust.
export type Props = {[string | number]: any}
export type Node = Props
export type Component = {
    key: string, render: () -> Node, cache: boolean?,
    onMount: (() -> (() -> ())?)?, onUnmount: (() -> ())?, onUpdate: (() -> ())?,
}
export type Handler = {
    kind: string?, model: {get: (any) -> any, set: (any, any) -> ()}?,
    onClick: (() -> ())?, onChange: ((any) -> ())?, onRowClick: ((any) -> ())?,
    onSubmit: ((string) -> ())?, owner: string?,
}
type Seen = {[{}]: boolean}
export type Index = {
    ids: {[string]: Handler}, components: {[string]: Component}, order: {string}, roots: {[string]: Props}, wrappers: {[string]: Props}, root: Props?,
}
type Memo<T> = {get: (Memo<T>) -> T, dispose: (Memo<T>) -> ()}
type Compute = <T>(() -> T) -> Memo<T>
type Detach = <T>(Memo<T>) -> boolean

-- Resolve descriptions once per update. Renderers never call Luau while painting.
local interactive: {[string]: boolean} = {Button=true, Input=true, Slider=true, Toggle=true, Checkbox=true, Table=true, VirtualList=true, Tab=true}
local private: {[string]: boolean} = {model=true, onClick=true, onChange=true, onRowClick=true, onSubmit=true}
local accepted: {[string]: {[string]: boolean}} = {
    onClick={Button=true,Tab=true}, onChange={Input=true, Slider=true, Toggle=true, Checkbox=true},
    onRowClick={Table=true, VirtualList=true}, onSubmit={Input=true},
}

local function validate(node: Props, path: string)
    if node.id ~= nil then
        local id: unknown = node.id
        if type(id)~='string' or not id:find('%S') then
            error(path..' ('..node.kind..').id requires a stable, non-empty string')
        end
    end
    for name,kinds in pairs(accepted) do
        if node[name] ~= nil and (not kinds[node.kind] or type(node[name]) ~= 'function') then
            local property = path..' ('..node.kind..' '..tostring(node.id)..').'..name
            if not kinds[node.kind] then error(property..' is not supported by this control') end
            error(property..' expects a function')
        end
    end
    if node.model ~= nil then
        assert(accepted.onChange[node.kind], path..' ('..node.kind..').model is not supported')
        assert(type(node.model)=='table' and type(node.model.get)=='function' and type(node.model.set)=='function',
            path..' ('..tostring(node.id)..').model expects ui.state')
    end
    if node.kind == 'Toggle' or node.kind == 'Checkbox' then
        assert(node.model and type(node.model:get())=='boolean', tostring(node.id)..'.model expects a boolean state')
    end
end

local function new_index(): Index
    return {ids={}, components={}, order={}, roots={}, wrappers={}}
end
local function add_component(index: Index, key: string, spec: Component, wrapper: Props)
    if index.components[key] then error('duplicate component key: '..key) end
    index.components[key], index.wrappers[key] = spec, wrapper
    index.order[#index.order+1] = key
end
local function add_id(index: Index, id: string, node: Handler)
    if index.ids[id] then error('duplicate id: '..id) end
    index.ids[id] = node
end

-- Do not publish an application-owned table as a handler. A later render
-- may assign its callbacks in place and then fail validation.
local empty_handler: Handler = {}
local function event_handler(node: Props, owner: string?): Handler
    if not interactive[node.kind] then return empty_handler end
    return {kind=node.kind, model=node.model, onClick=node.onClick,
            onChange=node.onChange, onRowClick=node.onRowClick, onSubmit=node.onSubmit, owner=owner}
end

-- The application owns the input tables. Only the resolved copies are shared.
local function same_fields(old: Props?, next_node: Props, skip_children: boolean?): boolean
    if not old then return false end
    for k,v in pairs(next_node) do
        if (not skip_children or type(k)~='number') and not rawequal(old[k], v) then return false end
    end
    for k in pairs(old) do
        if next_node[k] == nil then return false end
    end
    return true
end

return function(compute: Compute, detach_constant: Detach, style: (Props)->Props, tick: ()->())
    local renders = 0
    local immutable: Seen = setmetatable({}, {__mode='k'})
    local previous: {[{}]: Props} = setmetatable({}, {__mode='k'})
    local components: {[{}]: Memo<Index> | Index} = setmetatable({}, {__mode='k'})
    local resolve: (unknown, Seen, Index, string, string?) -> any

    local function component_tree(component: Component, description: Node, seen: Seen, index: Index): Props
        local result = resolve(description, seen, index, 'component['..component.key..']', component.key)
        assert(type(result)=='table' and result.kind, 'component render must return one UI element')
        local out: Props = table.clone(result)
        local keys = {component.key}
        local nested_keys: {string}? = result.__component_keys
        if nested_keys then table.move(nested_keys, 1, #nested_keys, 2, keys) end
        out.__component_keys = keys
        immutable[out] = true
        index.roots[component.key] = out
        return table.freeze(out)
    end
    local function cached_tree(value: Props, component: Component): Index
        local cached = components[value]
        if cached then
            if (cached :: Index).root then return cached :: Index end
            return (cached :: Memo<Index>):get()
        end
        -- Rendering and resolving are separate dependencies. Updating a child
        -- refreshes the index but preserves the parent's description, handlers
        -- and other children unless the parent itself read the changed value.
        -- Each render is a new revision even when it returns the same table.
        local description: Memo<{Node}>? = compute(function(): {Node}
            renders += 1
            return { (component.render()) }
        end)
        local content: Node
        local memo = compute(function(): Index
            if description then
                content = description:get()[1]
                if detach_constant(description) then description = nil end
            end
            local nested = new_index()
            nested.root = component_tree(component, content, {}, nested)
            return nested
        end)
        components[value] = memo
        cached = memo:get()
        if detach_constant(memo) then components[value] = cached end
        return cached
    end
    local function render_component(value: Props, seen: Seen, index: Index): Props
        local component: Component = value.__component
        add_component(index, component.key, component, value)
        if component.cache == false then
            tick()
            renders += 1
            return component_tree(component, component.render(), seen, index)
        end
        local cached = cached_tree(value, component)
        for id,node in pairs(cached.ids) do add_id(index, id, node) end
        for _,key in ipairs(cached.order) do add_component(index, key, cached.components[key], cached.wrappers[key]) end
        for key,root in pairs(cached.roots) do index.roots[key] = root end
        return assert(cached.root)
    end

    local function walk(input: unknown, seen: Seen, index: Index, path: string, owner: string?): any
        if type(input) ~= 'table' then return input end
        local value = input :: Props
        assert(not seen[value], 'cyclic UI description or binding')
        seen[value] = true
        local out: any
        local binding: (() -> unknown)? = value.__binding
        if binding then
            out = walk(binding(), seen, index, path, owner)
        elseif value.__computed or (value.get and value.set) then
            out = walk(value:get(), seen, index, path, owner)
        elseif value.__component then
            out = render_component(value, seen, index)
        else
            if value.kind then validate(value, if type(value.__location)=="string" then value.__location..": "..path else path) end
            out = table.create(#value)
            for i = 1, #value do
                out[i] = walk(value[i], seen, index, path..'['..i..']', owner)
                assert(out[i] ~= nil, 'UI child cannot resolve to nil')
            end
            for k,v in pairs(value) do
                if type(k)~='number' and not (value.kind and private[k]) then
                    out[k] = if type(v) == 'table' then walk(v, seen, index, path, owner) else v
                end
            end
            if value.kind == 'Toggle' or value.kind == 'Checkbox' then
                out.checked = value.model:get()
            elseif value.model then
                out.value = value.model:get()
            end
            if value.kind then
                if interactive[value.kind] and out.id == nil then out.id = "@"..path end
                if out.id then add_id(index, out.id, event_handler(value, owner)) end
                local old = previous[value]
                local skin = style(out)
                out.style = if old and same_fields(old.style, skin) then old.style else table.freeze(skin)
            end
            if same_fields(previous[value], out) then
                out = previous[value]
            else
                previous[value] = out
                if out.kind then
                    immutable[out] = true
                    table.freeze(out)
                end
            end
        end
        seen[value] = nil
        return out
    end
    resolve = walk
    -- A new page owns fresh memoized descriptions even when it reuses
    -- a globally declared component object with the same key.
    local scope = 0
    local function build(root: {}, page: number): (Index, number)
        if page ~= scope then
            scope = page
            table.clear(components)
            table.clear(previous)
        end
        renders = 0
        local index = new_index()
        index.root = resolve(root, {}, index, 'root', nil)
        return index, renders
    end
    local function forget(wrapper: Props)
        components[wrapper] = nil
    end
    return build, function(node: {}) return immutable[node] == true end, forget
end
