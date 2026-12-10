# Plugins

What a plugin is, where plugins go, how to write your first, and what a plugin can and cannot
do. Every function is listed in the [Plugin API](Plugin-API.md), and there are worked examples
in [Plugin examples](Plugin-examples.md).

## What a plugin is

A plugin is a Lua 5.4 file. It can:

- add **commands**, which you run from a key or from the command palette (`:`);
- add **previewers**, which decide what the preview pane shows for some kinds of file;
- be **told when things happen**: the folder changed or was read again, the cursor moved, a
  file was opened, an operation finished;
- put **text in the status bar**, **letters beside entries** and **folders in the sidebar**;
- **run programs**, waited for or left running with what they print on show.

A plugin never draws anything itself. It asks DHD for things ("show this message", "go to
this folder") and DHD does them.

## Where they go

```
~/.config/dhd/plugins/
├── hello.lua            a plugin in one file
└── git/
    ├── init.lua         a plugin in a folder: init.lua is what loads
    └── status.lua       its own files, for require
```

- Every `*.lua` file in the folder is a plugin, and so is every folder with an `init.lua`.
- Names beginning with a dot are passed over.
- They load in the order of their names.
- A plugin is called by its file or folder name without `.lua`: `git.lua` and `git/init.lua`
  are both the plugin `git`. That name is what error messages say.

The folder is the `plugins` folder beside the config file. If you start DHD with
`--config somewhere/config.toml`, plugins are read from `somewhere/plugins/`.

A plugin can `require` its own files and other plugins':

```lua
local words = require("git.status")   -- plugins/git/status.lua
```

## Your first plugin

Save this as `~/.config/dhd/plugins/hello.lua`:

```lua
dhd.command {
    name = "hello",
    title = "Say where I am",
    key = "g y",
    run = function(ctx)
        dhd.notify("You are in " .. ctx.cwd)
    end,
}
```

There is nothing to restart. Within a second the status bar says "Plugins reloaded". Then:

1. Press `:` for the command palette and type "say". Your command is in the list, with its
   key beside it.
2. Press `g y`. The status bar says where you are.

If no key is shown beside it, `g y` was taken already: see
[Commands and keys](#commands-and-keys) below. The palette always works.

Now make it do something with the file under the cursor:

```lua
dhd.command {
    name = "hello",
    title = "Copy the name under the cursor",
    key = "g y",
    run = function(ctx)
        if not ctx.hovered then
            dhd.error("Nothing is under the cursor")
            return
        end
        local name = ctx.hovered:match("([^/]+)/*$")
        dhd.clipboard(name)
        dhd.notify("Copied " .. name)
    end,
}
```

Save it and press `g y` again. `ctx` is what the command is told about the window: the folder
being shown, the entry under the cursor, what is marked. The [Plugin API](Plugin-API.md#ctx)
has the whole of it.

## Loading and reloading

DHD looks at the plugins folder about once a second. When a plugin is added, removed or
saved, **all** the plugins are loaded again from scratch. Then:

- the status bar says "Plugins reloaded", or the first thing that went wrong;
- the sidebar places, status-bar text and letters beside entries the old plugins put up are
  taken down, programs they left running are stopped, and the new ones are told where they
  are (a `cd` event);
- a question an old plugin was waiting on is put away.

Only the plugin files themselves are watched: `name.lua` and `name/init.lua`. After changing
another file inside a plugin's folder, save its `init.lua` too.

Without any plugins, Lua is not started at all.

## Commands and keys

```lua
dhd.command {
    name = "git-status",          -- how it is bound in the config
    title = "Show git status",    -- what the command palette shows
    key = "g y",                  -- the key it would like
    menu = true,                  -- also in the right-click menu (or { "md", "txt" })
    run = function(ctx) … end,
}
```

A name is lower-case letters, digits, `-` and `_`, starting with a letter. It may not be the
name of a built-in action (`refresh`, `quit`, …), nor one another plugin has taken.

**The key is a wish.** A plugin gets the key it asks for only when it gets in nobody's way:
the key is not bound already, you have not unbound it, and it is neither the start of another
binding nor a longer form of one. A plugin that asks for `j` or for `g` does not get it. Of
two plugins that ask for the same key, the first to load gets it.

You have the last word. Bind a command by name in the config, like an action:

```toml
[keymap.bind]
"ctrl+g" = "git-status"
```

Keys are written as in the rest of the config: `"g x"`, `"ctrl+f7"`. See [Keys](Keys.md).

Commands, previewers, event handlers and sidebar places are set up **while the plugin loads**,
at the top level of the file. Calling `dhd.command` from inside a running command is an error.

## Asking questions

A command can ask for a line of text or for one of a list, and simply wait for the answer:

```lua
run = function()
    local name = dhd.prompt("Name:", "untitled")
    if not name then
        return            -- escape was pressed
    end
    local kind = dhd.pick("Kind:", { "note", "script" })
    if not kind then
        return
    end
    dhd.notify(name .. " is a " .. kind)
end
```

- `dhd.prompt` asks in the status bar; `dhd.pick` brings up a list you can type to narrow.
- Both give back `nil` when the question is put away with `esc`.
- Both also give back a fresh `ctx` as a second value, since you may have moved while the
  question stood: `local name, ctx = dhd.prompt("Name:")`.
- Only commands may ask. An event handler or a previewer that asks gets an error.
- One question at a time. A command that asks twice without waiting is answered for the
  second.

There is a second form that does not wait and takes a function to call with the answer. See
the [Plugin API](Plugin-API.md#dhdprompt).

## Events

```lua
dhd.on("cd", function(ctx)
    dhd.segment("where", ctx.cwd)
end)
```

| Event | When | Extra in `ctx` |
| --- | --- | --- |
| `cd` | the folder in front changed: you went somewhere, or turned to another tab or pane | |
| `hover` | the cursor came to rest on another entry | |
| `open` | a file was opened | `ctx.opened`, and `ctx.with` when an application was chosen for it |
| `done` | a file operation finished | `ctx.message`, `ctx.failed` |
| `refresh` | the folder in front was read again: something was added to it or taken from it, an operation finished, what is shown of it changed (hidden files, a filter), or you asked for `refresh` | |

Handlers run in the background, so a slow one delays its own result and nothing else. Three
things follow from that:

- `hover` is told one at a time. Hold `j` down and the handler is called for where the cursor
  is when the last call comes back, not for every row passed.
- `refresh` is told one at a time too. A folder that something is writing to is read again
  and again; a handler slower than that is called once more when it is done, not once for
  every time.
- If you have moved on by the time a `cd`, `hover` or `refresh` handler finishes, what it
  asked for is thrown away. A branch name worked out for the last folder never lands on this
  one.

## Letters beside entries

```lua
dhd.tag("git", { ["/home/me/project/main.rs"] = "M" })   -- show them
dhd.tag("git", nil)                                      -- take them away
```

A few letters beside an entry's name, in the theme's `.files .row .tag` colour: git's `M`
beside a changed file, say. Each call replaces all that was shown under that name, so a
handler for `cd` (and for `refresh`, where they can go out of date) says what there is to say
of the folder in front and nothing else needs clearing up. See
[`dhd.tag`](Plugin-API.md#dhdtag), and `git-status.lua` among the
[examples](Plugin-examples.md#git-statuslua).

## Status-bar text

```lua
dhd.segment("git", "branch main")   -- show it
dhd.segment("git", nil)             -- take it away
```

Each plugin's text sits on the right of the status bar, before the item count, under a name
of your choosing. Setting the same name again replaces the text. Several are shown in the
order of their names.

## Sidebar places

```lua
dhd.place { name = "Work", path = "~/work" }
dhd.place { name = "Build", path = "/srv/build", group = "Work" }
```

Without a `group` the folder joins your own places at the top of the sidebar. With one it goes
under a heading of that name. The path must be whole: from `/` or `~`. A folder that is in the
list already is not added twice.

## Previewers

```lua
dhd.previewer {
    name = "sqlite-schema",
    extensions = { "sqlite", "db" },
    preview = function(file)
        local out = dhd.exec { "sqlite3", "-readonly", file.path, ".schema" }
        if not out or out.code ~= 0 then
            return nil                       -- leave it to the built-in preview
        end
        return { text = out.stdout, syntax = "sql" }
    end,
}
```

A previewer says which files it is for, by ending or by whole name, and gives back text, a
picture, a note, or `nil` to decline. The first previewer registered for a file wins. Folders
are never handed to a previewer.

## Programs that take a while

A command has ten seconds. For a program that takes longer, or one worth reading as it runs,
a command starts a **job** and ends: the program runs on, listed with the file operations
that are running, and the plugin is handed each line it prints.

```lua
dhd.command {
    name = "make",
    title = "Build this folder",
    key = "g k",
    run = function()
        dhd.job { "make", title = "Building", show = true }
    end,
}
```

`show = true` puts what it prints on show as it comes, in a panel over the window: `esc` puts
the panel away and leaves the program running, `ctrl+c` stops it. With a `line` function the
plugin decides what of each line is shown, which is how a program that prints JSON is turned
into something to read; [`dhd.json.decode`](Plugin-API.md#dhdjsondecode) reads it. The
output can be given keys of its own. `claude.lua` among the
[examples](Plugin-examples.md#claudelua) does all of this.
[`dhd.job`](Plugin-API.md#dhdjob) has the whole of it.

## When something goes wrong

Nothing a plugin does can take DHD down with it.

- **A plugin that fails to load** is named in the status bar with the file and line:
  `plugin git: git/init.lua:12: attempt to index a nil value`. The other plugins still load.
  What the plugin set up before the line that failed stays set up.
- **A command that fails** says so the same way. Nothing it asked for before failing is done.
- **An event handler that fails** is reported, and the other handlers still run.
- **A previewer that fails** shows its message in the preview pane.

Only one message fits in the status bar. With several broken plugins, fix the first and the
next is shown.

## What a plugin can and cannot do

**Plugins are not sandboxed.** A plugin runs as you, with Lua's standard library: `io`, `os`,
`string`, `table`, `math`, `utf8`, `coroutine` and `require`. It can read, write and delete
your files and start any program. Read a plugin before you install it, as you would a shell
script.

What is held back:

- Lua's `debug` library is not there, and plugins cannot load compiled (C) modules.
- A plugin cannot reach DHD's window. Everything goes through the `dhd` table.
- All plugins share one Lua. A global one plugin sets is seen by the rest, so keep to `local`.

**Time limits.** Lua that runs too long is stopped with "took too long and was stopped":

| What | Limit |
| --- | --- |
| loading one plugin | 2 seconds |
| a command, up to its end or its next question | 10 seconds |
| all the handlers of one event, between them | 2 seconds |
| one preview | 3 seconds |
| a program run with `dhd.exec` | 5 seconds unless you say otherwise, and never more than the plugin has left |
| a program left running with `dhd.job` | none. Each line it prints, and its end, gives the plugin 2 seconds |

The clock is looked at as Lua runs. Time spent inside one call into a library, reading a huge
file with `io.read` for instance, is not noticed until that call returns.

**Order of things.** What a command asks for (`dhd.cd`, `dhd.notify`, …) is collected and done
when the command ends or stops to ask a question, in the order it asked. So this does not
list the folder you asked to go to; it lists the one you were in:

```lua
dhd.cd("/tmp")
local entries = dhd.list(".")   -- still the folder the command was run in
```

Of several messages in one run, the last is the one left showing.

## See also

- [Plugin API](Plugin-API.md): every function, with examples.
- [Plugin examples](Plugin-examples.md): the six that come with DHD, and some recipes.
- [Keys](Keys.md) and [Configuration](Configuration.md): binding commands.
