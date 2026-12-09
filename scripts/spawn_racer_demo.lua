-- spawn_racer_demo.lua: one street racer cruising at 300 m, through the racers command.
-- Run: /luarun spawn_racer_demo   (end them with /racers clear)
local reply = devcmd("racers 1 cruise 300")
log("racers: " .. reply)
