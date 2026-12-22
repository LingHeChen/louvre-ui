--!strict
local task=require("@sdk/task")
type Fields = {[string]:string}
export type Options = {
    query:{[string]:any}?, headers:Fields?, cookies:Fields?, proxy:string?, timeout:number?,
    body:string?, json:any?, form:{[string]:any}?,
    field:string?, filename:string?, mime:string?, fields:Fields?, raw:boolean?, method:string?,
}
export type Response = {
    status:number, ok:boolean, headers:Fields, cookies:Fields, setCookies:{string},
    size:number, body:string, text:string, path:string?, json:(...any)->any,
}
type Request=(string,Options?)->task.Task<Response>
return (nil::any) :: {
    request:(string,string,Options?)->task.Task<Response>,
    get:Request,post:Request,put:Request,patch:Request,delete:Request,head:Request,options:Request,
    upload:(string,string,Options?)->task.Task<Response>,download:(string,string,Options?)->task.Task<Response>,
}
