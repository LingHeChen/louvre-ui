--!strict
local host = require("@sdk/host")

local function request(method: string, pattern: string, text: string)
    return {package = "regex", method = method, params = {pattern = pattern, text = text}}
end

return {
    isMatch = function(pattern: string, text: string): boolean
        return host.call("native.call", request("is_match", pattern, text))
    end,
    find = function(pattern: string, text: string): string?
        return host.call("native.call", request("find", pattern, text))
    end,
    findAsync = function(key: string, pattern: string, text: string, done: (string?, string?) -> ())
        host.task(key, "native.task", request("find", pattern, text), done)
    end,
}
