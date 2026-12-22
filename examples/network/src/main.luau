--!strict
local ui = require("ui")
local http = require("http")
local env = require("env")
local state = require("state")
local task = require("task")

local url = assert(env.get("API_URL"))
local status = state.new("点击刷新，获取 GitHub 仓库信息")
local detail = state.new("LingHeChen / louvre-ui")
local loading = state.new(false)
local current: task.Task<nil>? = nil

local function refresh()
    local pending = current
    if pending and task.cancel(pending) then
        loading:set(false)
        status:set("已取消请求")
        return
    end
    current = async(function()
        loading:set(true)
        status:set("正在连接…")
        local ok, message = pcall(function()
            local res = await(http.get(url, {timeout=10000, headers={Accept="application/json"}}))
            assert(res.ok, "HTTP " .. tostring(res.status))
            local repo = res.json()
            detail:set(repo.full_name)
            status:set(string.format("%d 颗星    ·    %d 次派生    ·    主分支 %s",
                repo.stargazers_count, repo.forks_count, repo.default_branch))
        end)
        if not ok then status:set("请求失败  " .. tostring(message)) end
        loading:set(false)
    end)
end

return ui.app {
    title="仓库动态 · Louvre UI", width=560, height=270,
    root=ui.Column {style={grow=true,padding=30,gap=16,background="#F3F5F7"},
        ui.Row {style={align_items="center",gap=9},
            ui.Div {style={width=8,height=8,border_radius=4,background="#248973"}},
            ui.Text {"GITHUB   /   仓库动态",style={font_size=12,color="#52616B",font_weight=600}},
            ui.Spacer(),
            ui.Button {id="refresh",shortcut="mod+r",onClick=refresh,
                text=ui.binding(function() return if loading:get() then "取消" else "刷新" end),
                style={background="#17685A",width=86,height=34,border_radius=8}},
        },
        ui.Column {style={grow=true,gap=12,padding=24,background="#FFFFFF",border_radius=16},
            ui.Text {text=detail,style={color="#18302E",font_size=24,font_weight=700}},
            ui.Text {text=status,style={color="#52616B",font_size=14}},
        },
    },
}
