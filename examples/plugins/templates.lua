-- New file from a template, on `g n`: choose a file from ~/Templates, give
-- the copy a name, and it appears in the folder being shown.
--
-- Shows how a command asks the user something and waits for the answer:
--   local value, ctx = dhd.pick("Title", items)
--   local text, ctx  = dhd.prompt("Title", "default")
-- Each gives back the answer and a fresh ctx, or nil when the user pressed
-- escape. (There is a second form that takes a function to call with the
-- answer instead of waiting: dhd.prompt { title, default, run = function(text,
-- ctx) ... end }, and the same for dhd.pick.)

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

        local template = dhd.pick("New file from which template?", items)
        if not template then
            return
        end
        local name, ctx = dhd.prompt("Name:", template:match("[^/]+$"))
        if not name or name == "" then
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
