-- Ask Claude about the folder being shown, on `g a`.
--
-- A line to type the question on comes up, and the question goes to Claude
-- Code (https://claude.com/claude-code), run in the folder being shown. Its
-- answer is shown as it is written. What it says on the way to one, and
-- what it reads, is shown only while it does: the answer is what stays.
-- Claude Code has to be installed and signed in: DHD keeps no keys and no
-- logins of its own, and without the `claude` program this does nothing
-- but say so.
--
-- What leaves this computer: the question, the names of the entries marked
-- (or the one under the cursor), and whatever Claude reads of the folder to
-- answer. With `g C`, also what git says of the folder: its branch, the
-- names of the files that are changed, and the first line of each of the
-- last fifteen commits. That goes to Anthropic, under the terms of your
-- Claude account. The first time, this is said and has to be agreed to.
-- Nothing is sent until a question is asked.
--
-- What Claude may do here: read files, list them and search them. It is
-- given no way to change a file or run a command, and none of the tools
-- and connectors set up for Claude Code elsewhere. To let it do more,
-- carry on in a terminal (`t`, once it has answered): there it is Claude
-- Code as you know it, asking before it changes anything.
--
-- Questions asked often have keys of their own:
--   g E  explain what is marked, or the entry under the cursor
--   g F  say what this folder is and how it is laid out
--   g C  say what has changed here, from what git says of it (it is
--        given that with the question: it cannot run git itself)
--
-- Keys, on the answer:
--   a    ask more, in the same conversation
--   o    go to a file or folder Claude read or named, once there is one
--   t    carry the conversation on in a terminal
--   y    copy the answer      ctrl+c  stop      esc  put it away
-- `g A` brings the last answer back. While Claude is at work, what it is
-- doing is shown in the status bar too, so the answer can be put away.
--
-- Where there is no answer because Claude Code is not signed in, or its
-- login has run out, the keys are others: `s` signs in, in a terminal, and
-- `r` asks the same again. `r` is there after any failure, and after a stop.

-- A DHD from before plugins could leave a program running cannot do this,
-- and says so here, not at the first question.
if not (dhd.job and dhd.json and dhd.keys and dhd.output and dhd.segment and dhd.reveal) then
    error("this DHD (" .. tostring(dhd.version) .. ") is too old for claude.lua: build and install it again", 0)
end

-- The program. A whole path, if it is not where DHD looks for programs:
-- started from a desktop's menu, DHD may not have ~/.local/bin on its PATH.
local claude = "claude"
-- Which model answers: "sonnet", "opus", "haiku" or a model's whole name.
-- nil leaves it to Claude Code.
local model = nil
-- Where Claude Code keeps its settings and its login, for one who has more
-- than one (CLAUDE_CONFIG_DIR). nil leaves it where it is.
local config_dir = nil
-- What Claude may use. These three only read.
local tools = "Read,Glob,Grep"
-- Git, for `g C`. A whole path, if it is not where DHD looks for programs.
local git = "git"
-- Where `~/` in an answer leads, for `o`.
local home = os.getenv("HOME")
-- How to run a program in a terminal: the terminal, then what goes before
-- the program. The first one there is, is used.
local terminals = {
    { "xdg-terminal-exec" },
    { "kitty" },
    { "foot" },
    { "ghostty", "-e" },
    { "alacritty", "-e" },
    { "wezterm", "start", "--" },
    { "konsole", "-e" },
}
local preferred = os.getenv("TERMINAL")
if preferred and preferred ~= "" then
    table.insert(terminals, 1, { preferred, "-e" })
end

-- Whether it has been agreed that questions leave this computer: a file
-- beside the plugins, so that it is asked once.
local agreed_file = dhd.plugin_dir .. "/.claude-agreed"

local function agreed()
    local file = io.open(agreed_file)
    if file then
        file:close()
        return true
    end
    local answer = dhd.pick("Your question and what Claude reads here go to Anthropic", {
        { label = "Go on", detail = "and do not ask again", value = true },
        { label = "Not now", value = false },
    })
    if not answer then
        return false
    end
    file = io.open(agreed_file, "w")
    if file then
        file:write("Agreed to in DHD. Delete this file to be asked again.\n")
        file:close()
    end
    return true
end

local function environment()
    if config_dir then
        return { CLAUDE_CONFIG_DIR = config_dir }
    end
end

-- A path as it is called from the folder the question was asked in.
local function from_here(path, cwd)
    if type(path) ~= "string" then
        return ""
    end
    if path:sub(1, #cwd + 1) == cwd .. "/" then
        return path:sub(#cwd + 2)
    end
    return path
end

-- What Claude is told of where it is, with each question, and anything
-- more a question comes with (what git says, for `g C`).
local function briefing(ctx, cwd, extra)
    local names = {}
    for index, path in ipairs(ctx.selected or {}) do
        if index > 40 then
            names[#names + 1] = "and " .. (#ctx.selected - 40) .. " more"
            break
        end
        names[#names + 1] = from_here(path, cwd)
    end
    local words = {
        "You are answering from inside a file manager. The folder it is showing is the working directory.",
        "You can read, list and search files. You cannot change them or run commands, so do not offer to.",
        "Your answer is shown as plain text in a small panel: write plain text without Markdown, and be brief.",
    }
    if #names > 0 and ctx.cwd == cwd then
        words[#words + 1] = "Marked there, or under the cursor: " .. table.concat(names, ", ") .. "."
    end
    if extra then
        words[#words + 1] = "\n\n" .. extra
    end
    return table.concat(words, " ")
end

-- Text cut to at most so many characters, with a sign that it was.
local function short(text, most)
    local length = utf8.len(text)
    if not length then
        -- Not UTF-8: counted in bytes.
        return #text > most and text:sub(1, most) .. "…" or text
    elseif length <= most then
        return text
    end
    return text:sub(1, utf8.offset(text, most + 1) - 1) .. "…"
end

-- Whether there is anything at a path. The folder it would be in is asked,
-- and the thing itself is not opened: opening a pipe waits for someone to
-- write to it, which may be for ever. `listed` keeps what each folder
-- holds, for the next of many paths asked after together.
local function exists(path, listed)
    local folder, name = path:match("^(.*)/([^/]+)$")
    if not folder then
        return false
    elseif folder == "" then
        folder = "/"
    end
    local names = listed[folder]
    if not names then
        names = {}
        for _, entry in ipairs(dhd.list(folder) or {}) do
            names[entry.name] = true
        end
        listed[folder] = names
    end
    return names[name] == true
end

-- Keeps a path for `o` to go to, if it is there and not kept already.
local function note(talk, path, listed)
    if type(path) ~= "string" or path == "" or path == talk.cwd or talk.seen[path] then
        return
    end
    if exists(path, listed or {}) then
        talk.seen[path] = true
        talk.paths[#talk.paths + 1] = path
    end
end

-- Keeps what an answer names that is there: "notes/todo.txt",
-- "src/main.rs:42", "~/.config/dhd".
local function named_in(talk, text)
    local listed = {}
    for word in text:gmatch("[^%s\"'`()%[%]<>{},;]+") do
        word = word:gsub("[.:!?]+$", "")
        word = word:gsub(":%d[%d:%-]*$", "")
        word = word:gsub("^%./", "")
        if #word > 1 and word ~= ".." then
            if word:sub(1, 2) == "~/" and home then
                word = home .. word:sub(2)
            elseif word:sub(1, 1) ~= "/" then
                word = talk.cwd .. "/" .. word
            end
            note(talk, (word:gsub("/+$", "")), listed)
        end
    end
end

-- What Claude is doing, to show while it does it: "Reading notes/todo.txt…".
local function describe(block, cwd)
    local input = type(block.input) == "table" and block.input or {}
    local doing
    if block.name == "Read" then
        doing = "Reading " .. from_here(input.file_path, cwd)
    elseif block.name == "Glob" then
        doing = "Looking for " .. tostring(input.pattern or "files")
    elseif block.name == "Grep" then
        doing = "Searching for " .. tostring(input.pattern or "text")
        if input.path then
            doing = doing .. " in " .. from_here(input.path, cwd)
        end
    else
        doing = "Using " .. tostring(block.name or "a tool")
    end
    return doing .. "…"
end

-- The newest conversation: its job, the session Claude Code knows it by,
-- the folder it is about, and all that has been said in it.
local last

local ask

-- Runs Claude Code in a terminal, with these words after its name.
local function in_terminal(cwd, ...)
    for _, terminal in ipairs(terminals) do
        local words = { table.unpack(terminal) }
        for _, word in ipairs { claude, ... } do
            words[#words + 1] = word
        end
        words.cwd = cwd
        words.env = environment()
        if dhd.spawn(words) then
            return
        end
    end
    dhd.error("No terminal found; set $TERMINAL")
end

-- Whether what Claude Code said of a failure is that it is not signed in.
-- It has said so in several ways.
local function wants_signing_in(why)
    why = why:lower()
    for _, sign in ipairs { "authenticat", "log ?in", "logged in", "sign in", "oauth", "api key", "unauthorized" } do
        if why:match(sign) then
            return true
        end
    end
    return false
end

-- Sends a question, about the folder of the conversation it carries on, or
-- else the one being shown.
ask = function(ctx, question, earlier, extra)
    local talk = {
        cwd = earlier and earlier.cwd or ctx.cwd,
        session = earlier and earlier.session,
        -- What the conversation began with besides the question: it is
        -- told again with each one after.
        extra = earlier and earlier.extra or extra,
        -- All that has been said and is kept: the questions, and the
        -- answers to them.
        text = (earlier and earlier.text:gsub("%s+$", "") .. "\n\n" or "") .. "› " .. question .. "\n\n",
        -- What Claude has read or named in it that is there, for `o`.
        paths = {},
        seen = {},
    }
    for _, path in ipairs(earlier and earlier.paths or {}) do
        note(talk, path)
    end
    -- What it is doing, in the status bar, for the newest conversation
    -- only: one that is not cannot say it is done for it.
    local state
    local function status(text)
        if last == talk and text ~= state then
            state = text
            dhd.segment("claude", text and short(text, 40))
        end
    end
    -- Until there is an answer, what Claude is writing is shown under what
    -- is kept, or else what it is doing. Neither stays: what it says on the
    -- way to an answer, and what it reads, are gone once they are done
    -- with, and only the answer is kept. `failed` is why, once it has.
    local draft, doing, failed = "", "", nil
    local function show()
        dhd.output(talk.job, talk.text .. (draft ~= "" and draft or doing))
    end
    -- Adds to what is kept, and leaves nothing under it.
    local function keep(text)
        talk.text = talk.text .. text
        draft, doing = "", ""
        show()
    end

    local words = {
        claude, "-p",
        "--output-format", "stream-json", "--verbose", "--include-partial-messages",
        "--tools", tools,
        -- None of the tools and connectors set up elsewhere.
        "--strict-mcp-config",
        "--append-system-prompt", briefing(ctx, talk.cwd, talk.extra),
    }
    if model then
        words[#words + 1] = "--model"
        words[#words + 1] = model
    end
    if talk.session then
        words[#words + 1] = "--resume"
        words[#words + 1] = talk.session
    end
    words.cwd = talk.cwd
    words.env = environment()
    words.title = "Claude"
    words.show = true
    words.text = talk.text
    -- The question is read by Claude Code, not given as an argument, where
    -- one that begins with a dash would be taken for an option.
    words.input = question

    -- Claude Code writes a line of JSON for each thing that happens.
    words.line = function(line)
        local event = dhd.json.decode(line)
        if type(event) ~= "table" then
            return
        end
        if type(event.session_id) == "string" then
            talk.session = event.session_id
        end
        if event.type == "stream_event" and type(event.event) == "table" then
            local inner = event.event
            local block, delta = inner.content_block, inner.delta
            if inner.type == "message_start" and draft ~= "" then
                -- It is writing again, so what it wrote before was not
                -- the answer.
                draft = ""
                show()
            elseif inner.type == "content_block_start" and type(block) == "table" and block.type == "text" then
                if draft ~= "" then
                    draft = draft .. "\n\n"
                end
            elseif inner.type == "content_block_delta" and type(delta) == "table" and delta.type == "text_delta" then
                draft = draft .. (delta.text or "")
                show()
                status("Claude: writing…")
            end
        elseif event.type == "assistant" and type(event.message) == "table" then
            -- It went to look at something: what it wrote was on the way
            -- there, and what it is looking at takes its place.
            for _, block in ipairs(event.message.content or {}) do
                if type(block) == "table" and block.type == "tool_use" then
                    draft, doing = "", describe(block, talk.cwd)
                    show()
                    status("Claude: " .. doing)
                    if block.name == "Read" and type(block.input) == "table" then
                        note(talk, block.input.file_path)
                    end
                end
            end
        elseif event.type == "result" then
            if event.is_error then
                failed = tostring(event.result or event.subtype or "It failed")
                keep("[" .. failed .. "]\n")
            elseif type(event.result) == "string" and event.result:match("%S") then
                -- The answer, as Claude Code gives it once it is whole.
                named_in(talk, event.result)
                keep(event.result)
            else
                named_in(talk, draft)
                keep(draft)
            end
        end
    end

    -- What the answer's keys are depends on how it ended, so they are
    -- given when it has: until then there is only stopping it.
    local more = {
        key = "a",
        title = "Ask more",
        run = function(now)
            local further = dhd.prompt("Ask more:")
            if further and further:match("%S") then
                ask(now, further, talk)
            end
        end,
    }
    local go = {
        key = "o",
        title = "Go to a file it read or named",
        run = function()
            local items = {}
            for _, path in ipairs(talk.paths) do
                items[#items + 1] = { label = from_here(path, talk.cwd), value = path }
            end
            local path = dhd.pick("Go to", items)
            if path then
                dhd.reveal(path)
            end
        end,
    }
    -- The keys an answer has, with `o` if there is anywhere to go.
    local function with_go(keys)
        if #talk.paths > 0 then
            keys[#keys + 1] = go
        end
        return keys
    end
    local terminal = {
        key = "t",
        title = "Carry on in a terminal",
        run = function()
            in_terminal(talk.cwd, "--resume", talk.session)
        end,
    }
    -- The same question again, as if this try had not been.
    local again = {
        key = "r",
        title = "Ask again",
        run = function(now)
            ask(now, question, earlier, extra)
        end,
    }
    local sign_in = {
        key = "s",
        title = "Sign in",
        run = function()
            in_terminal(talk.cwd, "auth", "login")
        end,
    }

    words.done = function(result)
        local said = ""
        if result.stopped then
            -- What it had written of an answer by then is kept.
            said = (draft ~= "" and draft .. "\n\n" or "") .. "[Stopped]\n"
        elseif result.code ~= 0 and not failed then
            failed = result.stderr:gsub("^%s+", "")
            failed = failed:gsub("%s+$", "")
            if failed == "" then
                failed = "Claude Code ended with code " .. tostring(result.code)
            end
            said = "[" .. failed .. "]\n"
        else
            said = draft
            named_in(talk, said)
        end
        status(nil)
        if result.stopped then
            dhd.keys(talk.job, talk.session and with_go { again, more, terminal } or { again })
        elseif not failed then
            dhd.keys(talk.job, with_go { more, terminal })
        elseif wants_signing_in(failed) then
            dhd.error("Claude Code is not signed in")
            dhd.keys(talk.job, { sign_in, again })
            said = said .. "\nClaude Code is not signed in, or its login has run out. Press s to sign in, in a "
                .. "terminal, and then r to ask again.\n"
        else
            dhd.error("Claude: " .. (failed:match("[^\n]+") or failed))
            dhd.keys(talk.job, { again })
        end
        keep(said)
    end

    local job, problem = dhd.job(words)
    if not job then
        if problem:match("No such file") then
            dhd.error("Claude Code was not found: install it, or say where it is at the top of claude.lua")
        else
            dhd.error("Claude Code could not be started: " .. problem)
        end
        return
    end
    talk.job = job
    -- The one before, if it is still at work, leaves the status bar to
    -- this one.
    last = talk
    status("Claude…")
end

dhd.command {
    name = "claude-ask",
    title = "Ask Claude about this folder",
    key = "g a",
    run = function()
        if not agreed() then
            return
        end
        local question, ctx = dhd.prompt("Ask Claude:")
        if question and question:match("%S") then
            ask(ctx, question)
        end
    end,
}

-- What git says of the folder, for Claude to go by: it cannot run git
-- itself. nil and why, if it is not in a repository.
local function what_git_says(cwd)
    local parts = {
        -- Only looked at: nothing of the repository is locked or written.
        { "Status:", { git, "--no-optional-locks", "status", "--short", "--branch" } },
        { "Changes not yet committed, in short:", { git, "--no-optional-locks", "diff", "HEAD", "--stat" } },
        { "The last commits:", { git, "log", "--oneline", "-15" } },
    }
    -- It is told again with each question after the first, and is no
    -- newer then.
    local said = { "What git said of this folder when this conversation began:" }
    for index, part in ipairs(parts) do
        local words = part[2]
        words.cwd = cwd
        words.timeout = 5
        local result, problem = dhd.exec(words)
        if not result then
            return nil, "git could not be run: " .. tostring(problem)
        elseif result.code ~= 0 and index == 1 then
            return nil, "Not in a git repository"
        end
        local out = result.code == 0 and result.stdout:gsub("%s+$", "") or ""
        said[#said + 1] = part[1] .. "\n" .. (out ~= "" and short(out, 6000) or "(nothing)")
    end
    return table.concat(said, "\n\n")
end

-- A question asked often, on a key of its own. `needs` says it is about
-- the entries marked or under the cursor; `gather` finds what more it
-- comes with, or nil and why it cannot be asked here.
local function ready_made(spec)
    dhd.command {
        name = spec.name,
        title = spec.title,
        key = spec.key,
        run = function(ctx)
            if spec.needs and #(ctx.selected or {}) == 0 then
                dhd.notify("Nothing is marked or under the cursor")
                return
            end
            local extra, problem
            if spec.gather then
                extra, problem = spec.gather(ctx)
                if not extra then
                    dhd.error(problem)
                    return
                end
            end
            if agreed() then
                ask(ctx, spec.question, nil, extra)
            end
        end,
    }
end

ready_made {
    name = "claude-explain",
    title = "Ask Claude to explain what is marked",
    key = "g E",
    needs = true,
    question = "Explain what is marked, or under the cursor: what it is, and what it is for.",
}

ready_made {
    name = "claude-folder",
    title = "Ask Claude what this folder is",
    key = "g F",
    question = "What is this folder for, and how is it laid out?",
}

ready_made {
    name = "claude-changes",
    title = "Ask Claude what has changed here",
    key = "g C",
    question = "What has changed here lately, and what is changed and not yet committed?",
    gather = function(ctx)
        return what_git_says(ctx.cwd)
    end,
}

dhd.command {
    name = "claude-answer",
    title = "Show what Claude last answered",
    key = "g A",
    run = function()
        if last then
            dhd.show(last.job)
        else
            dhd.notify("Claude has not been asked anything yet")
        end
    end,
}
