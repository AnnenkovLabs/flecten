-- Runs inside Hyprland and only reads: what every shortcut of a Lua configuration does, one line each, "number<tab>text".
-- Hyprland itself tells only the number. The command is in the upvalues of the function behind it.
local out = io.open(os.getenv("XDG_RUNTIME_DIR") .. "/flamewake-shortcuts", "w")
for number, f in pairs(debug.getregistry()) do
  if math.type(number) == "integer" and type(f) == "function" then
    local parts, info = {}, debug.getinfo(f, "S")
    local file = info.what ~= "C" and info.source:sub(1, 1) == "@" and io.open(info.source:sub(2))
    if file then
      local n = 0
      for line in file:lines() do
        n = n + 1
        if n >= info.linedefined and n <= info.lastlinedefined then parts[#parts + 1] = line end
      end
      file:close()
    end
    for i = 1, 20 do
      local name, value = debug.getupvalue(f, i)
      if not name then break end
      if type(value) == "string" or type(value) == "number" then
        parts[#parts + 1] = (name == "" and "" or name .. "=") .. value
      end
    end
    out:write(number, "\t", (table.concat(parts, " "):gsub("%s+", " ")), "\n")
  end
end
out:close()
