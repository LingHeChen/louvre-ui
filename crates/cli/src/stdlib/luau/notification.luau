--!strict
local task=require("@sdk/task")
return table.freeze({show=function(title:string,body:string?)
    return task.run("std.notification",{title=title,body=body})
end})
