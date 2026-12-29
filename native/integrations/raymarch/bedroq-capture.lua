--[[raymarch
name = "bedroq Capture"
description = "Dump several to-dos, ideas or notes at once and have them split."
symbol = "text.badge.plus"
argument = "say everything"
output = "notify"
]]
local tdx = os.getenv("HOME") .. "/.local/bin/tdx"
local function run(...)
    local out, err = raymarch.exec({tdx, ...})
    if not out then error(err, 0) end
    return out ~= "" and out or "Done"
end
return run("capture", "--source", "raymarch", raymarch.query)
