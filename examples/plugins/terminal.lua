-- Opens a terminal (a shell) in the folder being shown, on `g S`.
--
-- DHD has this built in, on `g s` (the `terminal` action, with `terminal`
-- under [general] in the config to name one). This is how a plugin does the
-- same, as the smallest useful example there is.
--
-- Tries $TERMINAL first, then xdg-terminal-exec, then the usual ones. Programs
-- a plugin starts begin in the folder the command was run from, so nothing
-- has to be passed to the terminal.

local terminals = { "xdg-terminal-exec", "kitty", "foot", "ghostty", "alacritty", "wezterm", "konsole" }
local preferred = os.getenv("TERMINAL")
if preferred and preferred ~= "" then
    table.insert(terminals, 1, preferred)
end

dhd.command {
    name = "terminal-here",
    title = "Open a terminal here",
    key = "g S",
    run = function()
        for _, terminal in ipairs(terminals) do
            if dhd.spawn { terminal } then
                return
            end
        end
        dhd.error("No terminal found; set $TERMINAL")
    end,
}
