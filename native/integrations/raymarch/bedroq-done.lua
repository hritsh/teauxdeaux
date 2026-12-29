--[[raymarch
name = "bedroq Done"
description = "Tick off a to-do task by name."
symbol = "checkmark.circle"
argument = "task"
output = "notify"
]]
local tdx = os.getenv("HOME") .. "/.local/bin/tdx"
local function run(...)
    local out, err = raymarch.exec({tdx, ...})
    if not out then error(err, 0) end
    return out ~= "" and out or "Done"
end
return run("done", raymarch.query)
