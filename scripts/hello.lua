-- hello.lua: prints where the player stands. Run: /luarun hello
local x, y, z = ped_coords(player())
if x then
  log(string.format("hello from Lua: you are at %.1f, %.1f, %.1f", x, y, z))
else
  log("hello from Lua: no player yet")
end
