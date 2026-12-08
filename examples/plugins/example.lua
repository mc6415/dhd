-- An example DHD plugin. Copy it to ~/.config/dhd/plugins/ to try it; DHD
-- loads every *.lua file (and every folder with an init.lua) in there, and
-- loads them again whenever one is saved.
--
-- The API is small and will change while DHD settles:
--
--   dhd.command { name, title, key, run = function(ctx) ... end }
--       ctx.cwd, ctx.hovered (may be nil), ctx.selected (a list), ctx.show_hidden
--   dhd.previewer { name, extensions, names, preview = function(file) ... end }
--       file.path, file.name, file.size
--       return a string, { text = ..., syntax = "json" }, { image = path },
--       { message = ... }, or nil to leave the file to the built-in preview
--
--   dhd.notify(text)   dhd.error(text)        show a message in the status bar
--   dhd.cd(path)       dhd.reveal(path)       go to a folder / to an entry
--   dhd.open(path)                            open with the default application
--   dhd.run("refresh")                        run a built-in action by name
--   dhd.clipboard(text)                       put text on the clipboard
--   dhd.list(path)                            what is in a folder: a list of
--       { name, path, is_dir, size }, or nil and a message
--   local text, ctx = dhd.prompt("Title", "default")
--   local value, ctx = dhd.pick("Title", items)
--       ask for a line of text, or for one of a list, and wait for the
--       answer; nil if the user pressed escape. An item is a string or
--       { label, detail, value }. Only inside a command. templates.lua
--       beside this file uses both; terminal.lua is the smallest useful
--       plugin there is.
--   dhd.prompt { title, default, run = function(text, ctx) ... end }
--   dhd.pick { title, items, run = function(value, ctx) ... end }
--       the same without waiting: `run` is called with the answer, and not
--       at all on escape
--   dhd.mark { path, ... }                    mark these entries of the folder
--       being shown and no others; {} clears the marks
--   dhd.on("cd", function(ctx) ... end)       be told when the folder in front
--       changes; see git-branch.lua. Also "hover" (the cursor is on another
--       entry), "open" (a file was opened: ctx.opened, ctx.with) and "done"
--       (a file operation finished: ctx.message, ctx.failed)
--   dhd.segment(name, text)                   text in the status bar; nil removes
--   dhd.place { name, path, group }           a folder in the sidebar ("~" is
--       home): with your places, or under a heading of its own with `group`
--   dhd.exec { "prog", "arg", cwd = ..., timeout = 5 }
--       waits; returns { code, stdout, stderr }, or nil and a message
--   dhd.spawn { "prog", "arg" }               starts it and does not wait
--
-- Commands show up in the command palette and can be bound in config.toml:
--   [keymap.bind]
--   "c n" = "copy-name"
-- A key a plugin asks for is given only if nothing else has it.

-- Copies the name of the entry under the cursor to the clipboard. (Its whole
-- path is built in, on `c p`.)
dhd.command {
    name = "copy-name",
    title = "Copy name to clipboard",
    key = "c n",
    run = function(ctx)
        if not ctx.hovered then
            return
        end
        local name = ctx.hovered:match("([^/]+)/*$") or ctx.hovered
        dhd.clipboard(name)
        dhd.notify("Copied " .. name)
    end,
}

-- Shows the tables of an SQLite database in the preview pane (needs sqlite3).
dhd.previewer {
    name = "sqlite-schema",
    extensions = { "sqlite", "sqlite3", "db" },
    preview = function(file)
        local out, problem = dhd.exec { "sqlite3", "-readonly", file.path, ".schema" }
        if not out then
            return { message = "Install sqlite3 to preview databases (" .. problem .. ")" }
        end
        if out.code ~= 0 then
            -- Not a database after all: leave it to the built-in preview.
            return nil
        end
        if out.stdout == "" then
            return { message = "An empty database" }
        end
        return { text = out.stdout, syntax = "sql" }
    end,
}
