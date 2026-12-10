use std::fs;
use std::time::Instant;

use tempfile::TempDir;

use super::*;

/// A plugin folder holding the given files.
fn plugins(files: &[(&str, &str)]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, source) in files {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    dir
}

fn host(files: &[(&str, &str)]) -> (Host, TempDir) {
    let dir = plugins(files);
    let host = Host::start(dir.path(), &["refresh", "quit"]);
    (host, dir)
}

fn context(cwd: &str) -> Context {
    Context {
        cwd: PathBuf::from(cwd),
        ..Context::default()
    }
}

#[test]
fn no_plugins_means_no_lua() {
    let dir = tempfile::tempdir().unwrap();
    for host in [
        Host::start(dir.path(), &[]),
        Host::start(&dir.path().join("missing"), &[]),
    ] {
        assert!(host.requests.is_none());
        assert!(host.commands().is_empty() && host.errors().is_empty());
        assert!(host.run("anything", Context::default()).is_err());
    }
}

#[test]
fn commands_are_registered_in_load_order() {
    let (host, _dir) = host(&[
        (
            "b.lua",
            r#"dhd.command { name = "second", run = function() end }"#,
        ),
        (
            "a/init.lua",
            r#"dhd.command { name = "first", title = "The first", key = "g 1", run = function() end }"#,
        ),
        (".hidden.lua", "error('never loaded')"),
        ("notes.txt", "not a plugin"),
        ("empty/readme", "a folder without init.lua"),
    ]);
    assert_eq!(host.errors(), &[] as &[String]);
    assert_eq!(
        host.commands(),
        [
            Command {
                name: "first".into(),
                title: "The first".into(),
                key: Some("g 1".into()),
                plugin: "a".into(),
                menu: InMenu::Never,
            },
            Command {
                name: "second".into(),
                title: "second".into(),
                key: None,
                plugin: "b".into(),
                menu: InMenu::Never,
            },
        ]
    );
}

#[test]
fn a_command_sees_the_context_and_asks_for_effects() {
    let (host, _dir) = host(&[(
        "tour.lua",
        r#"
        dhd.command {
            name = "tour",
            run = function(ctx)
                dhd.notify(ctx.cwd .. " " .. tostring(ctx.hovered) .. " " .. #ctx.selected)
                dhd.notify(ctx.selected[2])
                dhd.notify(ctx.show_hidden)
                dhd.cd("sub")
                dhd.cd("/abs")
                dhd.reveal("sub/file")
                if ctx.hovered then dhd.open(ctx.hovered) end
                dhd.run("refresh")
                dhd.clipboard(ctx.cwd)
                dhd.error(42)
            end,
        }
        "#,
    )]);
    let effects = host.run(
        "tour",
        Context {
            cwd: "/base".into(),
            hovered: Some("/base/one".into()),
            selected: vec!["/base/one".into(), "/base/two".into()],
            show_hidden: true,
            detail: Vec::new(),
        },
    );
    assert_eq!(
        effects,
        Ok(vec![
            Effect::Notify("/base /base/one 2".into()),
            Effect::Notify("/base/two".into()),
            Effect::Notify("true".into()),
            Effect::GoTo("/base/sub".into()),
            Effect::GoTo("/abs".into()),
            Effect::Reveal("/base/sub/file".into()),
            Effect::Open("/base/one".into()),
            Effect::Run("refresh".into()),
            Effect::Clipboard("/base".into()),
            Effect::Error("42".into()),
        ])
    );

    // Nothing is left over for the next run.
    let again = host.run("tour", context("/other")).unwrap();
    assert_eq!(again[0], Effect::Notify("/other nil 0".into()));
    assert_eq!(again.len(), 9);
}

#[test]
fn a_failing_command_reports_one_line_and_asks_for_nothing() {
    let (host, _dir) = host(&[(
        "bad.lua",
        r#"
        dhd.command { name = "boom", run = function() dhd.cd("/x") error("it broke") end }
        dhd.command { name = "nil-call", run = function() local t = nil; t.x() end }
        dhd.command { name = "late", run = function()
            dhd.command { name = "sneaky", run = function() end }
        end }
        "#,
    )]);
    assert_eq!(
        host.run("boom", context("/")),
        Err("boom: bad/bad.lua:2: it broke".into())
    );
    let message = host.run("nil-call", context("/")).unwrap_err();
    assert!(message.starts_with("nil-call: bad/bad.lua:3: attempt to index a nil value"));
    assert!(!message.contains('\n'));
    assert_eq!(
        host.run("late", context("/")),
        Err("late: dhd.command can only be used while the plugin loads".into())
    );
    assert_eq!(
        host.run("missing", context("/")),
        Err("missing: no such plugin command".into())
    );
    // The host is still alive after all that.
    assert_eq!(host.commands().len(), 3);
}

#[test]
fn a_broken_plugin_does_not_stop_the_others() {
    let (host, _dir) = host(&[
        ("a.lua", "this is not lua"),
        (
            "b.lua",
            "dhd.command { name = 'half', run = function() end }\nerror('gave up')",
        ),
        (
            "c.lua",
            "dhd.command { name = 'fine', run = function() end }",
        ),
        (
            "d.lua",
            "dhd.command { name = 'Bad Name', run = function() end }",
        ),
        (
            "e.lua",
            "dhd.command { name = 'refresh', run = function() end }",
        ),
        (
            "f.lua",
            "dhd.command { name = 'fine', run = function() end }",
        ),
        ("g.lua", "dhd.command { name = 'no-run' }"),
        (
            "h.lua",
            "dhd.previewer { name = 'nothing', preview = function() end }",
        ),
    ]);
    let names: Vec<&str> = host.commands().iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["half", "fine"]);

    let errors = host.errors();
    assert_eq!(errors.len(), 7, "{errors:#?}");
    assert!(
        errors[0].starts_with("plugin a: a/a.lua:1:"),
        "{}",
        errors[0]
    );
    assert_eq!(errors[1], "plugin b: b/b.lua:2: gave up");
    assert!(errors[2].contains("must be lower-case letters"));
    assert!(errors[3].ends_with("\"refresh\" is the name of a built-in action"));
    assert!(errors[4].ends_with("\"fine\" is already registered by the c plugin"));
    assert!(errors[5].ends_with("dhd.command: run is missing"));
    assert!(errors[6].contains("say which files \"nothing\" is for"));
}

#[test]
fn previewers_are_matched_by_ending_or_name() {
    let (host, dir) = host(&[(
        "views.lua",
        r#"
        dhd.previewer {
            name = "notes",
            extensions = { ".MD", "tar.zst" },
            names = { "Makefile" },
            preview = function(file)
                if file.name == "skip.md" then return nil end
                if file.name == "pic.md" then return { image = "thumb.png" } end
                if file.name == "note.md" then return { message = "Nothing to see" } end
                if file.name == "odd.md" then return 7 end
                if file.name == "bare.md" then return {} end
                if file.name == "Makefile" then return "plain" end
                return { text = file.path .. " " .. file.size, syntax = "json" }
            end,
        }
        dhd.previewer { name = "second", extensions = { "md" }, preview = function() return "no" end }
        "#,
    )]);
    assert_eq!(host.errors(), &[] as &[String]);
    assert_eq!(host.previewers().len(), 2);

    let wanted = |name: &str| host.previewer_for(Path::new("/somewhere").join(name).as_path());
    assert_eq!(wanted("README.md"), Some(0), "the first registered wins");
    assert_eq!(wanted("loud.MD"), Some(0));
    assert_eq!(wanted("backup.tar.zst"), Some(0));
    assert_eq!(wanted("Makefile"), Some(0));
    assert_eq!(wanted("makefile"), None, "whole names are matched exactly");
    assert_eq!(wanted("md"), None);
    assert_eq!(wanted(".md"), None);
    assert_eq!(wanted("readme.mdx"), None);
    assert_eq!(wanted("zst"), None);

    let file = dir.path().join("data.md");
    fs::write(&file, "12345").unwrap();
    let ask = |name: &str| host.preview(0, &dir.path().join(name));
    assert_eq!(
        ask("data.md"),
        Ok(Some(Custom::Text {
            text: format!("{} 5", file.display()),
            syntax: Some("json".into()),
        }))
    );
    assert_eq!(
        ask("Makefile"),
        Ok(Some(Custom::Text {
            text: "plain".into(),
            syntax: None
        }))
    );
    assert_eq!(ask("skip.md"), Ok(None));
    assert_eq!(
        ask("pic.md"),
        Ok(Some(Custom::Picture(dir.path().join("thumb.png"))))
    );
    assert_eq!(
        ask("note.md"),
        Ok(Some(Custom::Message("Nothing to see".into())))
    );
    assert_eq!(ask("odd.md"), Err("notes: returned a integer".into()));
    assert_eq!(
        ask("bare.md"),
        Err("notes: returned a table without text, image or message".into())
    );
    assert_eq!(host.preview(9, &file), Err("no such previewer".into()));
}

#[test]
fn runaway_lua_is_stopped() {
    let dir = plugins(&[
        ("a.lua", "while true do end"),
        (
            "b.lua",
            "dhd.command { name = 'ok', run = function() dhd.notify('hi') end }",
        ),
    ]);
    let started = Instant::now();
    let host = Host::start(dir.path(), &[]);
    let took = started.elapsed();
    assert!(took >= LOAD_LIMIT && took < LOAD_LIMIT * 3, "{took:?}");
    assert_eq!(host.errors()[0], "plugin a: took too long and was stopped");
    // The plugins after it load as usual.
    assert_eq!(host.errors().len(), 1, "{:?}", host.errors());
    assert_eq!(
        host.run("ok", Context::default()),
        Ok(vec![Effect::Notify("hi".into())])
    );
}

#[test]
fn programs_can_be_run_with_a_time_limit() {
    let dir = plugins(&[(
        "sh.lua",
        r#"
        dhd.command { name = "echo", run = function(ctx)
            local out = assert(dhd.exec { "sh", "-c", "pwd; echo oops >&2; exit 3" })
            dhd.notify(out.stdout .. "|" .. out.stderr .. "|" .. out.code)
        end }
        dhd.command { name = "missing", run = function()
            local out, problem = dhd.exec { "dhd-no-such-program" }
            dhd.notify(tostring(out) .. ": " .. problem)
        end }
        dhd.command { name = "slow", run = function()
            local out, problem = dhd.exec { "sleep", "30", timeout = 0.2 }
            dhd.notify(tostring(out) .. ": " .. problem)
        end }
        dhd.command { name = "empty", run = function() dhd.exec {} end }
        dhd.command { name = "spawn", run = function(ctx)
            assert(dhd.spawn { "sh", "-c", "echo made > spawned.txt" })
            local ok, problem = dhd.spawn { "dhd-no-such-program" }
            dhd.notify(tostring(ok) .. ": " .. problem)
        end }
        "#,
    )]);
    let host = Host::start(dir.path(), &[]);
    assert_eq!(host.errors(), &[] as &[String]);
    let cwd = dir.path().canonicalize().unwrap();
    let here = Context {
        cwd: cwd.clone(),
        ..Context::default()
    };

    assert_eq!(
        host.run("echo", here.clone()),
        Ok(vec![Effect::Notify(format!(
            "{}\n|oops\n|3",
            cwd.display()
        ))])
    );

    let missing = host.run("missing", here.clone()).unwrap();
    let Effect::Notify(text) = &missing[0] else {
        panic!("{missing:?}")
    };
    assert!(text.starts_with("nil: dhd-no-such-program: "), "{text}");

    let started = Instant::now();
    assert_eq!(
        host.run("slow", here.clone()),
        Ok(vec![Effect::Notify("nil: sleep: stopped after 1 s".into())])
    );
    assert!(started.elapsed() < Duration::from_secs(5));

    assert_eq!(
        host.run("empty", here.clone()),
        Err("empty: dhd.exec: give the program and its arguments as a list".into())
    );

    let spawned = host.run("spawn", here).unwrap();
    let Effect::Notify(text) = &spawned[0] else {
        panic!("{spawned:?}")
    };
    assert!(text.starts_with("nil: dhd-no-such-program: "), "{text}");
    let made = cwd.join("spawned.txt");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !made.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        made.exists(),
        "the spawned program ran in the command's folder"
    );
}

#[test]
fn plugins_can_require_their_own_files() {
    let (host, _dir) = host(&[
        (
            "kit/init.lua",
            "local words = require('kit.words')\ndhd.command { name = 'say', run = function() dhd.notify(words.hello) end }",
        ),
        ("kit/words.lua", "return { hello = 'chevron seven locked' }"),
    ]);
    assert_eq!(host.errors(), &[] as &[String]);
    assert_eq!(
        host.run("say", Context::default()),
        Ok(vec![Effect::Notify("chevron seven locked".into())])
    );
}

#[test]
fn the_stamp_changes_when_plugins_do() {
    let dir = plugins(&[("a.lua", "")]);
    let before = stamp(dir.path());
    assert_eq!(before.len(), 1);
    assert_eq!(stamp(dir.path()), before);

    fs::write(dir.path().join("b.lua"), "").unwrap();
    let added = stamp(dir.path());
    assert_ne!(added, before);

    fs::remove_file(dir.path().join("a.lua")).unwrap();
    assert_ne!(stamp(dir.path()), added);
    assert!(stamp(&dir.path().join("missing")).is_empty());
}

#[test]
fn the_example_plugin_loads() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    let host = Host::start(&examples, &[]);
    assert_eq!(host.errors(), &[] as &[String]);
    assert!(
        host.commands()
            .iter()
            .any(|command| command.name == "copy-stem")
    );
    assert_eq!(host.previewer_for(Path::new("/x/library.sqlite")), Some(0));
}

#[test]
fn commands_wait_for_answers_where_they_ask() {
    let (host, _dir) = host(&[(
        "wait.lua",
        r#"
        dhd.command { name = "note", run = function(ctx)
            local text, later = dhd.prompt("Note:", "todo")
            if not text then
                dhd.notify("no note")
                return
            end
            dhd.notify(text .. " from " .. ctx.cwd .. " in " .. later.cwd)
            local where = dhd.pick("Where?", { "here", { label = "There", value = { 4, 2 } } })
            if type(where) == "table" then where = where[1] + where[2] end
            dhd.notify("picked " .. tostring(where))
            -- The table form waits too when it is given no function.
            local last = dhd.prompt { title = "Last:" }
            dhd.notify("last " .. last)
        end }
        dhd.command { name = "mixed", run = function()
            dhd.pick { title = "Then", items = { "a" }, run = function(value)
                local more = dhd.prompt("More of " .. value .. "?")
                dhd.notify(value .. more)
            end }
        end }
        dhd.command { name = "broken", run = function()
            local text = dhd.prompt("Go on")
            error("after " .. text)
        end }
        dhd.command { name = "wrong", run = function() dhd.prompt(7) end }
        dhd.on("cd", function() dhd.prompt("never") end)
        "#,
    )]);
    assert_eq!(host.errors(), &[] as &[String]);

    let asked = host.run("note", context("/a")).unwrap();
    assert_eq!(
        asked,
        [Effect::Prompt {
            id: 1,
            title: "Note:".into(),
            default: "todo".into()
        }]
    );
    // The answer carries the command on from where it stopped, to the
    // next question.
    let next = host
        .answer(1, Answer::Text("milk".into()), context("/b"))
        .unwrap();
    assert_eq!(next[0], Effect::Notify("milk from /a in /b".into()));
    assert!(
        matches!(&next[1], Effect::Pick { id: 2, title, items } if title == "Where?" && items.len() == 2)
    );
    let next = host.answer(2, Answer::Choice(1), context("/b")).unwrap();
    assert_eq!(next[0], Effect::Notify("picked 6".into()));
    assert!(matches!(&next[1], Effect::Prompt { id: 3, .. }));
    assert_eq!(
        host.answer(3, Answer::Text("word".into()), context("/b")),
        Ok(vec![Effect::Notify("last word".into())])
    );
    // It has ended: there is nothing left to answer.
    assert!(
        host.answer(3, Answer::Text("again".into()), context("/b"))
            .is_err()
    );

    // Escape gives the command nil, and it goes on to say so.
    host.run("note", context("/a")).unwrap();
    assert_eq!(
        host.answer(4, Answer::Cancelled, context("/a")),
        Ok(vec![Effect::Notify("no note".into())])
    );

    // The two forms mix: a function given for one answer may wait for the
    // next. A function is not called when its question is put away.
    host.run("mixed", context("/a")).unwrap();
    let next = host.answer(5, Answer::Choice(0), context("/a")).unwrap();
    assert!(matches!(&next[0], Effect::Prompt { id: 6, title, .. } if title == "More of a?"));
    assert_eq!(
        host.answer(6, Answer::Text("b".into()), context("/a")),
        Ok(vec![Effect::Notify("ab".into())])
    );
    host.run("mixed", context("/a")).unwrap();
    assert_eq!(host.answer(7, Answer::Cancelled, context("/a")), Ok(vec![]));

    // What goes wrong after the wait is still reported, and a question
    // still belongs to a command.
    host.run("broken", context("/a")).unwrap();
    let problem = host
        .answer(8, Answer::Text("this".into()), context("/a"))
        .unwrap_err();
    assert!(problem.ends_with("after this"), "{problem}");
    let problem = host.run("wrong", context("/a")).unwrap_err();
    assert!(
        problem.ends_with("dhd.prompt: give a title, or a table"),
        "{problem}"
    );
    let told = host.emit("cd", context("/a")).unwrap();
    assert!(
        matches!(&told[0], Effect::Error(problem) if problem.ends_with("dhd.prompt can only be used from a command")),
        "{told:?}"
    );
}

#[test]
fn commands_ask_questions_and_are_given_the_answers() {
    let (host, _dir) = host(&[(
        "ask.lua",
        r#"
        dhd.command { name = "note", run = function(ctx)
            dhd.prompt { title = "Note:", default = "todo", run = function(text, later)
                dhd.notify(text .. " in " .. later.cwd)
                dhd.pick {
                    title = "Where?",
                    items = { "here", { label = "There", detail = "far", value = { 4, 2 } }, 7 },
                    run = function(value)
                        if type(value) == "table" then value = value[1] + value[2] end
                        dhd.notify("picked " .. tostring(value))
                    end,
                }
            end }
        end }
        dhd.command { name = "twice", run = function()
            dhd.prompt { title = "first", run = function() dhd.notify("first") end }
            dhd.prompt { title = "second", run = function() error("no good") end }
        end }
        dhd.previewer { name = "nosy", extensions = { "txt" }, preview = function()
            dhd.prompt { run = function() end }
        end }
        "#,
    )]);
    assert_eq!(host.errors(), &[] as &[String]);

    let asked = host.run("note", context("/a")).unwrap();
    assert_eq!(
        asked,
        [Effect::Prompt {
            id: 1,
            title: "Note:".into(),
            default: "todo".into()
        }]
    );
    // The answer runs the rest, which may ask again.
    let next = host
        .answer(1, Answer::Text("milk".into()), context("/b"))
        .unwrap();
    assert_eq!(next[0], Effect::Notify("milk in /b".into()));
    let Effect::Pick { id, title, items } = &next[1] else {
        panic!("{next:?}");
    };
    assert_eq!((*id, title.as_str()), (2, "Where?"));
    let rows: Vec<(&str, &str)> = items
        .iter()
        .map(|item| (item.label.as_str(), item.detail.as_str()))
        .collect();
    assert_eq!(rows, [("here", ""), ("There", "far"), ("7", "")]);
    // A question is answered once.
    assert!(
        host.answer(1, Answer::Text("again".into()), context("/b"))
            .is_err()
    );
    assert_eq!(
        host.answer(2, Answer::Choice(1), context("/b")).unwrap(),
        [Effect::Notify("picked 6".into())]
    );
    assert!(host.answer(2, Answer::Choice(0), context("/b")).is_err());

    // Asked twice, the second question is the one that stands.
    let asked = host.run("twice", context("/a")).unwrap();
    assert_eq!(asked.len(), 2);
    assert!(
        host.answer(3, Answer::Text(String::new()), context("/a"))
            .is_err()
    );
    assert_eq!(
        host.answer(4, Answer::Text(String::new()), context("/a")),
        Err("ask/ask.lua:17: no good".to_string())
    );

    // Only commands may ask.
    let previewer = host.previewer_for(Path::new("/a/x.txt")).unwrap();
    let refused = host.preview(previewer, Path::new("/a/x.txt")).unwrap_err();
    assert!(
        refused.contains("can only be used from a command"),
        "{refused}"
    );
}

#[test]
fn folders_are_listed_for_plugins() {
    let (host, dir) = host(&[(
        "ls.lua",
        r#"
        dhd.command { name = "ls", run = function(ctx)
            local entries = assert(dhd.list("."))
            local seen = {}
            for _, entry in ipairs(entries) do
                seen[#seen + 1] = entry.name .. (entry.is_dir and "/" or ":" .. entry.size)
            end
            dhd.notify(table.concat(seen, " "))
            local missing, problem = dhd.list("nowhere")
            dhd.notify(tostring(missing) .. " " .. tostring(problem ~= nil))
        end }
        "#,
    )]);
    let folder = dir.path().join("stuff");
    fs::create_dir_all(folder.join("sub")).unwrap();
    fs::write(folder.join("b.txt"), "four").unwrap();
    fs::write(folder.join("a.txt"), "").unwrap();
    let context = Context {
        cwd: folder,
        ..Context::default()
    };
    assert_eq!(
        host.run("ls", context).unwrap(),
        [
            Effect::Notify("a.txt:0 b.txt:4 sub/".into()),
            Effect::Notify("nil true".into())
        ]
    );
}

#[test]
fn letters_are_put_beside_entries_under_a_name() {
    let (host, _dir) = host(&[(
        "tags.lua",
        r#"
        dhd.command { name = "tag", run = function()
            dhd.tag("git", {
                ["/a/one"] = "M",
                two = "  ?? ",
                ["/a/long"] = "ABCDEFG",
                ["/a/blank"] = "   ",
                ["/a/count"] = 7,
            })
            dhd.tag("gone", nil)
            dhd.tag("none", {})
        end }
        dhd.command { name = "odd", run = function()
            dhd.tag("git", { ["/a/one"] = true })
        end }
        dhd.on("refresh", function(ctx)
            dhd.tag("seen", { [ctx.cwd .. "/here"] = "R" })
        end)
        "#,
    )]);
    assert_eq!(host.errors(), &[] as &[String]);

    // Each name's letters take the place of all it had: a path is from
    // the folder in front unless it is whole, the letters are cut to what
    // a row has room for, and what would show nothing is left out.
    let tag = |path: &str, text: &str| (PathBuf::from(path), text.to_string());
    assert_eq!(
        host.run("tag", context("/a")).unwrap(),
        [
            Effect::Tags {
                name: "git".into(),
                tags: vec![
                    tag("/a/count", "7"),
                    tag("/a/long", "ABCD"),
                    tag("/a/one", "M"),
                    tag("/a/two", "??"),
                ],
            },
            // With none, they are taken away.
            Effect::Tags {
                name: "gone".into(),
                tags: Vec::new(),
            },
            Effect::Tags {
                name: "none".into(),
                tags: Vec::new(),
            },
        ]
    );
    let odd = host.run("odd", context("/a")).unwrap_err();
    assert!(
        odd.contains("dhd.tag: what is shown beside a path is a string"),
        "{odd}"
    );

    // A plugin is told when the folder in front is read again.
    assert!(host.listens("refresh"));
    assert_eq!(
        host.emit("refresh", context("/b")),
        Ok(vec![Effect::Tags {
            name: "seen".into(),
            tags: vec![tag("/b/here", "R")],
        }])
    );
}

#[test]
fn the_example_plugins_load() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    let host = Host::start(&examples, &["refresh", "quit"]);
    assert_eq!(host.errors(), &[] as &[String]);
    let names: Vec<&str> = host
        .commands()
        .iter()
        .map(|command| command.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "claude-ask",
            "claude-explain",
            "claude-folder",
            "claude-changes",
            "claude-answer",
            "copy-stem",
            "new-from-template",
            "terminal-here"
        ]
    );
    assert_eq!(host.previewers().len(), 1);
}

#[test]
fn plugins_hear_of_events_and_add_to_the_sidebar_and_status_bar() {
    let (host, _dir) = host(&[
        (
            "a.lua",
            r#"
            dhd.place { name = "Work", path = "/srv/work" }
            dhd.place { path = "/srv/work" }
            dhd.place { path = "/srv/music" }
            dhd.place { name = "Build", path = "/srv/build", group = "Work" }
            dhd.on("cd", function(ctx)
                dhd.segment("where", "in " .. ctx.cwd)
                dhd.segment("gone", nil)
                dhd.segment("blank", "  ")
                dhd.mark { "one", "/b/two" }
            end)
            dhd.on("cd", function() error("no good") end)
            "#,
        ),
        (
            "b.lua",
            r#"
            dhd.on("cd", function() dhd.notify("second plugin") end)
            dhd.command { name = "late", run = function() dhd.on("cd", function() end) end }
            "#,
        ),
        ("c.lua", r#"dhd.on("resize", function() end)"#),
        (
            "f.lua",
            r#"
            dhd.on("open", function(ctx)
                dhd.notify(ctx.opened .. " with " .. tostring(ctx.with))
            end)
            dhd.on("done", function(ctx)
                dhd.notify(ctx.message .. (ctx.failed and " (failed)" or " (fine)"))
            end)
            dhd.on("hover", function(ctx) dhd.notify("on " .. tostring(ctx.hovered)) end)
            "#,
        ),
        ("d.lua", r#"dhd.place { path = "somewhere" }"#),
        (
            "e.lua",
            r#"dhd.on("cd", function() dhd.prompt { run = function() end } end)"#,
        ),
    ]);
    assert_eq!(
        host.errors(),
        [
            r#"plugin c: dhd.on: there is no event "resize"; there is cd, hover, open, done, refresh"#,
            r#"plugin d: dhd.place: "somewhere" must be a whole path, from / or ~"#,
        ]
    );
    let places: Vec<(&str, &Path, Option<&str>)> = host
        .places()
        .iter()
        .map(|place| {
            (
                place.name.as_str(),
                place.path.as_path(),
                place.group.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        places,
        [
            ("Work", Path::new("/srv/work"), None),
            ("music", Path::new("/srv/music"), None),
            // Under a heading of its own.
            ("Build", Path::new("/srv/build"), Some("Work")),
        ]
    );
    assert!(host.listens("cd") && !host.listens("resize"));

    // Every handler runs, in order; one that fails does not stop the rest,
    // and only commands may ask questions.
    let heard = host.emit("cd", context("/a")).unwrap();
    assert_eq!(heard.len(), 7, "{heard:?}");
    assert_eq!(
        heard[..5],
        [
            Effect::Segment {
                name: "where".into(),
                text: Some("in /a".into())
            },
            Effect::Segment {
                name: "gone".into(),
                text: None
            },
            Effect::Segment {
                name: "blank".into(),
                text: None
            },
            Effect::Mark(vec![PathBuf::from("/a/one"), PathBuf::from("/b/two")]),
            Effect::Error("a, on cd: a/a.lua:12: no good".into()),
        ]
    );
    assert_eq!(heard[5], Effect::Notify("second plugin".into()));
    let Effect::Error(refused) = &heard[6] else {
        panic!("{heard:?}");
    };
    assert!(
        refused.contains("can only be used from a command"),
        "{refused}"
    );
    assert_eq!(host.emit("resize", context("/a")).unwrap(), []);
    // Events say more about themselves in the table the handler is given.
    let told = |detail: Vec<(&'static str, Detail)>| Context {
        cwd: "/a".into(),
        detail,
        ..Context::default()
    };
    assert_eq!(
        host.emit(
            "open",
            told(vec![("opened", Detail::Path("/a/x.txt".into()))])
        ),
        Ok(vec![Effect::Notify("/a/x.txt with nil".into())])
    );
    assert_eq!(
        host.emit(
            "done",
            told(vec![
                ("message", Detail::Text("Copied 2 items".into())),
                ("failed", Detail::Flag(false))
            ])
        ),
        Ok(vec![Effect::Notify("Copied 2 items (fine)".into())])
    );
    assert_eq!(
        host.emit("hover", context("/a")),
        Ok(vec![Effect::Notify("on nil".into())])
    );
    assert!(host.listens("hover") && host.listens("open") && host.listens("done"));

    // Listening starts while loading, not later.
    assert!(host.run("late", context("/a")).is_err());

    // Without plugins nothing listens.
    assert!(!Host::default().listens("cd"));
    assert!(Host::default().places().is_empty());
}

#[test]
fn a_command_says_whether_the_menu_offers_it() {
    let (host, _dir) = host(&[(
        "m.lua",
        r#"
        dhd.command { name = "anywhere", menu = true, run = function() end }
        dhd.command { name = "notes", menu = { ".MD", "tar.zst" }, run = function() end }
        dhd.command { name = "nowhere", run = function() end }
        dhd.command { name = "off", menu = false, run = function() end }
        "#,
    )]);
    assert_eq!(host.errors(), &[] as &[String]);
    let menu = |name: &str| {
        let command = host.commands().iter().find(|c| c.name == name).unwrap();
        command.menu.clone()
    };
    assert_eq!(menu("anywhere"), InMenu::Always);
    assert_eq!(menu("nowhere"), InMenu::Never);
    assert_eq!(menu("off"), InMenu::Never);
    assert_eq!(
        menu("notes"),
        InMenu::Endings(vec!["md".into(), "tar.zst".into()])
    );
    assert!(menu("anywhere").offers("a folder", true));
    assert!(menu("notes").offers("Read Me.MD", false));
    assert!(menu("notes").offers("backup.tar.zst", false));
    // Not a folder that happens to end so, nor a name that is the ending.
    assert!(!menu("notes").offers("docs.md", true));
    assert!(!menu("notes").offers("md", false));
    assert!(!menu("nowhere").offers("a.md", false));

    for wrong in ["menu = 3", "menu = {}", "menu = 'md'"] {
        let source = format!("dhd.command {{ name = 'x', {wrong}, run = function() end }}");
        let (refused, _dir) = super::tests::host(&[("w.lua", source.as_str())]);
        assert!(
            refused.errors()[0].contains("menu is true, or a list of endings"),
            "{wrong}: {:?}",
            refused.errors()
        );
    }
}

/// Everything the host has to say until the job with this number has
/// ended.
fn until_ended(host: &Host, job: u64) -> Vec<Update> {
    let started = Instant::now();
    let mut updates = Vec::new();
    loop {
        updates.extend(host.updates());
        if updates
            .iter()
            .any(|update| matches!(update, Update::Ended { id, .. } if *id == job))
        {
            return updates;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "job {job} did not end: {updates:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

/// What the job with this number was given to show, in one piece.
fn shown(updates: &[Update], job: u64) -> String {
    updates
        .iter()
        .filter_map(|update| match update {
            Update::Output { id, text } if *id == job => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// Whether a process with this number is still there.
fn alive(pid: &str) -> bool {
    // A program that has ended and not been waited for is still listed,
    // but as a zombie.
    fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
        .is_ok_and(|stat| !stat.contains(") Z "))
}

fn gone(pid: &str) -> bool {
    let started = Instant::now();
    while alive(pid) {
        if started.elapsed() > Duration::from_secs(10) {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

#[test]
fn a_job_runs_on_and_hands_over_what_it_prints() {
    let dir = plugins(&[(
        "job.lua",
        r#"
        dhd.command { name = "go", run = function(ctx)
            local job = assert(dhd.job {
                "sh", "-c", 'pwd; echo "$WORD"; echo oops >&2; read said; echo "heard $said"; exit 4',
                title = "Listening", show = true, text = "So far. ", input = "a word\n",
                env = { WORD = "set" },
                line = function(line)
                    if line == "set" then return nil end
                    return "<" .. line .. ">"
                end,
                done = function(result)
                    dhd.notify("ended with " .. tostring(result.code))
                    return " code " .. result.code .. " " .. tostring(result.stopped) .. " " .. result.stderr
                end,
                keys = { { key = "t", title = "Tell", run = function() end } },
            })
            dhd.notify("started " .. job)
        end }
        dhd.command { name = "plain", run = function(ctx)
            dhd.job { "printf", "one\ntwo\r\nthree" }
        end }
        dhd.command { name = "missing", run = function()
            local job, problem = dhd.job { "dhd-no-such-program" }
            dhd.notify(tostring(job) .. ": " .. problem)
        end }
        "#,
    )]);
    let host = Host::start(dir.path(), &[]);
    assert_eq!(host.errors(), &[] as &[String]);
    let cwd = dir.path().canonicalize().unwrap();
    let here = Context {
        cwd: cwd.clone(),
        ..Context::default()
    };

    // The command is back at once: the program runs on without it.
    assert_eq!(
        host.run("go", here.clone()),
        Ok(vec![Effect::Notify("started 1".into())])
    );
    let updates = until_ended(&host, 1);
    assert_eq!(
        updates[0],
        Update::Started {
            id: 1,
            title: "Listening".into(),
            show: true,
            text: "So far. ".into(),
            keys: vec![JobKey {
                key: "t".into(),
                title: "Tell".into()
            }],
        }
    );
    assert_eq!(
        shown(&updates, 1),
        format!("<{}><heard a word> code 4 false oops\n", cwd.display())
    );
    // How it ended comes along, and last what its functions asked for,
    // so that what they say of it is what is left showing.
    let last: Vec<&Update> = updates.iter().rev().take(2).collect();
    assert_eq!(
        last,
        [
            &Update::Effects(vec![Effect::Notify("ended with 4".into())]),
            &Update::Ended {
                id: 1,
                code: Some(4),
                stopped: false
            },
        ]
    );

    // With nothing to make anything of them, the lines are shown as they
    // are, under the program's own name.
    host.run("plain", here.clone()).unwrap();
    let updates = until_ended(&host, 2);
    assert_eq!(
        updates[0],
        Update::Started {
            id: 2,
            title: "printf".into(),
            show: false,
            text: String::new(),
            keys: Vec::new(),
        }
    );
    assert_eq!(shown(&updates, 2), "one\ntwo\nthree\n");

    let missing = host.run("missing", here).unwrap();
    let Effect::Notify(text) = &missing[0] else {
        panic!("{missing:?}")
    };
    assert!(text.starts_with("nil: dhd-no-such-program: "), "{text}");
    assert_eq!(host.updates(), []);
}

#[test]
fn a_job_can_be_stopped_with_all_it_started() {
    let dir = plugins(&[(
        "stop.lua",
        r#"
        local last
        dhd.command { name = "go", run = function()
            last = dhd.job { "sh", "-c", "sleep 300 & echo $!; wait", title = "Waiting",
                done = function(result) return "stopped " .. tostring(result.stopped) end }
        end }
        -- One that will not go when asked.
        dhd.command { name = "stubborn", run = function()
            last = dhd.job { "sh", "-c", "trap '' TERM; echo $$; sleep 300", title = "Stubborn" }
        end }
        dhd.command { name = "stop", run = function()
            dhd.notify(tostring(dhd.stop(last)) .. " " .. tostring(dhd.stop(99)))
        end }
        dhd.command { name = "many", run = function()
            local problems = {}
            for _ = 1, 9 do
                local job, problem = dhd.job { "sleep", "300" }
                problems[#problems + 1] = problem
            end
            dhd.notify(table.concat(problems, ","))
        end }
        "#,
    )]);
    let host = Host::start(dir.path(), &[]);
    assert_eq!(host.errors(), &[] as &[String]);

    // From the front end: the program it started goes with it.
    host.run("go", context("/")).unwrap();
    let pid = loop {
        let said = shown(&host.updates(), 1);
        if !said.is_empty() {
            break said;
        }
        thread::sleep(Duration::from_millis(10));
    };
    assert!(alive(&pid));
    host.stop(1);
    let updates = until_ended(&host, 1);
    assert_eq!(shown(&updates, 1), "stopped true");
    assert_eq!(
        updates.last(),
        Some(&Update::Ended {
            id: 1,
            code: None,
            stopped: true
        })
    );
    assert!(gone(&pid));

    // From the plugin. One that does not go when asked is killed.
    host.run("stubborn", context("/")).unwrap();
    let pid = loop {
        let said = shown(&host.updates(), 2);
        if !said.is_empty() {
            break said;
        }
        thread::sleep(Duration::from_millis(10));
    };
    let asked = Instant::now();
    assert_eq!(
        host.run("stop", context("/")),
        Ok(vec![Effect::Notify("true false".into())])
    );
    until_ended(&host, 2);
    assert!(
        asked.elapsed() >= Duration::from_secs(1),
        "it was given time"
    );
    assert!(gone(&pid));

    // Only so many at once; and when the last handle goes, so do they.
    assert_eq!(
        host.run("many", context("/")),
        Ok(vec![Effect::Notify("8 are running already".into())])
    );
    let shared = host.hold.0.clone();
    assert!(shared.get(10).is_some());
    drop(host);
    assert!(shared.get(10).is_none());
}

#[test]
fn nothing_is_started_while_plugins_load_or_by_a_previewer() {
    let dir = plugins(&[
        ("early.lua", r#"dhd.job { "true" }"#),
        (
            "peek.lua",
            r#"
            dhd.previewer { name = "peek", extensions = { "txt" }, preview = function(file)
                dhd.job { "true" }
            end }
            "#,
        ),
    ]);
    let host = Host::start(dir.path(), &[]);
    assert_eq!(
        host.errors(),
        ["plugin early: dhd.job cannot be used while the plugin loads"]
    );
    assert_eq!(
        host.preview(0, Path::new("/tmp/notes.txt")),
        Err("peek: dhd.job cannot be used from a previewer".into())
    );
    assert_eq!(host.updates(), []);
}

#[test]
fn a_failing_line_function_ends_the_job() {
    let dir = plugins(&[(
        "broken.lua",
        r#"
        dhd.command { name = "go", run = function()
            dhd.job { "sh", "-c", "echo one; echo two; sleep 300", title = "Broken",
                line = function(line) error("cannot read " .. line) end,
                done = function(result) error("nor end") end }
        end }
        "#,
    )]);
    let host = Host::start(dir.path(), &[]);
    assert_eq!(host.errors(), &[] as &[String]);
    host.run("go", context("/")).unwrap();
    let updates = until_ended(&host, 1);
    let problems: Vec<&str> = updates
        .iter()
        .filter_map(|update| match update {
            Update::Effects(effects) => Some(effects),
            _ => None,
        })
        .flatten()
        .map(|effect| match effect {
            Effect::Error(text) => text.as_str(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        problems,
        [
            "Broken: broken/broken.lua:4: cannot read one",
            "Broken: broken/broken.lua:5: nor end"
        ]
    );
    assert_eq!(shown(&updates, 1), "");
    assert!(updates.contains(&Update::Ended {
        id: 1,
        code: None,
        stopped: true
    }));
}

#[test]
fn the_keys_of_a_job_run_like_commands_and_outlive_it() {
    let dir = plugins(&[(
        "keys.lua",
        r#"
        dhd.command { name = "go", run = function()
            local job
            job = dhd.job { "true", title = "Short",
                keys = {
                    { key = "a", title = "Ask", run = function(ctx)
                        local said = dhd.prompt("More:")
                        dhd.notify(said .. " in " .. ctx.cwd)
                    end },
                    { key = "s", run = function() dhd.show(job) end },
                    { key = "x", title = "Fail", run = function() error("no") end },
                } }
        end }
        dhd.command { name = "other", run = function()
            local known = dhd.keys(1, { { key = "n", title = "New", run = function() dhd.notify("new") end } })
            dhd.notify(tostring(known) .. " " .. tostring(dhd.keys(99, {})))
        end }
        dhd.command { name = "none", run = function() dhd.keys(1) end }
        "#,
    )]);
    let host = Host::start(dir.path(), &[]);
    assert_eq!(host.errors(), &[] as &[String]);
    host.run("go", context("/")).unwrap();
    let updates = until_ended(&host, 1);
    let Update::Started { keys, .. } = &updates[0] else {
        panic!("{updates:?}")
    };
    // A key with no title is listed as itself.
    let titles: Vec<&str> = keys.iter().map(|key| key.title.as_str()).collect();
    assert_eq!(titles, ["Ask", "s", "Fail"]);

    // It has ended, and its keys still answer: a question may be asked.
    let asked = host.press(1, 0, context("/tmp")).unwrap();
    let [Effect::Prompt { id, title, .. }] = asked.as_slice() else {
        panic!("{asked:?}")
    };
    assert_eq!(title, "More:");
    assert_eq!(
        host.answer(*id, Answer::Text("this".into()), context("/tmp")),
        Ok(vec![Effect::Notify("this in /tmp".into())])
    );
    assert_eq!(host.press(1, 1, context("/")), Ok(vec![Effect::ShowJob(1)]));
    assert_eq!(
        host.press(1, 2, context("/")),
        Err("Short: keys/keys.lua:11: no".into())
    );
    let nothing = Err("that key no longer does anything".to_string());
    assert_eq!(host.press(1, 3, context("/")), nothing);
    assert_eq!(host.press(7, 0, context("/")), nothing);

    // Its keys can be changed for others, at any time.
    assert_eq!(
        host.run("other", context("/")),
        Ok(vec![Effect::Notify("true false".into())])
    );
    assert_eq!(
        host.updates(),
        [Update::Keys {
            id: 1,
            keys: vec![JobKey {
                key: "n".into(),
                title: "New".into()
            }]
        }]
    );
    assert_eq!(
        host.press(1, 0, context("/")),
        Ok(vec![Effect::Notify("new".into())])
    );
    assert_eq!(host.press(1, 1, context("/")), nothing);
    host.run("none", context("/")).unwrap();
    assert_eq!(
        host.updates(),
        [Update::Keys {
            id: 1,
            keys: Vec::new()
        }]
    );
    assert_eq!(host.press(1, 0, context("/")), nothing);

    // Only the last few that ended are remembered.
    for job in 0..KEPT as u64 {
        host.run("go", context("/")).unwrap();
        until_ended(&host, job + 2);
    }
    assert_eq!(
        host.run("other", context("/")),
        Ok(vec![Effect::Notify("false false".into())])
    );
    assert_eq!(host.press(2, 1, context("/")), Ok(vec![Effect::ShowJob(2)]));
}

#[test]
fn json_is_read_into_tables() {
    let (host, _dir) = host(&[(
        "json.lua",
        r#"
        dhd.command { name = "read", run = function()
            local value = assert(dhd.json.decode(
                '{"type":"delta","n":3,"half":0.5,"on":true,"none":null,"list":[1,"two",{"deep":[]}],"text":"a\\nb \\u00e9"}'))
            dhd.notify(table.concat({
                value.type, math.type(value.n), value.half, tostring(value.on), tostring(value.none),
                #value.list, value.list[2], type(value.list[3].deep), value.text,
            }, "|"))
            local nothing, problem = dhd.json.decode("{ not json")
            dhd.notify(tostring(nothing) .. ": " .. problem)
            dhd.notify(tostring(dhd.json.decode("7")))
        end }
        "#,
    )]);
    assert_eq!(host.errors(), &[] as &[String]);
    assert_eq!(
        host.run("read", context("/")),
        Ok(vec![
            Effect::Notify("delta|integer|0.5|true|nil|3|two|table|a\nb é".into()),
            Effect::Notify("nil: key must be a string at line 1 column 3".into()),
            Effect::Notify("7".into()),
        ])
    );
}

#[test]
fn what_a_job_has_said_can_be_rewritten() {
    let dir = plugins(&[(
        "rewrite.lua",
        r#"
        dhd.command { name = "go", run = function()
            local job
            job = dhd.job { "printf", "a\nb\nc\n",
                line = function(line)
                    if line == "b" then
                        dhd.output(job, "nothing")
                        dhd.output(job, "B")
                        return "+"
                    end
                    return line
                end,
                done = function() return "." end }
        end }
        dhd.command { name = "after", run = function()
            dhd.notify(tostring(dhd.output(1, "over")) .. " " .. tostring(dhd.output(99, "none")))
        end }
        "#,
    )]);
    let host = Host::start(dir.path(), &[]);
    assert_eq!(host.errors(), &[] as &[String]);
    host.run("go", context("/")).unwrap();

    // What it rewrites takes the place of what came before, and what
    // comes after is added to it. Of two rewritings at once, one is told.
    let updates = until_ended(&host, 1);
    let mut text = String::new();
    let mut rewritten = 0;
    for update in &updates {
        match update {
            Update::Output { text: more, .. } => text.push_str(more),
            Update::Rewrite { text: whole, .. } => {
                rewritten += 1;
                text.clone_from(whole);
            }
            _ => {}
        }
    }
    assert_eq!(text, "B+c.");
    assert_eq!(rewritten, 1);

    // It can be done whenever, for as long as the job is known.
    assert_eq!(
        host.run("after", context("/")),
        Ok(vec![Effect::Notify("true false".into())])
    );
    assert_eq!(
        host.updates(),
        [Update::Rewrite {
            id: 1,
            text: "over".into()
        }]
    );
}
