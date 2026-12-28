--[[raymarch
name = "Teaux Open"
description = "Open the teauxdeaux to-do list, on one task if named."
symbol = "checklist"
argument = "task, or leave empty"
output = "silent"
]]
local tdx = os.getenv("HOME") .. "/.local/bin/tdx"
local function run(...)
    local out, err = raymarch.exec({tdx, ...})
    if not out then error(err, 0) end
    return out ~= "" and out or "Done"
end
if raymarch.query == "" then run("go") else run("go", raymarch.query) end
