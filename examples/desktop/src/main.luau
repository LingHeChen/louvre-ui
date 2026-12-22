--!strict
local ui, state = require("ui"), require("state")
local window, menu, shortcut = require("window"), require("menu"), require("shortcut")
local dialog, clipboard, fs = require("dialog"), require("clipboard"), require("fs")
local path, store, env = require("path"), require("store"), require("env")
local timer, time, log = require("timer"), require("time"), require("log")

ui.theme({mode="light", background="#EFEDE5", text="#253F42", accent="#23595A",
    hover="#1A4A4C", pressed="#123C40", focus="#BD7941", muted="#5C7372", soft="#DFEAE5"})

local note = state.new("山里下过一场小雨。\n\n沿着石阶往上走，竹叶尖的水珠一颗颗落进茶园。\n到了山顶，云刚好散开。", "note")
local name = state.new("山间小记.txt", "filename")
local status = state.new("在本机编辑")
local modified = state.new(false, "modified")
local busy = state.new(false)
local preview = state.new(false)
local mod = if env.platform == "macos" then "⌘" else "Ctrl + "
local count = state.computed(function() return tostring(utf8.len(note:get()) or 0).." 字符" end)

-- The child may be closed from its own title bar at any time.
local function send()
    if not preview:get() then return end
    local ok = pcall(function()
        await(window.post("reader", {name=name:get(), text=note:get()}))
    end)
    if not ok then preview:set(false) end
end
local refresh = timer.debounce(80, send)
window.on("closed", function(id)
    if id == "reader" then preview:set(false) end
end)

local function action(work: ()->())
    return function()
        if busy:get() then return end
        async(function()
            busy:set(true)
            local ok, problem = pcall(work)
            busy:set(false)
            if not ok then
                log.error(problem)
                status:set("操作失败，原文仍保留")
                await(dialog.message("未能完成操作", {level="error", detail=tostring(problem)}))
            end
        end)
    end
end

local function replace(title: string, value: string, draft: boolean)
    assert(#value<=128*1024 and utf8.len(value) and not string.find(value,"\0",1,true),
        "请选择 128 KiB 以内的 UTF-8 纯文本。")
    if modified:get() and not await(dialog.confirm("替换尚未导出的内容？",
        {ok="替换", cancel="保留", detail="可以先将当前内容另存为文本文件。"})) then return end
    note:set(value)
    name:set(title)
    modified:set(draft)
    status:set(if draft then "已恢复本地草稿" else "已载入文件副本")
    refresh()
end

local open = action(function()
    local file = await(dialog.open({label="选择纯文本"}))
    if file then replace(path.basename(file), await(fs.read(file)), false) end
end)
local save = action(function()
    local file = await(dialog.save({name=name:get()}))
    if not file then return end
    local snapshot = note:get()
    await(fs.write(file, snapshot))
    name:set(path.basename(file))
    modified:set(note:get()~=snapshot)
    status:set("已导出  "..time.format(nil,"%H:%M"))
    refresh()
end)
local show = action(function()
    if table.find(await(window.list()), "reader") then
        await(window.focus("reader"))
    else
        await(window.open("src/reader.luau", {id="reader", width=520, height=560}))
    end
    preview:set(true)
    send()
end)
local extras: {menu.Item} = {
    {id="copy", label="复制全文"},
    {separator=true},
    {id="store", label="保留一份本地草稿"},
    {id="restore", label="恢复本地草稿"},
}
local function handleExtra(id: string?)
    if id=="copy" then
        await(clipboard.writeText(note:get()))
        status:set("已复制全文")
    elseif id=="store" then
        await(store.set("draft", {name=name:get(), text=note:get()}))
        status:set("草稿已存到本机")
    elseif id=="restore" then
        local draft = await(store.get("draft"))
        if draft then replace(draft.name, draft.text, true) else status:set("暂无本地草稿") end
    end
end
local more = action(function() handleExtra(await(menu.popup(extras))) end)
local function choose(id: string)
    if id=="open" then open()
    elseif id=="save" then save()
    elseif id=="preview" then show()
    else action(function() handleExtra(id) end)() end
end

if not env.isPreview then
    async(function()
        await(menu.bar({
            {label="文件",items={{id="open",label="打开文本…"},{id="save",label="另存为…"}}},
            {label="编辑",items=extras},
            {label="查看",items={{id="preview",label="阅读预览"}}},
        }, choose))
        await(menu.context(extras,choose))
        await(shortcut.register("mod+o", open))
        await(shortcut.register("mod+s", save))
        await(shortcut.register("mod+shift+p", show))
        preview:set(table.find(await(window.list()), "reader")~=nil)
        send()
    end)
end
local function button(id: string,label: string,fn: ()->(),primary: boolean?)
    return ui.Button{id=id, text=label, disabled=busy, onClick=fn,
        style={width=if primary then 106 else 76, height=36, border_radius=9, font_size=14,
            color=if primary then "#FFFFFF" else "$accent",
            background=if primary then "$accent" else "#F9F9F3",
            hover_background=if primary then "$hover" else "#DDE5DD"}}
end
local logo = ui.Div{style={width=40, height=40, border_radius=12, background="$accent"},
    ui.Canvas{label="纸笺", style={width=40,height=40},
        ui.Path{points={{10,8},{24,8},{30,14},{30,32},{10,32}}, fill="#FFFBEB"},
        ui.Path{points={{24,8},{24,14},{30,14}}, fill="#E7A363"},
        ui.Rect{x=14,y=18,width=12,height=2,radius=1,fill="#3A6E65"},
        ui.Rect{x=14,y=23,width=8,height=2,radius=1,fill="#3A6E65"},
    }}
return ui.app{
    title="纸笺 · Louvre UI",width=824,height=560,
    root=ui.Column{style={grow=true,background="$background",padding=26,gap=20},
        ui.Row{style={align_items="center",gap=10},
            logo, ui.Text{"纸笺",style={font_weight=700,font_size=22}}, ui.Spacer(),
            button("open","打开",open), button("save","另存为",save),
            button("more","更多",more), button("preview","阅读预览",show,true),
        },
        ui.Column{style={grow=true,gap=18,padding=30,border_radius=18,background="#FFFDF8",
            border_color="#E1DFD3",border_width=1},
            ui.Row{style={align_items="center",gap=10},
                ui.Div{style={width=8,height=8,border_radius=4,background=ui.binding(function()
                    return if modified:get() then "#CB7439" else "#4A8372" end)}},
                ui.Text{text=name,style={font_size=19,font_weight=650}},ui.Spacer(),
                ui.Text{text=count,style={font_size=13,color="$muted"}},
            },
            ui.Div{style={height=1,background="#EAE7DE"}},
            ui.TextArea{id="note",label="正文",model=note,autofocus=true,placeholder="开始写作…",
                onChange=function()
                    modified:set(true)
                    status:set("有未导出的更改")
                    refresh()
                end,
                style={grow=true,color="#374E4F",font_size=17,padding=0,border_width=0,background="#FFFDF8"}},
            ui.Row{style={align_items="center",gap=8},
                ui.Text{text=status,style={font_size=13,color="$muted"}},ui.Spacer(),
                ui.Text{text=ui.binding(function() return if preview:get() then "预览已同步" else "" end),
                    style={font_size=13,color="$accent"}},
            },
        },
        ui.Row{style={align_items="center"},
            ui.Text{mod.."O  打开      "..mod.."S  另存为",style={font_size=12,color="$muted"}},
            ui.Spacer(),ui.Text{"UTF-8     /     纯文本",style={font_size=12,color="$muted"}},
        },
    },
}
