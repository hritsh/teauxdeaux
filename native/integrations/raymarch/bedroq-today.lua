--[[raymarch
name = "bedroq Today"
description = "Show the to-do list for today."
symbol = "calendar"
output = "show"
]]
local tdx = os.getenv("HOME") .. "/.local/bin/tdx"
local function run(...)
    local out, err = raymarch.exec({tdx, ...})
    if not out then error(err, 0) end
    return out ~= "" and out or "Done"
end
return run("list")
