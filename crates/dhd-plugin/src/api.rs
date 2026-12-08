//! The global `dhd` table that plugins see.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Duration;

use mlua::{Function, Lua, Table, Value};

use crate::{
    Choice, Command, Deadline, EVENTS, Effect, Place, Previewer, State, Waiting, exec, lua_path,
    rust_path,
};

/// How long `dhd.exec` waits for a program unless told otherwise.
const EXEC_TIMEOUT: Duration = Duration::from_secs(5);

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
    dhd.set("prompt", lua.create_function(prompt)?)?;
    dhd.set("pick", lua.create_function(pick)?)?;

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

    lua.globals().set("dhd", dhd)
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
    let mut state = lua.app_data_mut::<State>().expect("state is set");
    if !state.places.iter().any(|known| known.path == path) {
        state.places.push(Place { name, path });
    }
    Ok(())
}

/// Puts a question to the user for the running command and gives back the
/// number it goes out under.
fn ask(lua: &Lua, what: &str, run: Function, values: Vec<Value>) -> mlua::Result<u64> {
    let mut state = lua.app_data_mut::<State>().expect("state is set");
    if !state.in_command {
        return fail(format!("{what} can only be used from a command"));
    }
    state.asked += 1;
    let id = state.asked;
    state.waiting = Some(Waiting { id, run, values });
    Ok(id)
}

/// Text for the user out of a field that may be missing.
fn shown(spec: &Table, key: &str) -> mlua::Result<String> {
    Ok(spec
        .get::<Option<mlua::LuaString>>(key)?
        .map(|text| text.to_string_lossy())
        .unwrap_or_default())
}

/// `dhd.prompt { title = …, default = …, run = function(text, ctx) … end }`
fn prompt(lua: &Lua, spec: Table) -> mlua::Result<()> {
    let what = "dhd.prompt";
    let run: Function = required(&spec, "run", what)?;
    let title = shown(&spec, "title")?;
    let default = shown(&spec, "default")?;
    let id = ask(lua, what, run, Vec::new())?;
    effect(lua, Effect::Prompt { id, title, default })
}

/// `dhd.pick { title = …, items = { "one", { label = …, detail = …, value = … } },
/// run = function(value, ctx) … end }`
fn pick(lua: &Lua, spec: Table) -> mlua::Result<()> {
    let what = "dhd.pick";
    let run: Function = required(&spec, "run", what)?;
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
    effect(lua, Effect::Pick { id, title, items })
}

/// `dhd.command { name = …, title = …, key = …, run = function(ctx) … end }`
fn command(lua: &Lua, spec: Table) -> mlua::Result<()> {
    let what = "dhd.command";
    let plugin = loading(lua, what)?;
    let name = checked_name(&spec, what)?;
    let run: Function = required(&spec, "run", what)?;
    let title = spec.get::<Option<String>>("title")?;
    let key = spec.get::<Option<String>>("key")?;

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
