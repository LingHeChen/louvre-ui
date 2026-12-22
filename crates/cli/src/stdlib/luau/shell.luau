--!strict
local desktop=require("@sdk/desktop")
return table.freeze({
    openUrl=function(url:string) return desktop.request("shell.url",{url=url}) end,
    open=function(path:string) return desktop.request("shell.open",{path=path}) end,
    reveal=function(path:string) return desktop.request("shell.reveal",{path=path}) end,
})
