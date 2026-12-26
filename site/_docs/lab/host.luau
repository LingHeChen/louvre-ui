-- Web preview adapter. The compiled application gets the Louvre modules and pure builtins only.
-- Internal modules are assembled from crates/core/luau at site build time.
local entry = ...
local modules = {}
local function require(name)
    return assert(modules[name], "missing internal module: " .. name)
end
-- @louvre-core@

local now, timers, sequence = 0, {}, 0
local function unsupported()
    error("此能力需要桌面 CLI 或 Rust 宿主。请下载脚本，在本机项目中运行。", 2)
end
local function cancel(owner, key)
    for index = #timers, 1, -1 do
        local item = timers[index]
        if item.owner == owner and (key == nil or item.key == key) then
            table.remove(timers, index)
        end
    end
end
local bridge = {
    threads = coroutine,
    monotonic = function() return now end,
    after = function(owner, key, ms, callback)
        assert(type(ms) == "number" and ms > 0 and ms <= 86400000, "定时器延迟须在 1 至 86400000 毫秒内")
        assert(#timers < 32, "网页预览最多同时使用 32 个定时器")
        cancel(owner, key)
        sequence += 1
        table.insert(timers, { owner = owner, key = key, at = now + ms, id = sequence, callback = callback })
    end,
    cancel = cancel,
    release = function(owner) cancel(owner, nil) end,
    rows = unsupported, call = unsupported, action = unsupported, task = unsupported, listen = unsupported, acquire = unsupported,
}
local sdk, build, spawn, wait = makeUI(bridge)
local output = {}
local function write(...)
    local parts = {}
    for i = 1, math.min(12, select("#", ...)) do
        parts[i] = tostring(select(i, ...)):sub(1, 180)
    end
    if #output >= 12 then table.remove(output, 1) end
    table.insert(output, table.concat(parts, "  "))
end
local environment = {
    assert = assert, error = error, ipairs = ipairs, pairs = pairs, next = next,
    select = select, tostring = tostring, tonumber = tonumber, type = type, typeof = typeof,
    pcall = pcall, xpcall = xpcall, rawequal = rawequal, rawget = rawget,
    setmetatable = setmetatable, getmetatable = getmetatable,
    math = math, string = string, table = table, utf8 = utf8, bit32 = bit32,
    async = spawn, await = wait, print = write,
    require = function(name)
        assert(type(name) == "string", "require 需要模块名")
        local module = name:gsub("^@sdk/", "")
        local value = sdk[module]
        assert(value, "网页预览不提供模块 " .. name .. "。请下载后在桌面项目中运行。")
        return value
    end,
}
setfenv(entry, table.freeze(environment))
local spec = entry()
assert(type(spec) == "table", "入口需要 return 一个控件或 ui.app { root = ... }")
local app = build(spec)
assert(type(app.width) == "number" and app.width > 0 and type(app.height) == "number" and app.height > 0,
    "窗口尺寸必须为正数")

-- Keep the worker boundary limited to numbers, booleans and bounded UTF-8 JSON.
-- Numeric keys preserve ordered children even when the table also has named properties.
local function json(value)
    local parts, size, nodes = {}, 0, 0
    local function add(text)
        size += #text
        assert(size <= 256 * 1024, "预览结果超过 256 KiB，请减少节点或文字")
        table.insert(parts, text)
    end
    local function quote(s)
        assert(#s <= 32768 and utf8.len(s), "请使用有效 UTF-8 文本，每段最多 32 KiB")
        return '"' .. s:gsub('[%c"\\]', function(c) return string.format("\\u%04x", string.byte(c)) end) .. '"'
    end
    local function encode(v, depth)
        local kind = type(v)
        if kind == "table" then
            assert(not v.__slot, "Slot 需要 Rust 宿主")
            nodes += 1
            assert(nodes <= 2400 and depth < 52, "预览内容过大或嵌套过深")
            add("{")
            local first = true
            for key, val in next, v do
                if (type(key) == "string" or type(key) == "number") and not tostring(key):match("^__") then
                    if not first then add(",") end
                    add(quote(tostring(key)))
                    add(":")
                    encode(val, depth + 1)
                    first = false
                end
            end
            add("}")
        elseif kind == "string" then add(quote(v))
        elseif kind == "boolean" then add(tostring(v))
        elseif kind == "number" and math.abs(v) < math.huge then add(tostring(v))
        else error("无法预览的属性值 " .. kind) end
    end
    encode(value, 0)
    return table.concat(parts)
end
local function nextTimer()
    local best, index = nil, nil
    for i, item in ipairs(timers) do
        if not best or item.at < best.at or (item.at == best.at and item.id < best.id) then
            best, index = item, i
        end
    end
    return best, index
end
local function step(time, event, id, value)
    now = time
    app.begin()
    if event == "tick" then
        local job, i = nextTimer()
        if job and job.at <= now then
            table.remove(timers, i)
            app.complete(job.owner, job.callback, nil, nil)
        end
    elseif event ~= "init" then
        app.dispatch(id, event, value)
    end
    for _ = 1, 16 do
        local root, _, title = app.snapshot()
        if not app.advance() then
            app.finish()
            local nextJob = nextTimer()
            return json({
                root = root, width = app.width, height = app.height, title = title or app.title,
                theme = sdk.ui.tokens(), log = output,
            }), if nextJob then math.max(0, nextJob.at - now) else -1
        end
    end
    error("界面在 16 次更新后仍未稳定，请检查组件是否循环修改状态")
end
return step
