# Morning notes

Written overnight on 2026-12-08 while you slept. Read top to bottom: what to try first, then the
choices to go through, then the log of what was done. `DECISIONS.md` has the same decisions in
its usual terse form; this file adds the alternatives.

## Try first

The night's work stopped at about 04:00; the rest of the list was finished in the morning.
Everything below is built, tested (248 automated tests, all passing) and in the release binary.
None of it has been seen in a real window; I only looked at headless screenshots.

Run `./target/release/dhd` and try, in this order:

1. **The window itself**: drag the header, double-click it, resize from the edges, the three
   buttons. If corners or shadow look wrong on KDE, set `[window] corner_radius = 0`.
2. **`T`**: the theme picker. Arrow through it; the window changes as you go. `docs/themes.png`
   shows all thirteen.
3. **`g` and wait**: the key hints.
4. **`, s`** then click the "Name" column title: sorting.
5. **`O`** on a file: open with. This reads your real application lists for the first time.
6. **`b`** in a folder: bookmark. **`A`**: new file. **`g d`**: the whole sidebar by keyboard.
   Note `g d`, enter used to land on the first drive and now lands on Home.
7. Does **`c p`** copy the path now? Still unanswered from before.
8. Copy `examples/plugins/templates.lua` to `~/.config/dhd/plugins/`, put a file in
   `~/Templates`, press **`g n`**: a plugin asking two questions.

Not run by me, yours to run when you want them: `dist/install.sh`, then
`dist/portal.sh enable` and `dist/default-file-manager.sh enable`.

**Left undone** (in the order I would have gone on):

- Ideas noted but not started: undo for file operations, a sort order remembered per folder,
  the desktop's icon theme as an option, more plugin events. Drag and drop to other programs
  is not possible with iced on Wayland today.
- Nothing is committed; the project is still not a git repository.

## Choices to go through

Each has what I picked, why, and what else it could be. Say the number and the alternative and I
will switch it.

### Themes

1. **Themes are CSS files of custom properties.** Your idea, taken as is:

   ```css
   :root {
     --background: #2e3440;
     --text: #d8dee9;
     --accent: #88c0d0;
   }
   ```

   Three colours are enough; the other seven (surface, muted, selection, marked, search, border,
   danger) are mixed from them when left out. A theme may also set `--font`, `--font-size`,
   `--row-height`, `--radius` and `--syntax` (the colours for code in the preview).
   *Alternatives:* (a) TOML theme files, consistent with the config but less familiar and no
   editor colour swatches; (b) real CSS with selectors (`.sidebar { background: … }`), far more
   power but it needs a CSS engine and ties themes to the widget tree, so every layout change
   would break themes. I would only go to (b) if you find properties too coarse.

2. **Only declarations are read; unknown properties are ignored silently.** That lets a theme
   carry a palette (`--blue: #89b4fa; --accent: var(--blue);`). The cost: a typo such as
   `--acent` is not reported. *Alternative:* warn about properties nothing uses. I held back
   because pasted palettes would then warn about every spare colour.

3. **`name = "auto"` is the default and follows the desktop**: `~/.config/dhd/theme.css` if there
   is one, else GTK's colours (your Matugen setup), else the built-in blue. This replaces
   `colors = "auto"` and `colors.toml`, which I had added a few hours earlier and you have not
   used. `name = "dhd-dark"` is the old `colors = "builtin"`.
   *Alternative:* keep `colors` as a separate switch from `name`. One key seemed simpler.

4. **Thirteen themes are built in**: dhd-dark, dhd-light, Catppuccin Mocha and Latte, Gruvbox dark
   and light, Nord, Tokyo Night, Dracula, Rose Pine, Solarized dark and light, Everforest. See
   them all in `docs/themes.png`. The palettes are from memory of the published ones, so a shade
   may be off; they are plain files in `crates/dhd-config/themes/` if you want to correct one.
   *Alternative:* ship only dhd-dark and dhd-light and leave the rest to users.

5. **A theme picker on `T`** (`ctrl+alt+t` in the conventional keymap). Moving through the list
   tries each theme on live; enter keeps it, escape goes back.
   *Alternative key:* `g s` or palette-only. `T` was free and easy to remember.

6. **A pick is remembered in `~/.local/state/dhd/theme`, not written into your config file.** If
   the config file names a theme, that one comes back at the next start and the status bar says
   so. *Alternative:* have the picker rewrite `name =` in `config.toml`. I avoided editing a
   file you write by hand, but it would make the config the single place the theme is recorded.

7. **Anything written in `[theme]` beats the theme file**, colours and sizes alike, so one line in
   the config can pin your font over every theme. *Alternative:* the theme file wins. Then a
   theme could override your font size, which seemed wrong.

8. **`--radius` in a theme sets how round highlights are; the window's corners stay in
   `[window] corner_radius`**, because the window's shape is fixed when it opens.

### Installing, Open/Save dialogs, "Show in folder"

9. **Three scripts you run, nothing I ran.** `dist/install.sh` installs under `~/.local` and
   changes no behaviour. `dist/portal.sh enable` gives Open/Save dialogs to DHD.
   `dist/default-file-manager.sh enable` makes folders and "Show in folder" open DHD.
   `dist/uninstall.sh` undoes all of it. I ran them only inside a scratch home folder.
   *Alternatives:* one script that does everything (quicker, but switching the system's file
   dialog felt like its own decision); or a proper package (PKGBUILD), which the brief rules out
   for now.

10. **`portal.sh` never edits a portals file you wrote**; it prints the line to add. It writes
    `~/.config/xdg-desktop-portal/kde-portals.conf` (and `niri-portals.conf`) as a copy of the
    system's with the file chooser set to DHD. *Alternative:* edit an existing file in place
    with a backup.

11. **"Show in folder" goes through `dhd-portal --file-manager`**, a second mode of the same
    small program, started by D-Bus when a browser asks. *Alternative:* build it into `dhd`
    itself, which would mean a D-Bus library in the file manager.

### Daily-use additions

12. **Key hints**: press `g` and wait a third of a second, and a panel in the corner lists what
    can follow (`g` first item, `h` home, `d` drives, …). Typed quickly, nothing appears.
    `[general] key_hints = false` turns it off; `key_hint_delay` sets the wait.
    *Alternatives:* show at once (set the delay to 0); a full cheat-sheet overlay on `?` (the
    command palette on `:` already lists every action with its keys, so I did not add one).

13. **Sorting while running**: `, n` / `, s` / `, m` for name, size, date and `, r` to reverse,
    or click a column title. Size and date start largest and newest first. The order lasts until
    DHD closes. *Alternatives:* remember the order between runs, or per folder (Dolphin does
    per folder; it needs a store of folder settings, which I left out).

14. **`A` makes an empty file**, beside `a` for a folder. *Alternative:* one key where a trailing
    `/` in the name means folder, as yazi does.

15. **File-type icons by name ending** (image, audio, video, archive, code, text). They are
    DHD's own line drawings, tinted by the theme. *Alternative:* the desktop's icon theme
    (Breeze, Papirus…). That would look like every other app and ignore the theme's colours,
    and it needs an icon-theme lookup; say if you would rather have it.

16. **Icons can be replaced** with your own SVGs in `~/.config/dhd/icons/` (`folder.svg`,
    `file.svg`, `image.svg`, … `close.svg`). Read at start, not live.

17. **Bookmarks on `b`** (`ctrl+d` conventional): toggles a bookmark for the folder you are in.
    Bookmarks show in the sidebar under the places and are kept in `~/.local/state/dhd/bookmarks`.
    *Alternatives:* keep them in the config file only (then DHD never writes them, you do); or
    vim-style lettered marks (`m a`, `' a`). Lettered marks are quicker to jump to but invisible;
    say if you want them as well.

18. **`[sidebar] places` in the config** replaces the default places (Home, Desktop, …) with your
    own list. Left out, nothing changes.

19. **`g d` lists the whole sidebar** (places, bookmarks, drives, servers), where it listed only
    drives and servers. Its palette name is now "Go to a place or drive". *Alternative:* a
    separate key for places and bookmarks.

20. **Free space and marked size in the status bar**: "7 items · 2 marked (1.4 MiB) · 212 GiB
    free". *Alternative:* leave the bar quieter and show free space only in the drives list.

21. **Open with on `O`** (`ctrl+shift+o` conventional): a picker of applications for the file
    under the cursor or the marked files. The default leads, then others that take that kind
    of file, then every other installed application. Terminal applications are left out, and
    choosing one does not change the default. *Alternatives:* add "always use this" to set the
    default; include terminal applications by starting them in your terminal.

25. **Restoring tabs is opt-in**: `[general] restore_tabs = true` brings back the last run's
    tabs and splits when DHD starts with no folder named. Off by default, because `dhd` typed
    in a terminal is expected to open where you are. Saved on quitting, so a killed window
    keeps the session before it. *Alternatives:* on by default (as Dolphin does); or restore
    only when started from the launcher, not a terminal.

28. **The row under the mouse is tinted**, in the file lists and the pickers. Pressing any key
    clears the tint until the mouse moves again. *Alternative:* no hover at all, as a
    keyboard-first tool; `--selection` in a theme decides its colour either way.

### Plugins

22. **Plugin commands can ask questions**: `dhd.prompt { title, default, run }` for a line of
    text and `dhd.pick { title, items, run }` for one of a list. They use DHD's own prompt and
    fuzzy picker, and `run` gets the answer. Before this a plugin could only act on what was
    under the cursor. *Alternative:* a blocking style (`local name = dhd.prompt("Name:")`),
    nicer to write but it needs coroutines through the host; I can add it on top later without
    breaking this form.

23. **`dhd.list(path)`** returns a folder's entries (`name`, `path`, `is_dir`, `size`).

24. **Two more example plugins** in `examples/plugins/`: `terminal.lua` (terminal here on
    `g s`; `g t` was taken by next tab) and `templates.lua` (new file from `~/Templates` on
    `g n`). They are examples, not installed. *Alternative:* build "terminal here" in as a
    real action with a `[general] terminal` setting. I kept it a plugin to show the API is
    enough for it; say if you would rather it were built in.

26. **Plugins hear when the folder in front changes**: `dhd.on("cd", function(ctx) … end)`. It
    fires on going somewhere and on switching tab or pane, in the background, with two seconds
    for all handlers together. *Alternatives:* more events (start, quit, a file being opened,
    marks changing); I built only the one I had a use for. Say which you want.

27. **Plugins can write in the window**: `dhd.segment(name, text)` for status-bar text,
    `dhd.place { name, path }` for a sidebar folder, `dhd.mark { paths }` to set the marks.
    Plugin places go after yours in the top group. *Alternative:* a "Plugins" group of their
    own in the sidebar. `examples/plugins/git-branch.lua` uses the first two ideas to show the
    git branch in the status bar.

## Added beyond the brief

- **Thirteen built-in themes and a theme picker** (see choices 4 and 5).
- **`dhd --themes` and `dhd --print-theme <name>`**: list the themes, and print a built-in one as
  a start for your own (`dhd --print-theme nord > ~/.config/dhd/themes/mine.css`).
- **Contrast checks on the built-in themes** in the tests, so a theme with unreadable text fails
  the build.

- **"Show in folder" support** (`org.freedesktop.FileManager1`), so browsers can reveal a
  download in DHD. Off until `dist/default-file-manager.sh enable`.
- **`dhd <file>`** opens the file's folder with the cursor on the file.
- **A launcher entry and an app icon** (`dist/dhd.desktop`, `dist/dhd.svg`: a ring of seven keys
  round a lit centre).
- **A README**, mostly for the theme reference. The brief lists docs as a non-goal for v1; this
  is one page and easy to delete.

- **Key hints, runtime sorting with clickable column titles, new empty file, file-type icons,
  replaceable icons** (choices 12 to 16).

- **Bookmarks, configurable sidebar places, free space and marked size in the status bar**
  (choices 17 to 20).
- **A speed measurement**: 50,000 files list in about 40 ms; a key press or redraw takes under
  0.1 ms. Kept as a test (`measures_a_very_large_folder`) that fails if drawing gets slow.

- **Open with** (choice 21).
- **Plugin questions, `dhd.list`, two example plugins** (choices 22 to 24).
- **Restoring the last run's tabs**, off unless asked for (choice 25).
- **Plugin events, status-bar text, sidebar places and marking from plugins; a git-branch
  example; a tint on the row under the mouse** (choices 26 to 28).

## Log

- 01:55 Started. Plan for the night, in order: themes as CSS files (your idea), the leftovers of
  phase 5 (install files for the Open/Save dialog), then the gaps between DHD and a daily file
  manager, most useful first.
- 02:15 Themes done: CSS theme files, thirteen built in, live theme picker, Matugen template
  moved to CSS, example config rewritten. 224 tests pass; release binary rebuilt. Checked every
  theme in headless screenshots (`docs/themes.png`).
- 02:40 Phase 5 finished off: install, portal and default-file-manager scripts, uninstall,
  launcher entry, icon, "Show in folder" service, `dhd <file>`. README written. Brief marked.
  228 tests pass.
- 03:10 Key hints, sorting from keys and column titles, new file, file-type icons and icon
  overrides. 234 tests pass.
- 03:40 Bookmarks, sidebar places from the config, the sidebar picker, free space and marked
  size in the status bar, the speed measurement. 236 tests pass, lint clean.
- 04:00 Open with. 240 tests pass. Usage limit reached; stopped here. See "Try first" at the top
  for what is left.
- Morning: README keys brought up to date; plugins can ask for text or a choice, `dhd.list`,
  two example plugins. 244 tests pass, lint clean.
- Morning: restoring tabs (opt-in). 245 tests pass, lint clean, release binary rebuilt.
- Morning: the Claude Doc copy of the brief brought up to date.
- Morning: plugin events, status-bar text, sidebar places and marking from plugins; the
  git-branch example; hover tint. 248 tests pass, lint clean, release binary rebuilt.
- Later: "open this folder with" on `g o`, asked for by you. 249 tests pass.

## After the first day of use

You tried the overnight work on 2026-12-08, found it as expected, and asked for the ideas I had
noted. All five are built; `DECISIONS.md` has them under "After the first day of use". The
choices to look at, numbered on from the list above:

29. **Undo on `u`** (`ctrl+z` conventional), twenty operations deep, for the run only. What an
    operation made goes to the trash rather than being deleted. Deleting for good and "extract
    to" cannot be undone; there is no redo. *Alternatives:* redo on `ctrl+r`-style key; keep
    the undo list between runs; delete copies outright instead of trashing them.

30. **A sort order belongs to the folder it was chosen in** and is remembered between runs.
    `[general] sort_scope = "everywhere"` gives back yesterday's behaviour (every folder, until
    DHD closes). *Alternative:* make "everywhere" the default and folders the option.

31. **"Open with" leads with what you used last** for that kind of file, then what you used
    before, then the desktop's default. So `g o`, enter opens the folder in the IDE you picked
    last time. *Alternative:* keep the desktop's default on top and list recent ones under it.

32. **Plugin events `hover`, `open` and `done`** join `cd`.

33. **`[theme] icons = "desktop"`** uses your desktop's icon theme (yours is set to
    Wallpaper-Icons) for files, folders and places; `"dhd"` stays the default. The icons keep
    their own colours, so they do not follow DHD's theme. *Alternatives:* make "desktop" the
    default; or let a CSS theme choose (`--icons`).

To check by hand, since tests cannot: `u` after trashing something (it restores from your real
trash, which no test of mine touched), and `icons = "desktop"` with your real theme.

- Later on 2026-12-08: undo, per-folder sorting, recent applications in "open with", three more
  plugin events, the desktop's icon theme. 258 tests pass, lint clean, release binary rebuilt.
