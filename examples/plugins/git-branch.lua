-- Shows the git branch of the folder in front in the status bar.
--
-- Shows the two things a plugin can do without being asked:
--   dhd.on("cd", function(ctx) ... end)   be told when the folder in front
--       changes, by going somewhere or by turning to another tab or pane
--   dhd.segment(name, text)               put text in the status bar under a
--       name of your choosing; nil or "" takes it away again
-- Handlers run in the background, so a slow one delays its own text and
-- nothing else. They get two seconds between them.

dhd.on("cd", function()
    -- Programs start in the folder in front.
    local out = dhd.exec { "git", "branch", "--show-current", timeout = 1 }
    local branch = ""
    if out and out.code == 0 then
        branch = out.stdout:gsub("%s+$", "")
    end
    dhd.segment("git", branch ~= "" and ("branch " .. branch) or nil)
end)
