--!strict
local state=require("@sdk/state")
local locale=state.new(require("@sdk/env").locale)
local messages=state.new({} :: {[string]:{[string]:string}})
local fallback="en"
local function normalized(s:string):string return (s:gsub("_","-"):lower()) end
local i18n={} :: any
function i18n.add(name:string,values:{[string]:string})
    local catalog=table.clone(messages:get())
    local lang=normalized(name)
    local copy=table.clone(catalog[lang] or {})
    for k,v in pairs(values) do copy[k]=v end
    catalog[lang]=copy
    messages:set(catalog)
end
function i18n.setLocale(name:string) locale:set(name) end
function i18n.locale():string return locale:get() end
function i18n.setFallback(name:string) fallback=normalized(name);messages:set(table.clone(messages:get())) end
function i18n.t(key:string,args:{[string]:any}?):string
    local lang=normalized(locale:get())
    local catalog=messages:get()
    local text: string?=nil
    for _,code in ipairs({lang,lang:match("^[^-]+") or lang,fallback}) do
        local row=catalog[code]
        if row and row[key] then text=row[key];break end
    end
    return ((text or key):gsub("{([%w_]+)}",function(field)
        if args and args[field]~=nil then return tostring(args[field]) end
        return "{"..field.."}"
    end))
end
return table.freeze(i18n)
