# Morning notes

Written overnight on 2026-12-08 while you slept. Read top to bottom: what to try first, then the
choices to go through, then the log of what was done. `DECISIONS.md` has the same decisions in
its usual terse form; this file adds the alternatives.

**The newest notes are at the very foot, under "While you were out"** (2026-12-08, evening):
what was added unattended, what to try, and what is yours to decide.

**Where things stood before that is under "The review"**: the choices below were gone
through later the same day, and what follows is kept as it was written, with each choice's
outcome added to it.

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
7. Does **`c p`** copy the path now? Still unanswered from before. (Since the review, `c p` is
   built in rather than a plugin's.)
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

Each has what I picked, why, and what else it could be. We went through all of them on
2026-12-08: each now ends with what was decided, and "The review" at the foot of this file lists
what changed and what to try.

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

   → **Decided, 2026-12-08:** **Changed.** You chose "the selector subset": themes now also take
   rules for DHD's parts, with a fixed set of properties (`.sidebar { background: … }`). The colours
   above work as before. `dhd --print-theme base` lists every part.

2. **Only declarations are read; unknown properties are ignored silently.** That lets a theme
   carry a palette (`--blue: #89b4fa; --accent: var(--blue);`). The cost: a typo such as
   `--acent` is not reported. *Alternative:* warn about properties nothing uses. I held back
   because pasted palettes would then warn about every spare colour.

   → **Decided, 2026-12-08:** **Changed.** You chose to warn for rules only: an unknown part, state
   or property inside a rule is said in the status bar with file and line; spare palette colours
   stay silent.

3. **`name = "auto"` is the default and follows the desktop**: `~/.config/dhd/theme.css` if there
   is one, else GTK's colours (your Matugen setup), else the built-in blue. This replaces
   `colors = "auto"` and `colors.toml`, which I had added a few hours earlier and you have not
   used. `name = "dhd-dark"` is the old `colors = "builtin"`.
   *Alternative:* keep `colors` as a separate switch from `name`. One key seemed simpler.

   → **Decided, 2026-12-08:** **Kept.**

4. **Thirteen themes are built in**: dhd-dark, dhd-light, Catppuccin Mocha and Latte, Gruvbox dark
   and light, Nord, Tokyo Night, Dracula, Rose Pine, Solarized dark and light, Everforest. See
   them all in `docs/themes.png`. The palettes are from memory of the published ones, so a shade
   may be off; they are plain files in `crates/dhd-config/themes/` if you want to correct one.
   *Alternative:* ship only dhd-dark and dhd-light and leave the rest to users.

   → **Decided, 2026-12-08:** **Kept**, all thirteen.

5. **A theme picker on `T`** (`ctrl+alt+t` in the conventional keymap). Moving through the list
   tries each theme on live; enter keeps it, escape goes back.
   *Alternative key:* `g s` or palette-only. `T` was free and easy to remember.

   → **Decided, 2026-12-08:** **Kept**; not raised in the review.

6. **A pick is remembered in `~/.local/state/dhd/theme`, not written into your config file.** If
   the config file names a theme, that one comes back at the next start and the status bar says
   so. *Alternative:* have the picker rewrite `name =` in `config.toml`. I avoided editing a
   file you write by hand, but it would make the config the single place the theme is recorded.

   → **Decided, 2026-12-08:** **Kept**: the state file.

7. **Anything written in `[theme]` beats the theme file**, colours and sizes alike, so one line in
   the config can pin your font over every theme. *Alternative:* the theme file wins. Then a
   theme could override your font size, which seemed wrong.

   → **Decided, 2026-12-08:** **Kept**: the config wins.

8. **`--radius` in a theme sets how round highlights are; the window's corners stay in
   `[window] corner_radius`**, because the window's shape is fixed when it opens.

   → **Decided, 2026-12-08:** **Kept**; nothing to choose.

### Installing, Open/Save dialogs, "Show in folder"

9. **Three scripts you run, nothing I ran.** `dist/install.sh` installs under `~/.local` and
   changes no behaviour. `dist/portal.sh enable` gives Open/Save dialogs to DHD.
   `dist/default-file-manager.sh enable` makes folders and "Show in folder" open DHD.
   `dist/uninstall.sh` undoes all of it. I ran them only inside a scratch home folder.
   *Alternatives:* one script that does everything (quicker, but switching the system's file
   dialog felt like its own decision); or a proper package (PKGBUILD), which the brief rules out
   for now.

   → **Decided, 2026-12-08:** **Changed.** You chose to add a PKGBUILD and keep the scripts:
   `dist/PKGBUILD`, for a distribution of your own. Built with `makepkg` to check it, never
   installed.

10. **`portal.sh` never edits a portals file you wrote**; it prints the line to add. It writes
    `~/.config/xdg-desktop-portal/kde-portals.conf` (and `niri-portals.conf`) as a copy of the
    system's with the file chooser set to DHD. *Alternative:* edit an existing file in place
    with a backup.

    → **Decided, 2026-12-08:** **Kept**: it prints the line.

11. **"Show in folder" goes through `dhd-portal --file-manager`**, a second mode of the same
    small program, started by D-Bus when a browser asks. *Alternative:* build it into `dhd`
    itself, which would mean a D-Bus library in the file manager.

    → **Decided, 2026-12-08:** **Kept** in `dhd-portal`.

### Daily-use additions

12. **Key hints**: press `g` and wait a third of a second, and a panel in the corner lists what
    can follow (`g` first item, `h` home, `d` drives, …). Typed quickly, nothing appears.
    `[general] key_hints = false` turns it off; `key_hint_delay` sets the wait.
    *Alternatives:* show at once (set the delay to 0); a full cheat-sheet overlay on `?` (the
    command palette on `:` already lists every action with its keys, so I did not add one).

    → **Decided, 2026-12-08:** **Kept**: after 350 ms.

13. **Sorting while running**: `, n` / `, s` / `, m` for name, size, date and `, r` to reverse,
    or click a column title. Size and date start largest and newest first. The order lasts until
    DHD closes. *Alternatives:* remember the order between runs, or per folder (Dolphin does
    per folder; it needs a store of folder settings, which I left out).

    → **Decided, 2026-12-08:** **Superseded** by choice 30: the order is remembered per folder.

14. **`A` makes an empty file**, beside `a` for a folder. *Alternative:* one key where a trailing
    `/` in the name means folder, as yazi does.

    → **Decided, 2026-12-08:** **Changed.** You asked for both: `a` and `A` stay, and both take
    paths. `test/test.txt` makes the folder and the file; a name ending in `/` is a folder.

15. **File-type icons by name ending** (image, audio, video, archive, code, text). They are
    DHD's own line drawings, tinted by the theme. *Alternative:* the desktop's icon theme
    (Breeze, Papirus…). That would look like every other app and ignore the theme's colours,
    and it needs an icon-theme lookup; say if you would rather have it.

    → **Decided, 2026-12-08:** **Superseded** by choice 33: the desktop's icons are an option.

16. **Icons can be replaced** with your own SVGs in `~/.config/dhd/icons/` (`folder.svg`,
    `file.svg`, `image.svg`, … `close.svg`). Read at start, not live.

    → **Decided, 2026-12-08:** **Kept**; nothing to choose.

17. **Bookmarks on `b`** (`ctrl+d` conventional): toggles a bookmark for the folder you are in.
    Bookmarks show in the sidebar under the places and are kept in `~/.local/state/dhd/bookmarks`.
    *Alternatives:* keep them in the config file only (then DHD never writes them, you do); or
    vim-style lettered marks (`m a`, `' a`). Lettered marks are quicker to jump to but invisible;
    say if you want them as well.

    → **Decided, 2026-12-08:** **Changed.** You asked for lettered marks too: `m` then a letter, `'`
    then the letter. Bookmarks stay as they are.

18. **`[sidebar] places` in the config** replaces the default places (Home, Desktop, …) with your
    own list. Left out, nothing changes.

    → **Decided, 2026-12-08:** **Kept**; nothing to choose.

19. **`g d` lists the whole sidebar** (places, bookmarks, drives, servers), where it listed only
    drives and servers. Its palette name is now "Go to a place or drive". *Alternative:* a
    separate key for places and bookmarks.

    → **Decided, 2026-12-08:** **Changed.** You asked for both: `g d` is drives and servers again,
    `g p` is places and bookmarks, and `[general] all_destinations = true` puts everything on `g d`.

20. **Free space and marked size in the status bar**: "7 items · 2 marked (1.4 MiB) · 212 GiB
    free". *Alternative:* leave the bar quieter and show free space only in the drives list.

    → **Decided, 2026-12-08:** **Kept.**

21. **Open with on `O`** (`ctrl+shift+o` conventional): a picker of applications for the file
    under the cursor or the marked files. The default leads, then others that take that kind
    of file, then every other installed application. Terminal applications are left out, and
    choosing one does not change the default. *Alternatives:* add "always use this" to set the
    default; include terminal applications by starting them in your terminal.

    → **Decided, 2026-12-08:** **Kept** as is.

25. **Restoring tabs is opt-in**: `[general] restore_tabs = true` brings back the last run's
    tabs and splits when DHD starts with no folder named. Off by default, because `dhd` typed
    in a terminal is expected to open where you are. Saved on quitting, so a killed window
    keeps the session before it. *Alternatives:* on by default (as Dolphin does); or restore
    only when started from the launcher, not a terminal.

    → **Decided, 2026-12-08:** **Kept**: off unless set.

28. **The row under the mouse is tinted**, in the file lists and the pickers. Pressing any key
    clears the tint until the mouse moves again. *Alternative:* no hover at all, as a
    keyboard-first tool; `--selection` in a theme decides its colour either way.

    → **Decided, 2026-12-08:** **Kept**: tinted.

### Plugins

22. **Plugin commands can ask questions**: `dhd.prompt { title, default, run }` for a line of
    text and `dhd.pick { title, items, run }` for one of a list. They use DHD's own prompt and
    fuzzy picker, and `run` gets the answer. Before this a plugin could only act on what was
    under the cursor. *Alternative:* a blocking style (`local name = dhd.prompt("Name:")`),
    nicer to write but it needs coroutines through the host; I can add it on top later without
    breaking this form.

    → **Decided, 2026-12-08:** **Changed.** You chose to add the blocking form: `local name =
    dhd.prompt("Name:")`. The `run` form still works.

23. **`dhd.list(path)`** returns a folder's entries (`name`, `path`, `is_dir`, `size`).

    → **Decided, 2026-12-08:** **Kept**; nothing to choose.

24. **Two more example plugins** in `examples/plugins/`: `terminal.lua` (terminal here on
    `g s`; `g t` was taken by next tab) and `templates.lua` (new file from `~/Templates` on
    `g n`). They are examples, not installed. *Alternative:* build "terminal here" in as a
    real action with a `[general] terminal` setting. I kept it a plugin to show the API is
    enough for it; say if you would rather it were built in.

    → **Decided, 2026-12-08:** **Changed.** You chose to build it in and keep the plugin as an
    example: `g s` opens a terminal here, `[general] terminal` names it. The example moved to `g S`.

26. **Plugins hear when the folder in front changes**: `dhd.on("cd", function(ctx) … end)`. It
    fires on going somewhere and on switching tab or pane, in the background, with two seconds
    for all handlers together. *Alternatives:* more events (start, quit, a file being opened,
    marks changing); I built only the one I had a use for. Say which you want.

    → **Decided, 2026-12-08:** **Kept**; three more events came with choice 32.

27. **Plugins can write in the window**: `dhd.segment(name, text)` for status-bar text,
    `dhd.place { name, path }` for a sidebar folder, `dhd.mark { paths }` to set the marks.
    Plugin places go after yours in the top group. *Alternative:* a "Plugins" group of their
    own in the sidebar. `examples/plugins/git-branch.lua` uses the first two ideas to show the
    git branch in the status bar.

    → **Decided, 2026-12-08:** **Changed**, on my suggestion when you asked for one: plugin places
    still join yours, and `dhd.place { group = "…" }` gives one a heading of its own.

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

    → **Decided, 2026-12-08:** **Changed.** You asked for redo: `U` (`ctrl+shift+z` conventional).
    The rest is kept.

30. **A sort order belongs to the folder it was chosen in** and is remembered between runs.
    `[general] sort_scope = "everywhere"` gives back yesterday's behaviour (every folder, until
    DHD closes). *Alternative:* make "everywhere" the default and folders the option.

    → **Decided, 2026-12-08:** **Kept**: that folder, remembered.

31. **"Open with" leads with what you used last** for that kind of file, then what you used
    before, then the desktop's default. So `g o`, enter opens the folder in the IDE you picked
    last time. *Alternative:* keep the desktop's default on top and list recent ones under it.

    → **Decided, 2026-12-08:** **Changed.** You chose the desktop's default first; what you used
    before comes under it.

32. **Plugin events `hover`, `open` and `done`** join `cd`.

    → **Decided, 2026-12-08:** **Kept**; nothing to choose.

33. **`[theme] icons = "desktop"`** uses your desktop's icon theme (yours is set to
    Wallpaper-Icons) for files, folders and places; `"dhd"` stays the default. The icons keep
    their own colours, so they do not follow DHD's theme. *Alternatives:* make "desktop" the
    default; or let a CSS theme choose (`--icons`).

    → **Decided, 2026-12-08:** **Changed.** You chose to let a theme choose: `--icons: Papirus;` in
    a theme. `dhd` stays the default and the config's `icons` wins.

To check by hand, since tests cannot: `u` after trashing something (it restores from your real
trash, which no test of mine touched), and `icons = "desktop"` with your real theme.

- Later on 2026-12-08: undo, per-folder sorting, recent applications in "open with", three more
  plugin events, the desktop's icon theme. 258 tests pass, lint clean, release binary rebuilt.

## The review

On 2026-12-08 we went through the 33 choices. Twenty were kept or needed no choosing; the
thirteen that changed are built, each marked above and logged in `DECISIONS.md` under "The
review". In short:

| Choice | Now |
| --- | --- |
| 1, 2 | Themes take rules for parts of the window, and say what is wrong with one |
| 33 | A theme can name its icons (`--icons`) |
| 9 | `dist/PKGBUILD` beside the scripts |
| 14 | `a` and `A` take paths: `test/test.txt` |
| 17 | Lettered marks: `m a`, `' a` |
| 19 | `g d` drives and servers, `g p` places and bookmarks, `all_destinations` for one list |
| 24 | A terminal here, built in on `g s` |
| (try-first 7) | Copy path, built in on `c p` |
| 29 | Redo on `U` |
| 31 | "Open with" leads with the desktop's default |
| 22 | Plugin commands can wait: `local name = dhd.prompt("Name:")` |
| 27 | `dhd.place { group = "…" }` |

**Try**, in this order:

1. `dhd --print-theme base | less`: every part a theme can restyle. Then put a rule in a theme
   of your own (`~/.config/dhd/themes/mine.css`), say
   `.files .row:selected { background: transparent; border: 2px solid var(--accent); }`, pick
   the theme with `T`, and save a typo into it to see the complaint.
   `target/screenshots/theme-with-rules-tiny-skia.png` is a headless render of such a theme.
2. `a`, type `one/two/notes.txt`, enter; `u` takes all of it back, `U` puts it back.
3. `m a` in one folder, go elsewhere, `' a`. `'` and wait: the letters in use.
4. `g s`: does your terminal open here? If the wrong one does, set `[general] terminal`.
5. `c p` on a file, paste somewhere.
6. `g p`, `g d`.

**Not seen by me in a real window**, only in tests and headless renders: all of the above.
Specifically unproven: which terminal `g s` finds on your machine; redo of something restored
from the real trash; `--icons` with a real icon theme.

**Not done:** the review's changes are not committed (one commit exists, `81db92c`, from before
them), and nothing is pushed. (Since then: both commits are made and pushed, and DHD is
GPL-3.0-or-later.)

- Later on 2026-12-08: the review, and everything it changed.

## While you were out (2026-12-08, evening)

You asked me to keep going: add what a file manager needs, note it so we can go through it, and
start the documentation as a wiki. This is that note. `DECISIONS.md` has the same under
"Additions while the user was away", in its terse form.

324 tests pass and the linter is clean. You installed it with `dist/install.sh --no-build`,
tried it in a real window on the evening of 2026-12-08, said it all seemed to be working, and
asked for it to be committed and pushed.

### What was added

| What | Keys (vim / conventional) |
| --- | --- |
| Properties: kind, size, what a folder holds, dates, owner, nine permission switches | `g i` / `alt+enter`, and the foot of the right-click menu |
| Files on the desktop's clipboard: copy here, paste in Dolphin, and the other way | `y` `x` `p` as before |
| Paste as links | `P` / `ctrl+shift+v` |
| Search inside the files under a folder | `g /` / `ctrl+shift+f` |
| Show only the names that fit what you type (`*.jpg` too) | `, f` / `ctrl+i` |
| Mark by a pattern (`*.jpg`), turn the marks about | `*`, `v` / `ctrl+s`, `ctrl+shift+a` |
| Mark with the mouse | `ctrl`+click, `shift`+click |
| Copy the name | `c n` / `ctrl+alt+c` |
| Drop onto a folder's row or a place in the sidebar, from outside or within the window | the mouse |
| SVGs previewed as pictures | |
| Plugin commands in the right-click menu | `menu = true` in `dhd.command` |
| `dhd --check`: everything wrong with the config, theme and plugins at once | a terminal |
| Hide and show the preview pane | `, p` / `f11` |
| Back and forward on a mouse's thumb buttons | |
| Copies keep the date of their source | |
| The wiki: twenty pages in `wiki/`, three of them checked by tests | start at `wiki/Home.md` |

### Try, in this order

Safest first. I have seen all of it only in tests and headless renders.

1. `g i` on a file, on a folder with a lot in it, and with several marked. `h j k l` and
   `space` on the switches. Does the folder's total look right next to `du -sb`?
2. `*`, type `*.md`, enter. `v`. `ctrl`+click and `shift`+click on rows.
3. `y` on a file, go elsewhere, `P`. Then `u`. `g /` in a folder of source or notes, type a
   word, enter; type more to narrow the lines, enter on one.
4. `, p` twice. The thumb buttons, if your mouse has them.
5. **The clipboard.** `y` on a file in DHD, paste in Dolphin. Copy a file in Dolphin, `p` in
   DHD. Cut in one, paste in the other. If anything is off, `[general] clipboard = false` puts
   it back as it was, and nothing here can close the window: it uses a connection of its own.
6. **Drag and drop**, now with more to it: drag a file onto a
   folder in the same list (the folder should light up, then "Move into … / Copy into …");
   drag between panes; drag in from Dolphin onto a folder row; drag onto a bookmark in the
   sidebar. If the window closes, `[general] drag_and_drop = false`, and tell me what you were
   doing.
7. `, f`, type `txt`, enter: only those names. `ctrl+a` marks what is shown. `esc` shows
   everything. A right click on a file with the example plugin in place offers "Copy name
   without its extension".
8. In a terminal: `dhd --check`. Preview an SVG.

### Yours to decide

Each is what I picked and what else it could be.

1. **The wiki lives in the repository** (`wiki/`), not in GitHub's wiki. Pages change in the
   same commit as the code and tests can check them. GitHub's own wiki needs a paid plan while
   the repository is private, and its first page has to be made on the website.
   `dist/publish-wiki.sh` copies the pages across whenever you want one (`--dry-run` shows what
   it would publish). *Or:* GitHub's wiki as the only home; or a generated site (mdBook) later.
2. **A plain click leaves the marks alone**; only `ctrl` and `shift` clicks change them. That
   fits DHD, where the cursor and the marks are two things, but Dolphin and Nautilus clear the
   selection on a plain click. *Or:* a plain click clears the marks.
3. **Permission switches act at once**, with no Apply and no undo on `u`. *Or:* an Apply button;
   or record the old mode so `u` puts it back.
4. **Paste means the desktop clipboard's files when another program copied since**, and DHD's
   own last copy otherwise. *Or:* always DHD's own, with a separate key for the clipboard's.
5. **A drop from another program is always a copy; a drag within DHD asks** move or copy.
   *Or:* move within a drive and copy across drives without asking, as some file managers do.
6. **The example plugin** was `copy-name` on `c n`, which is now built in. I changed it to
   `copy-stem` (the name without its extension) on `c s`. *Or:* drop the command from the
   example and leave the previewer.
7. **Words in the properties:** "Holds" for a folder's total; the switches read Read / Write /
   Run for a file and List / Change / Enter for a folder, with "No write" when off. *Or:* the
   usual r/w/x.
8. **Paste is always in the right-click menus**, even with nothing copied, since what there is
   to paste may be in another program; with nothing anywhere it says so. *Or:* ask the
   clipboard each time a menu opens and leave Paste out when it is empty.
9. **Searching inside files is plain text**, smart about case, and reads no `.gitignore`.
   *Or:* patterns (regular expressions); or handing it to `ripgrep` when that is installed.
10. **A filter goes when you leave the folder**, and hides marks along with names. *Or:* keep
    it across folders until `esc`, as Dolphin's filter bar does.
11. Still open from before: MIT for the examples; an embedded terminal; whether `programs`
    should default to `"run"`.

### Added and mended later the same evening

- **`dhd --check`** prints every problem with the config, its keys, the theme and the plugins,
  where the status bar shows the first. Exits with 1 when there is one. I tried it on a scratch
  config, not on yours: it is safe to run, it opens no window.
- **A drive or server that will not let go** (`g e`, the eject button): the panes that stepped
  out of it come back, where before they were left outside it.
- **Places, bookmarks, mounted drives and servers in the sidebar take drops**, from outside and
  from DHD's own lists, and light up while files are over them (`.sidebar .row:drop`).
- **SVGs are previewed as pictures**, drawn off the UI thread by the renderer iced already
  brings (no new crate in the build). Files an SVG links to are not read.
- **Plugin commands in the right-click menu**: `dhd.command { …, menu = true }`, or
  `menu = { "md", "txt" }` for files that end so. The example plugin's command uses it.
- **Servers connected to are remembered**: `up` and `down` at the "Connect to:" prompt, and at
  the foot of `g d`. A password typed into an address is never kept, and no longer shown in
  the status bar either (it was, before).
- **Bookmarks can be renamed and reordered** from their right-click menu, which also gained
  Properties.
- **Drives and servers in the sidebar have a right-click menu**: open, open in a new tab, eject
  or disconnect, properties; "Mount and open" for a drive that is not mounted.
- **"Show properties" from other programs** opens the properties dialog, by a new
  `dhd --properties FILE`. Needs the new `dhd-portal` running, so log out and in after
  installing, or it goes on only showing the item.

### A second pair of eyes

With this much uncommitted, I had a separate session read the whole change for bugs, without
telling it what I thought of the code. It confirmed the drop targets, the filter and the
permission arithmetic, and found nine things. All nine are mended, each with a test:

1. **`esc` did not call off a cut.** The cut stayed on the desktop's clipboard, so a later
   paste moved the file after all. Now `esc` takes it off the clipboard, and a paste will not
   take a called-off cut from there even where the clipboard could not be emptied.
2. **In the Miller layout, a drop over the parent's column went into a subfolder** of the main
   list that happened to be level with the pointer. It now goes into the folder shown.
3. **A mouse's back button worked under an open menu**, after which "Move to trash" would have
   been about a different list. The thumb buttons and the header's arrows now wait.
4. **A compressed file named `.svg`** would have been unpacked whole, however large. Not drawn.
5. **A move by dragging forgot what had been cut elsewhere**, and could empty a clipboard that
   by then held something else. Only a cut of the very things moved is forgotten, and the
   clipboard is emptied only if it still holds them.
6. **A paste went to the folder in front when the clipboard answered**, not when the key was
   pressed; and a paste straight after a copy could read the clipboard before the copy was on
   it. The folder is now fixed at the key, and the read waits for the copy to arrive.
7. **A search inside files given up with `esc`** could fill the next search's list with its
   own half-finished results.
8. **Properties of a link to a folder** said the folder "holds" the few bytes of the link.
9. **`dhd --check`** did not report an icon theme that is not installed.

### Found and left alone

The sessions that wrote the wiki read the code closely and listed what looked wrong or missing.
I fixed the small ones (see "Smaller" in `DECISIONS.md`). These are left, most useful first:

**Looks wrong**

- A theme rule always beats a more specific rule of the base theme: restyling
  `.files .row:selected` also changes the pane without the keyboard, since base's
  `:selected:unfocused` loses to it. This is how CSS ranks a page's rules over the browser's
  own, and a test pins it (`a_themes_rules_win_over_the_base_ones`), so it is deliberate; but
  it surprised the session reading the code, and it will surprise theme writers. The other
  way is to rank by how particular a rule is first, and by whose it is second.
- A password typed into a server's address (`sftp://me:secret@host`) is passed to `kioclient`
  or `gio` on their command line, as it always was: visible to your other programs while they
  run. DHD no longer keeps or shows it, but refusing such addresses and letting the desktop
  ask would be cleaner.
- Plugins are not sandboxed: Lua's `io` and `os` are there. The README did not say so; the wiki
  now does. Worth deciding whether that is the intent.
- `transparent` and `color-mix()` work in theme rules but not in the ten colour variables.
- An SVG built to be slow to draw holds up later previews until it is done: drawing it has no
  time limit, where `pdftoppm` and the like get five seconds. Files over 4 MiB are not drawn.
- `restore_tabs` has nothing to restore the first time it is turned on.
- Replacement icons are read once at start; themes, plugins and config reload live.
- `measures_a_very_large_folder` is `#[ignore]`d, so it guards speed only when run by name.

**Expected of a file manager and not there**

- A picture under the mouse while dragging.
- Encrypted (LUKS) drives: they are left out of the list with no word.
- Unmounting a removable drive without powering it off.
- Dragging the dividers between panes; reordering tabs; a rubber-band selection.
- Marks are dropped on leaving a folder.
- Properties: owner and group changes, permissions for everything inside a folder, checksums.
- File operations for plugins that join undo.
- Translations; a screen reader's view of the window.

**Packaging**

- `dist/PKGBUILD` still has `url="https://example.org/dhd"`, and removing the package does not
  undo `portal.sh enable` or `default-file-manager.sh enable`.
- No `rust-version` is declared; the code needs a recent stable (let-chains).
- `portal.sh enable` assumes `[preferred]` is the last section of the portal file it copies.
- `install.sh` and `uninstall.sh` reload the bus less carefully than `default-file-manager.sh`.

- Evening of 2026-12-08: the above. 324 tests pass.

## The seven additions (from 2026-12-09)

Built in the order in `BRIEF.md`, one commit each, not pushed. Choices of mine are in
`DECISIONS.md` under "Seven additions after v1".

- **Extract and trash** (done). `ctrl+e` (vim) or `alt+shift+e` (conventional), and "Extract
  and trash the archive" in the menu on an archive. To try: extract something, look in the
  trash for the archive, press `u` and see the archive back and the folder gone. If you would
  like other keys, say: these were the nearest free ones to `e`.
- **Copy notifications** (done, **needs a try by hand**: no test sends a real one). Start a
  copy that takes more than five seconds (a few GB, or to a USB stick), switch to another
  window, and a notification should say "Copying finished". `notify_after = 0` in the config
  makes every operation that ends out of sight send one, which is quicker to try. If nothing
  shows, `notify-send test` in a terminal says whether the desktop shows them at all.
- **Folder sizes** (done). On by default; `folder_sizes = false` turns them off. Worth a look
  in your home folder and in `/`: adding up a very large tree takes a while the first time
  (it shows `…` until done) and I could only time it on small trees. If it gets in the way
  there, the choices are a limit on how deep or how long it looks, or off by default.
- **Looking inside archives** (done). `enter` on an archive goes in; `h` comes out. Copy out
  with `y`, then `p` in a real folder. `archives = "open"` gives the old behaviour. Things to
  try for real: a big `.tar.gz` (the first listing reads the whole file), a `.7z` and a `.rar`
  if you have them (tests cover zip and tar only), and an archive with a password.
- **The grid** (done). `, g` in a folder of photos; `+` and `-` for size; `h`/`l` now move
  along the row in a grid (`enter` and `backspace` open and go up). Things to judge by eye:
  how the thumbnails look on your screen (they are made at 2× for HiDPI), whether 96 is the
  right starting size, and whether `h`/`l` changing meaning in a grid feels right or wrong.
  Thumbnails land in `~/.cache/thumbnails`, shared with Dolphin; a folder Dolphin has already
  seen should fill in at once.
- **As administrator** (done, **untested for real**: I ran nothing as root). To try: run
  `dist/install.sh` (it now installs `dhd-root` too), then in DHD copy a file, go to `/etc`
  (or any root-owned folder), paste. You should get "Do it as administrator?", then Plasma's
  password prompt, then "Copied 1 item, as administrator". Then delete it with `D` the same
  way. Things I could not check: that `pkexec` finds an agent, what the prompt says, and
  that stopping a long copy as administrator works. On niri you need a polkit agent running.
  The helper was tested end to end as an ordinary user, and the question and its answers
  with a stand-in for polkit.
- **Phones and cameras** (done, **untested for real**: no phone was plugged in). To try: plug
  in a phone, unlock it, choose file transfer. It should appear under "Drives" with a phone
  icon within a second or two. Click it. On Plasma this asks kio-fuse for `mtp:/`; I expect
  the window to land in the phone's storage. If it says "Could not open …", the status bar
  has KDE's reason and GVfs's: that text is what I need to see. Also worth a look: whether
  the phone's name reads well, and whether it vanishes when unplugged.

### Where things stand

All seven are in, each its own commit on `main`, **nothing pushed** (`git log origin/main..`
shows them). `cargo test --workspace`, clippy and fmt are clean. There is a third program
now, `dhd-root`, so `dist/install.sh` (without `--no-build`, or after
`cargo build --release -p dhd -p dhd-portal -p dhd-root`) installs three.

Not tested by hand, because they cannot be from here: notifications, as administrator, and
phones. The grid, the inside of an archive and the administrator's question were drawn
headless and looked at; the rest is covered by tests only.

**These were gone through on 2026-12-09**: see "The decisions, gone through" at the end of
this file for what you kept, what you changed and what to try.

Decisions I took that you may want to overrule, most arguable first (all in `DECISIONS.md`
under "Seven additions"):

1. `h`/`l` move along the row in a grid, so there `enter`/`backspace` open and go up.
2. As administrator: the password every time; not undoable; never the trash; never replace.
3. `enter` goes into archives but opens `.jar`, `.iso`, `.deb`, `.rpm` as the desktop does.
4. Grid view and icon size: the view is remembered per folder, the size only for the run.
5. A phone that is open is listed twice: with the drives, and under "Network".
6. Folder sizes are skipped on servers, phones and inside archives; so are thumbnails.

The README screenshots still show folders with a dash for a size: `dist/screenshots.sh`
redraws them when you are happy with how things look.

## Progress: the panel and the desktop (2026-12-09, later)

Both are in. To try, rebuild all three programs first (`dhd-portal` has a new job):
`dist/install.sh`, or `cargo build --release -p dhd -p dhd-portal -p dhd-root`.

- **The panel**: copy something that takes more than two seconds. A panel comes up bottom
  right with a bar, percent, speed and time left; × stops that job, `, o` hides the panel.
  Drawn headless and looked at (`target/screenshots/progress-panel-tiny-skia.png`).
- **The desktop** (**not seen for real**): start the same copy and switch to another window.
  After two seconds Plasma should show it as a job in the notifications, like Dolphin's,
  with a stop button; at the end it should say "Copied …" with "Open containing folder".
  Without copying anything, this shows a made-up job for six seconds:

  ```sh
  (printf 'job\t1\t42\t440401920\t1048576000\t52428800\t3\t12\t8000\tCopying\t3 of 12\t/tmp\n'
   sleep 6
   printf 'end\t1\tdone\tCopying finished\tCopied 12 items\n'; sleep 1) | ~/Projects/dhd/target/release/dhd-portal --progress
  ```

  Things I would like to hear about: whether the popup's wording reads well ("3 of 12 items
  to tmp" is Plasma's, from the figures), whether the name and icon are DHD's, and on niri
  whether mako or whatever you run there draws the bar.

## The decisions, gone through (2026-12-09)

You kept four as they were (`h`/`l` in a grid, the archive exceptions, skipping slow places,
the two-second wait) and "never the trash" for the administrator. The rest are changed and
built; nothing is pushed. Rebuild and install all three programs first: `dist/install.sh`.

To try, in this order:

1. **Grid size remembered.** `, g` in a folder, `+` a couple of times, close DHD, open it:
   the icons should be the size you left. Then set `grid_icon_size` to something else in
   the config: the grid should jump to that.
2. **The administrator, without the new rule.** Copy a file, go to `/etc`, paste, say yes,
   give the password. Then `u`: the password is asked for again, and the status should say
   "Undid the copy: 1 item deleted for good, as administrator".
3. **Remembering the password.** `dist/admin-policy.sh enable` (it runs one `sudo install`,
   and prints it first). Then repeat step 2: the prompt should now be in DHD's words, and
   the `u` straight after should not ask. `dist/admin-policy.sh status` shows the rule;
   `disable` removes it.
4. **Replace.** Make `/etc/dhd-test.txt` that way, change your copy, paste again and choose
   Replace. The question should warn that what is replaced is gone for good. Afterwards
   `D` on it, as administrator, to tidy up.
5. **A half-made copy.** Hard to set up by hand: a folder holding a file you may not read
   (`sudo chown root` and `chmod 600` one file in it), copied somewhere of yours. It
   should stop part way, ask, and end as one folder, not "name" and "name (1)".
6. **The phone, once.** Plug in, open it from "Drives". It should stay there, undimmed, and
   not appear under "Network". On Plasma there is nothing to disconnect; with `gvfs-mtp`
   and no kio-fuse there should be a button and a menu line.

What I could not check from here: every one of these that involves a password or a phone.
In particular whether polkit really keeps the password for the window (it depends on the
agent as well), and what the folder for a phone is called on your machine, which is what
tells DHD that a "Network" entry is a phone (`mtp/…` under kio-fuse, `mtp:host=…` under
GVfs). If the phone still shows twice, the path in the status bar while inside it is what
I need to see.

## The theme editor (2026-12-09)

Built, committed, not pushed. **I have not opened it in a real window**: it was drawn
headless (pictures in `target/screenshots/theme-editor-*.png`) and driven by tests.

To try: `dist/install.sh`, then `dhd-theme` (or "DHD Themes" in the launcher), or without
installing, `cargo run --release -p dhd -- --theme-editor`.

1. It should open on the theme DHD wears, as a copy called `my-<name>`, with a sample window
   on the right showing a made-up project folder.
2. Click **Accent**, drag the hue slider: the folders and highlights in the sample should
   follow as you drag. Type a hex in the field.
3. Try the buttons over the sample, each in turn.
4. Tick **Corners** and **Row height** and move them.
5. **Save**, then in DHD press `T` and pick it. With DHD still open, change a colour in the
   editor and save again: DHD should follow within a second.
6. Close with something unsaved: it should say so and stay open; close again to drop it.

Things I could not judge from a picture and would like to hear about:

- Whether dragging a slider is smooth. Each step rewrites a small file and restyles the
  sample; I expect it to be fine but have only seen single frames.
- Whether the window's size and the split between panel and sample feel right on your
  screen (it opens at 1560 by 900; the panel is 352 wide).
- Whether three sliders are enough, or a colour square is wanted.

**Opacity, added the same day.** Each colour has a fourth slider. To try:

1. In the editor open **Background**, pull Opacity to about 75%: a wallpaper appears behind
   the sample and shows through it. Do the same to **Surface**. Look at "A menu" and
   "Commands" with it.
2. **Save and use**, then open a new DHD window: your desktop should show through. This is
   the part I most want checked, on Plasma and on niri, as I have not seen it.
3. On niri, if the focus ring's colour fills the window, that is niri drawing it behind the
   window: `prefer-no-csd`, or a window rule with `draw-border-with-background false`.
4. In a DHD window that opened with a solid theme on niri, pick the see-through one with
   `T`: it should stay solid and say that it shows in the next window.

**Each colour's opacity its own, fixed after you tried it.** Background 100% with Surface
0% now gives a solid file list between clear bars, and the other way about. Worth a look in
the real window in Miller view and with the file dialog (the pick bar), which I only
reasoned about.

**Popups have their own colour now** ("Popups", last in the editor's list). Left alone it is
the surface made solid, so the properties dialog, menus and palette should be solid in a
see-through theme without doing anything. Open it and lower its opacity to taste.

**Where things come up** (bottom of the editor's panel): click one of nine places for the
key hints, the progress list and the command palette. In DHD itself, the hints are worth
trying in a real window at `top-left` with and without a second tab open.

**Blur, added after that.** What shows through a see-through theme is blurred by the
desktop, unless the theme has "Blur what shows through the window" unticked.

1. With the see-through theme from above, a new DHD window should show the desktop
   blurred, on Plasma and on niri. Resize it and maximise it: the blur should keep to the
   window, round corners included.
2. Untick the box in the editor, save: the open DHD window should go sharp within a second;
   tick and save, blurred again.
3. If a window dies as it opens with that theme, put `blur = false` under `[theme]` in the
   config and tell me: this talks to the compositor directly and I could not try it.
- On niri, whether the window tiles sensibly.

What is deliberately not there yet: restyling single parts of the window (rules). That is
the next piece if this one is worth keeping.
