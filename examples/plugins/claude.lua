-- Ask Claude about the folder being shown, on `g a`.
--
-- A line to type the question on comes up, and the question goes to Claude
-- Code (https://claude.com/claude-code), run in the folder being shown. Its
-- answer is shown as it is written. Claude Code has to be installed and
-- signed in: DHD keeps no keys and no logins of its own, and without the
-- `claude` program this does nothing but say so.
--
-- What leaves this computer: the question, the names of the entries marked
-- (or the one under the cursor), and whatever Claude reads of the folder to
-- answer. That goes to Anthropic, under the terms of your Claude account.
-- The first time, this is said and has to be agreed to. Nothing is sent
-- until a question is asked.
--
-- What Claude may do here: read files, list them and search them. It is
-- given no way to change a file or run a command, and none of the tools
-- and connectors set up for Claude Code elsewhere. To let it do more,
-- carry on in a terminal (`t`, once it has answered): there it is Claude
-- Code as you know it, asking before it changes anything.
--
-- Keys, on the answer:
--   a    ask more, in the same conversation
--   t    carry the conversation on in a terminal
--   y    copy the answer      ctrl+c  stop      esc  put it away
-- `g A` brings the last answer back.
--
-- Where there is no answer because Claude Code is not signed in, or its
-- login has run out, the keys are others: `s` signs in, in a terminal, and
-- `r` asks the same again. `r` is there after any failure, and after a stop.

-- A DHD from before plugins could leave a program running cannot do this,
-- and says so here, not at the first question.
if not (dhd.job and dhd.json) then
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

-- What Claude is told of where it is, with each question.
local function briefing(ctx, cwd)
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
    return table.concat(words, " ")
end

-- One line for something Claude did, such as "Read notes/todo.txt".
local function describe(block, cwd)
    local input = type(block.input) == "table" and block.input or {}
    local about = input.file_path or input.pattern or input.path or ""
    about = from_here(about, cwd)
    if input.pattern and input.path then
        about = about .. " in " .. from_here(input.path, cwd)
    end
    local line = "· " .. tostring(block.name or "Tool") .. " " .. about
    return (line:gsub("%s+$", ""))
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
ask = function(ctx, question, earlier)
    local talk = {
        cwd = earlier and earlier.cwd or ctx.cwd,
        session = earlier and earlier.session,
        text = (earlier and earlier.text:gsub("%s+$", "") .. "\n\n" or "") .. "› " .. question .. "\n\n",
        running = true,
    }
    -- What is shown is kept, to be shown again above the next answer.
    local function say(text)
        talk.text = talk.text .. text
        return text
    end
    -- What sets a new paragraph apart from what is there.
    local function gap()
        if talk.text:sub(-2) == "\n\n" then
            return ""
        end
        return talk.text:sub(-1) == "\n" and "\n" or "\n\n"
    end
    -- What puts a line of its own after what is there.
    local function new_line()
        return talk.text:sub(-1) == "\n" and "" or "\n\n"
    end
    -- `failed` is why, once it has.
    local written, failed, seen = false, nil, {}

    local words = {
        claude, "-p",
        "--output-format", "stream-json", "--verbose", "--include-partial-messages",
        "--tools", tools,
        -- None of the tools and connectors set up elsewhere.
        "--strict-mcp-config",
        "--append-system-prompt", briefing(ctx, talk.cwd),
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
            return nil
        end
        if type(event.session_id) == "string" then
            talk.session = event.session_id
        end
        if event.type == "stream_event" and type(event.event) == "table" then
            local inner = event.event
            local block, delta = inner.content_block, inner.delta
            if inner.type == "content_block_start" and type(block) == "table" and block.type == "text" then
                return say(gap())
            elseif inner.type == "content_block_delta" and type(delta) == "table" and delta.type == "text_delta" then
                written = true
                return say(delta.text or "")
            end
        elseif event.type == "assistant" and type(event.message) == "table" then
            -- What it looked at, a line each.
            local lines = ""
            for _, block in ipairs(event.message.content or {}) do
                if type(block) == "table" and block.type == "tool_use" and not seen[block.id] then
                    seen[block.id or #seen] = true
                    lines = lines .. describe(block, talk.cwd) .. "\n"
                end
            end
            if lines ~= "" then
                return say(new_line() .. lines)
            end
        elseif event.type == "result" then
            if event.is_error then
                failed = tostring(event.result or event.subtype or "It failed")
                return say(new_line() .. "[" .. failed .. "]\n")
            elseif not written and type(event.result) == "string" then
                return say(gap() .. event.result)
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
            ask(now, question, earlier)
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
        talk.running = false
        local said = ""
        if result.stopped then
            said = new_line() .. "[Stopped]\n"
        elseif result.code ~= 0 and not failed then
            failed = result.stderr:gsub("^%s+", "")
            failed = failed:gsub("%s+$", "")
            if failed == "" then
                failed = "Claude Code ended with code " .. tostring(result.code)
            end
            said = new_line() .. "[" .. failed .. "]\n"
        end
        if result.stopped then
            dhd.keys(talk.job, talk.session and { again, more, terminal } or { again })
        elseif not failed then
            dhd.keys(talk.job, { more, terminal })
        elseif wants_signing_in(failed) then
            dhd.error("Claude Code is not signed in")
            dhd.keys(talk.job, { sign_in, again })
            said = said .. "\nClaude Code is not signed in, or its login has run out. Press s to sign in, in a "
                .. "terminal, and then r to ask again.\n"
        else
            dhd.error("Claude: " .. (failed:match("[^\n]+") or failed))
            dhd.keys(talk.job, { again })
        end
        return say(said)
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
    last = talk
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
