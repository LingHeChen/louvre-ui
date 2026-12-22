--!strict
local host = require("@sdk/host")

local function request(method: string, pattern: string, text: string)
    return {package = "regex", method = method, params = {pattern = pattern, text = text}}
end

-- The JSON bridge preserves null inside arrays as a sentinel. A missing
-- match in this API is an optional string, so normalize it at the boundary.
local function matchOrNil(value: any): string?
    if type(value) == "string" then return value end
    return nil
end

return {
    isMatch = function(pattern: string, text: string): boolean
        return host.call("native.call", request("is_match", pattern, text))
    end,
    find = function(pattern: string, text: string): string?
        return matchOrNil(host.call("native.call", request("find", pattern, text)))
    end,
    findAsync = function(key: string, pattern: string, text: string, done: (string?, string?) -> ())
        host.task(key, "native.task", request("find", pattern, text), function(value, err)
            done(matchOrNil(value), err)
        end)
    end,
}
