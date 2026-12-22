--!strict
local host=require("@sdk/host")
local task=require("@sdk/task")
local base64=require("@sdk/base64")
local http: any={}
local function request(method:string,url:string,options:any?)
    local req:any=table.clone(options or {})
    req.method,req.url,req.service=string.upper(method),url,"http"
    if req.body~=nil then req.body=base64.encode(req.body) end
    return async(function()
        local response=await(task.run("std.net",req))
        local body=base64.decode(response.body or "")
        response.body,response.text=body,body
        response.json=function() return host.call("std.json.decode",body) end
        return table.freeze(response)
    end)
end
http.request=request
for _,method in ipairs({"get","post","put","patch","delete","head","options"}) do
    http[method]=function(url:string,options:any?) return request(method,url,options) end
end
function http.upload(url:string,path:string,options:any?)
    local req=table.clone(options or {})
    req.upload=path
    return request(req.method or "POST",url,req)
end
function http.download(url:string,path:string,options:any?)
    local req=table.clone(options or {})
    req.download=path
    return request("GET",url,req)
end
return table.freeze(http)
