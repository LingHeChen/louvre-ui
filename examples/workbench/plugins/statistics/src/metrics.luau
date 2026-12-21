--!strict
local function measure(text: string): (number, number)
    local compact = text:gsub("%s+", "")
    local chars = utf8.len(compact) or 0
    local paragraphs, previous = 0, false
    for line in (text .. "\n"):gmatch("([^\n]*)\n") do
        local hasText = line:find("%S") ~= nil
        if hasText and not previous then paragraphs += 1 end
        previous = hasText
    end
    return chars, paragraphs
end
return measure
