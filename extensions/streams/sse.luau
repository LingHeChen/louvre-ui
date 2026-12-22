--!strict
local task=require("@sdk/task")
export type Event = {event:string,id:string,data:string,retry:number?}
export type Options = {headers:{[string]:string}?,cookies:{[string]:string}?,timeout:number?,lastEventId:string?,proxy:string?}
export type Stream = {
    next:(Stream)->task.Task<Event?>,receive:(Stream)->task.Task<Event?>,
    close:(Stream)->task.Task<nil>,
}
return (nil::any)::{connect:(string,Options?)->task.Task<Stream>}
