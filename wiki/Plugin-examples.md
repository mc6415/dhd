# Plugin examples

A walk through the six plugins in `examples/plugins/`, then some short recipes to copy. For
the functions they use, see the [Plugin API](Plugin-API.md).

To try an example, copy it into your plugins folder. It loads within a second:

```sh
mkdir -p ~/.config/dhd/plugins
cp examples/plugins/git-branch.lua ~/.config/dhd/plugins/
```

| File | What it adds | Shows how to |
| --- | --- | --- |
| `example.lua` | a "copy name" command; a preview of SQLite databases | write a command and a previewer; every function is named in its opening comment |
| `terminal.lua` | a terminal in the folder being shown, on `g S` | start a program and not wait for it |
| `templates.lua` | a new file from a template, on `g n` | ask the user two questions in a row |
| `git-branch.lua` | the git branch in the status bar | act without being asked, on an event |
| `git-status.lua` | git's letter beside each entry: `M`, `A`, `?` | put letters of your own on the rows, and keep them up to date |
| `claude.lua` | a question to Claude about the folder being shown, on `g a` | leave a program running and show what it says as it comes |

## example.lua

Two things in one file: a command and a previewer.

**The command** copies the name of the entry under the cursor without its extension:
`holiday` for `holiday.jpg`.

```lua
dhd.command {
    name = "copy-stem",
    title = "Copy name without its extension",
    key = "c s",
    menu = true,
    run = function(ctx)
        if not ctx.hovered then
            return
        end
        local name = ctx.hovered:match("([^/]+)/*$") or ctx.hovered
        -- A dot that begins the name is part of it: .bashrc stays whole.
        local stem = name:match("^(.+)%.[^.]+$") or name
        dhd.clipboard(stem)
        dhd.notify("Copied " .. stem)
    end,
}
```

- `ctx.hovered` is `nil` in an empty folder, so that is checked first.
- `ctx.hovered` is a whole path. `:match("([^/]+)/*$")` takes the last part of it, and
  `:match("^(.+)%.[^.]+$")` what comes before its last dot.
- It asks for `c s`. The name itself and the whole path are built in, on `c n` and `c p`, and
  a plugin is only given a key that nothing else has.
- `menu = true` also puts it in the right-click menu of every file and folder. A list of
  endings, `menu = { "md", "txt" }`, would offer it on those files only.

**The previewer** shows the tables of an SQLite database.

```lua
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
```

It shows three of the things a previewer can answer with (the others are a plain string and
`{ image = path }`):

- `dhd.exec` gives `nil` and a reason when the program is not installed. The previewer turns
  that into a `message`, so the preview pane says what to install.
- A `.db` file that is not SQLite makes `sqlite3` fail. Returning `nil` hands the file back
  to the built-in preview.
- `{ text = …, syntax = "sql" }` shows the schema coloured as SQL.

## terminal.lua

The smallest useful plugin: a terminal in the folder being shown. DHD has this built in on
`g s`; the example shows how a plugin does the same.

```lua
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
```

- The list is built once, when the plugin loads. Code at the top level of the file runs then;
  code inside `run` runs each time the command does.
- `dhd.spawn` gives `nil` when the program cannot be started, so the loop tries each until
  one starts.
- Nothing is passed to the terminal to say where to open. Programs a plugin starts begin in
  the folder the command was run from.

## templates.lua

A new file from a template: choose a file from `~/Templates`, give the copy a name, and it
appears in the folder being shown.

```lua
local template = dhd.pick("New file from which template?", items)
if not template then
    return
end
local name, ctx = dhd.prompt("Name:", template:match("[^/]+$"))
if not name or name == "" then
    return
end
local target = ctx.cwd .. "/" .. name
```

- The command stops at `dhd.pick` until you choose, then again at `dhd.prompt` until you
  type a name. Both give `nil` on `esc`, and each is checked.
- Each item was built as `{ label = entry.name, value = entry.path }`: the list shows names,
  and the command gets the whole path back.
- The prompt starts out holding the template's own name.
- `dhd.prompt` gives back a fresh `ctx` as its second value. The copy goes to the folder you
  are in when you answer, not the one you were in when you pressed `g n`.

The rest makes the copy and shows it:

```lua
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
```

- `exists` is the plugin's own few lines around Lua's `io.open`. The standard library is
  there to use.
- `dhd.exec` can fail in two ways: the program could not be run (`out` is `nil` and `problem`
  says why), or it ran and failed (`out.code` is not 0 and `out.stderr` says why). The one
  line covers both.
- `dhd.reveal` puts the cursor on the new file.

The templates are listed with `dhd.list(folder)`. The folder is `$XDG_TEMPLATES_DIR` if that
is set in the environment, else `~/Templates`.

## git-branch.lua

Shows the git branch of the folder in front in the status bar. Nobody presses a key for it.

```lua
dhd.on("cd", function()
    -- Programs start in the folder in front.
    local out = dhd.exec { "git", "branch", "--show-current", timeout = 1 }
    local branch = ""
    if out and out.code == 0 then
        branch = out.stdout:gsub("%s+$", "")
    end
    dhd.segment("git", branch ~= "" and ("branch " .. branch) or nil)
end)
```

- `cd` is told whenever the folder in front changes, turning to another tab or pane included.
- `timeout = 1` keeps a slow disk from using up the two seconds the handlers of an event
  have between them.
- `out.stdout` ends in a new line; `gsub("%s+$", "")` takes it off.
- Outside a git repository `git` fails, `branch` stays empty, and `dhd.segment("git", nil)`
  takes the text away. Without that the last repository's branch would stay up.
- If you have gone on to another folder before `git` answers, DHD drops the result.

## git-status.lua

Shows what git says of each entry beside its name, as `git status` and most editors do:

| Letter | The entry is |
| --- | --- |
| `M` | changed |
| `A` | added, and not yet committed |
| `D` | deleted (seen on a folder that had it) |
| `R` | renamed |
| `U` | changed on both sides of a merge, and not settled |
| `?` | not known to git |

A folder gets the letter of what is in it; with several, the first of `U M A D R ?` that any
of them has. Entries git ignores, and ones with nothing to say of them, get none.

The heart of it:

```lua
local function show(ctx)
    …
    local status = run("status", "--porcelain=v1", "-z", "--untracked-files=normal", "--", ".")
    …
    dhd.tag("git", tags)        -- tags[path] = "M"
end

dhd.on("cd", show)
dhd.on("refresh", show)
```

- `dhd.tag("git", tags)` replaces all the letters shown under `"git"`, so there is nothing
  to clear up from the folder before. Outside a repository it is `dhd.tag("git", nil)`.
- `cd` says them when you arrive; `refresh` says them again when the folder is read again:
  after a file operation, when something is added or taken away, or on `ctrl+r` (`f5`).
- **A change inside a file does not have the folder read again**, so a file you have just
  saved in an editor keeps its old letter until then. Neither does a commit made in a
  terminal. Press `ctrl+r`.
- Git is run with `--no-optional-locks`: it only looks, and never gets in the way of a
  `git` you are running yourself.
- `-z` ends each line with a nought, not a new line, and leaves odd names as they are. After
  something renamed comes what it was called before, which is passed over.
- In a folder git knows nothing of, git names the folder and says nothing of what is in
  it. Everything in it is given the folder's `?`.
- The letters are of the folder in front. With two panes, the other pane's go when you turn
  away from it and come back when you turn to it.
- `local git = "git"` at the top is where to put a whole path, if git is not where DHD
  looks for programs.

Goes well with `git-branch.lua`: the branch in the status bar, the letters on the rows.

## claude.lua

Asks [Claude Code](https://claude.com/claude-code) about the folder being shown. Press `g a`,
type a question, and the answer is written into a panel as it comes:

```
› Which of these are safe to delete?

The three .log files are from last week's builds and nothing reads them. …
```

Only the questions and the answers stay. While Claude is on its way to an answer, what it is
doing is shown in the answer's place ("Reading build/README…", or whatever it says before it
goes to look), and is gone when the next thing takes over. The status bar says the same in
short ("Claude: Reading build/README…"), so the panel can be put away with `esc` while you
wait and brought back with `g A`.

It needs Claude Code installed and signed in. DHD keeps no keys and no logins: the plugin
only runs the `claude` program, as you would in a terminal.

| Key | |
| --- | --- |
| `g a` | ask about the folder being shown |
| `g E` | ask it to explain what is marked, or the entry under the cursor |
| `g F` | ask what this folder is for and how it is laid out |
| `g C` | ask what has changed here, in a git repository |
| `g A` | bring the last answer back |
| `a`, on an answer | ask more, in the same conversation |
| `o`, on an answer | go to a file or folder Claude read, or named in its answer |
| `t`, on an answer | carry the conversation on in a terminal |
| `y` `ctrl+c` `esc`, on an answer | copy it, stop it, put it away |
| `r`, where it failed or was stopped | ask the same again |
| `s`, where Claude Code is not signed in | sign in, in a terminal |

**What leaves your computer.** The question, the names of what is marked (or of the entry
under the cursor), and whatever Claude reads of the folder to answer. With `g C`, also what
git says of the folder: its branch, the names of the files that are changed, and the first
line of each of the last fifteen commits. That goes to Anthropic, under the terms of your
own Claude account. The first time you ask, the plugin says so and waits for you to agree;
it remembers that in `.claude-agreed` beside the plugins. Nothing is sent until you ask a
question.

**What Claude may do.** Read files, list them and search them. The plugin gives it no way to
change a file or run a command (`--tools Read,Glob,Grep`), and none of the tools and
connectors you have set up for Claude Code elsewhere (`--strict-mcp-config`). Your own
Claude Code settings, hooks and `CLAUDE.md` files still apply. To let it do more, press `t`:
the same conversation opens in a terminal as Claude Code itself, which asks before it
changes anything.

The top of the file has what you may want to change:

```lua
local claude = "claude"          -- a whole path, if DHD cannot find it
local model = nil                -- "sonnet", "opus", "haiku"; nil leaves it to Claude Code
local config_dir = nil           -- CLAUDE_CONFIG_DIR, for a second login
local tools = "Read,Glob,Grep"   -- what Claude may use
local git = "git"                -- for `g C`; a whole path, if DHD cannot find it
```

Started from a desktop's menu, DHD may not have `~/.local/bin` on its `PATH`. If the plugin
says Claude Code was not found though it is installed, give `claude` its whole path.

**The questions on keys of their own.** `g E`, `g F` and `g C` ask without your typing
anything, and are otherwise as any other question: `a` asks more of the same conversation.
`g C` works only in a git repository, and says so elsewhere. Claude is given no way to run
git, so the plugin runs it (`git status`, `git diff HEAD --stat`, `git log --oneline -15`,
looking only) and hands what it said over with the question. To add a question of your own,
copy one of the `ready_made { … }` blocks near the end of the file and give it another name,
key and question.

**Going to what it named.** Once Claude has read a file, or its answer names one that is
there (`notes/todo.txt`, `src/main.rs:42`, `~/.config/dhd`), `o` lists them, and the one
you choose is shown in its folder with the cursor on it.

**Not signed in.** When Claude Code will not answer because it is not signed in, or its
login has run out, the panel says so under Claude Code's own words, and its keys change:
`s` opens a terminal on `claude auth login`, and once that is done `r` asks the same
question again.

If you are signed in and it still says you are not, it is likely looking at another login
than the one you use. A terminal that sets `CLAUDE_CONFIG_DIR` (in your shell's start-up
files, say) has Claude Code keep its login in that folder; DHD started from the desktop's
menu knows nothing of that variable, and Claude Code falls back on `~/.claude`. Name the
folder in `config_dir` and the plugin hands it over, to the sign-in and the terminal too:

```lua
local config_dir = os.getenv("HOME") .. "/.claude-work"
```

If it says "this DHD (0.1.0) is too old for claude.lua", the DHD that is running was built before
plugins could leave a program running: build and install it again (`dist/install.sh`), and
start it afresh.

How it works:

- The question is asked with `dhd.prompt`, and the program started with
  [`dhd.job`](Plugin-API.md#dhdjob), so the ten seconds a command has do not matter: the
  command is over as soon as Claude Code has started.
- Claude Code is run as `claude -p --output-format stream-json`, which prints a line of JSON
  for each thing that happens. The job's `line` function reads each with `dhd.json.decode`.
- The plugin keeps the conversation so far, and what Claude is writing just now apart from
  it. Each piece that comes is added to the second, and the two are put on show together
  with [`dhd.output`](Plugin-API.md#dhdoutput). When Claude turns to read a file, what it
  wrote was not the answer: it is dropped, and "Reading notes.txt…" is shown instead. What
  it writes last is the answer, and joins what is kept.
- The question goes in as `input`, not as an argument, where one beginning with a dash would
  be taken for an option.
- The first line of JSON names the conversation. "Ask more" starts another job with
  `--resume` and that name, and with `text` set to what has been kept, so the new answer
  goes on under the old.
- `done` adds why it ended, where it did not end well: "[Stopped]", or what Claude Code
  printed as an error. It is also where the answer gets its keys, with
  [`dhd.keys`](Plugin-API.md#dhdkeys), since which are worth having depends on how it went:
  "Ask more" after an answer, "Ask again" after a failure, "Sign in" when the failure reads
  like one of signing in.

What it does not do: the answer is plain text, so Markdown is not drawn (Claude is asked to
write without it); and the question is one line.

## Recipes

Short plugins that use only what the API has. Each is a whole file.

### Open what is selected in an editor

```lua
dhd.command {
    name = "edit",
    title = "Open in the editor",
    run = function(ctx)
        if #ctx.selected == 0 then
            dhd.error("Nothing to open")
            return
        end
        local command = { "code" }
        for _, path in ipairs(ctx.selected) do
            command[#command + 1] = path
        end
        local ok, problem = dhd.spawn(command)
        if not ok then
            dhd.error(problem)
        end
    end,
}
```

`ctx.selected` is the marked entries, or the one under the cursor when nothing is marked, so
the command works both ways. There is no `key` here: bind one in the config, under
`[keymap.bind]`, as `"ctrl+e" = "edit"`.

### Pretty-print JSON in the preview

```lua
dhd.previewer {
    name = "json-pretty",
    extensions = { "json" },
    preview = function(file)
        -- Large files are left to the built-in preview.
        if (file.size or 0) > 1024 * 1024 then
            return nil
        end
        local out = dhd.exec { "jq", ".", file.path, timeout = 2 }
        if not out or out.code ~= 0 then
            return nil
        end
        return { text = out.stdout, syntax = "json" }
    end,
}
```

Returning `nil` whenever anything is off (no `jq`, not valid JSON, too big) means the file is
never worse off than without the plugin.

### A sidebar group for your projects

```lua
local home = os.getenv("HOME") or ""
for _, entry in ipairs(dhd.list(home .. "/Projects") or {}) do
    if entry.is_dir and not entry.name:match("^%.") then
        dhd.place { name = entry.name, path = entry.path, group = "Projects" }
    end
end
```

This runs at the top level of the file, while the plugin loads, which is the only time
`dhd.place` may be called. The list is made once: after adding a project, save the plugin
file again to have it reread.

### Tell the desktop when something fails

```lua
dhd.on("done", function(ctx)
    if ctx.failed then
        dhd.spawn { "notify-send", "DHD", ctx.message }
    end
end)
```

`done` is told after every file operation, with what the status bar says of it. This sends
the failures on to the desktop's notifications, for when a long copy fails while you are
looking at another window. It needs `notify-send`.

### Go to the top of the git repository

```lua
dhd.command {
    name = "git-top",
    title = "Go to the top of this repository",
    run = function()
        local out = dhd.exec { "git", "rev-parse", "--show-toplevel" }
        if not out or out.code ~= 0 then
            dhd.error("Not in a git repository")
            return
        end
        dhd.cd((out.stdout:gsub("%s+$", "")))
    end,
}
```

`gsub` gives back two values, the text and how many changes it made. The extra brackets
keep only the text.

## See also

- [Plugins](Plugins.md): where plugins go, limits and safety.
- [Plugin API](Plugin-API.md): every function.
