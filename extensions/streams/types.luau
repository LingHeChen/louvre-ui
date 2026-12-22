--!strict
local task=require("@sdk/task")
export type Options = {headers:{[string]:string}?,cookies:{[string]:string}?,timeout:number?}
export type Socket = {
    send:(Socket,string,boolean?)->task.Task<number>,
    write:(Socket,string,boolean?)->task.Task<number>,
    receive:(Socket,number?)->task.Task<string?>,
    read:(Socket,number?)->task.Task<string?>,
    close:(Socket)->task.Task<nil>,
}
return (nil::any)::{connect:(string,Options?)->task.Task<Socket>}
