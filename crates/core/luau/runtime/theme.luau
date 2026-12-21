--!strict
type Palette = {[string]: string}
type Props = {[string | number]: any}
type State = {get: (State)->Palette, set: (State, Palette)->()}
local light: Palette = {
    mode="light", background="#F4F6FA", surface="#FFFFFF", text="#192337", muted="#56657B",
    border="#DCE2EC", accent="#2456C8", hover="#1846AC", pressed="#133987",
    onAccent="#FFFFFF", soft="#E6EDFF", focus="#5078F6",
}
local dark: Palette = {
    mode="dark", background="#141820", surface="#202632", text="#F1F4FA", muted="#A9B7CD",
    border="#3C465A", accent="#446EE5", hover="#365BD5", pressed="#2C4AB2",
    onAccent="#FFFFFF", soft="#2D3C60", focus="#9DBAFF",
}
local function palette(value: string | Palette): Palette
    local mode = if type(value) == "string" then value else value.mode or "light"
    assert(mode == "light" or mode == "dark", "theme must use light or dark")
    local tokens = table.clone(if mode == "light" then light else dark)
    if type(value) == "table" then
        for key,color in pairs(value) do
            assert(tokens[key], "unknown theme token: "..key)
            assert(key=="mode" or color:match("^#%x%x%x%x%x%x$"), "expected #RRGGBB for "..key)
            tokens[key] = color
        end
    end
    return table.freeze(tokens)
end

return function(state: (Palette)->State)
    local theme = state(palette("light"))
    local function tokens(): Palette return theme:get() end
    local function set(value: string | Palette) theme:set(palette(value)) end
    local function style(node: Props): Props
        local t = tokens()
        local s: Props = {color=t.text, font_size=14, auto_width=true, focus_color=t.focus}
        local k = node.kind
        if k=="Button" or k=="Tab" then
            s.padding, s.border_radius, s.font_weight = 9, 8, 600
            if k=="Tab" and not node.checked then
                s.background, s.color, s.hover_background = t.surface, t.muted, t.soft
            else
                s.background, s.color, s.hover_background = t.accent, t.onAccent, t.hover
            end
            s.active_background = t.pressed
        elseif k=="Toggle" or k=="Checkbox" then
            s.padding, s.border_radius, s.hover_background = 6, 6, t.soft
        elseif k=="Input" then
            s.background, s.border_color, s.border_width = t.surface, t.border, 1
            s.height, s.padding, s.border_radius = if node.multiline then 180 else 40, 8, 8
        elseif k=="Slider" or k=="Progress" then
            s.height, s.color, s.border_color = 22, t.accent, t.border
        elseif k=="Table" or k=="VirtualList" then
            s.background, s.border_color, s.hover_background, s.active_background = t.surface,t.border,t.soft,t.accent
            s.height, s.font_size = 400, 13
        end
        for key, v in pairs((node.style or {}) :: Props) do
            if type(v)=="string" and string.sub(v,1,1)=="$" then
                local name = string.sub(v,2)
                s[key] = assert(t[name], "unknown theme token: "..name)
            else
                s[key] = v
            end
        end
        if node.disabled then s.opacity = (s.opacity or 1) * 0.55 end
        return s
    end
    return style, set, tokens
end
