-- Shows what git says of each entry beside its name: M for changed, A for
-- added, ? for not yet known to git, and so on. A folder gets the letter
-- of what is in it.
--
-- Shows the two things a plugin needs for marks of its own on the rows:
--   dhd.tag(name, { [path] = "M", ... })   a few letters beside these
--       entries, in place of all that was shown under this name before;
--       nil or {} takes them away
--   dhd.on("refresh", function(ctx) ... end)   be told when the folder in
--       front is read again: something was added to it or taken from it,
--       an operation finished, or `refresh` was asked for
-- A change inside a file does not have the folder read again. `refresh`
-- (`ctrl+r`, or `f5`) brings the letters up to date.

-- Git. A whole path, if it is not where DHD looks for programs.
local git = "git"

-- Which letter stands for a folder, of those of the things in it: the
-- first of these that any of them has.
local weightiest = { "U", "M", "A", "D", "R", "?" }

-- One letter for the two git gives: the first is what is staged, the
-- second what is not.
local function letter(staged, unstaged)
    if staged == "?" then
        return "?"
    elseif staged == "U" or unstaged == "U" or (staged == "A" and unstaged == "A")
        or (staged == "D" and unstaged == "D") then
        -- Both sides changed it, and it has yet to be settled.
        return "U"
    end
    local one = unstaged ~= " " and unstaged or staged
    -- A change of kind is a change, and a copy is something added.
    return one == "T" and "M" or one == "C" and "A" or one
end

local function show(ctx)
    local run = function(...)
        -- Only looked at: nothing of the repository is locked or written.
        local out = dhd.exec { git, "--no-optional-locks", cwd = ctx.cwd, timeout = 1.5, ... }
        return out and out.code == 0 and out.stdout or nil
    end
    -- Where the folder in front is in its repository: "" at the top of
    -- it, "src/" inside. Not in one, there is nothing to show.
    local prefix = run("rev-parse", "--show-prefix")
    if not prefix then
        dhd.tag("git", nil)
        return
    end
    prefix = prefix:gsub("%s+$", "")
    -- A line for each thing changed, ending in a nought: two letters, a
    -- space, and its path from the top of the repository.
    local status = run("status", "--porcelain=v1", "-z", "--untracked-files=normal", "--", ".")
    if not status then
        dhd.tag("git", nil)
        return
    end

    local found = {}
    local renamed = false
    for record in status:gmatch("([^\0]+)\0") do
        if renamed then
            -- After something renamed comes what it was called before.
            renamed = false
        elseif #record > 3 then
            local staged, unstaged, path = record:sub(1, 1), record:sub(2, 2), record:sub(4)
            renamed = (staged .. unstaged):match("[RC]") ~= nil
            if path:sub(1, #prefix) == prefix then
                -- What it is under, of the entries of this folder.
                local name = path:sub(#prefix + 1):match("^[^/]+")
                if name then
                    local key = ctx.cwd .. "/" .. name
                    found[key] = found[key] or {}
                    found[key][letter(staged, unstaged)] = true
                end
            end
            if path:sub(-1) == "/" and prefix:sub(1, #path) == path then
                -- A folder git says one thing of, all of it ("new/",
                -- not yet known), and the folder in front is it or is
                -- inside it: so that is said of everything here.
                for _, entry in ipairs(dhd.list(ctx.cwd) or {}) do
                    found[entry.path] = found[entry.path] or {}
                    found[entry.path][letter(staged, unstaged)] = true
                end
            end
        end
    end

    local tags = {}
    for path, letters in pairs(found) do
        for _, one in ipairs(weightiest) do
            if letters[one] then
                tags[path] = one
                break
            end
        end
    end
    dhd.tag("git", tags)
end

dhd.on("cd", show)
dhd.on("refresh", show)
