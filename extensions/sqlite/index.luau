--!strict
local host = require("@sdk/host")

type Params = { [string]: any }
type Row = { [string]: any }
type Args = { string | number | boolean }
local function request(method: string, params: Params)
    return { package = "sqlite", method = method, params = params }
end
local function call(method: string, params: Params): any
    return host.call("native.call", request(method, params))
end

local function open(name: string?)
    local handle: number = call("open", { name = name or ":memory:" })
    local function statement(sql: string, bindings: Args?): Params
        return { handle = handle, sql = sql, bindings = bindings }
    end
    return {
        execute = function(_self: any, sql: string, bindings: Args?): number
            return call("execute", statement(sql, bindings))
        end,
        query = function(_self: any, sql: string, bindings: Args?): {Row}
            return call("query", statement(sql, bindings))
        end,
        queryAsync = function(_self: any, key: string, sql: string, bindings: Args?, done: ({Row}?, string?) -> ())
            host.task(key, "native.task", request("query", statement(sql, bindings)), done)
        end,
        close = function(_self: any): boolean
            return call("close", { handle = handle })
        end,
    }
end
return { open = open }
