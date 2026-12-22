--!strict
local c = {} :: any
function c.map(input:{any},fn:(any,number)->any)
    local result=table.create(#input)
    for i,value in ipairs(input) do result[i]=fn(value,i) end
    return result
end
function c.filter(input:{any},test:(any,number)->boolean)
    local result={}
    for i,value in ipairs(input) do if test(value,i) then table.insert(result,value) end end
    return result
end
function c.groupBy(input:{any},key:(any)->any)
    local groups: any={}
    for _,value in ipairs(input) do
        local k=key(value)
        local group=groups[k]
        if group==nil then group={};groups[k]=group end
        table.insert(group,value)
    end
    return groups
end
function c.reduce(input:{any},fn:(any,any,number)->any,init:any)
    local result=init
    for i,value in ipairs(input) do result=fn(result,value,i) end
    return result
end
function c.unique(input:{any},key:((any)->any)?)
    local seen={}
    return c.filter(input,function(v:any)
        local k=if key then key(v) else v
        if seen[k] then return false end
        seen[k]=true
        return true
    end)
end
function c.sortBy(input:{any},key:(any)->any)
    local result=table.clone(input)
    table.sort(result,function(a,b) return key(a)<key(b) end)
    return result
end
return table.freeze(c)
