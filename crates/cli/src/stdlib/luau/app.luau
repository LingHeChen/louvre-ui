--!strict
local host=require("@sdk/host")
local app=host.call("std.app")
function app.quit() host.action("std.quit") end
return table.freeze(app)
