--!strict
local host = require("@sdk/host")

type Row = { [string]: string }
local function read(text: string)
    return {package = "csv", method = "parse", params = {text = text}}
end
return {
    parse = function(text: string): {Row}
        return host.call("native.call", read(text))
    end,
    parseAsync = function(key: string, text: string, done: ({Row}?, string?) -> ())
        host.task(key, "native.task", read(text), done)
    end,
    encode = function(columns: {string}, rows: {{string}}): string
        return host.call("native.call", {package = "csv", method = "encode",
            params = {columns = columns, rows = rows}})
    end,
}
