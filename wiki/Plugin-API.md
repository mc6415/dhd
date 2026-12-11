# Plugin API

Everything in the global `dhd` table that plugins see: each function, what it takes, what it
gives back, and a short example. For an introduction, start with [Plugins](Plugins.md).

The API is small and may still change while DHD settles.

## At a glance

| | |
| --- | --- |
| **Set up, while the plugin loads** | [`dhd.command`](#dhdcommand), [`dhd.previewer`](#dhdpreviewer), [`dhd.on`](#dhdon), [`dhd.place`](#dhdplace) |
| **Ask DHD to do something** | [`dhd.notify`](#dhdnotify-dhderror), [`dhd.error`](#dhdnotify-dhderror), [`dhd.cd`](#dhdcd), [`dhd.reveal`](#dhdreveal), [`dhd.open`](#dhdopen), [`dhd.run`](#dhdrun), [`dhd.clipboard`](#dhdclipboard), [`dhd.mark`](#dhdmark), [`dhd.segment`](#dhdsegment), [`dhd.tag`](#dhdtag) |
| **Ask the user** | [`dhd.prompt`](#dhdprompt), [`dhd.pick`](#dhdpick) |
| **Look and run** | [`dhd.list`](#dhdlist), [`dhd.exec`](#dhdexec), [`dhd.spawn`](#dhdspawn), [`dhd.json.decode`](#dhdjsondecode) |
| **Leave a program running** | [`dhd.job`](#dhdjob), [`dhd.stop`](#dhdstop), [`dhd.show`](#dhdshow), [`dhd.output`](#dhdoutput), [`dhd.keys`](#dhdkeys) |
| **Values** | [`dhd.version`](#values), [`dhd.plugin_dir`](#values) |

Lua's own standard library is there too, bar `debug`: see
[what a plugin can and cannot do](Plugins.md#what-a-plugin-can-and-cannot-do).

## Paths

- A path is a Lua string. Odd bytes in a file name survive the trip both ways.
- A relative path is taken from the folder the plugin was called in: `ctx.cwd` for a command
  or an event handler, the file's own folder for a previewer. `dhd.cd("sub")` goes to a
  folder inside the one being shown.
- Only `dhd.place` understands `~`. Elsewhere use `os.getenv("HOME")`.

## ctx

The table a command's `run` and an event's handler are given. It says where the keyboard is.

| Field | What it is |
| --- | --- |
| `ctx.cwd` | the folder being shown |
| `ctx.hovered` | the entry under the cursor, as a whole path. `nil` in an empty folder |
| `ctx.selected` | a list of whole paths: the marked entries, or the hovered one when nothing is marked |
| `ctx.show_hidden` | whether hidden files are being shown |

Events add fields of their own; see [`dhd.on`](#dhdon).

```lua
run = function(ctx)
    dhd.notify(#ctx.selected .. " selected in " .. ctx.cwd)
end
```

## Values

| Value | What it is |
| --- | --- |
| `dhd.version` | DHD's version, as text: `"0.1.0"` |
| `dhd.plugin_dir` | the folder the plugins are in |

```lua
local settings = dhd.plugin_dir .. "/git/settings.txt"
```

---

## Set up

These four may only be called while the plugin loads, at the top level of its file. Called
later, from inside a command for instance, they raise
`… can only be used while the plugin loads`.

### dhd.command

```lua
dhd.command { name = …, title = …, key = …, menu = …, run = function(ctx) … end }
```

Adds a command, run from a key, from the command palette or, if it asks, from the right-click
menu.

| Field | | |
| --- | --- | --- |
| `name` | needed | What the command is bound by in the config. Lower-case letters, digits, `-` and `_`, starting with a letter. Not the name of a built-in action, and not one another plugin has taken |
| `run` | needed | The function to call, with [`ctx`](#ctx) |
| `title` | | What the command palette shows. Left out, the name |
| `key` | | The key the command would like: `"g x"`, `"ctrl+f7"`. Given only if nothing else has it; see [Commands and keys](Plugins.md#commands-and-keys) |
| `menu` | | `true` puts the command in the right-click menu of every file and folder. A list of endings, `{ "md", "tar.zst" }`, puts it in the menu of files whose names end so (case ignored, the dot optional). Left out or `false`, it is not in menus |

```lua
dhd.command {
    name = "copy-folder",
    title = "Copy this folder's path",
    key = "c f",
    run = function(ctx)
        dhd.clipboard(ctx.cwd)
        dhd.notify("Copied " .. ctx.cwd)
    end,
}
```

A command in the menu sits in a group of its own above "Properties", under its `title`, with
its key beside it. With several things marked, it is offered only if it is for every one of
them, and `ctx.selected` has them all. It is not offered in the trash, on the empty part of a
list, or while files are being chosen for another program.

```lua
dhd.command {
    name = "word-count",
    title = "Count the words",
    menu = { "md", "txt" },
    run = function(ctx)
        local counted = dhd.exec { "wc", "-w", ctx.hovered }
        if counted and counted.code == 0 then
            dhd.notify(counted.stdout:match("%d+") .. " words")
        end
    end,
}
```

A command may run for ten seconds. It runs as a coroutine, which is how
[`dhd.prompt`](#dhdprompt) and [`dhd.pick`](#dhdpick) can wait in the middle of it.

### dhd.previewer

```lua
dhd.previewer { name = …, extensions = { … }, names = { … }, preview = function(file) … end }
```

Adds a previewer: what the preview pane shows for some files.

| Field | | |
| --- | --- | --- |
| `name` | needed | As for a command's name. No two previewers may share one |
| `preview` | needed | The function to call, with `file` |
| `extensions` | one of the two | Endings, with or without the dot, in any case: `{ "md", "tar.zst" }` |
| `names` | one of the two | Whole file names, matched exactly: `{ "Makefile" }` |

`file` has:

| Field | What it is |
| --- | --- |
| `file.path` | the whole path |
| `file.name` | the name alone |
| `file.size` | the size in bytes. Missing if the file could not be looked at |

What `preview` gives back decides what is shown:

| Returned | Shown |
| --- | --- |
| a string | that text |
| `{ text = …, syntax = "json" }` | that text, coloured as the kind of file `syntax` names by its ending (`json`, `md`, `sql`). `syntax` may be left out |
| `{ image = path }` | that picture file. A relative path is taken from the file's folder |
| `{ message = … }` | a plain note, the way "Binary file" is shown |
| `nil` | the built-in preview: the previewer declines |

Anything else is an error, shown in the preview pane.

```lua
dhd.previewer {
    name = "word-count",
    extensions = { "txt" },
    preview = function(file)
        local out = dhd.exec { "wc", "-w", file.path }
        if not out or out.code ~= 0 then
            return nil
        end
        return { message = out.stdout:match("%d+") .. " words" }
    end,
}
```

The first previewer registered for a file wins. A previewer has three seconds, is never given
a folder, and may not ask questions. Anything it asks DHD to do (`dhd.notify` and the rest) is
dropped.

### dhd.on

```lua
dhd.on(event, function(ctx) … end)
```

Calls the function whenever the event happens. There are five events:

| Event | When | Added to `ctx` |
| --- | --- | --- |
| `"cd"` | the folder in front changed: by going somewhere, or by turning to another tab or pane | |
| `"hover"` | the cursor came to rest on another entry | |
| `"open"` | a file was opened | `ctx.opened`: the file. `ctx.with`: the application's name, when one was chosen with "open with"; otherwise `nil` |
| `"done"` | a file operation finished | `ctx.message`: what the status bar says of it. `ctx.failed`: `true` if anything went wrong |
| `"refresh"` | the folder in front was read again: something was added to it or taken from it, a file operation finished, what is shown of it changed (hidden files, a filter), or `refresh` was asked for | |

Any other name is an error that lists the five.

```lua
dhd.on("done", function(ctx)
    if ctx.failed then
        dhd.spawn { "notify-send", "DHD", ctx.message }
    end
end)
```

Handlers are called in the order they were registered, and one that fails does not stop the
rest. All the handlers of one event have two seconds between them. A handler may not ask
questions. For how `cd`, `hover` and `refresh` results are dropped when you have moved on, see
[Events](Plugins.md#events).

### dhd.place

```lua
dhd.place { path = …, name = …, group = … }
```

Adds a folder to the sidebar.

| Field | | |
| --- | --- | --- |
| `path` | needed | A whole path, from `/` or `~` |
| `name` | | What it is listed as. Left out, the folder's own name |
| `group` | | A heading to list it under. Left out, it joins your own places |

```lua
dhd.place { path = "~/Projects" }
dhd.place { name = "Build", path = "/srv/build", group = "Work" }
dhd.place { name = "Logs", path = "/var/log", group = "Work" }
```

A path that has been added already is not added again.

---

## Ask DHD to do something

These ten give nothing back. What they ask for is done **when the command ends or stops to
ask a question**, in the order asked; see
[Order of things](Plugins.md#what-a-plugin-can-and-cannot-do). They work from commands,
event handlers and the functions of a [job](#dhdjob).

### dhd.notify, dhd.error

```lua
dhd.notify(text)
dhd.error(text)
```

Shows a message in the status bar; `dhd.error` shows it as an error. Anything can be passed
and is turned into text as `tostring` would. Of several in one run, the last is left showing.

```lua
dhd.notify("Copied " .. #ctx.selected .. " names")
dhd.error("sqlite3 is not installed")
```

### dhd.cd

```lua
dhd.cd(path)
```

Shows this folder in the pane with the keyboard. It goes into the pane's history, so "back"
returns from it.

```lua
dhd.cd(os.getenv("HOME") .. "/Downloads")
dhd.cd("..")
```

### dhd.reveal

```lua
dhd.reveal(path)
```

Shows the folder this file is in, with the cursor on the file.

```lua
dhd.reveal(ctx.cwd .. "/notes.txt")
```

### dhd.open

```lua
dhd.open(path)
```

Opens the file as you would by pressing `enter` on it: with the default application. A
program is asked about first, not started behind your back.

```lua
dhd.open(ctx.cwd .. "/README.md")
```

### dhd.run

```lua
dhd.run(name)
```

Runs a built-in action by its name, the same names the config binds keys to. An unknown name
shows `dhd.run: no action called "…"`. The command palette (`:`) lists every action there is.

```lua
dhd.run("refresh")
dhd.run("toggle_hidden")
```

The names:

| | |
| --- | --- |
| Moving | `cursor_down` `cursor_up` `cursor_top` `cursor_bottom` `page_down` `page_up` `cursor_left` `cursor_right` `left_or_parent` `right_or_open` |
| Going places | `open` `open_with` `open_folder_with` `parent_dir` `go_home` `go_to` `back` `forward` `devices` `places` `bookmark` `set_letter` `go_to_letter` `go_trash` `go_recent` `jump` `recent` `find_file` `find_in_files` `connect` `eject` `terminal` |
| Marking and the clipboard | `toggle_mark` `mark_all` `invert_marks` `mark_pattern` `yank` `cut` `paste` `paste_link` `copy_path` `copy_name` |
| Changing files | `trash` `delete` `restore` `empty_trash` `undo` `redo` `rename` `new_dir` `new_file` `extract` `extract_to` `extract_trash` `compress` `checksum` |
| The view | `toggle_hidden` `toggle_preview` `toggle_grid` `toggle_numbers` `grid_bigger` `grid_smaller` `sort_name` `sort_size` `sort_modified` `sort_reverse` `refresh` `search` `search_next` `search_prev` `filter` `themes` `menu` `properties` `command_palette` |
| Tabs and panes | `new_tab` `close_tab` `next_tab` `prev_tab` `toggle_split` `switch_pane` `compare` |
| Operations | `toggle_progress` `results` `go_on` `pause` `stop` |
| The rest | `cancel` `quit` `choose` `next_filter` |

### dhd.clipboard

```lua
dhd.clipboard(text)
```

Puts text on the clipboard.

```lua
dhd.clipboard(table.concat(ctx.selected, "\n"))
```

### dhd.mark

```lua
dhd.mark { path, … }
```

Marks these entries of the folder being shown, and no others. Paths that are not in the
folder are passed over. An empty list clears the marks.

```lua
-- Mark every Lua file here.
local wanted = {}
for _, entry in ipairs(dhd.list(".") or {}) do
    if entry.name:match("%.lua$") then
        wanted[#wanted + 1] = entry.path
    end
end
dhd.mark(wanted)
```

### dhd.segment

```lua
dhd.segment(name, text)
```

Shows text in the status bar under a name of your choosing, until it is changed. With `nil`,
an empty string or only spaces, takes it away. Several segments are shown in the order of
their names.

```lua
dhd.segment("git", "branch main")
dhd.segment("git", nil)
```

### dhd.tag

```lua
dhd.tag(name, { [path] = letters, … })
```

Shows a few letters beside these entries, between the name and the size, wherever they are
listed. They take the place of everything shown under this name before, so each call says
all there is to say. With `nil` or an empty table, takes them away.

- The name is of your choosing, as with `dhd.segment`. Two plugins with names of their own
  do not get in each other's way: an entry both have something to say of shows both, in the
  order of the names.
- At most four letters are shown; the rest are cut off. Blank ones show nothing.
- A path that is not whole is taken from the folder the plugin was called in.
- The colour is the theme's: [`.files .row .tag`](Theme-reference.md#file-list).
- A [grid](Getting-around.md#the-grid)'s cells have no room for them and show none.

```lua
-- A star beside every file over a mebibyte.
dhd.on("cd", function(ctx)
    local big = {}
    for _, entry in ipairs(dhd.list(ctx.cwd) or {}) do
        if not entry.is_dir and entry.size > 1024 * 1024 then
            big[entry.path] = "*"
        end
    end
    dhd.tag("big", big)
end)
```

Tags are not kept for you from one folder to the next: say them again on `cd`, and on
`refresh` if they can go out of date. [`git-status.lua`](Plugin-examples.md#git-statuslua)
does both.

---

## Ask the user

Both questions come in two forms. Only a command may ask, and one question stands at a time.

### dhd.prompt

Asks for a line of text, in the status bar.

**Waiting form.** The command stops there until the answer is in.

```lua
local text, ctx = dhd.prompt(title, default)
local text, ctx = dhd.prompt { title = …, default = … }
```

Gives back the text typed and a fresh [`ctx`](#ctx). On `esc` the text is `nil`. `default` is
what the line starts out holding, and may be left out.

```lua
local name, ctx = dhd.prompt("Name:", "untitled.txt")
if not name or name == "" then
    return
end
dhd.notify("Making " .. ctx.cwd .. "/" .. name)
```

**Function form.** Returns at once; `run` is called with the answer later.

```lua
dhd.prompt { title = …, default = …, run = function(text, ctx) … end }
```

`run` is not called at all on `esc`.

```lua
dhd.prompt {
    title = "Note:",
    run = function(text)
        dhd.notify("Noted: " .. text)
    end,
}
```

### dhd.pick

Asks for one of a list. The list can be narrowed by typing.

**Waiting form.**

```lua
local value, ctx = dhd.pick(title, items)
local value, ctx = dhd.pick { title = …, items = … }
```

**Function form.**

```lua
dhd.pick { title = …, items = …, run = function(value, ctx) … end }
```

Each item is one of:

| Item | Shown as | The value given back |
| --- | --- | --- |
| a string | itself | itself |
| `{ label = …, detail = …, value = … }` | `label`, with `detail` dimmed beside it | `value`, which may be anything, a table included. Left out, the label |
| anything else (a number, say) | as `tostring` gives it | itself |

`label` is needed in a table item. On `esc` the waiting form gives `nil`, and the function
form does not call `run`.

```lua
local branch = dhd.pick("Switch to:", {
    "main",
    { label = "release", detail = "v1.2", value = "release/1.2" },
})
if branch then
    dhd.exec { "git", "switch", branch }
    dhd.run("refresh")
end
```

The two forms mix: a `run` function given for one answer may itself wait for the next.

---

## Look and run

These four do their work at once and give back the result.

### dhd.list

```lua
local entries, problem = dhd.list(path)
```

What is in a folder, in the order of the names. Hidden entries are included. Gives back a
list, or `nil` and what went wrong.

Each entry has:

| Field | What it is |
| --- | --- |
| `name` | the name alone |
| `path` | the whole path |
| `is_dir` | whether it is a folder. A link to a folder counts as one |
| `size` | the size in bytes |

```lua
local entries, problem = dhd.list(ctx.cwd)
if not entries then
    dhd.error(problem)
    return
end
dhd.notify(#entries .. " things here")
```

### dhd.exec

```lua
local out, problem = dhd.exec { program, argument, …, cwd = …, env = …, timeout = … }
```

Runs a program, waits for it to end, and gives back what it printed.

| Field | |
| --- | --- |
| the list part | The program and its arguments, each a string. There is no shell: nothing is split or expanded |
| `cwd` | The folder to run it in. Left out, the folder the plugin was called in |
| `env` | A table of environment variables to give it besides DHD's own: `{ LANG = "C" }`. `false` takes one away: `{ PAGER = false }` |
| `timeout` | Seconds to wait before stopping it. Left out, 5. Never longer than the plugin itself has left |

Gives back a table, or `nil` and a message when the program could not be started or was
stopped for taking too long.

| Field | What it is |
| --- | --- |
| `out.code` | the exit code. `nil` if a signal ended it |
| `out.stdout` | what it printed |
| `out.stderr` | what it printed as errors |

A program that ran and failed still gives a table: check `out.code`. The program gets no
input. At most 16 MiB of each stream is kept.

```lua
local out, problem = dhd.exec { "git", "status", "--short", timeout = 2 }
if not out then
    dhd.error(problem)             -- "git: No such file or directory …"
elseif out.code ~= 0 then
    dhd.error(out.stderr)
else
    dhd.notify(out.stdout)
end
```

For a shell's features, run the shell: `dhd.exec { "sh", "-c", "ls | wc -l" }`.

### dhd.spawn

```lua
local ok, problem = dhd.spawn { program, argument, …, cwd = …, env = … }
```

Starts a program and does not wait for it. Gives back `true`, or `nil` and a message when it
could not be started. The program gets no input and what it prints goes nowhere. It is left
to run on its own: DHD does not wait for it or stop it, and it goes on after DHD has gone.
`cwd` and `env` are as for [`dhd.exec`](#dhdexec).

```lua
if not dhd.spawn { "kitty" } then
    dhd.error("kitty is not installed")
end
```

To be handed what a program prints while it runs, or to be able to stop it, use
[`dhd.job`](#dhdjob).

### dhd.json.decode

```lua
local value, problem = dhd.json.decode(text)
```

Reads JSON, which is what many programs print when asked to be read by another. Gives back
what it says, or `nil` and what is wrong with it.

| JSON | Lua |
| --- | --- |
| an object | a table, by name |
| an array | a list, from 1 |
| a string, `true`, `false` | the same |
| a number | an integer where it is one, else a float |
| `null` | `nil`: a field that is null is a field that is not there |

```lua
local out = dhd.exec { "lsblk", "--json" }
local disks = out and dhd.json.decode(out.stdout)
if disks then
    dhd.notify(#disks.blockdevices .. " disks")
end
```

---

## Leave a program running

A command has ten seconds, and [`dhd.exec`](#dhdexec) no longer than that. A program that
takes longer, or whose output is worth reading as it comes (a build, a download, an
assistant writing an answer), is started as a job. The command that starts it ends at once.
The program runs on, and DHD:

- lists it with the file operations that are running, where it can be stopped;
- hands the plugin each line it prints, as it prints it;
- shows what the plugin makes of those lines, if asked to, in a panel that scrolls;
- stops it when DHD quits, or when the plugins are loaded again.

### dhd.job

```lua
local job, problem = dhd.job {
    program, argument, …,
    cwd = …, env = …, input = …,
    title = …, show = …, text = …,
    line = function(line) … end,
    done = function(result) … end,
    keys = { { key = …, title = …, run = function(ctx) … end }, … },
}
```

Starts a program and gives back at once: a number to know the job by, or `nil` and a message
when it could not be started.

| Field | |
| --- | --- |
| the list part, `cwd`, `env` | As for [`dhd.exec`](#dhdexec) |
| `input` | Text for the program to read (its standard input). Left out, it has nothing to read |
| `title` | What it is called where running things are listed, and above its output. Left out, the program's name |
| `show` | `true` puts its output on show at once. Left out, it runs out of the way |
| `text` | What its output begins with, before the program has printed anything |
| `line` | Called with each line the program prints, without its line ending. What it gives back is added to the output |
| `done` | Called once, when the program has ended. What it gives back is added to the output |
| `keys` | Keys for the output to answer to, each with what it is for |

**The output** is text: whatever `text` held, then what `line` gave back for each line, then
what `done` gave back. A string is added as it is, with no new line put after it. `nil` and
`false` add nothing. Without a `line` function every line is added as the program printed
it, each on a line of its own. Only the last half a megabyte or so is kept.
[`dhd.output`](#dhdoutput) puts other text in place of all of it.

```lua
-- A build, with what it prints to read as it goes.
dhd.command {
    name = "make",
    title = "Build this folder",
    run = function()
        dhd.job { "make", title = "Building", show = true }
    end,
}
```

**`line`** is given one string. What a program prints as errors is not handed over line by
line: it comes at the end, in `result.stderr`. A line longer than 4 MiB is cut short.

**`done`** is given a table:

| Field | What it is |
| --- | --- |
| `result.code` | the exit code. `nil` if a signal ended it |
| `result.stopped` | `true` if it was stopped: from the list, with `ctrl+c`, or by [`dhd.stop`](#dhdstop) |
| `result.stderr` | what it printed as errors: the first 64 KiB |

```lua
dhd.job {
    "rsync", "-a", "--info=progress2", ctx.cwd .. "/", "backup:/srv/copy/",
    title = "Backing up",
    line = function(line)
        local percent = line:match("(%d+)%%")
        if percent then
            dhd.segment("backup", "backup " .. percent .. "%")
        end
    end,
    done = function(result)
        dhd.segment("backup", nil)
        if result.code == 0 then
            dhd.notify("Backed up")
        elseif not result.stopped then
            dhd.error("Backup failed: " .. result.stderr)
        end
    end,
}
```

Both functions may ask DHD to do things (`dhd.notify`, `dhd.segment`, `dhd.run` and the
rest), and may start another job. Neither may ask a question. Each call has two seconds. A
relative path in them is taken from the job's own folder. If `line` fails, the error is
shown, the program is stopped, and `done` is still called.

**`keys`** are for the output while it is on show. Each is a table:

| Field | | |
| --- | --- | --- |
| `key` | needed | One key: `"a"`, `"enter"`, `"ctrl+r"`. Not one the output keeps for itself, which are listed under [`dhd.show`](#dhdshow) |
| `run` | needed | The function to call, with [`ctx`](#ctx). It is run as a command is: it has ten seconds and may ask questions |
| `title` | | What the key is for, shown on a button under the output. Left out, the key itself |

The keys go on working after the program has ended, for as long as the output is kept.
[`dhd.keys`](#dhdkeys) changes them later, when what is worth offering depends on how it
went.

```lua
dhd.job {
    "sh", "-c", "make test 2>&1 | tee test.log",
    title = "Testing",
    show = true,
    keys = {
        { key = "o", title = "Open the log", run = function() dhd.open("test.log") end },
    },
}
```

Up to eight jobs run at once: past that `dhd.job` gives `nil` and "8 are running already".
A job cannot be started while the plugin loads, nor from a previewer.

A job that ends while its output is not on show says so in the status bar: "Building: done",
"Building: failed". One that ran a while and ended while DHD's window was not in front is
told to the desktop as well, as a file operation is; see `notify` in
[Configuration](Configuration.md).

### dhd.stop

```lua
local was_running = dhd.stop(job)
```

Asks a job to end, along with any programs it started itself: they are sent the signal to
terminate (`SIGTERM`, what `kill` sends; not the `SIGINT` of `ctrl+c` in a terminal). One that has not gone two seconds later is killed. Gives back whether there was a
job running under that number. `done` is called as for any other end, with
`result.stopped` set.

```lua
local running
dhd.command {
    name = "watch",
    run = function()
        if running then
            dhd.stop(running)
        end
        running = dhd.job { "inotifywait", "-m", ".", title = "Watching", show = true }
    end,
}
```

### dhd.show

```lua
dhd.show(job)
```

Puts the output of a job on show: over the window, with its title, how it is doing, the text,
and its keys as buttons, on a second line where one is too short for them all. It works for
a job that has ended too. DHD keeps the output of the
last twelve that ended; of an older one it says "that is no longer kept". Like the other
requests, it is done when the command ends.

While output is on show the keyboard is its own:

| Key | |
| --- | --- |
| `j` `k`, `down` `up` | move through the text |
| `space` `pagedown`, `pageup` | a screenful at a time |
| `g` `home`, `G` `end` | the top, the end |
| `y` | copy the whole text |
| `ctrl+c` | stop the program |
| `esc` `q` | put it away. The program runs on |
| the job's own `keys` | what the plugin gave them |

### dhd.output

```lua
local known = dhd.output(job, text)
```

Puts this text in place of all the job has had to say. What `line` and `done` give back
after that is added to it. Gives back whether the job is one DHD still knows. Unlike the
requests, it is done at once, and it works after the program has ended too.

It is for output that is not a log: something shown only while it lasts, such as what the
program is doing just now, with what is worth keeping above it.

```lua
local job
local kept = ""
job = dhd.job {
    "sh", "-c", "for file in *.flac; do echo \"$file\"; flac --test --silent \"$file\" || echo \"BAD $file\"; done",
    title = "Checking",
    show = true,
    line = function(line)
        local bad = line:match("^BAD (.*)")
        if bad then
            kept = kept .. bad .. " is damaged\n"
        end
        -- The file being checked is shown only until the next one is.
        dhd.output(job, kept .. (bad and "" or "Checking " .. line .. "…"))
    end,
    done = function()
        dhd.output(job, kept ~= "" and kept or "All of them are sound.")
    end,
}
```

### dhd.keys

```lua
local known = dhd.keys(job, { { key = …, title = …, run = function(ctx) … end }, … })
```

Gives the output of a job other keys, in place of those it had. The list is as the `keys` of
[`dhd.job`](#dhdjob); an empty one, or none, takes them all away. Gives back whether the job
is one DHD still knows. Unlike the requests, it is done at once.

It is for keys that depend on how things went, and `done` is the usual place for it:

```lua
local job
job = dhd.job {
    "make",
    title = "Building",
    show = true,
    done = function(result)
        if result.code ~= 0 and not result.stopped then
            dhd.keys(job, {
                { key = "e", title = "Open the first error", run = function() … end },
            })
        end
    end,
}
```

### Reading the output

While the program runs, the end of the text is kept in sight as more comes, until you move
up from it. A job that is running and out of sight is in the panel of running operations: a
click on its name shows its output, and the cross beside it stops it.

## See also

- [Plugins](Plugins.md): the introduction, limits and safety.
- [Plugin examples](Plugin-examples.md): whole plugins to copy from.
