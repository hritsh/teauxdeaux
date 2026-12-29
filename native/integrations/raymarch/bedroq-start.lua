--[[raymarch
name = "bedroq Start"
description = "Start the focus timer on a task."
symbol = "play.circle"
argument = "task"
output = "notify"
]]
local tdx = os.getenv("HOME") .. "/.local/bin/tdx"
local function run(...)
    local out, err = raymarch.exec({tdx, ...})
    if not out then error(err, 0) end
    return out ~= "" and out or "Done"
end
return run("start", raymarch.query)
