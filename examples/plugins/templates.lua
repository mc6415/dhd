-- New file from a template, on `g n`: choose a file from ~/Templates, give
-- the copy a name, and it appears in the folder being shown.
--
-- Shows the two ways a command can ask the user something:
--   dhd.pick   { title, items, run = function(value, ctx) ... end }
--   dhd.prompt { title, default, run = function(text, ctx) ... end }
-- Each `run` is called once the user has answered, with the answer and a
-- fresh ctx. Escape leaves it uncalled. One question at a time: ask the next
-- from inside `run`, as here.

local folder = os.getenv("XDG_TEMPLATES_DIR") or ((os.getenv("HOME") or "") .. "/Templates")

local function exists(path)
    local file = io.open(path, "r")
    if file then
        file:close()
    end
    return file ~= nil
end

dhd.command {
    name = "new-from-template",
    title = "New file from a template",
    key = "g n",
    run = function()
        local entries = dhd.list(folder)
        local items = {}
        for _, entry in ipairs(entries or {}) do
            if not entry.is_dir then
                items[#items + 1] = { label = entry.name, value = entry.path }
            end
        end
        if #items == 0 then
            dhd.notify("No templates: put some files in " .. folder)
            return
        end

        dhd.pick {
            title = "New file from which template?",
            items = items,
            run = function(template)
                dhd.prompt {
                    title = "Name:",
                    default = template:match("[^/]+$"),
                    run = function(name, ctx)
                        if name == "" then
                            return
                        end
                        local target = ctx.cwd .. "/" .. name
                        if exists(target) then
                            dhd.error(name .. " is here already")
                            return
                        end
                        local out, problem = dhd.exec { "cp", "--", template, target }
                        if not out or out.code ~= 0 then
                            dhd.error("Could not copy: " .. (problem or out.stderr))
                            return
                        end
                        dhd.reveal(target)
                    end,
                }
            end,
        }
    end,
}
