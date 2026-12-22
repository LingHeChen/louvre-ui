--!strict
local task=require("@sdk/task")
local menu=require("@sdk/menu")
export type Options={items:{menu.Item},tooltip:string?,icon:string?}
return (nil::any)::{create:(Options,(string)->())->task.Task<()->()>}
