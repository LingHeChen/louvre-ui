--!strict
local paths=require("@sdk/host").call("std.dirs")
local dirs: any={}
for _,name in ipairs({"appData","temp","cache","home","documents","desktop","downloads","pictures","project"}) do
    dirs[name]=function() return paths[name] end
end
return table.freeze(dirs)
