//! The global `dhd` table that plugins see.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Arc;
use std::time::Duration;

use mlua::{Function, Lua, Table, Value};

use crate::jobs::Shared;
use crate::{
    Choice, Command, Deadline, EVENTS, Effect, Job, JobKey, Place, Previewer, State, Update,
    Waiting, exec, lua_path, rust_path,
};

/// How long `dhd.exec` waits for a program unless told otherwise.
const EXEC_TIMEOUT: Duration = Duration::from_secs(5);
/// How many letters of a tag given with `dhd.tag` are shown beside a row.
const TAG_LETTERS: usize = 4;

fn fail<T>(message: impl std::fmt::Display) -> mlua::Result<T> {
    Err(mlua::Error::runtime(message))
}

pub fn install(lua: &Lua, dir: &Path, deadline: &Deadline) -> mlua::Result<()> {
    let dhd = lua.create_table()?;
    dhd.set("version", env!("CARGO_PKG_VERSION"))?;
    dhd.set("plugin_dir", lua_path(lua, dir)?)?;

    dhd.set("command", lua.create_function(command)?)?;
    dhd.set("previewer", lua.create_function(previewer)?)?;
    dhd.set("on", lua.create_function(on)?)?;
    dhd.set("place", lua.create_function(place)?)?;
    dhd.set(
        "mark",
        lua.create_function(|lua, paths: Table| {
            let mut marked = Vec::new();
            for path in paths.sequence_values::<mlua::LuaString>() {
                marked.push(resolve(lua, &path?));
            }
            effect(lua, Effect::Mark(marked))
        })?,
    )?;
    dhd.set(
        "segment",
        lua.create_function(|lua, (name, text): (String, Option<mlua::LuaString>)| {
            let text = text
                .map(|text| text.to_string_lossy())
                .filter(|text| !text.trim().is_empty());
            effect(lua, Effect::Segment { name, text })
        })?,
    )?;
    dhd.set(
        "tag",
        lua.create_function(|lua, (name, tags): (String, Option<Table>)| {
            let mut tagged = Vec::new();
            let tags = match tags {
                Some(tags) => tags,
                None => lua.create_table()?,
            };
            for pair in tags.pairs::<mlua::LuaString, mlua::Value>() {
                let (path, text) = pair?;
                let text = match text {
                    mlua::Value::String(text) => text.to_string_lossy(),
                    mlua::Value::Integer(number) => number.to_string(),
                    _ => return fail("dhd.tag: what is shown beside a path is a string"),
                };
                // A row has room for a few letters and no more.
                let text: String = text.trim().chars().take(TAG_LETTERS).collect();
                if !text.is_empty() {
                    tagged.push((resolve(lua, &path), text));
                }
            }
            // In an order that does not change from one run to the next.
            tagged.sort();
            effect(lua, Effect::Tags { name, tags: tagged })
        })?,
    )?;
    // Asked with a function for the answer, a question returns at once.
    // Asked without, the command waits there: it is a coroutine, and
    // yields until the answer is in.
    let waiting: Function = lua
        .load(
            r#"
            local ask, yield = ...
            return function(...)
                if ask(...) then
                    return yield()
                end
            end
            "#,
        )
        .set_name("=dhd")
        .into_function()?;
    let coroutine: Table = lua.globals().get("coroutine")?;
    let pause: Function = coroutine.get("yield")?;
    dhd.set(
        "prompt",
        waiting.call::<Function>((lua.create_function(prompt)?, pause.clone()))?,
    )?;
    dhd.set(
        "pick",
        waiting.call::<Function>((lua.create_function(pick)?, pause))?,
    )?;

    dhd.set(
        "notify",
        lua.create_function(|lua, text: Value| effect(lua, Effect::Notify(text.to_string()?)))?,
    )?;
    dhd.set(
        "error",
        lua.create_function(|lua, text: Value| effect(lua, Effect::Error(text.to_string()?)))?,
    )?;
    dhd.set(
        "cd",
        lua.create_function(|lua, path: mlua::LuaString| {
            effect(lua, Effect::GoTo(resolve(lua, &path)))
        })?,
    )?;
    dhd.set(
        "reveal",
        lua.create_function(|lua, path: mlua::LuaString| {
            effect(lua, Effect::Reveal(resolve(lua, &path)))
        })?,
    )?;
    dhd.set(
        "open",
        lua.create_function(|lua, path: mlua::LuaString| {
            effect(lua, Effect::Open(resolve(lua, &path)))
        })?,
    )?;
    dhd.set(
        "run",
        lua.create_function(|lua, name: String| effect(lua, Effect::Run(name)))?,
    )?;
    dhd.set(
        "clipboard",
        lua.create_function(|lua, text: mlua::LuaString| {
            effect(lua, Effect::Clipboard(text.to_string_lossy()))
        })?,
    )?;

    dhd.set("list", lua.create_function(list)?)?;

    let limit = deadline.clone();
    dhd.set(
        "exec",
        lua.create_function(move |lua, spec: Table| {
            let command = program(lua, &spec, "dhd.exec")?;
            let asked = spec
                .get::<Option<f64>>("timeout")?
                .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
                .map_or(EXEC_TIMEOUT, Duration::from_secs_f64);
            // Never longer than the plugin itself has left.
            let timeout = asked.min(limit.remaining());
            match exec::run(command, timeout) {
                Ok(output) => {
                    let result = lua.create_table()?;
                    result.set("code", output.code)?;
                    result.set("stdout", lua.create_string(&output.stdout)?)?;
                    result.set("stderr", lua.create_string(&output.stderr)?)?;
                    Ok((Value::Table(result), None))
                }
                Err(message) => Ok((Value::Nil, Some(message))),
            }
        })?,
    )?;
    dhd.set(
        "spawn",
        lua.create_function(|lua, spec: Table| {
            let command = program(lua, &spec, "dhd.spawn")?;
            Ok(match exec::spawn(command) {
                Ok(()) => (Value::Boolean(true), None),
                Err(message) => (Value::Nil, Some(message)),
            })
        })?,
    )?;

    dhd.set("job", lua.create_function(job)?)?;
    dhd.set(
        "stop",
        lua.create_function(|lua, id: u64| Ok(jobs(lua).stop(id)))?,
    )?;
    dhd.set(
        "show",
        lua.create_function(|lua, id: u64| effect(lua, Effect::ShowJob(id)))?,
    )?;
    dhd.set(
        "output",
        lua.create_function(|lua, (id, text): (u64, mlua::LuaString)| {
            let known = {
                let mut state = lua.app_data_mut::<State>().expect("state is set");
                let known = state.jobs.contains_key(&id);
                if known {
                    state.rewrote = Some(id);
                }
                known
            };
            if known {
                jobs(lua).tell([Update::Rewrite {
                    id,
                    text: text.to_string_lossy(),
                }]);
            }
            Ok(known)
        })?,
    )?;
    dhd.set(
        "keys",
        lua.create_function(|lua, (id, listed): (u64, Option<Table>)| {
            let (keys, runs) = job_keys(listed, "dhd.keys")?;
            let known = match lua
                .app_data_mut::<State>()
                .expect("state is set")
                .jobs
                .get_mut(&id)
            {
                Some(job) => {
                    job.keys = runs;
                    true
                }
                None => false,
            };
            if known {
                jobs(lua).tell([Update::Keys { id, keys }]);
            }
            Ok(known)
        })?,
    )?;

    let json = lua.create_table()?;
    json.set(
        "decode",
        lua.create_function(|lua, text: mlua::LuaString| {
            Ok(
                match serde_json::from_slice::<serde_json::Value>(&text.as_bytes()) {
                    Ok(value) => (from_json(lua, value)?, None),
                    Err(error) => (Value::Nil, Some(error.to_string())),
                },
            )
        })?,
    )?;
    dhd.set("json", json)?;

    lua.globals().set("dhd", dhd)
}

/// The programs plugins have running.
fn jobs(lua: &Lua) -> Arc<Shared> {
    lua.app_data_ref::<Arc<Shared>>()
        .expect("jobs are set")
        .clone()
}

/// What JSON says, as Lua has it: a list from an array, a table from an
/// object. `null` is `nil`, so a field that is null is one that is not
/// there.
fn from_json(lua: &Lua, value: serde_json::Value) -> mlua::Result<Value> {
    use serde_json::Value as Json;
    Ok(match value {
        Json::Null => Value::Nil,
        Json::Bool(flag) => Value::Boolean(flag),
        Json::Number(number) => match number.as_i64() {
            Some(whole) => Value::Integer(whole),
            None => Value::Number(number.as_f64().unwrap_or(f64::NAN)),
        },
        Json::String(text) => Value::String(lua.create_string(&text)?),
        Json::Array(items) => {
            let list = lua.create_table_with_capacity(items.len(), 0)?;
            for (index, item) in items.into_iter().enumerate() {
                list.raw_set(index + 1, from_json(lua, item)?)?;
            }
            Value::Table(list)
        }
        Json::Object(fields) => {
            let table = lua.create_table_with_capacity(0, fields.len())?;
            for (name, field) in fields {
                table.raw_set(name, from_json(lua, field)?)?;
            }
            Value::Table(table)
        }
    })
}

/// `{ { key = …, title = …, run = function(ctx) … end }, … }`: the keys the
/// output of a job answers to, and what each does.
fn job_keys(listed: Option<Table>, what: &str) -> mlua::Result<(Vec<JobKey>, Vec<Function>)> {
    let mut keys = Vec::new();
    let mut runs = Vec::new();
    for entry in listed
        .iter()
        .flat_map(|listed| listed.sequence_values::<Table>())
    {
        let entry = entry?;
        let key: String = required(&entry, "key", what)?;
        runs.push(required::<Function>(&entry, "run", what)?);
        keys.push(JobKey {
            title: match shown(&entry, "title")? {
                title if title.is_empty() => key.clone(),
                title => title,
            },
            key,
        });
    }
    Ok((keys, runs))
}

/// `dhd.job { "make", "-j8", title = …, show = true, text = …, input = …,
/// line = function(line) … end, done = function(result) … end,
/// keys = { { key = …, title = …, run = function(ctx) … end } } }`: starts a
/// program and leaves it running. Gives back its number, or nothing and
/// what went wrong.
fn job(lua: &Lua, spec: Table) -> mlua::Result<(Value, Option<String>)> {
    let what = "dhd.job";
    {
        let state = lua.app_data_ref::<State>().expect("state is set");
        if state.loading.is_some() {
            return fail(format!("{what} cannot be used while the plugin loads"));
        }
        if state.previewing {
            return fail(format!("{what} cannot be used from a previewer"));
        }
    }
    let command = program(lua, &spec, what)?;
    let title = match shown(&spec, "title")? {
        title if title.trim().is_empty() => Path::new(command.get_program())
            .file_name()
            .unwrap_or(command.get_program())
            .to_string_lossy()
            .into_owned(),
        title => title,
    };
    let input = spec
        .get::<Option<mlua::LuaString>>("input")?
        .map(|input| input.as_bytes().to_vec());

    let (keys, runs) = job_keys(spec.get("keys")?, what)?;

    let job = Job {
        title: title.clone(),
        cwd: command.get_current_dir().map(Path::to_path_buf),
        running: true,
        line: spec.get("line")?,
        done: spec.get("done")?,
        keys: runs,
        deaf: false,
    };
    let show = spec.get::<Option<bool>>("show")?.unwrap_or(false);
    let text = shown(&spec, "text")?;
    let shared = jobs(lua);
    match shared.start(command, input) {
        Ok(id) => {
            lua.app_data_mut::<State>()
                .expect("state is set")
                .jobs
                .insert(id, job);
            shared.tell([Update::Started {
                id,
                title,
                show,
                text,
                keys,
            }]);
            Ok((Value::Integer(id as i64), None))
        }
        Err(message) => Ok((Value::Nil, Some(message))),
    }
}

fn effect(lua: &Lua, effect: Effect) -> mlua::Result<()> {
    lua.app_data_mut::<State>()
        .expect("state is set")
        .effects
        .push(effect);
    Ok(())
}

/// A path from a plugin. A relative one is taken from the folder the command
/// was run in.
fn resolve(lua: &Lua, path: &mlua::LuaString) -> PathBuf {
    let path = rust_path(path);
    let state = lua.app_data_ref::<State>().expect("state is set");
    match &state.cwd {
        Some(cwd) => cwd.join(path),
        None => path,
    }
}

/// `{ "git", "status", cwd = "/somewhere" }` as a program to run.
fn program(lua: &Lua, spec: &Table, what: &str) -> mlua::Result<process::Command> {
    let mut parts = Vec::new();
    for part in spec.sequence_values::<mlua::LuaString>() {
        parts.push(OsString::from_vec(part?.as_bytes().to_vec()));
    }
    let Some((name, arguments)) = parts.split_first() else {
        return fail(format!(
            "{what}: give the program and its arguments as a list"
        ));
    };
    let mut command = process::Command::new(name);
    command.args(arguments);

    let cwd = match spec.get::<Option<mlua::LuaString>>("cwd")? {
        Some(cwd) => Some(resolve(lua, &cwd)),
        None => lua
            .app_data_ref::<State>()
            .expect("state is set")
            .cwd
            .clone(),
    };
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    // `env = { NAME = "value", OTHER = false }`: set for the program, or
    // with `false`, taken away from it.
    if let Some(env) = spec.get::<Option<Table>>("env")? {
        for pair in env.pairs::<mlua::LuaString, Value>() {
            let (name, value) = pair?;
            let name = OsString::from_vec(name.as_bytes().to_vec());
            match value {
                Value::Boolean(false) => {
                    command.env_remove(name);
                }
                Value::String(value) => {
                    command.env(name, OsString::from_vec(value.as_bytes().to_vec()));
                }
                other => {
                    command.env(name, other.to_string()?);
                }
            }
        }
    }
    Ok(command)
}

/// The plugin being loaded. Registering is only possible while loading, so
/// the list of commands cannot change under the front end.
fn loading(lua: &Lua, what: &str) -> mlua::Result<String> {
    match &lua.app_data_ref::<State>().expect("state is set").loading {
        Some(plugin) => Ok(plugin.clone()),
        None => fail(format!("{what} can only be used while the plugin loads")),
    }
}

fn required<T: mlua::FromLua>(spec: &Table, key: &str, what: &str) -> mlua::Result<T> {
    match spec.get::<Option<T>>(key)? {
        Some(value) => Ok(value),
        None => fail(format!("{what}: {key} is missing")),
    }
}

fn valid_name(name: &str) -> bool {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(allowed)
}

fn checked_name(spec: &Table, what: &str) -> mlua::Result<String> {
    let name: String = required(spec, "name", what)?;
    if valid_name(&name) {
        Ok(name)
    } else {
        fail(format!(
            "{what}: the name {name:?} must be lower-case letters, digits, - and _, starting with a letter"
        ))
    }
}

/// `dhd.list(path)`: what is in a folder, by name: a list of
/// `{ name, path, is_dir, size }`, or nil and what went wrong.
fn list(lua: &Lua, path: mlua::LuaString) -> mlua::Result<(Value, Option<String>)> {
    let folder = resolve(lua, &path);
    let entries = match std::fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) => return Ok((Value::Nil, Some(error.to_string()))),
    };
    let mut found: Vec<(OsString, PathBuf, bool, u64)> = entries
        .flatten()
        .map(|entry| {
            // Followed, so a link to a folder counts as a folder.
            let meta = std::fs::metadata(entry.path()).ok();
            (
                entry.file_name(),
                entry.path(),
                meta.as_ref().is_some_and(std::fs::Metadata::is_dir),
                meta.map_or(0, |meta| meta.len()),
            )
        })
        .collect();
    found.sort();
    let listed = lua.create_table()?;
    for (name, path, is_dir, size) in found {
        let entry = lua.create_table()?;
        entry.set("name", lua_path(lua, Path::new(&name))?)?;
        entry.set("path", lua_path(lua, &path)?)?;
        entry.set("is_dir", is_dir)?;
        entry.set("size", size)?;
        listed.push(entry)?;
    }
    Ok((Value::Table(listed), None))
}

/// `dhd.on("cd", function(ctx) … end)`: be told when something happens.
fn on(lua: &Lua, (event, run): (String, Function)) -> mlua::Result<()> {
    let what = "dhd.on";
    let plugin = loading(lua, what)?;
    if !EVENTS.contains(&event.as_str()) {
        return fail(format!(
            "{what}: there is no event {event:?}; there is {}",
            EVENTS.join(", ")
        ));
    }
    lua.app_data_mut::<State>()
        .expect("state is set")
        .handlers
        .push((event, plugin, run));
    Ok(())
}

/// `dhd.place { name = …, path = … }`: add a folder to the sidebar. `~`
/// stands for the home folder.
fn place(lua: &Lua, spec: Table) -> mlua::Result<()> {
    let what = "dhd.place";
    loading(lua, what)?;
    let given: mlua::LuaString = required(&spec, "path", what)?;
    let mut path = rust_path(&given);
    if let Ok(rest) = path.strip_prefix("~") {
        let Some(home) = std::env::var_os("HOME") else {
            return fail(format!("{what}: there is no home folder for ~"));
        };
        path = PathBuf::from(home).join(rest);
    }
    if !path.is_absolute() {
        return fail(format!(
            "{what}: {:?} must be a whole path, from / or ~",
            path.display().to_string()
        ));
    }
    let name = match spec.get::<Option<mlua::LuaString>>("name")? {
        Some(name) => name.to_string_lossy(),
        None => path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ),
    };
    let group = spec
        .get::<Option<mlua::LuaString>>("group")?
        .map(|group| group.to_string_lossy().trim().to_string())
        .filter(|group| !group.is_empty());
    let mut state = lua.app_data_mut::<State>().expect("state is set");
    if !state.places.iter().any(|known| known.path == path) {
        state.places.push(Place { name, path, group });
    }
    Ok(())
}

/// Puts a question to the user for the running command and gives back the
/// number it goes out under.
fn ask(lua: &Lua, what: &str, run: Option<Function>, values: Vec<Value>) -> mlua::Result<u64> {
    let mut state = lua.app_data_mut::<State>().expect("state is set");
    if !state.in_command {
        return fail(format!("{what} can only be used from a command"));
    }
    state.asked += 1;
    let id = state.asked;
    state.waiting = Some(Waiting {
        id,
        run,
        thread: None,
        values,
    });
    Ok(id)
}

/// Text for the user out of a field that may be missing.
fn shown(spec: &Table, key: &str) -> mlua::Result<String> {
    Ok(spec
        .get::<Option<mlua::LuaString>>(key)?
        .map(|text| text.to_string_lossy())
        .unwrap_or_default())
}

/// The question's own table, or one made of the two plain arguments of
/// the short form: `dhd.prompt("Name:", "untitled")`.
fn spec_of(lua: &Lua, first: Value, second: Value, key: &str, what: &str) -> mlua::Result<Table> {
    match first {
        Value::Table(spec) => Ok(spec),
        Value::String(title) => {
            let spec = lua.create_table()?;
            spec.set("title", title)?;
            spec.set(key, second)?;
            Ok(spec)
        }
        _ => fail(format!("{what}: give a title, or a table")),
    }
}

/// `dhd.prompt { title = …, default = …, run = function(text, ctx) … end }`,
/// or, to wait for the text: `local text = dhd.prompt("Title", "default")`.
/// Gives back whether the command is to wait for the answer.
fn prompt(lua: &Lua, (first, second): (Value, Value)) -> mlua::Result<bool> {
    let what = "dhd.prompt";
    let spec = spec_of(lua, first, second, "default", what)?;
    let run: Option<Function> = spec.get("run")?;
    let waits = run.is_none();
    let title = shown(&spec, "title")?;
    let default = shown(&spec, "default")?;
    let id = ask(lua, what, run, Vec::new())?;
    effect(lua, Effect::Prompt { id, title, default })?;
    Ok(waits)
}

/// `dhd.pick { title = …, items = { "one", { label = …, detail = …, value = … } },
/// run = function(value, ctx) … end }`, or, to wait for the choice:
/// `local value = dhd.pick("Title", { … })`. Gives back whether the command
/// is to wait for the answer.
fn pick(lua: &Lua, (first, second): (Value, Value)) -> mlua::Result<bool> {
    let what = "dhd.pick";
    let spec = spec_of(lua, first, second, "items", what)?;
    let run: Option<Function> = spec.get("run")?;
    let waits = run.is_none();
    let title = shown(&spec, "title")?;
    let listed: Table = required(&spec, "items", what)?;
    let mut items = Vec::new();
    let mut values = Vec::new();
    for item in listed.sequence_values::<Value>() {
        match item? {
            Value::Table(row) => {
                let Some(label) = row.get::<Option<mlua::LuaString>>("label")? else {
                    return fail(format!("{what}: an item has no label"));
                };
                let value: Value = row.get("value")?;
                // A row with no value of its own stands for its label.
                values.push(if value.is_nil() {
                    Value::String(label.clone())
                } else {
                    value
                });
                items.push(Choice {
                    label: label.to_string_lossy(),
                    detail: shown(&row, "detail")?,
                });
            }
            Value::String(text) => {
                items.push(Choice {
                    label: text.to_string_lossy(),
                    detail: String::new(),
                });
                values.push(Value::String(text));
            }
            other => {
                items.push(Choice {
                    label: other.to_string()?,
                    detail: String::new(),
                });
                values.push(other);
            }
        }
    }
    let id = ask(lua, what, run, values)?;
    effect(lua, Effect::Pick { id, title, items })?;
    Ok(waits)
}

/// `dhd.command { name = …, title = …, key = …, run = function(ctx) … end }`
fn command(lua: &Lua, spec: Table) -> mlua::Result<()> {
    let what = "dhd.command";
    let plugin = loading(lua, what)?;
    let name = checked_name(&spec, what)?;
    let run: Function = required(&spec, "run", what)?;
    let title = spec.get::<Option<String>>("title")?;
    let key = spec.get::<Option<String>>("key")?;
    // `menu = true` puts it in the menu of every file and folder; a list
    // of endings, in the menu of files that end so.
    let menu = match spec.get::<Value>("menu")? {
        Value::Nil | Value::Boolean(false) => crate::InMenu::Never,
        Value::Boolean(true) => crate::InMenu::Always,
        Value::Table(endings) => {
            let endings: Vec<String> = endings
                .sequence_values::<String>()
                .collect::<mlua::Result<Vec<String>>>()?
                .iter()
                .map(|ending| ending.trim_start_matches('.').to_lowercase())
                .filter(|ending| !ending.is_empty())
                .collect();
            if endings.is_empty() {
                return fail(format!(
                    "{what}: menu is true, or a list of endings such as {{ \"md\" }}"
                ));
            }
            crate::InMenu::Endings(endings)
        }
        _ => {
            return fail(format!(
                "{what}: menu is true, or a list of endings such as {{ \"md\" }}"
            ));
        }
    };

    let mut state = lua.app_data_mut::<State>().expect("state is set");
    if state.reserved.contains(&name) {
        return fail(format!("{what}: {name:?} is the name of a built-in action"));
    }
    if let Some((taken, _)) = state.commands.iter().find(|(known, _)| known.name == name) {
        return fail(format!(
            "{what}: {name:?} is already registered by the {} plugin",
            taken.plugin
        ));
    }
    state.commands.push((
        Command {
            title: title.unwrap_or_else(|| name.clone()),
            name,
            key,
            plugin,
            menu,
        },
        run,
    ));
    Ok(())
}

/// `dhd.previewer { name = …, extensions = { "md" }, names = { "Makefile" },
/// preview = function(file) … end }`
fn previewer(lua: &Lua, spec: Table) -> mlua::Result<()> {
    let what = "dhd.previewer";
    let plugin = loading(lua, what)?;
    let name = checked_name(&spec, what)?;
    let preview: Function = required(&spec, "preview", what)?;

    let list = |key: &str| -> mlua::Result<Vec<String>> {
        match spec.get::<Option<Table>>(key)? {
            Some(table) => table.sequence_values::<String>().collect(),
            None => Ok(Vec::new()),
        }
    };
    let extensions: Vec<String> = list("extensions")?
        .iter()
        .map(|extension| extension.trim_start_matches('.').to_lowercase())
        .filter(|extension| !extension.is_empty())
        .collect();
    let names = list("names")?;
    if extensions.is_empty() && names.is_empty() {
        return fail(format!(
            "{what}: say which files {name:?} is for with extensions or names"
        ));
    }

    let mut state = lua.app_data_mut::<State>().expect("state is set");
    if let Some((taken, _)) = state
        .previewers
        .iter()
        .find(|(known, _)| known.name == name)
    {
        return fail(format!(
            "{what}: {name:?} is already registered by the {} plugin",
            taken.plugin
        ));
    }
    state.previewers.push((
        Previewer {
            name,
            plugin,
            extensions,
            names,
        },
        preview,
    ));
    Ok(())
}
