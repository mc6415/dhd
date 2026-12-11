# Architecture

For someone who wants to change DHD: how the code is laid out, how the window works, where each
kind of thing lives, and how to test a change. For using DHD, start at [Home](Home.md).

## The six crates

A Cargo workspace, 2024 edition, all `GPL-3.0-or-later`.

| Crate | What it is | Depends on |
| --- | --- | --- |
| `dhd-core` | The file model and everything done to files: listing, sorting, copy/move/trash, undo, archives and looking inside them, drives, servers, phones and cameras, previews, thumbnails, properties, folder sizes, comparing two folders, checksums, requests for the administrator's helper, the fonts installed, searching inside files, fuzzy matching, frecency, the applications that open a file and running programs, icon themes | no other DHD crate, and no UI toolkit |
| `dhd-config` | The config file, the keymap, themes and the theme rule engine | no other DHD crate, and no UI toolkit |
| `dhd-plugin` | The Lua plugin host | only `mlua`, `serde_json` and `libc` |
| `dhd` | The window: the `dhd` program, built on iced. The theme editor is the same program under another name (`dhd-theme`) | the three above |
| `dhd-portal` | The `dhd-portal` program, which is everything of DHD's that speaks D-Bus: Open/Save dialogs, "Show in folder", and the desktop's view of running operations | no other DHD crate |
| `dhd-root` | The `dhd-root` program: one file operation done as the administrator | only `dhd-core` |

The rules these keep:

- **`dhd-core` and `dhd-config` are UI-free.** Nothing in them names iced. A colour is
  `dhd_config::Color`, a key is `dhd_config::Chord`; the `dhd` crate turns those into iced's
  (`style.rs`, `keys.rs`). This is what lets them be tested without a window, and what would
  let another front end use them.
- **`dhd-plugin` knows nothing of files or windows.** It hands back plain data, and the window
  decides what to do with it.
- **`dhd-portal` does not link the file manager.** It runs `dhd --pick` as a program. The file
  manager stays free of D-Bus, and a dialog that crashes cannot take the service down. See
  [File dialogs](File-dialogs.md).

- **The window never runs as root.** What needs the administrator is one request, written
  down and handed to `dhd-root`, which polkit starts (`pkexec`) after asking for the
  password. The helper does that one thing and ends. It takes no arguments and reads no
  config; a request with a line it does not understand is refused whole.
  `dhd_core::elevated` has the request, how it is written, the helper's side and the
  window's. Taking such a thing back is another request (`Undo::AsAdmin`), asked for the
  same way. The helper has no trash: what it deletes or replaces is gone.

- **The theme editor's sample is the window itself.** `theme_editor` holds a real `App` over
  a made-up home folder and draws its `view()`. Every message that view would send is
  dropped, and its subscriptions are not run, so it does nothing but be looked at; what it
  shows is set by sending it messages (`theme_editor::sample::stage`). A click on it is the
  editor's: nothing knows which colour each part of that view is painted with, so the editor
  takes a picture of its own window (`window::screenshot`) and tells the colour from the
  pixels under the pointer (`painted_with`). The theme being
  edited is a file in the sample's own config folder, which the sample reads as DHD reads
  any theme. What the editor can hold of a theme, and how it is written and read back, is
  `dhd_config::draft`, which has no UI in it.

If something needs both files and the window, the part that touches files goes in `dhd-core`
as a plain function, and the window calls it.

## The window

`crates/dhd/src/`, the iced application. iced is an Elm-style toolkit: one state, messages that
change it, and a function that draws it.

| File | What is in it |
| --- | --- |
| `main.rs` | Command line (`Args`), the window's settings, starting iced, printing the answer in picking mode |
| `app.rs` | `App` (the state), `Message`, `update`, `subscription`, and everything an action does |
| `view.rs` | `App::view`: the whole window, drawn from the state |
| `browser.rs` | `Browser`, the state of one file list, and `Tab`, which holds one or two |
| `picker.rs` | The floating fuzzy list: command palette, file finder, lines found inside files, folder jumper, files opened lately, drives and places, "open with", theme picker, plugin choices |
| `previewer.rs` | The preview pane's state and a few recent previews |
| `pick.rs` | Picking for another program (`--pick`) |
| `style.rs` | The theme as iced colours, fonts and sizes |
| `icons.rs` | DHD's own icons, replacements, and the desktop's icon theme |
| `keys.rs` | iced key events to `Chord`s |
| `format.rs` | Sizes, dates and permissions as text |
| `dnd.rs` | Drag and drop, spoken to the compositor by hand |
| `blur.rs` | Asking the compositor to blur what shows through a see-through window, also by hand |
| `theme_editor.rs` | The theme editor (`dhd-theme`): its controls, and the sample window beside them |
| `clip.rs` | Files on the desktop's clipboard, to and from other file managers |
| `recent.rs` | The files opened lately: the desktop's `recently-used.xbel`, DHD's own list, and what was left out of them |
| `errand.rs` | A program a plugin left running (`dhd.job`): how it is doing, what it has printed, the keys its output answers to |
| `outside.rs` | Running operations shown by the desktop while the window is out of sight, through `dhd-portal --progress` |
| `notice.rs` | A notification when something long has finished out of sight (`notify-send`) |
| `film.rs` | Tests only: the moving pictures for the README, drawn without a window |

The tests are in `app/tests.rs` and `theme_editor/tests.rs`; `theme_editor/sample.rs` is the
editor's sample window.

### State, messages, update

`App` holds everything: the tabs, the config, the keymap, the style, the prompt or picker that
is up, running jobs, the undo history, the plugins.

Everything that happens is a `Message`: a key press, a click, a folder that finished listing,
an operation that ended, a timer tick. `App::update` takes one and returns a `Task` for
anything that has to happen off the UI thread.

A key press goes: iced event → `on_event` → `Message::Key` → `on_key`, which turns it into a
`Chord`, lets whatever is on top (a menu, the properties, the picker, a prompt, what a plugin's
program has printed) have it first,
and otherwise
asks the keymap. The keymap answers with an `Action` or a plugin command, a "more keys to
come", or nothing. `App::run(action)` is the one place every action is carried out, whether it
came from a key, the command palette, a menu item, a button or a plugin.

So to add something a user can do:

1. Add the action to the table at the top of `crates/dhd-config/src/keymap.rs` (variant, config
   name, description) and bind it in both presets there.
2. Handle it in `App::run` in `app.rs`.
3. If it changes files, write that as a function in `dhd-core` and add an `Op` for it (below).
4. Add it to `config.example.toml`, `README.md` and the wiki's [Keys](Keys.md).

### The view and its layers

`App::view` builds the window fresh from the state each time. The base is a column: header,
tab bar (when there is more than one tab), the panes in the order `[layout] panes` gives, the
picking bar (in picking mode), the status bar.

Everything that floats is a layer in a `Stack` over that base, pushed in `view()`:

- the panel of running operations (`jobs_panel`), under everything that asks for an answer;
- the picker, or else the dialog for the prompt that is up (bulk rename, running a program, a
  paste that clashes);
- the key hints;
- the properties (`App::props`);
- what a plugin's program has printed, or what an operation failed on (`App::reading`);
- the menu;
- the resize grips at the window's edges, when DHD draws its own frame.

A new overlay is a new layer there and a field on `App` that says it is up. Short questions
(rename, new folder, yes/no) are not layers: they are drawn in the status bar from
`App::prompt`.

### Subscriptions

`App::subscription` listens for:

- window and input events (`on_event`);
- close requests, so DHD can refuse to close while files are still being copied;
- a tick every 750 ms (`Message::Watch`) that checks the config file, the plugins folder, the
  theme's files, the folders on screen and the list of drives for changes. There is no inotify:
  each check is a `stat`;
- a tick every 200 ms while an operation runs, to redraw its progress;
- a tick every 80 ms while a plugin's program runs (`Message::PluginNews`), to take in what it
  has printed;
- what is dropped on the window, when drag and drop is on.

`on_event` is a plain function pointer, so it cannot see the app. Where the mouse is and where
it went down are kept in two statics beside it (`POINTER`, `PRESSED`). That way moving the
mouse sends no message and redraws nothing.

## File operations

Nothing that touches the disk for more than a moment runs on the UI thread.

An operation is an `Op` (`app.rs`): `Copy`, `Move`, `Trash`, `Delete`, `Rename`, `BulkRename`,
`NewDir`, `NewFile`, `Extract`, `Compress`, `PutBack`, `Purge`, `Undo`, `Checksum`, and so on.
`App::spawn(op)`:

1. makes a `Job` with a fresh `Arc<Control>` and pushes it on `App::jobs`;
2. runs `op.run(&control, bin)` in `tokio::task::spawn_blocking`;
3. returns a `Task` that ends in `Message::OpDone(OpDone)`.

`Op::run` calls into `dhd-core` (`ops`, `archive`, `inside`, `bulk`, `undo`, `checksum`,
`elevated`), which returns a `Report`:
what was done, made, moved, replaced, skipped, and what failed and why. `Op::run` reduces that
to an `OpDone`: the status-bar message, whether it is an error, where to put the cursor, and
the `Undo` step that would take it back.

`Control` (`dhd-core/src/ops.rs`) is the link while it runs. The operation counts items and
bytes into it, the status bar reads them, and `cancel()` asks it to stop: it finishes the step
it is on, tidies up anything half-made, and returns. `pause()` has it wait at the same places
it would stop at (within a file, every chunk) until `resume()`; the operation asks
`stopped()`, which waits, and whoever watches asks `is_cancelled()`, which never does. bsdtar
is paused with `SIGSTOP`, and the administrator's helper is sent `pause` and `resume` lines.
A copy first adds up what it has to write (`ops::weigh`) and puts that in too, and says which
file it is on.

A name that is taken is settled by a `Clash`: `KeepBoth`, `Replace`, `Skip`. A copy or a move
that stopped or failed part-way says in `Report::begun` which pairs it had started on; the app
keeps them (`OpDone`'s `unfinished`), and `go_on` hands them to `ops::finish_copies` or
`finish_moves`. Going on never replaces twice: `Clash::going_on()` turns `Replace` into
`ReplaceUnlike`, which leaves alone what is already there with the same size and date.

Two folders in the window are not folders on the disk: the trash, and Recent (`App::is_recent`),
a list of files with their real paths shown in an empty folder of DHD's own. Each is listed its
own way in `App::list_in`, and the actions that make no sense there are refused where they are
dispatched.

Five times a second while anything runs, `Message::Progress` redraws, and `App::tick_jobs`
notes each job's byte count; its speed is the change over the last five seconds (`rate`), and
the time left follows from that. `Job::fraction`, `title` and `figures` turn all of it into
what the panel shows (`view.rs`, `jobs_panel`).

The desktop's view of a job is the one place the window needs a program that stays on the
session bus: Plasma drops a job the moment whoever asked for it leaves. So `outside.rs`
starts `dhd-portal --progress` once and writes it lines (`job …` about once a second for each
job the desktop is showing, `end …` when one is over), and reads `stop <id>` back when the
desktop's stop button is pressed. `dhd-portal`'s `progress.rs` turns the lines into calls on
`org.kde.JobViewServerV2` where Plasma is running and on `org.freedesktop.Notifications`
elsewhere. The two programs share no code, only that line format, which each one's tests
hold to the same example. The file manager still links no D-Bus.

Listing a folder, walking for the file finder, building a preview, looking up applications,
mounting a drive and running a plugin all go the same way: `Task::perform` around
`spawn_blocking`, ending in a message.

### The trash and undo

`dhd-core/src/undo.rs` has the `Bin` trait: discard, restore, list, put back, purge, and
`home()`, the folder that stands for the trash when it is looked into. There are two bins:

- `DesktopBin`, the real one: the desktop's trash, through the `trash` crate.
- `FolderBin`, a folder. Tests use it, so no test ever touches the real trash.

`the_bin()` in `app.rs` picks by `cfg(test)`. Everything that trashes takes a `&dyn Bin`.

An operation that can be taken back leaves an `Undo`: `Discard` (things it made go to the bin),
`MoveBack` (things it moved go back), `Restore` (things it binned come out), `Swap` (both: what
an extract made goes to the bin and the archive it binned comes out) or `AsAdmin` (a request
for the helper). **Undoing never
removes anything for good**: what was made goes to the trash. The app keeps the last twenty
steps, and each undo leaves the step that redoes it.

The trash view is the ordinary file list. When a list's folder is `bin.home()`, it is filled
from `bin.list()` instead of from the disk, and `App::run` refuses the actions that would
change things there.

## Themes

Three steps, the first two in `dhd-config`:

1. **`themes.rs`** finds the theme (your `themes` folder, the built-in ones, or for `auto` the
   desktop's colours) and reads its CSS into eleven colours, a few sizes, where three floating
   panels go, whether to blur, and a list of raw rules.
   What `[theme]` in the config writes wins over it.
2. **`look.rs`** is the rule engine. `PARTS` is the table of every part of the window a theme
   can style: its path from the outside in (`["files", "row", "size"]`), its states
   (`["hover", "selected"]`), and whether it has a box. `themes/base.css` gives every part its
   usual look in terms of the eleven colours, and a theme's own rules are laid over that. A
   selector that names a part or a state not in `PARTS`, or a property there is not, is a
   complaint with the file and line; the rest still applies. `Look::props(path)` answers what a
   part looks like in the states it is in.
3. **`style.rs`** in `dhd` turns that into iced types. `Style::part(&[Node])` gives a `Part`:
   background, text colour, border, font.

The view never writes a colour. It asks for a part:

```rust
let row = self.part(&[("files", &[]), ("row", when(selected, &["selected"]))]);
```

and helpers put it to use: `panel(&part)` for a container, `self.words(&part, text)` for text,
`self.pressable(outer, leaf, states)` for a button's idle and hovered looks.

**Nothing is drawn under the parts that cover the window.** The header, tabs, sidebar, file
list, parent column, preview, status bar and pick bar (`style::REGIONS`) are each filled for
themselves; one with no background of its own takes `.window`'s, which `Style::part` sees to.
So what a region is filled with is all there is between the eye and the desktop there, and
each colour's opacity stands alone. A new region that covers part of the window belongs in
that list, or it leaves a hole.

**See-through is decided when the window opens.** A Wayland window is made with or without
transparency and cannot change. `app::opens_see_through` reads the theme the window will
wear before there is a window, and `main.rs` asks for a transparent one if any region or
separator is not solid, or if DHD rounds its own corners. A see-through theme picked later
in a window that opened solid is drawn solid (`App::clear_colour`) and the status bar says
so.

**Blur is `blur.rs`.** winit and iced speak only KDE's older blur protocol
(`org_kde_kwin_blur`), which the KWin (6.8) and niri (26.04) this was written against do not
offer. `Blur::start` wraps the window's own Wayland
connection, as `dnd.rs` does, and asks through `ext-background-effect-v1` for the blur to
follow the window's rounded shape (`blur::shape`). `App::blur_wanted` says when, and with
what size; it is asked again when the window is resized or the theme changes. A compositor
without the protocol is not asked, and nothing is said.

**What floats is placed by the theme.** `dhd_config::Place` is one of nine places, and
`Style` carries one each for the key hints, the running operations and the picker.
`App::placed` in `view.rs` puts a panel in its place, clear of the bars.

So a new piece of the window is: a line in `PARTS`, a rule in `base.css`, and `self.part(...)`
in the view. Tests in `dhd-config` check that `base.css` and `PARTS` agree
(`every_part_can_be_reached_and_the_base_rules_are_sound`) and that every built-in theme has
readable contrast (`the_built_in_themes_are_all_sound`), so a theme with unreadable text fails
the build. [Theme reference](Theme-reference.md) is the
user's side of the same table.

## Plugins

`dhd-plugin` embeds Lua 5.4 (`mlua`, with Lua built in). All plugins share one Lua state, which
lives on a thread of its own. `Host` is a cheap handle to it whose calls block until Lua
answers, so the window always calls it from `spawn_blocking`.

While a plugin file loads, it registers commands, previewers, event handlers and sidebar places
through the global `dhd` table (`api.rs`). Later the window asks the host to run a command, and
gets back a list of `Effect`s: show a message, go to a folder, open a file, run an action, mark
entries, go to an entry, put text on the clipboard, put text in the status bar or letters
beside entries, show what a program has printed, ask a question. A previewer gives back a `Custom` preview.
**Plugins never touch the window**; `App` applies the effects.

A command that asks a question (`dhd.prompt`, `dhd.pick`) is a Lua coroutine that yields. The
effect carries a number; when the user answers, `Host::answer` resumes it.

Time limits are enforced with a Lua hook: 2 seconds to load, 10 for a command, 2 for an event's
handlers, 3 for a preview. `exec.rs` runs other programs for plugins, also with a limit.

**Jobs** are the one thing that is not an answer to something the window asked. `dhd.job`
starts a program and returns (`jobs.rs`): threads of its own read what it prints into lines
and wait for it to end, and Lua's thread, which otherwise sleeps until asked something, wakes
some thirty times a second while any job runs to hand those lines to the plugin's `line`
function. Nothing of a plugin's ever runs off Lua's thread. What comes of it is left as
`Update`s (started, more output, effects, ended) which the window collects with
`Host::updates`, on a timer while anything is running and after every command. The window
keeps each as an `Errand` (`errand.rs`) under a number of its own, since plugins that are
loaded again count theirs from one again.

A job's program leads a process group of its own, so that stopping it (`SIGTERM`, then
`SIGKILL` two seconds later) stops what it started as well. When the last `Host` handle is
dropped, at a reload or when the window goes, every job is killed: there is nobody left to
hear from it. A program that prints faster than the plugin reads is made to wait, as it would
on a full pipe.

The plugins folder is watched like the config: a changed file reloads them all.
[Plugins](Plugins.md) and [Plugin API](Plugin-API.md) are the user's side.

## Drag and drop

`crates/dhd/src/dnd.rs`. iced sits on winit, and winit has no drag and drop on Wayland in
either direction. So DHD speaks the protocol itself.

- `window::run` hands out the window's raw `wl_display` and `wl_surface`. `Dnd::start` wraps
  that same connection with `wayland-client` (`Backend::from_foreign_display`), with an event
  queue and a thread (`dhd-dnd`) of its own. This is how the clipboard library under iced works
  too.
- It binds its own `wl_seat` and `wl_pointer`, only to learn the serial of the press a drag
  starts from, and a `wl_data_device`.
- Files travel as `text/uri-list`; going out, also as plain paths.
- The app talks to the thread through a channel and a wake pipe (`Dnd::drag`). The thread talks
  back through a closure that ends up as `Message::Dropped(dnd::Event)`: `Over`, `Left`,
  `Dropped`.
- A drop from another program is read from a pipe on a short-lived thread. A drop of DHD's own
  drag (onto a folder, or the other pane) needs no reading: the thread already knows the paths.

Where a drop landed is worked out, not asked for: nothing in iced says what is under a point,
and the pointer is not the window's while something is dragged over it. Which pane comes from
the window's width and the layout (`App::pane_at`), the same sums that size the columns. Which
row comes from where the rows begin (`App::list_top`: the header, the tab bar when there is one,
a split pane's title, the column titles), the list's scroll offset and the row height
(`App::entry_at`, which knows the grid's cells too). `App::landing` tries the lines of the
sidebar first (`App::place_at`), then puts the two together into a folder to drop into, or
nothing.
Change the layout of `view()` above the rows and `list_top` has to follow; the ignored test
`renders_screenshots_of_a_drop_onto_a_folder` draws the result to check by eye.

The part that speaks to the compositor cannot be tested without one. A mistake there is a
protocol error, and the compositor closes the window. `[general] drag_and_drop = false` is the
way out. Tests cover the address lists and the app's side, through the `DRAGGED` seam below.

## The clipboard

`crates/dhd/src/clip.rs`. Text goes on the clipboard through iced (`iced::clipboard::write`).
Files do not fit there: iced's clipboard is text only, and other file managers expect several
forms at once (`text/uri-list`, `x-special/gnome-copied-files`, KDE's cut mark, plain paths).

Unlike drag and drop, this does **not** go through the window's connection. `clip.rs` uses the
`wl-clipboard-rs` crate, which opens a connection of its own and speaks the data-control
protocol that clipboard managers use (`ext-data-control`, or wlroots' older one). Two things
follow. Nothing that goes wrong there can take the window with it, since a protocol error ends
that connection and not the window's. And nothing needs the keyboard or the serial of a key
press, which setting the clipboard the ordinary way does.

- `offer` puts the files on the clipboard in every form; the library answers requests for them
  from a thread of its own for as long as they are what the clipboard holds. `App::offer_files`
  calls it from a thread on every copy and cut.
- `read` asks which forms the clipboard has and reads the files out of them. `App::read_clipboard`
  runs it off the UI thread on every paste, and the answer comes back as `Message::Clipboard`.
- `App::paste_from` decides what a paste means: the clipboard's files, unless they are the ones
  DHD itself copied last (then DHD's own record is used, which knows about the cut), or DHD's
  own when the clipboard holds no files.
- Where the compositor has neither protocol both calls fail quietly, and copy and paste work
  inside DHD as they did before. `[general] clipboard = false` skips them altogether.

`gnome` and `from_gnome` are pure and tested. The rest cannot be tested without a compositor;
tests stand a thread-local in for the clipboard (`CLIPBOARD`, below).

## Tests

```sh
cargo test --workspace
```

Most of the tests are in `crates/dhd/src/app/tests.rs`, and they drive the real `update` loop
without a window.

`Harness` makes a temporary folder with a small tree in it (`alpha/`, `beta/`, `one.txt`,
`two.txt`, `three.tar.gz`, `.hidden`), a config file and a state folder, starts `App` on it,
and runs every `Task` that `update` returns to completion. A test then reads like a session:

```rust
let mut h = Harness::new();
h.cursor_to("one.txt");
h.keys("y");            // copy
h.cursor_to("beta");
h.keys("l p");          // go in, paste
assert!(h.root.join("beta/one.txt").exists());
assert_eq!(h.app.status.text, "Copied 1 item");
```

`h.keys("g g")` sends key presses through the real keymap, `h.send(message)` sends any message,
`h.write_config(text)` rewrites the config as a user would, and `h.names()` is what the list
shows.

### File operations, stopped everywhere

Copying and moving are tested by more than examples, in `crates/dhd-core/src/ops.rs`:

- **Stopped at every place they can be.** Under `cfg(test)` a `Control` counts how often it is
  asked whether to stop, and `Control::stopping_at(n)` says yes at the `n`th asking. A test
  runs the same operation over and over, stopped at the first place, then the second, until
  one run gets to the end, and after each looks at what is on disk. A copy must leave whole
  copies or none; a move must leave each thing whole in one place and absent from the other;
  replacing must lose no file's contents, counting the bin; and an undo, itself stopped
  anywhere, must be able to finish.
- **With every write failing in turn.** `Control::failing_at(n)` has the `n`th thing written
  refused as if the disk were full: a folder made, a piece of a file, a link, the removing of
  what was moved. After each, the source must be untouched, no file at the other end may be
  less than its source, and going on with what was begun must finish it, once and whole.
- **On a drive that cannot keep everything.** `Control::refusing(names)` has nothing of those
  names made, as FAT refuses a link or a `?`: a copied folder must go without them and say
  which (`Report::left_out`), a moved one must stay where it was with nothing left at the
  other end, and a copy stopped part-way must not speak of what it left out of a folder that
  is no longer there. Which of the kernel's answers mean "there is no such thing here" and
  which mean "you may not" is `not_made`'s to tell, and has a test of its own.
- **On an awkward tree** (`awkward`): a file longer than is copied in one piece, a pipe, links
  that lead nowhere, a name that is not UTF-8, a file that may not be written.
- **On trees made by dice** (`grow`), sixty of them, the same each run: each is copied, held
  against what `cp -a` makes of it, moved away and back, binned and restored, and deleted. A
  failure names its seed.
- **Across file systems**, where the build folder and the temporary folder are on different
  ones (`elsewhere`), which is how a move that has to copy is reached. Where they are not,
  those tests pass without looking.

Anything here that could wait for ever runs on a thread with ten seconds to answer, so that
going wrong fails a test and does not hang the run.

One more needs a drive of another kind than tests are run on, and so is `#[ignore]`d and has
a script of its own. `dist/try-drives.sh` makes a small drive in FAT, in exFAT and in ext4,
each out of a file, mounts it with the settings UDisks gives a stick, and runs the test on it.
Mounting takes root, so it asks for your password once, for `mount` and `umount` alone; the
test runs as you. It tries plain files of every permission, a list of awkward names, links and pipes, a folder with some of
everything, and then a file too big for the room there is. It holds each drive to losing
nothing and saying what it would not take, and prints the rest to be read. The top of the
script says all that it touches.

Two more are marked `#[ignore]` because they measure and do not judge: a folder of a hundred
thousand files, listed, sorted, walked, copied and deleted, and the same folder gone into,
marked, sorted and searched in the window. Each prints what every step took:

```sh
cargo test -p dhd-core -- --ignored --nocapture a_hundred_thousand
cargo test -p dhd -- --ignored --nocapture a_hundred_thousand
```

### Tests never touch the real desktop

This is a rule, not a habit. Under `cfg(test)` the app's ways out are replaced:

| What | In a test |
| --- | --- |
| Opening a file | noted in `OPENED` |
| Starting a program or a terminal | the command is noted in `LAUNCHED` |
| Text for the clipboard | noted in `COPIED` |
| Files on the clipboard | `CLIPBOARD` stands in for it: written by a copy, read by a paste, set by a test to play another file manager |
| A drag out of the window | noted in `DRAGGED` |
| The trash | a `FolderBin` beside the test's state folder |
| Drives and servers | the pretend ones in `MOUNTABLE` and `CONNECTABLE`; ejections noted in `EJECTED` |
| The desktop's colours, applications and icon themes | files inside the test's folder (`Args::gtk_css`, `apps`, `icons`) |
| The compositor | none: `ask_for_dnd` does nothing |
| Notifications | noted in `NOTIFIED` |
| The desktop's view of running operations | the lines are noted in `TOLD_DESKTOP`; `DESKTOP_LISTENS` says whether anyone is there |
| Doing something as administrator | the request is noted in `ASKED_AS_ADMIN`, and done in the test's own process if the test stands for an administrator who says yes |
| The desktop's list of recent files, the thumbnail store, the cache | files and folders inside the test's folder (`Args::recent`, `thumbs_dir`, `cache_dir`) |
| The fonts installed, in the theme editor | a made-up list (`Setup::fonts`) |

`dhd-portal`'s tests talk to its services over a socket pair of their own, never the session
bus, with a shell script standing in for `dhd`.

A few tests in `dhd-core` are marked `#[ignore]` because they do use the real trash. They are
for running by hand, on purpose.

### Looking at the window without opening one

Tests marked `#[ignore]` with "writes images" render `App::view` headlessly:

```sh
ICED_TEST_BACKEND=tiny-skia cargo test -p dhd -- --ignored renders_screenshots
```

The images land in `target/screenshots/`. `shoot(&h, "name")` in a test takes one. Use this for
any change to the view: put the app in the state you want with the harness, shoot it, and look.

### Speed

`measures_a_very_large_folder` lists a folder of 50,000 files, prints how long listing, drawing
and moving the cursor take, and fails if building the view or moving the cursor takes 8 ms or
more. It is slow to set up, so it is `#[ignore]`d too; run it by name after a change to the
list or the view:

```sh
cargo test -p dhd --release -- --ignored --nocapture measures_a_very_large_folder
```

## Before a change is done

```sh
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets
cargo build --release -p dhd -p dhd-portal -p dhd-root
```

All four clean. Then the paperwork, which is part of the change:

- `config.example.toml` for a new config key or action name; `README.md` and this wiki for
  anything a user can see.
