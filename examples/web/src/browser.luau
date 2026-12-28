--!strict
local web = require("web")
local palette = require("./palette")

return palette(function()
    local screen = web.viewport()
    return screen.width - screen.safeArea.left - screen.safeArea.right
end, function(hex: string)
    web.download("swatch.css", ":root { --pigment: " .. hex .. "; }\n")
end)
