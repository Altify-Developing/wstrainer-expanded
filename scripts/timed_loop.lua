-- @hotreload  (edit and save this file while it runs: it restarts with the new code)
-- timed_loop.lua: logs your position every 2 s, ten times. Run: /luarun timed_loop, /luastop ends it.
for i = 1, 10 do
  local x, y, z = ped_coords(player())
  log(string.format("tick %d: %.1f %.1f %.1f", i, x or 0, y or 0, z or 0))
  wait(2000)
end
log("timed loop done")
