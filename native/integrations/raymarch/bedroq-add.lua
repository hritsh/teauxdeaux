--[[raymarch
name = "bedroq Add"
description = "Add one to-do task. Understands dates, times, #lists and !urgent."
symbol = "plus.circle"
argument = "call mum tomorrow 4pm #personal"
output = "notify"
]]
local tdx = os.getenv("HOME") .. "/.local/bin/tdx"
local function run(...)
    local out, err = raymarch.exec({tdx, ...})
    if not out then error(err, 0) end
    return out ~= "" and out or "Done"
end
return run("add", raymarch.query)
