--[[raymarch
name = "Teaux Find"
description = "Search all tasks, ideas, notes and saved documents."
symbol = "magnifyingglass"
argument = "Search teauxdeaux"
output = "search"
]]
local tdx = os.getenv("HOME") .. "/.local/bin/tdx"
if raymarch.query == "" then return {} end
local out, err = raymarch.exec({tdx, "find", raymarch.query, "--json"})
if not out then error(err, 0) end
print(out)
