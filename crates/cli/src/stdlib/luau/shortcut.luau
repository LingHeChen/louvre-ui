--!strict
local desktop=require("@sdk/desktop")
return table.freeze({
    register=function(chord:string,fn:()->())
        return desktop.bind("shortcut.register",{chord=chord},fn)
    end,
    global=function(chord:string,fn:()->())
        return desktop.bind("shortcut.register",{chord=chord,global=true},fn)
    end,
})
