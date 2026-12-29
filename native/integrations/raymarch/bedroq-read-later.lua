--[[raymarch
name = "bedroq Read Later"
description = "Save the copied ChatGPT answer or Markdown to read later."
symbol = "book"
output = "notify"
]]
local tdx = os.getenv("HOME") .. "/.local/bin/tdx"
local function run(...)
    local out, err = raymarch.exec({tdx, ...})
    if not out then error(err, 0) end
    return out ~= "" and out or "Done"
end
return run("import", "clip")
