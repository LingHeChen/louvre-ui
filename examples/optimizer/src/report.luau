--!strict
local sqlite = require("sqlite")
local regex = require("regex")

local function summarize()
    local db = sqlite.open(":memory:")
    db:execute("CREATE TABLE receipts (code TEXT, item TEXT, amount INTEGER, valid INTEGER)")
    local function record(code: string, item: string, amount: number)
        local valid = regex.isMatch("^RC-[0-9]{4}$", code)
        db:execute("INSERT INTO receipts VALUES (?, ?, ?, ?)", {code, item, amount, if valid then 1 else 0})
    end
    record("RC-0418", "图册印刷", 680)
    record("RC-0419", "装裱材料", 240)
    record("RC-042O", "同城配送", 96)
    local rows = db:query("SELECT * FROM receipts ORDER BY rowid")
    local summary = db:query("SELECT count(*) AS n, sum(valid) AS checked, sum(amount * valid) AS total FROM receipts")[1]
    assert(db:close())
    return { rows = rows, summary = summary }
end

-- Only exportJson needs this module. The main window never asks for it.
local function exportJson(value: any)
    return require("json").encode(value)
end

return table.freeze({
    summarize = summarize,
    exportJson = exportJson,
    sync = function() return require("./sync") end,
})
