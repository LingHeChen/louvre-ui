--!strict
local desktop=require("@sdk/desktop")
local function read()
    return async(function()
        local text=await(desktop.request("clipboard.read"))
        if type(text)=="string" then return text end
        return nil
    end)
end
local function write(text:string) return desktop.request("clipboard.write",{text=text}) end
return table.freeze({read=read,write=write,readText=read,writeText=write})
