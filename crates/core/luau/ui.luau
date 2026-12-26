--!strict
local makeGraph = require("./runtime/reactivity")
local makeSnapshot = require("./runtime/snapshot")
local makeRouter = require("./runtime/router")
local makeTheme = require("./runtime/theme")
local lifecycle = require("./runtime/lifecycle")
local makeScope = require("./runtime/scope")
local makeTasks = require("./runtime/tasks")
local makeTimers = require("./runtime/timer")
local makeEffects = require("./runtime/effects")
local makeEvents = require("./runtime/event")

export type Node = makeSnapshot.Node
export type Component = makeSnapshot.Component
export type State<T> = makeGraph.State<T>
export type Computed<T> = makeGraph.Computed<T>
export type Route = makeRouter.Route
export type Page = makeRouter.Page
type Options = {
    title: string?, width: number?, height: number?, root: Node?,
    routes: {Route}?, initial: string?, params: makeRouter.Params?, data: {}?,
}
type Bridge = {
    location: (() -> string?)?,
    rows: ({{key:string, cells:{string}}}) -> any,
    threads: any, monotonic: ()->number,
    call: (string, any?) -> any, action: (string, any?) -> (),
    task: (number,string,string,any,(any,string?)->()) -> (),
    after: (number,string,number,() -> ()) -> (),
    listen: (number,string,string,(any) -> ()) -> (),
    acquire: (number,string,string,any?) -> (),
    cancel: (number,string) -> (), release: (number) -> (),
}
local bridge: Bridge = ...
local named: {[string]: State<any>} = {}
local journal: {[State<any>]: {unknown}}? = nil
local created: {[string]: boolean} = {}
local resolving = false
local function record(state: State<any>, old: unknown)
    assert(not resolving, "renders and bindings must not write state")
    if journal and not journal[state] then journal[state] = {old} end
end

local graph, detach = makeGraph(record)
local style, setTheme, tokens = makeTheme(graph.state)
-- Only a cache=false component reads this marker. It stays observable
-- even when nested in a cached parent that has no other dependencies.
local tick = graph.computed(function() return {} end)
local resolve, cacheable, forget = makeSnapshot(graph.computed, detach, style, function() tick:get() end)
local scope = makeScope(bridge.release)
local scoped, current = scope.scoped, scope.id
local host = {
    call = bridge.call,
    action = function(name: string, argument: any?)
        current()
        scope.start(function() bridge.action(name, argument) end)
    end,
    task = function(key: string, name: string, argument: any, done: (any, string?) -> ())
        bridge.task(current(), key, name, argument, done)
    end,
    after = function(key: string, ms: number, done: () -> ())
        bridge.after(current(), key, ms, done)
    end,
    listen = function(key: string, topic: string, done: (any) -> ())
        scope.start(function() bridge.listen(current(), key, topic, done) end)
    end,
    acquire = function(key: string, name: string, argument: any?)
        scope.start(function() bridge.acquire(current(), key, name, argument) end)
    end,
    cancel = function(key: string)
        scope.start(function() bridge.cancel(current(), key) end)
    end,
}

local tasks, async, await, checkErrors = makeTasks(scope, host, bridge.threads)
local timers = makeTimers(tasks, async, await, bridge.monotonic, scope.stage)
local events = makeEvents(scope)
local function control(kind: string)
    return function(props: Node?): Node
        local node: Node = if props then table.clone(props) else {}
        if type(node[1]) == "string" then
            assert(not node.text, "supply text once")
            node.text = table.remove(node :: any, 1)
        end
        if bridge.location then node.__location = bridge.location() end
        node.kind = kind
        return node
    end
end

local ui = {
    batch = graph.batch, computed = graph.computed, memo = graph.computed,
    invalidate = graph.invalidate, dispose = graph.dispose,
    theme = setTheme, tokens = tokens, rows = bridge.rows,
    Div = control("Div"), Text = control("Text"), Image = control("Image"),
    Button = control("Button"), Input = control("Input"), Slider = control("Slider"),
    Canvas = control("Canvas"), Group = control("Group"), Circle = control("Circle"),
    Rect = control("Rect"), Path = control("Path"), Toggle = control("Toggle"),
    Checkbox = control("Checkbox"), Progress = control("Progress"), Tab = control("Tab"),
    Table = control("Table"), VirtualList = control("VirtualList"),
}
function ui.state<T>(value: T, key: string?): State<T>
    local state = graph.state(value)
    if key ~= nil then
        assert(type(key) == "string" and key ~= "", "state key required")
        assert(not named[key], "duplicate state key: "..key)
        named[key] = state
        if journal then created[key] = true end
    end
    return state
end
function ui.binding<T>(fn: () -> T)
    assert(type(fn)=="function", "binding expects function")
    return {__binding=fn}
end

local function container(props: Node?, direction: string): Node
    local node = ui.Div(props)
    local s: Node = table.clone(node.style or {})
    if node.gap ~= nil then s.gap = node.gap end
    s.flex_direction = direction
    node.style = s
    return node
end
function ui.Column(props: Node?): Node return container(props, "column") end
function ui.Row(props: Node?): Node return container(props, "row") end
function ui.Slot(props: Node): Node
    local node = ui.Div(props)
    node.__slot = true
    return node
end
function ui.Scroll(props: Node): Node
    local node = ui.Column(props)
    node.style.overflow = "scroll"
    return node
end
function ui.TextArea(props: Node): Node
    local node = ui.Input(props)
    node.multiline = true
    return node
end
function ui.Spacer(): Node return ui.Div{style={grow=true}} end
function ui.Divider(): Node return ui.Div{style={height=1, background="$border"}} end
function ui.page(page: Page): Page
    assert(type(page.setup)=="function", "page.setup required")
    return page
end
function ui.route(route: Route): Route return route end
function ui.component(spec: Component | (() -> Node)): Node
    if type(spec)=="function" then return spec() end
    assert(type(spec.key)=="string" and spec.key:find("%S"), "component requires a stable key")
    assert(type(spec.render)=="function", "component requires render")
    for _,name in ipairs{"onMount","onUnmount","onUpdate"} do
        assert((spec :: any)[name]==nil or type((spec :: any)[name])=="function", spec.key.."."..name.." expects function")
    end
    return {__component=spec}
end

function ui.app(spec: Options): Options
    assert((spec.root ~= nil) ~= (spec.routes ~= nil), "provide either root or routes")
    return spec
end

local function dispatch(node: makeSnapshot.Handler, event: string, value: any)
    if event == "submit" then
        if node.onSubmit then node.onSubmit(value) end
        return
    elseif node.kind == "Toggle" or node.kind == "Checkbox" then
        value = not assert(node.model):get()
    elseif node.kind == "Table" or node.kind == "VirtualList" then
        if node.onRowClick then node.onRowClick(value) end
        return
    end
    if node.model then node.model:set(value) end
    if node.onChange then node.onChange(value) end
    if node.onClick then node.onClick() end
end

local state: any = {
    new=ui.state, computed=ui.computed, memo=ui.memo, batch=ui.batch,
    invalidate=ui.invalidate, dispose=ui.dispose, untrack=graph.untrack,
}
local effects = makeEffects(scope, state)
local activeRouter: makeRouter.Router? = nil
local function router()
    return assert(activeRouter, "app has no routes")
end
local routes = {
    page=ui.page, route=ui.route,
    current=function() return router():current() end,
    go=function(name: string, params: makeRouter.Params?) router():go(name, params) end,
    back=function() router():back() end,
    mount=function(route: makeRouter.Route) router():mount(route) end,
    export=function() return router():export() end,
    restore=function(entries: {makeRouter.Entry}) router():restore(entries) end,
}
-- Keep transaction machinery private. Public scripts only return descriptions.
local function build(description: any)
    local spec: Options = if description.kind or description.__component then {root=description} else ui.app(description)
    local mounts = lifecycle(scoped, scope.release, forget)
    local router: makeRouter.Router? = nil
    if spec.routes then
        router = makeRouter(graph.state, {
            routes=spec.routes, initial=assert(spec.initial, "initial route required"),
            params=spec.params, data=spec.data,
        })
    end
    activeRouter = router
    local function restore()
        for signal,old in pairs(assert(journal)) do signal:set(old[1]) end
    end
    return {
        title=spec.title or "Louvre UI", width=spec.width or 800, height=spec.height or 600,
        is_snapshot_cacheable=cacheable,
        snapshot=function()
            local page = router and router:current()
            local scope = if page then page.scope else 0
            graph.invalidate(tick)
            resolving = true
            local index, renders = resolve(if page then page.root else assert(spec.root), scope)
            resolving = false
            mounts.stage(index, scope)
            return assert(index.root), page and page.name, page and page.title, page and page.scope, renders
        end,
        export_state=function()
            local result: {[string]: string | boolean | number} = {}
            for key,state in pairs(named) do
                local value = state:get()
                if type(value)=="boolean" or type(value)=="number" or type(value)=="string" then result[key]=value end
            end
            return result
        end,
        import_state=function(values: {[string]: unknown})
            for key,value in pairs(values) do
                local state = named[key]
                if state and type(state:get()) == type(value) then state:set(value) end
            end
        end,
        begin=function()
            assert(not journal, "nested UI transaction")
            journal, created = {}, {}
            mounts.begin()
            scope.begin()
        end,
        advance=function()
            local lifecycleChanged=mounts.advance()
            local effectChanged=effects()
            checkErrors()
            return lifecycleChanged or effectChanged
        end,
        finish=function()
            mounts.finish()
            scope.finish()
            journal = nil
        end,
        rollback=function()
            resolving = false
            if not journal then return "" end
            local errors = mounts.rollback(restore)
            scope.rollback()
            pcall(checkErrors)
            for key in pairs(created) do named[key]=nil end
            restore()
            journal = nil
            return errors
        end,
        dispose=function()
            local errors=mounts.dispose()
            local globalErrors=scope.dispose()
            if errors=="" then return globalErrors end
            if globalErrors~="" then return errors.."\n"..globalErrors end
            return errors
        end,
        dispatch=function(id: string, event: string, value: any)
            local handler, token = mounts.handler(id)
            scoped(token, function() graph.batch(dispatch, handler, event, value) end)
        end,
        complete=function(token: number, done: (any,string?)->(), value: any, err: string?)
            scoped(token, function() graph.batch(done, value, err) end)
        end,
    }
end
return {
    ui=table.freeze(ui), host=table.freeze(host),
    state=table.freeze(state), router=table.freeze(routes), task=tasks, timer=timers, event=events,
},build,async,await
