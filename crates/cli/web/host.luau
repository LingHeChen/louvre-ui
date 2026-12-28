-- Trusted Web host. Each source arrives as a separate VM function. No JS object,
-- raw loader, filesystem path or browser global enters an application environment.
local internal, files, imports, env, info = {}, {}, {}, {}, {}
local factory, licenses, dev
local function register(kind, name, value, other)
    if kind == "core" then
        local globals = getfenv()
        setfenv(value, setmetatable({
            require=function(key) return assert(internal[key], "missing runtime module "..key) end,
        }, {__index=globals}))
        if name == "ui" then factory = value
        else
            internal[name] = value()
            if name == "./runtime/snapshot" then internal["./snapshot"] = internal[name] end
        end
    elseif kind == "source" then files[name] = value
    elseif kind == "import" then
        imports[name] = imports[name] or {}
        imports[name][value] = other
    elseif kind == "env" then env[name] = value
    elseif kind == "app" then info[name] = value
    elseif kind == "licenses" then licenses = value
    elseif kind == "dev" then dev = value
    end
end

local function scope(path)
    return path:match("^packages/([^/]+)/") or ""
end
local function resolve(origin, name)
    local owner = scope(origin)
    local deps = imports[owner]
    local package = name:gsub("^@pkg/", "")
    if deps and deps[package] then return deps[package] end
    assert(#name <= 256 and (name:sub(1,2) == "./" or name:sub(1,3) == "../"),
        origin..": unavailable Web module "..name)
    local parts = origin:split("/")
    table.remove(parts)
    for _, part in ipairs(name:split("/")) do
        if part == ".." then
            assert(#parts > 0, origin..": outside source bundle")
            table.remove(parts)
        elseif part ~= "." then
            assert(part ~= "", origin..": invalid import")
            table.insert(parts,part)
        end
    end
    local path = table.concat(parts,"/")
    if not path:match("%.luau$") then path ..= ".luau" end
    assert(scope(path) == owner, origin..": package boundary crossed by "..name)
    return path
end

local now, serial, timers, jobs, commands = 0, 0, {}, {}, {}
local function command(op, a, b, c)
    assert(#commands < 512, "too many browser actions in one frame")
    table.insert(commands,{op=op,a=a,b=b,c=c})
end
local function cancel(owner,key)
    for i=#timers,1,-1 do
        local t=timers[i]
        if t.owner==owner and (not key or t.key==key) then table.remove(timers,i) end
    end
    for id,t in pairs(jobs) do
        if t.owner==owner and (not key or t.key==key) then jobs[id]=nil end
    end
end
local function nextTimer()
    local best, at
    for i,t in ipairs(timers) do
        if not best or t.at < best.at then best,at=t,i end
    end
    return best,at
end

local function dense(data)
    if type(data)~="table" then return false end
    local count=0
    for key in next,data do
        if type(key)~="number" or key<1 or key>#data or key%1~=0 then return false end
        count+=1
    end
    return count==#data
end
local function rows(data)
    assert(dense(data) and #data<=1024, "ui.rows expects a page of up to 1024 rows")
    local keys, copy, count, bytes = {}, {}, nil, 0
    for i,item in ipairs(data) do
        local key, cells = item.key,item.cells
        assert(type(key)=="string" and key:find("%S") and #key<=1024 and not keys[key],
            "ui.rows needs unique non-empty keys")
        keys[key] = true
        assert(dense(cells),"ui.rows cells must be an array")
        count = count or #cells
        assert(#cells==count and count>0 and count<=256,"invalid ui.rows column count")
        bytes += #key
        for _,cell in ipairs(cells) do
            assert(type(cell)=="string","ui.rows expects strings")
            bytes += #cell
        end
        assert(bytes<=2*1024*1024,"ui.rows page exceeds 2 MiB")
        copy[i]=table.freeze({key=key,cells=table.freeze(table.clone(cells))})
    end
    return table.freeze(setmetatable({rows=table.freeze(copy)}, {
        __index={len=function() return #copy end},
    }))
end
local function unsupported(name)
    error("Unavailable on Web: "..tostring(name),2)
end
local function write(...)
    local parts={}
    for i=1,math.min(select("#",...),24) do
        parts[i]=tostring(select(i,...)):sub(1,2048)
    end
    command("log","log",table.concat(parts,"\t"))
end

local function viewport(width,height,scale,theme,top,right,bottom,left)
    local safeArea=table.freeze({top=top,right=right,bottom=bottom,left=left})
    return table.freeze({width=width,height=height,scale=scale,theme=theme,safeArea=safeArea})
end
local function boot(entry, width, height, scale, mode, base, hash, locale, ...)
    local settings = {values=table.freeze(env),mode=if dev then "development" else "production",isDev=dev,isPackaged=not dev,
        isPreview=false,locale=locale,arch="wasm32",platform="web"}
    local bridge = {
        threads=coroutine, monotonic=function() return now end,
        rows=rows, cancel=cancel, release=function(owner) cancel(owner,nil) end,
        after=function(owner,key,ms,callback)
            assert(type(ms)=="number" and ms>0 and ms<=86400000,"invalid timer delay")
            cancel(owner,key)
            assert(#timers<4096,"too many timers")
            table.insert(timers,{owner=owner,key=key,at=now+ms,callback=callback})
        end,
        call=function(name)
            if name=="std.env" then return table.clone(settings) end
            if name=="app.info" then return {platform="web",api=info.louvreVersion} end
            unsupported(name)
        end,
        action=function(name,args)
            if name=="std.log" then command("log",args[1],args[2])
            else unsupported(name) end
        end,
        task=function(owner,key,name,arg,done)
            if name~="std.ui" or type(arg)~="table"
                or (arg.op~="clipboard.write" and arg.op~="clipboard.read") then unsupported(name) end
            cancel(owner,key)
            serial+=1
            jobs[serial]={owner=owner,key=key,callback=done}
            command(arg.op,serial,arg.text)
        end,
        listen=unsupported, acquire=unsupported,
    }
    local sdk, build, spawn, wait = factory(bridge)
    local ui, event = sdk.ui, sdk.event
    local view=ui.state(viewport(width,height,scale,mode,...))
    local location=ui.state(table.freeze({base=base,hash=hash}))
    local function on(name,fn) return event.on("web."..name,fn) end
    local function navigate(path,how)
        assert(type(path)=="string" and path:sub(1,1)=="#","web.navigate expects a #fragment")
        assert(not how or how=="replace" or how=="push","invalid navigation mode")
        location:set(table.freeze({base=base,hash=path}))
        command("navigate",path,how)
    end
    local titleOverride, activeTitle, focused=nil, info.name, true
    local function setTitle(title)
        assert(type(title)=="string", "expected a window title")
        titleOverride=title
    end
    sdk.web = table.freeze({
        viewport=function() return view:get() end, location=function() return location:get() end,
        on=on, navigate=navigate, back=function() command("back") end,
        focus=function(id,select) command("focus",id,select) end,
        scrollTo=function(id,smooth) command("scroll",id,smooth) end,
        setTitle=setTitle,
        download=function(filename,text) command("download",filename,text) end,
        licenses=function() return licenses end,
    })
    local function windowInfo()
        local current=table.clone(view:get())
        current.id,current.title,current.x,current.y="main",titleOverride or activeTitle,0,0
        current.focused,current.maximized,current.fullscreen=focused,false,false
        return current
    end
    local window={id="main",on=on,info=function() return spawn(windowInfo) end,
        list=function() return spawn(function() return {"main"} end) end,
        setTitle=function(title) return spawn(function() setTitle(title);return true end) end}
    for _,op in ipairs({"resize","open","post","onMessage","focus","close","minimize","maximize","fullscreen"}) do
        window[op]=function() unsupported("window."..op) end
    end
    sdk.window=table.freeze(window)
    local function screen()
        local s=windowInfo()
        s.id,s.current,s.primary=1,true,true
        return s
    end
    sdk.screen=table.freeze({current=function() return spawn(screen) end,
        list=function() return spawn(function() return {screen()} end) end})
    local function readText() return sdk.task.run("std.ui",{op="clipboard.read"}) end
    local function writeText(text)
        assert(type(text)=="string","clipboard.write expects a string")
        return sdk.task.run("std.ui",{op="clipboard.write",text=text})
    end
    sdk.clipboard=table.freeze({read=readText,readText=readText,write=writeText,writeText=writeText})
    info.quit=function() unsupported("app.quit") end
    sdk.app=table.freeze(info)

    local globals=table.freeze({
        assert=assert,error=error,ipairs=ipairs,pairs=pairs,next=next,select=select,
        tostring=tostring,tonumber=tonumber,type=type,typeof=typeof,pcall=pcall,xpcall=xpcall,
        rawequal=rawequal,rawget=rawget,setmetatable=setmetatable,getmetatable=getmetatable,
        math=math,string=string,table=table,utf8=utf8,bit32=bit32,print=write,async=spawn,await=wait,
    })
    local cache,visiting,depth={},{},0
    local function load(path)
        if cache[path]~=nil then return cache[path] end
        assert(depth<32,"module import depth exceeded")
        assert(not visiting[path],"cyclic require: "..path)
        local chunk=assert(files[path],"missing module: "..path)
        local function require(name)
            assert(type(name)=="string","require expects a string")
            local key=name:gsub("^@sdk/","")
            local library=path:sub(1,5)=="@sdk/"
            local declared=not library and imports[scope(path)] and imports[scope(path)][name]
            if not declared or name:sub(1,5)=="@sdk/" then
                if sdk[key] then return sdk[key] end
                if files["@sdk/"..key] then return load("@sdk/"..key) end
            end
            assert(not library,"unknown SDK module "..name)
            return load(resolve(path,name))
        end
        local sandbox=table.freeze(setmetatable({require=require},{__index=globals}))
        setfenv(chunk,sandbox)
        visiting[path]=true
        depth+=1
        local ok,value=pcall(chunk)
        depth-=1
        visiting[path]=nil
        if not ok then error(path..": "..tostring(value),0) end
        assert(value~=nil,path..": module must return a value")
        cache[path]=value
        return value
    end
    local spec=load(entry)
    assert(type(spec)=="table","entry must return a UI description")
    local app=build(spec)
    local previous,controls=nil,{}
    -- Retire only changed branches. The encoder re-registers the new ids after
    -- removal so moving a control between two parents cannot erase its handler.
    local function retire(old,current)
        if not old or old==current then return end
        if old.id then controls[old.id]=nil end
        for i,child in ipairs(old) do retire(child,current and current[i]) end
    end
    local function target(node)
        local hint=node.web
        if hint and (hint.asset or hint.href) then return "a" end
        return hint and hint.tag
    end

    -- Encode only revised branches. A null child reuses the DOM subtree at
    -- this slot; a fresh parent always receives a complete child description.
    local function pack(root,title)
        local pieces,n,bytes={},0,0
        local function append(s)
            bytes+=#s
            assert(bytes<=8*1024*1024,"Web frame exceeds 8 MiB")
            table.insert(pieces,s)
        end
        local function quote(s)
            assert(#s<=2*1024*1024 and utf8.len(s),"expected UTF-8 text up to 2 MiB")
            return '"'..s:gsub('[%c"\\]',function(c) return string.format("\\u%04x",string.byte(c)) end)..'"'
        end
        local function encode(value,depth,old,node)
            local kind=type(value)
            if node and old==value then append("null");return end
            if kind=="string" then append(quote(value))
            elseif kind=="number" and math.abs(value)<math.huge or kind=="boolean" then append(tostring(value))
            elseif kind=="table" then
                n+=1
                assert(n<=100000 and depth<128,"Web frame too large or deeply nested")
                if node then
                    -- An empty slot in a shared desktop template is an ordinary Div.
                    assert(value.kind,"expected a UI node in the Web tree")
                    if old and (value.id~=old.id or value.kind~=old.kind or value.multiline~=old.multiline
                        or target(value)~=target(old)) then old=nil end
                    if value.id then controls[value.id]=value end
                    if value.kind=="Canvas" then old=nil end
                end
                append("{")
                local first=true
                for key,item in next,value do
                    if (type(key)=="string" or type(key)=="number") and not tostring(key):match("^__") then
                        if not first then append(",") end
                        first=false
                        append(quote(tostring(key)))
                        append(":")
                        local child=node and type(key)=="number"
                        if key=="source" and old and item==old.source and
                            (value.kind=="Table" or value.kind=="VirtualList") then
                            append("null")
                        else
                            encode(item,depth+1,if child and old then old[key] else nil,child)
                        end
                    end
                end
                append("}")
            else error("invalid Web property type: "..kind) end
        end
        append('{"root":')
        encode(root,0,previous,true)
        append(',"info":')
        activeTitle=title or spec.title or info.name
        encode({title=titleOverride or activeTitle,theme=ui.tokens(),commands=commands},0,nil,false)
        append("}")
        previous,commands=root,{}
        return table.concat(pieces)
    end
    local function update(op,id,value,extra,detail,...)
        if op=="tick" then
            -- Preserve insertion order for jobs due at the same instant.
            local limit=#timers
            for _=1,math.min(limit,128) do
                local t,i=nextTimer()
                if not t or t.at>now then break end
                table.remove(timers,i)
                app.complete(t.owner,t.callback,nil,nil)
            end
        elseif op=="result" then
            local job=jobs[id]
            if job then jobs[id]=nil;app.complete(job.owner,job.callback,value,extra) end
        elseif op=="resize" then
            local before=view:get()
            local current=viewport(id,value,extra,detail,...)
            view:set(current)
            event.emit("web.resize",current)
            if before.theme~=detail then event.emit("web.theme",detail) end
        elseif op=="hashchange" then
            location:set(table.freeze({base=base,hash=id}))
            event.emit("web.hashchange",id)
        elseif op=="section" or op=="focus" then
            if op=="focus" then focused=id end
            event.emit("web."..op,id)
        elseif op~="init" then
            local node=controls[id]
            if not node or node.disabled then return end -- late input from a removed row
            if op=="row" then
                local item=node.source.rows[value]
                if not item or item.key~=extra then return end
                value={index=value,key=item.key}
            end
            app.dispatch(id,op,value)
        end
    end
    local function step(time,op,id,value,extra,detail,...)
        now=time
        if op=="dispose" then app.dispose();return "{}",-1 end
        app.begin()
        update(op,id,value,extra,detail,...)
        for _=1,16 do
            local root,_,title=app.snapshot()
            if not app.advance() then
                app.finish()
                retire(previous,root)
                local nextJob=nextTimer()
                local frame=pack(root,title)
                return frame,if nextJob then math.max(0,nextJob.at-now) else -1
            end
        end
        error("UI did not settle after 16 updates")
    end
    return function(...)
        local ok,result,delay=pcall(step,...)
        if not ok then app.rollback();error(result,0) end
        return result,delay
    end
end
return register,boot
