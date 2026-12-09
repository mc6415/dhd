# DHD decision log

Decisions made while building, newest phase last. The brief (`BRIEF.md`) holds the decisions made
up front; this file records the ones made along the way, with the reason, so any of them can be
revisited. Entries marked **(Claude)** were made without asking, under the standing instruction to
"make decisions you believe to be sensible and note them down".

## Phase 1: skeleton

- **Three crates.** `dhd-core` (files, operations; no UI), `dhd-config` (TOML, keymap; no UI) and
  `dhd` (the iced window). Follows the brief's architecture; the plugin host joins in phase 3.
- **iced 0.14, Wayland only.** The `x11` feature is switched off, matching the non-goal. **(Claude)**
- **No licence set yet.** The brief says "personal, maybe public later", so the manifests carry
  none. **(Claude)**
- **Paste never overwrites.** A name clash produces `name (1).ext`. Safer than a prompt, and no
  conflict dialog exists yet. **(Claude)**
- **Trash does not ask; permanent delete does.** Trash is recoverable. **(Claude)**
- **Batch operations continue past a failure** and report "N done, M failed: first error".
  **(Claude)**
- **Changes on disk and in the config are picked up by polling** every 0.75 s (file timestamps),
  not by inotify. Simpler, and immune to editors that replace the file on save. **(Claude)**
- **A bad config never takes the app down.** The last good config stays active and the error shows
  in the status bar. Unknown keys are errors, so typos are caught. **(Claude)**
- **`layout.panes` is an ordered list** (`["sidebar", "files", "preview"]`): leave a pane out to
  hide it, reorder to move it. **(Claude)**
- **Key notation.** `g g` for sequences, `ctrl+d`, `shift+delete`; Shift on a letter is written as
  the capital (`G`). A binding that is also the start of a longer one is reported as a warning.
  **(Claude)**
- **Vim preset follows yazi where they overlap** (`y` yank, `x` cut, `p` paste, `d` trash,
  `D` delete, `r` rename, `a` new folder, `.` hidden files, `H`/`L` back/forward). **(Claude)**
- **Only visible rows of the file list are built**, with spacers for the rest. This is the "early
  spike" on large-directory lists that the brief's risk section asks for. **(Claude)**
- **The preview pane shows details only** (kind, size, date, permissions) until phase 3.

## Phase 2: keyboard flow and layouts

- **`/` is a vim-style incremental search of the current folder**: jump as you type, `n`/`N` to
  step, smart-case, matches highlighted until `esc`. A filter (hiding non-matches) was the
  alternative; jumping keeps the list stable. **(Claude)**
- **`esc` clears one thing at a time**: the search highlight, then marks, then the yank buffer.
  **(Claude)**
- **Fuzzy matching uses the `nucleo-matcher` library** (the matcher from the Helix editor) rather
  than a hand-written scorer. Proven quality, and fast enough for whole directory trees. **(Claude)**
- **The command palette opens with `:`** (vim) or `ctrl+shift+p` (conventional) and lists every
  action with its live key bindings. **(Claude)**
- **Actions are declared in one table** giving the enum, the config name and the palette title, so
  they cannot drift apart. **(Claude)**

- **The palette, file finder and folder jumper are one "picker" overlay** with different items, so
  they look and behave the same. **(Claude)**
- **File finder (`f`, or `ctrl+p` conventional).** Lists everything under the current folder,
  nearest levels first. It skips hidden entries unless hidden files are shown, does not follow
  symlinked folders (no loops), and stops at 100,000 entries with a note in the picker. It does not
  read `.gitignore`: a file manager should show what is on disk. **(Claude)**
- **Choosing a found entry reveals it** (go to its folder, cursor on it) rather than opening it;
  `enter` then opens. One predictable behaviour for files and folders alike. **(Claude)**
- **Ranking runs on every keystroke on the UI thread.** Measured at 6–12 ms for 100,000 paths, so
  no background machinery is needed yet. **(Claude)**
- **Folder jumper (`z`, or `ctrl+g` conventional)** ranks visited folders the way zoxide does:
  one point per visit, weighted ×4 within the hour, ×2 within a day, ×0.5 within a week, ×0.25
  after; the store ages by 10% once the points pass 10,000. With a query, fuzzy score decides and
  frecency breaks ties. **(Claude)**
- **Visit history lives in `~/.local/state/dhd/frecency.tsv`** (override with `--state-dir`), one
  line per folder, rewritten atomically after each visit. A folder that fails to open is dropped
  from it. It is DHD's own store, not shared with zoxide. **(Claude)**
- **Tabs** (`t` new, `ctrl+w` close, `g t`/`g T` or `]`/`[` to cycle; conventional: `ctrl+t`,
  `ctrl+w`, `ctrl+tab`, `ctrl+shift+tab`). A new tab opens on the folder you are in with the cursor
  where it was. The tab bar only appears once there are two tabs. Click a tab to switch,
  middle-click to close. **(Claude)**
- **Closing the last tab closes the window**, as browsers and most file managers do. **(Claude)**
- **`dhd dir1 dir2 …` opens one tab per folder.** **(Claude)**
- **Each tab holds one or two panes.** `w` (`f6` conventional) splits or unsplits the current tab;
  `tab` moves the keyboard to the other pane; clicking a row does the same. Unsplitting keeps the
  pane that has the keyboard. Each pane has its own folder, cursor, marks and history. **(Claude)**
- **`layout.mode` picks how the files pane is arranged**: `single`, `dual` (every tab starts
  split) or `miller` (the parent folder in a column on the left). Changing it in the config
  re-arranges the open tabs straight away. **(Claude)**
- **The Miller column shows the parent only**, not a third column for the folder under the cursor:
  the preview pane will do that job in phase 3. It does not scroll; it shows the stretch of the
  parent around the current folder, and clicking a folder goes there. A split tab does not show it
  (no room). **(Claude)**
- **Yank, cut and the search are shared by all tabs and panes; marks are per pane.** So copying
  between panes is yank in one, paste in the other. There are no separate "copy to other pane"
  commands yet. **(Claude)**
- **Showing hidden files is one switch for every tab and pane.** **(Claude)**
- **Only the folders on screen are watched for outside changes**; a background tab catches up
  within a second of coming to the front. **(Claude)**
- **Opening a new tab or splitting does not count as a visit** for the folder jumper. **(Claude)**
- **Narrow file lists drop the date column, then the size column**, before names get squeezed
  (below about 170 px for the name). Found when the split view showed two-letter names. **(Claude)**
- **Screenshots for checking layouts are rendered headlessly** (`iced_test`, software renderer)
  by an ignored test, into `target/screenshots`:
  `ICED_TEST_BACKEND=tiny-skia cargo test -p dhd -- --ignored renders_screenshots`. No window
  opens. Earlier checks launched the real window, which takes focus from whatever is on screen.
  **(Claude)**
- **Tests can never start a real application.** In test builds "open with the default
  application" is only recorded. Added after a screenshot script opened Ark on the desktop.
  **(Claude)**
- **Long operations show progress and can be stopped.** The status bar shows "Copying 2 of 5
  (1.3 GiB)…" while one runs. `ctrl+c` (vim) or `shift+esc` (conventional) stops the newest one;
  plain `esc` does not, so clearing a search can never abort a copy by accident. **(Claude)**
- **A stopped copy removes the item it was half-way through**; items already finished stay. A
  stopped move keeps the cut, so paste can be tried again. **(Claude)**
- **Files are copied in 8 MiB pieces** rather than one system call per file, which is what makes
  progress and stopping possible inside a large file. Copies keep permissions; they do not keep
  modification times (same as before). **(Claude)**
- **The window will not close while an operation is running**: quit, closing the last tab and the
  window's close button all show "Still working" instead, because leaving would abandon the copy
  half-way. **(Claude)**
- **Folder lists are not refreshed while an operation runs**, only when it ends. **(Claude)**

## Phase 3: preview and plugins

- **The preview pane shows compact details, then the content**: the names in a folder, the start
  of a text file, a picture, the first page of a PDF, a frame of a video, or the paths in an
  archive. When there is nothing to show it says why ("Binary file", "Empty file"). **(Claude)**
- **Previews are loaded in the background, one at a time; the newest request wins**, so holding
  `j` never queues up a backlog. The last 8 are kept for going back and forth. A preview is redone
  when the file's size or modification time changes. **(Claude)**
- **Limits**: 256 KiB or 400 lines of text, 400 characters per line, 500 names from a folder or
  archive, pictures shrunk to fit 1024 px. Fixed for now, not in the config. **(Claude)**
- **Pictures and text are read in-process; PDFs, videos and archives use `pdftoppm`,
  `ffmpegthumbnailer` and `bsdtar`.** A missing tool gives "Install … to preview this kind of
  file"; a tool that takes over 5 seconds is killed. Pipes, sockets and devices are never opened.
  **(Claude)**
- **Picture formats built in**: PNG, JPEG, GIF (first frame), WebP, BMP, ICO, TIFF, QOI. SVG is
  shown as its source text, not drawn. **(Claude)**
- **Code is coloured with the grammars and themes that the `bat` pager ships** (`syntect` and
  `two-face` crates, pure-Rust regex engine so there is no C dependency). `theme.syntax` names the
  colour theme; `auto` picks OneHalfDark or OneHalfLight from how dark `surface` is. A wrong name
  lists the valid ones in the status bar. **(Claude)**
- **The preview scrolls with the mouse wheel only**; there are no keys for it yet. **(Claude)**
- **Plugins are Lua 5.4 files in `plugins/` beside the config file** (`~/.config/dhd/plugins/`):
  every `name.lua` and every `name/init.lua`, loaded in name order. Lua is built into the binary
  (no system Lua needed). With no plugins, no Lua is started at all. `examples/plugins/example.lua`
  documents the API. **(Claude)**
- **A fourth crate, `dhd-plugin`, holds the Lua host.** It depends on neither the core nor the
  window: a command is given a snapshot (folder, entry under the cursor, selection) and hands back
  a list of requests (go here, show this message, run that action), which the app carries out.
  Plugins therefore cannot reach the UI, and the host is testable on its own. **(Claude)**
- **Lua runs on its own thread**, so a slow plugin cannot freeze the window. Time limits: 2 s for
  a plugin to load, 10 s for a command, 3 s for a preview, 5 s by default for a program run with
  `dhd.exec`. A limit stops Lua code; it cannot interrupt one long call into a library such as
  `io.popen`. **(Claude)**
- **Plugin commands are actions**: they appear in the command palette and are bound by name under
  `[keymap.bind]`. A plugin may suggest a key, which is used only if it is free; the preset and
  the config file always win, so a plugin can never take over `j`. A command may not use the name
  of a built-in action. **(Claude)**
- **A plugin previewer is chosen by file ending or whole name and goes before the built-in
  preview**; returning `nil` hands the file back. It can return text (optionally coloured as a
  named kind of file), a picture file, or a short message. The first previewer registered for an
  ending wins. **(Claude)**
- **A broken plugin is reported in the status bar and the others still load.** Saving a plugin
  reloads all of them at once (the same polling as the config file). Files a plugin `require`s
  from its own folder are not watched. **(Claude)**
- **`dhd.clipboard(text)` copies through the window itself**, not through a helper such as
  `wl-copy`, which may not be installed (the first example plugin failed for exactly that reason).
  **(Claude)**
- **Plugins are not sandboxed**: they get Lua's `io` and `os` and can run programs. They are the
  user's own code, like a shell script. **(Claude)**
- **Not in the plugin API yet**: reacting to events (entering a folder, selection changes),
  prompting for input, changing marks, adding columns or sidebar entries. **(Claude)**

## Phase 4: bulk operations and devices

- **Rename with two or more entries marked renames them together**; with one or none it is the
  ordinary rename. No separate key to learn. **(Claude)**
- **Bulk rename is find-and-replace with a live preview**, not a list edited in a text editor.
  "Find" is a regular expression (lower case ignores case, like `/`); with it empty, "Replace" is
  a template for the name and the extension is kept. `{n}` counts, `{n:03}` pads, `{name}` and
  `{ext}` are the old name and extension, `$1` a regex group. Every old and new name is shown
  before anything happens. **(Claude)**
- **A bulk rename with any clash does not start**: a duplicate, a name already in the folder, or
  an invalid name is marked in red and `enter` is refused until it is fixed. Names can be swapped
  or shifted along (`a`→`b`, `b`→`a`); one entry is parked under a temporary name to make room.
  Nothing is ever overwritten. **(Claude)**
- **Archives are handled by `bsdtar`** (libarchive), the tool already used to preview them: one
  program for zip, 7z, tar and its compressed forms, rar, iso and more, and killing it is how a
  long job is stopped. Without it installed the status bar says so. **(Claude)**
- **Extract (`e`, `ctrl+e` conventional) unpacks beside the archive into a new folder named after
  it**, so loose files never scatter and nothing is overwritten. An archive holding a single file
  or folder unpacks to just that, without a folder around it. Stopping or a failure leaves nothing
  behind. Password-protected archives fail with bsdtar's message; there is no password prompt.
  **(Claude)**
- **Compress (`E`, `ctrl+shift+e` conventional) asks for the archive's name, and the ending picks
  the format.** One entry lends its name, several take the folder's. The ending offered is
  `general.archive_format` (default `zip`, the most portable). An existing file is never replaced.
  Progress shows the archive's size so far. **(Claude)**
- **A lone compressed file (`notes.gz`) is not treated as an archive.** **(Claude)**
- **Drives are listed with `lsblk` and mounted through UDisks2 using `udisksctl`**, not by
  talking D-Bus directly: no extra dependency, the same service and mount places
  (`/run/media/<user>/`) as other file managers, and the system's own password dialog when a
  drive needs one. **(Claude)**
- **The sidebar gets a "Drives" section**: removable drives first, then other filesystems that
  are not part of the running system. Mounted ones have an eject button; unmounted ones are dimmed
  and a click mounts and opens them. Left out: the system's own mounts (`/`, `/boot`, `/home` and
  the like), swap, firmware and recovery partitions, loop devices, and locked encrypted
  partitions. **(Claude)**
- **From the keyboard: `g d` lists the drives, `g e` ejects the one the current folder is on**
  (`ctrl+shift+d` and `ctrl+shift+u` conventional). **(Claude)**
- **Eject unmounts everything on a removable drive and powers it off**; a drive that cannot be
  powered off (card readers) is just unmounted. A fixed drive is only unmounted. Panes showing the
  drive go to the home folder first. **(Claude)**
- **Plugging and unplugging is noticed by watching two small kernel files** (`/proc/partitions`
  and the mount table) on the existing 0.75 s tick; `lsblk` only runs when they change. **(Claude)**
- **Fixed drives the system mounts at start-up (such as `/mnt/storage`) are listed but have no
  eject button**, and `g e` does nothing on them: unmounting those is not an everyday action.
  Eject applies to removable drives and to anything mounted under `/run/media` or `/media`.
  **(Claude)**
- **Network locations reuse the desktop's own mounts**, as the brief decided: DHD speaks no SFTP
  or SMB itself. "Connect to a server" (`g c`, `ctrl+k` conventional) takes an address such as
  `sftp://me@host/folder` or `smb://nas/share`, asks KDE's kio-fuse to show it as a folder, and
  falls back to GVfs (`gio mount`). kio-fuse goes first because KDE can put up a password dialog;
  GVfs only works where no password has to be typed (keys, an agent, a saved password, a guest
  share). **(Claude)**
- **The sidebar gets a "Network" section** listing what is mounted now: GVfs and kio-fuse
  locations and system mounts of network types (cifs, nfs, sshfs, rclone, davfs). They are in the
  `g d` list too. GVfs mounts made elsewhere are noticed within about six seconds. **(Claude)**
- **Only GVfs locations can be disconnected from DHD** (eject button, `g e`). kio-fuse drops its
  own when unused, and system mounts are the system's. **(Claude)**
- **Connecting to a real server has not been tried**: listing and address handling are tested,
  the two connect commands are not. No server addresses are remembered between runs yet.
  **(Claude)**
- **Encrypted drives cannot be unlocked from DHD yet**; once unlocked elsewhere they appear.
  **(Claude)**

- **"Go to…" takes a typed path** (asked for on 2026-12-08): `g l` in the vim keys, `ctrl+l` in
  both sets. `~` is the home folder, a path not starting at `/` is taken from the folder being
  shown, and a path to a file goes to its folder with the cursor on it. The prompt starts with the
  current folder selected, so typing replaces it. **(user asked; details Claude)**
- **Tab fills in folder names in the go-to prompt**, as far as the folders there agree, and lists
  them when there are several. Capitals are ignored only when nothing matches with them; hidden
  folders are offered once a dot is typed. **(Claude)**
- **"Extract to…" asks where the contents should go** (asked for on 2026-12-08): `alt+e` in the
  vim keys, `ctrl+alt+e` conventional. Plain extract (`e`) is unchanged: a new folder beside the
  archive, or the one thing inside lifted out. **(user asked; details Claude)**
- **The folder offered is one named after the archive**, in the other pane's folder when the
  window is split, else in this one. Any path can be typed in its place, with `~` and Tab as in
  "go to"; a folder that is not there is made. **(Claude)**
- **One archive's contents go straight into the folder named; each of several gets a folder of
  its own there.** **(Claude)**
- **Extracting into a folder never replaces what is in it.** Folders on both sides are merged;
  a file whose name is taken is left out, and the status line says how many were. **(Claude)**
- **A complaint about a prompt's text shows beside the text**, and goes when typing resumes.
  Before, it was hidden behind the prompt. **(Claude)**

## Phase 5: picker mode and portal

- **Picker mode is the same window started with `--pick file|files|folder|folders|save`.** It
  prints what was chosen, one path a line (`--print0` for NUL), and exits with 1 when nothing
  was. Usable from scripts as well as from the portal. **(Claude)**
- **`enter` on a file chooses it; `ctrl+enter` accepts** (new action `choose`): the marked
  entries, else the file under the cursor, else, for folders, the folder being shown. `esc` with
  nothing left to clear cancels, as in a dialog; `q` cancels too. A bar above the status line has
  Cancel and accept buttons for the mouse. **(Claude)**
- **Only what can be chosen is listed**: folders always, files when files are wanted and the
  file type on show lets them through. `alt+f` (action `next_filter`) or a click on the type
  moves to the next one. **(Claude)**
- **Saving asks for the name in the status line** and asks again before a name that is taken.
  DHD writes nothing itself; the asking program does. **(Claude)**
- **The portal side is a separate small program, `dhd-portal`**, that answers
  `org.freedesktop.impl.portal.FileChooser` by running `dhd --pick`. It keeps the file manager
  free of D-Bus, and a crash in one dialog cannot take the service down. It uses the `zbus`
  library. **(Claude)**
- **File types given as MIME types are turned into name patterns** from the system's MIME
  database, so a file with no telling ending is not shown under such a type. **(Claude)**
- **Not done in the portal**: the dialog is not tied to the asking program's window (iced cannot
  do that yet), the extra choices some programs add to a dialog are ignored, and which file type
  was on show at the end is not reported back. **(Claude)**
- **Each program starts where it last chose something**, for as long as the service runs, when it
  names no folder itself. **(Claude)**
- **Installing is three scripts the user runs, all within the home folder** (`dist/`):
  `install.sh` puts the programs, launcher entry, icon and portal definition in place and changes
  no behaviour; `portal.sh enable` gives Open/Save dialogs to DHD; `default-file-manager.sh
  enable` gives it folders and "Show in folder". `uninstall.sh` undoes all three. **(Claude)**
- **`portal.sh` writes `~/.config/xdg-desktop-portal/<desktop>-portals.conf`** as a copy of the
  system's file with the file chooser set to `dhd`, marked as its own. A file the user wrote is
  never edited; the line to add is printed instead. **(Claude)**
- **"Show in folder" is answered by `dhd-portal --file-manager`**
  (`org.freedesktop.FileManager1`), which runs `dhd <paths>`. **(Claude)**
- **`dhd <file>` opens the file's folder with the cursor on the file**, showing hidden files if
  it is one. **(Claude)**
- **Tried only in a scratch home folder**: the scripts were run end to end with a stand-in for
  `xdg-mime` and no service restarts. Neither picker mode in a real window nor either service on
  the real session bus has been tried. **(Claude)**

## The look (asked for on 2026-12-08)

- **No title bar.** DHD's own header takes its place: back, forward and up, the path as steps
  that can be clicked, and the window's buttons. Dragging the header moves the window, a double
  click maximises it, and thin strips along the edges resize it. `[window] decorations = true`
  brings the desktop's title bar back. **(user asked; details Claude)**
- **Window buttons suit the desktop**: none where windows are tiled (niri, sway, Hyprland), close
  alone on GNOME, all three elsewhere; `[window] buttons` overrides. **(Claude)**
- **Rounded corners and a hairline round the window** where the desktop leaves the window's shape
  to the window (KDE, GNOME). This needs a see-through window. On tiling desktops, and when
  maximised, the corners are square and there is no hairline. **(Claude)**
- **Colours follow Matugen out of the box by reading GTK 4's colours** (`~/.config/gtk-4.0/gtk.css`
  and what it imports). That is where the usual Matugen GTK template, DankMaterialShell and the
  user's own wallpaper tool already write, so nothing has to be set up. With nothing to follow,
  the built-in blue. Rereads when the files change. **(user asked; how is Claude's)**
- **GTK has no names for some of DHD's colours** (muted text, selection, border, search), so those
  are mixed from the background, text and accent. **(Claude)**
- **Icons** in the header, sidebar and file list: nineteen small line drawings made for DHD, kept
  in the program and tinted with the theme. Folders are told apart by icon now, not by blue names
  and a trailing slash; a marked entry gets a tick. **(Claude)**
- **Highlights are rounded and stop short of the pane's edges**, in the list, the sidebar and the
  finder. Tabs are rounded too, the active one lifted onto the list's colour, which replaces the
  accent line under it. **(Claude)**
- **Not tried in a real window**: dragging, resizing by the edges, the window buttons and the
  see-through corners all depend on the compositor and could only be checked in headless
  screenshots. **(Claude)**

## Themes (overnight, 2026-12-08)

- **A theme is a CSS file of custom properties** (`--background: #2e3440;`). Only declarations are
  read; selectors and braces are there so editors treat it as CSS. Ten colours, plus `--font`,
  `--font-size`, `--row-height`, `--radius` and `--syntax`. **(user's idea; details Claude)**
- **Three colours are enough**: background, text and accent. The other seven are mixed from
  those when left out. **(Claude)**
- **`var(--other)`, `@import`, `rgb()`, `hsl()` work**; so do GTK's `@define-color` lines under
  libadwaita's names, so a Matugen GTK colour file is a DHD theme as it stands. **(Claude)**
- **Unknown properties are ignored without complaint**, so a palette of spare variables can sit
  in the file. A known property with a bad value is an error, shown in the status bar, and the
  built-in look stands in. **(Claude)**
- **Where themes live**: `themes/<name>.css` beside the config file, then thirteen built in
  (dhd-dark, dhd-light, Catppuccin Mocha and Latte, Gruvbox dark and light, Nord, Tokyo Night,
  Dracula, Rose Pine, Solarized dark and light, Everforest). A file of the same name replaces a
  built-in one. **(Claude)**
- **`[theme] name` picks the theme; `auto`, the default, follows the desktop**: a `theme.css`
  beside the config file, else GTK's colours, else dhd-dark. This replaces `colors = "auto" |
  "builtin"` and `colors.toml` from earlier the same night; `name = "dhd-dark"` is the old
  "builtin". **(Claude)**
- **Anything written in `[theme]` wins over the theme file**: a colour, the font, a size. The
  example config therefore has them all commented out. **(Claude)**
- **A theme picker** (`T`; `ctrl+alt+t` conventional; "Choose a theme" in the palette). Moving
  through the list tries each theme on, enter keeps it, escape goes back. **(Claude)**
- **A pick is remembered in the state folder, not written into the config file.** A `name`
  written in the config comes back at the next start, and the status bar says so when a pick
  goes against it. **(Claude)**
- **`dhd --themes` lists them and `dhd --print-theme <name>` prints a built-in one**, as a start
  for a theme of one's own. **(Claude)**
- **The Matugen template is now CSS** (`dist/matugen/dhd.css`, writing `~/.config/dhd/theme.css`).
  **(Claude)**
- **`radius` is themeable**: how round highlights and buttons are, 0 for square. The window's own
  corner radius stays in `[window]`, since it is fixed when the window opens. **(Claude)**
- **Built-in themes are checked for contrast** in the tests: text against the list, the panels
  and the cursor row. Solarized sets the floor; its colours are kept as published. **(Claude)**

## Daily-use additions (overnight, 2026-12-08)

None of these is in the brief; each was added because a daily file manager is missed without
it. `MORNING.md` has the alternatives.

- **Key hints.** After the first key of a longer binding, a panel in the corner lists what can
  follow, with what each does. It waits 350 ms so that bindings typed from memory bring nothing
  up. `[general] key_hints` and `key_hint_delay`. **(Claude)**
- **Sorting while running**: `, n`, `, s`, `, m` sort by name, size, date; `, r` reverses
  (`ctrl+1/2/3/0` conventional). A click on a column title does the same. Sizes and dates start
  from the largest and newest; the same key again turns the order round. The sorted column
  carries an arrow. The order holds until DHD closes or the config's sort changes. **(Claude)**
- **New empty file** on `A` (`ctrl+alt+n` conventional). **(Claude)**
- **Files get an icon by their ending**: image, audio, video, archive, code, text; else the plain
  file. **(Claude)**
- **Any icon can be replaced** by `~/.config/dhd/icons/<name>.svg`, tinted like the built-in
  ones. Read once at start. **(Claude)**
- **Bookmarks**: `b` (`ctrl+d` conventional) bookmarks the folder being shown, or removes its
  bookmark. They are listed in the sidebar under the places and kept in the state folder.
  **(Claude)**
- **The sidebar's places can be set in the config** (`[sidebar] places`), replacing Home and the
  desktop's usual folders. **(Claude)**
- **`g d` now lists the whole sidebar**: places, bookmarks, drives, servers. It listed only
  drives and servers before. **(Claude)**
- **The status bar says how much room is left** on the filesystem of the folder being shown, and
  the total size of the marked files. **(Claude)**
- **Speed was measured, not assumed**: in a folder of 50,000 files, listing takes about 40 ms
  and a key press or redraw under a tenth of a millisecond. The measurement is an ignored test,
  `measures_a_very_large_folder`, with a ceiling it fails above. **(Claude)**

- **Open with**: `O` (`ctrl+shift+o` conventional) lists the applications for the file under
  the cursor, or the marked ones: the desktop's default first, then the others that take that
  kind of file, then every other installed application. Read from the desktop's own lists
  (`mimeinfo.cache`, `mimeapps.list`, `.desktop` files); the kind of file goes by its name.
  Applications that run in a terminal are left out. It does not change the default. **(Claude)**

- **Plugin commands can ask the user things**: `dhd.prompt { title, default, run }` for a line
  of text and `dhd.pick { title, items, run }` for one of a list, shown in DHD's own prompt and
  picker. `run` is called with the answer; one question at a time, the next asked from inside
  `run`. Callbacks, not coroutines, so a waiting question holds nothing up. **(Claude)**
- **`dhd.list(path)`** gives a plugin a folder's contents, so plugins need not shell out to
  `ls`. **(Claude)**
- **Two more example plugins**: `terminal.lua` (a terminal here, `g s`) and `templates.lua`
  (new file from `~/Templates`, `g n`). A test loads every shipped example. **(Claude)**

- **Tabs can come back**: with `[general] restore_tabs = true`, starting without a folder opens
  the tabs and splits the last run closed with. Off by default; `dhd <folder>` always opens just
  that folder. Kept in the state folder on quitting. **(Claude)**

- **Plugins are told when the folder in front changes**: `dhd.on("cd", fn)`, on going somewhere
  and on turning to another tab or pane. Handlers run in the background; one that fails is
  reported and the rest still run. `cd` is the only event so far. **(Claude)**
- **Plugins can write in the window**: `dhd.segment(name, text)` puts text in the status bar,
  `dhd.place { name, path }` adds a folder to the sidebar, `dhd.mark { paths }` sets the marks.
  A fourth example, `git-branch.lua`, shows the branch in the status bar. **(Claude)**
- **The row under the mouse is tinted**, in file lists and pickers, fainter than the cursor's
  row. A key press clears it, so it never competes with the keyboard cursor. **(Claude)**

- **Open this folder with** (asked for on 2026-12-08): `g o` (`ctrl+alt+o` conventional) lists
  applications for the folder being shown, to open it in an IDE for one. Applications that say
  they take folders come first, then every other; DHD leaves itself out. **(Claude)** for the
  keys and the ordering.

## After the first day of use (2026-12-08)

The user tried the overnight work, found it as expected, and asked for the ideas noted but not
started. Decisions below are **(Claude)** unless marked.

- **Undo**: `u` (`ctrl+z` conventional) takes back the last file operation, and the one before
  it on the next press, twenty deep, for this run only. Copies, new files and folders, archives
  and extractions go to the trash; moves and renames go back; trashed things are restored.
  Deleting for good and "extract to" are not undoable. There is no redo.
- **Undo never deletes**: what an operation made goes to the trash, not away for good, in case
  it was changed since.
- **Trashing goes through one seam** (`dhd_core::undo::Bin`), so tests use a folder and never
  the desktop's trash. Restoring from the real trash is covered only by a test that runs on
  request.
- **A sort order belongs to its folder**: sorting from the keys or a column title sorts the
  folder in front and is remembered for it between runs (`~/.local/state/dhd/sorts`).
  `[general] sort_scope = "everywhere"` gives the earlier behaviour: every folder, until DHD
  closes.

- **"Open with" leads with what was used before**: for each kind of file (and for folders), the
  last three applications chosen come first, marked "last used" and "used before", ahead of the
  desktop's default. Kept between runs (`~/.local/state/dhd/open-with`). It still does not
  change the desktop's default.
- **Three more plugin events**: `hover` (the cursor came to rest on another entry), `open` (a
  file was opened; `ctx.opened`, `ctx.with`) and `done` (a file operation finished;
  `ctx.message`, `ctx.failed`). `hover` is told one at a time, so holding a key down does not
  queue a call for every row passed.
- **The desktop's icon theme is an option**: `[theme] icons = "desktop"` (or a theme's name)
  draws files, folders, places and drives with the desktop's icons, in their own colours.
  `"dhd"`, the default, keeps the built-in drawings. Header and window buttons, the tick on
  marked rows and the eject button are always DHD's. Where a theme lacks an icon, DHD's is used.
- **Which icon a file gets** goes by the kind of file its name says it is, through the shared
  MIME database, then the theme's own fallbacks. File contents are never read for it.
- **The desktop's theme is read from** KDE's `kdeglobals` and GTK's `settings.ini`, the
  desktop's own first; failing both, Breeze, then Adwaita. Not from gsettings/dconf.

## The review (2026-12-08)

The user went through the 33 choices in `MORNING.md`. What they changed is below, marked
**(user)**; how each was carried out is **(Claude)** where it says so. Choices not listed were
kept as they were.

- **Themes take rules for parts of the window** (choice 1). **(user)**: "the selector subset",
  over a full CSS engine. A rule is `<parts> { <properties> }`: selectors are DHD's own named
  parts from the outside in, with states (`.files .row:selected .size`); properties are
  `background`, `color`, `border`, `border-color`, `border-width`, `border-radius`,
  `font-size`, `font-weight`, `font-style`. The rest of this entry is **(Claude)**:
  - *DHD's default look is itself a stylesheet* (`crates/dhd-config/themes/base.css`), over the
    theme's ten colours. So an unthemed window is drawn by the same path as a themed one, the
    file doubles as the reference of parts, and `dhd --print-theme base` prints it. Checked
    against screenshots from before: the same, pixel for pixel.
  - *A theme's rule always beats a base rule* for the same part, whatever the specificity of
    either; among a theme's own rules it is specificity, then order, as in CSS. Otherwise a
    plain `.files .row { … }` would lose to the base's `.files .row:selected`.
  - *`color` and the font properties pass down* to the parts inside; the rest do not.
  - *Layout is not a theme's*: no padding, margins, widths or display. Parts are restyled, not
    rearranged, so a layout change in DHD does not break themes.
  - *Rules are read only from DHD theme files* (and what they `@import`). GTK's own sheets are
    full of rules for GTK's widgets and are passed over without complaint.
  - `var()` in a rule sees the colours as they ended up, after the config's overrides.
  - Also taken: the seventeen oldest CSS colour names, `transparent`, `color-mix(in srgb, …)`.
  - Text fields and scrollbars keep iced's own look from the palette; not parts yet.
- **What is wrong with a rule is said** (choice 2). **(user)**: warn for rules only. An unknown
  part, state or property, a selector nothing is laid out like, or a bad value shows in the
  status bar as `mine.css:12: …`, with how many more there are. The rule is dropped and the rest
  of the theme stands. Spare `--palette` properties are still never complained of.
- **A theme can name its icons** (choice 33). **(user)**. `--icons: Papirus;` (or `desktop`, or
  `dhd`). `[theme] icons` in the config wins, like every other config key; `dhd` stays the
  default. Trying a theme on in the picker tries its icons on too. **(Claude)** for those two.
- **A PKGBUILD beside the scripts** (choice 9). **(user)**, for a distribution of their own.
  `dist/PKGBUILD` builds from its checkout, runs the tests, installs under `/usr`. **(Claude)**:
  - It does not take over "Show in folder" (`org.freedesktop.FileManager1.service`): Dolphin
    and Nautilus ship a file of that name and only one package may own it. The per-user switch
    stays, installed as `/usr/share/dhd/default-file-manager.sh`, with `portal.sh` beside it;
    both now find a system install as well as a per-user one.
  - `options=(!lto)`: the built-in Lua is C linked by rustc.
  - Built with `makepkg` to check it; never installed.
  - `license` was a placeholder until a licence was chosen (see "The licence").
- **New file and new folder take paths** (choice 14). **(user)**: keep both keys, and let
  `test/test.txt` make the folder and the file. **(Claude)**: a name ending in `/` is a folder on
  either key; `..`, a leading `/` and empty names are refused; a path that fails part-way
  takes back what it made; undo takes back the whole path, not just the last name.
- **Lettered marks as well as bookmarks** (choice 17). **(user)**. `m` then a letter gives the
  folder in front that letter; `'` then the letter goes there. **(Claude)**: letters and digits;
  the folder's own letter again takes it away; kept between runs
  (`~/.local/state/dhd/letters`); the key hints list the letters in use; `ctrl+shift+m` and
  `ctrl+m` in the conventional keymap; actions `set_letter` and `go_to_letter`.
- **Places and drives on separate keys, one list on request** (choice 19). **(user)**. `g d` is
  drives and servers again; `g p` (`ctrl+b` conventional) is places and bookmarks;
  `[general] all_destinations = true` puts everything on `g d`. The setting's name is
  **(Claude)**.
- **A terminal here is built in** (choice 24). **(user)**, keeping the plugin as an example.
  `g s` (`shift+f4` conventional), action `terminal`. **(Claude)**: `[general] terminal` names
  the program; empty tries `$TERMINAL`, `xdg-terminal-exec`, then kitty, foot, ghostty,
  alacritty, wezterm, konsole, gnome-terminal. The example plugin moved to `g S`.
- **Copy path is built in on `c p`** **(user)** (`ctrl+shift+c` conventional, action
  `copy_path`). The marked entries, else the one under the cursor, else the folder; several go
  one to a line. The example plugin's command became `copy-name` on `c n`. **(Claude)**
- **Redo** (choice 29). **(user)**. `U` (`ctrl+shift+z` or `ctrl+y` conventional). **(Claude)**:
  vim's `ctrl+r` was already "refresh"; a redo list is dropped as soon as something new is done;
  redoing is the undo step's own inverse, so the two cannot drift apart.
- **"Open with" leads with the desktop's default** (choice 31). **(user)**, reversing the first
  day's order. Then the applications used before for that kind of file, then the rest.
- **Plugin commands can wait for an answer** (choice 22). **(user)**: add the blocking form,
  keep the callback one. `local name = dhd.prompt("Name:")`. **(Claude)**: commands run as Lua
  coroutines; escape gives `nil` rather than ending the command, so a plugin can clean up.
- **Plugin places can have a heading of their own** (choice 27). **(Claude)**, the user having
  asked for a suggestion: they join the user's places unless `dhd.place { group = "…" }` names
  a group, which gets its own heading in the sidebar.
- **Git**: the user said to init and commit locally. One commit was made (`81db92c`), under the
  personal identity, before this review's changes; those are not committed.

## The icon (2026-12-08)

- **The icon is the dial**: two rings of keys round a lit amber dome, on a dark tile, in
  dhd-dark's own blue. It is the device the project is named after, drawn abstractly: no glyphs
  from the series. `dist/dhd.svg`, replacing the first night's flat placeholder. **(Claude)**,
  asked for an icon without a brief; two alternatives are kept in `docs/icons/` (the dial on a
  folder, and a D whose bowl is the keys), all three shown at 256 to 16 pixels on dark and
  light in `docs/icons.png`. `cp docs/icons/folder.svg dist/dhd.svg` switches.
- Plain gradients only, no filters, so Qt's and GTK's SVG renderers both draw it.

## Running programs (2026-12-08)

Found by the user on first use as the default file manager: opening a program gave KDE's
"launching executables is not allowed in this context", because DHD handed every file to the
desktop's opener. All **(Claude)**:

- **DHD runs programs itself.** A program is a compiled binary or AppImage, a script that is
  marked as runnable, or a `.desktop` launcher. Told by how the file starts, never by its name
  or its permissions alone, so a photo on a drive where everything is marked runnable is still
  a photo, and shared libraries are not offered.
- **It asks first**, in a dialog over the dimmed window with a button for each answer and its
  key: No `n`, In a terminal `t`, Run `enter` (`y` too), and for a script Open as text `o`. A
  click outside is a no. It began as a line in the status bar; the user found that too easy to
  miss (2026-12-08). A held-down enter that opened the dialog does not also answer it: only a
  fresh press does. Themes style it as `.dialog .title`, `.dialog .button` (`:hover`,
  `:primary`) and `.dialog .button .key`. Asking is the default because a file manager that runs
  whatever is under the cursor on one key press is a trap; `[general] programs = "run"` skips
  the question, and `"open"` gives the old behaviour.
- **A download not yet marked as runnable** (the usual state of a fresh AppImage) is always
  asked about, whatever the setting, and marked when the answer is yes.
- **In a terminal**, the terminal stays up until enter is pressed once the program ends, so
  output can be read. It is the same terminal `g s` finds.
- Programs start in their own folder; a launcher where its `Path` says.
- A plugin's `dhd.open` goes the same way: it cannot run a program without the question.
- `xdg-utils` moved from optional to required in the PKGBUILD: every other file still opens
  through `xdg-open`.

## What a default file manager needs (2026-12-08)

The user asked what was missing next to other file managers, and then for the first four on the
list. All **(Claude)** unless said.

**Pasting where a name is taken**

- It asks, in the same kind of dialog as running a program: Keep both (`enter`), Replace (`r`),
  Skip (`s`), Cancel (`n`, `esc`, a click outside). One answer covers every clash in the paste;
  there is no question per file.
- **Keep both is the answer enter gives**, because it is what pasting always did and loses
  nothing.
- **Replace sends what was there to the trash**, never deletes it. A folder pasted onto a folder
  is merged: what only the old one held stays, and only files inside that clash are replaced.
- **Undo** takes away exactly what the paste made (never a folder that was merged into) or moves
  things back, remaking a folder that went with a move. What was replaced stays in the trash to
  be put back by hand: undo does not restore it.
- A copy pasted into the folder it came from is a duplicate and is not asked about.

**The trash**

- It is a place at the foot of the sidebar, a key (`g b`) and a step in the path bar. A sidebar
  written out in the config is taken as written; the trash's folder can be added to it.
- **It is one list for every drive's trash**, shown under the names the things had (hidden ones
  too), with where the one under the cursor was and when it went, in the status bar. It is the
  ordinary file list, so marking, sorting, searching and the preview all work in it.
- `R` puts back, and that can be undone. `d` and `D` both delete for good there, after a y/n
  question. `g X` empties it from anywhere, after asking.
- **Nothing is changed in it**: no paste, new file, rename, cut, extract or compress. Folders in
  it can be looked into, but putting back and deleting are done from the trash itself.

**The right-click menu**

- A right click on a row, on the empty part of a list, or on a folder in the sidebar. `g m`
  (`shift+f10`) brings up the row's menu in the middle of the window.
- **Every item names its key**, so the menu teaches the keyboard. It lists what fits what was
  clicked: Extract only on archives, Paste only when something is yanked, Put back in the trash.
- A click on something unmarked is about that alone and drops the marks; on one of several
  marked, about them all.
- `j`/`k` or the arrows move along it, `enter` chooses, any other key puts it away.
- Where the mouse is comes from a note kept beside the app, so moving the mouse still sends no
  message and redraws nothing.
- Themes style it as `.menu`, `.menu .item` (`:hover`, `:active`, `:danger`), `.menu .item .key`.
- Not in it yet: plugin commands.

**Drag and drop**

- **DHD speaks to the compositor itself.** winit, under iced, has no drag and drop on Wayland in
  either direction. `crates/dhd/src/dnd.rs` uses the window's own Wayland connection with a
  queue and a thread of its own, which is how the clipboard library iced uses works. New direct
  dependencies: `wayland-client` (already in the build) and `libc`.
- Files travel as `text/uri-list`, and going out also as plain paths for terminals and editors.
- **Out:** the mouse going down on a row and moving 8 pixels makes a drag of that row, or of
  everything marked if the row is among them. What takes the files chooses a copy or a move.
- **In:** files dropped on the window are copied into the list they are dropped on (off the
  lists, the one with the keyboard), with the same question as a paste where names are taken.
  Always a copy: a move by a stray drop is the worse mistake.
- **Between panes** (asked for by the user the same day): with the view split, a drag that
  began in one pane may be dropped on the other. The pane that would take it is tinted
  (`.files:drop` in themes), and where it is dropped a menu asks: Move here (`enter`), Copy
  here, Cancel. Asking, as KDE's file managers do, because a drag has no modifier keys DHD can
  count on to tell a move from a copy. A drop on the pane it came from, or on a pane showing
  the same folder, does nothing. Which pane is under the pointer is worked out from the
  window's width and the configured layout, the same sums that size the columns.
- **Not yet:** dropping onto a particular folder row or sidebar place; a picture under the mouse
  while dragging. The first needs the window to know which row is under a point.
- `[general] drag_and_drop = false` turns it off.
- **Untried in a real window when written.** The lists of addresses and the app's side are
  tested; the talk with the compositor cannot be without one. A mistake there is a protocol
  error, which closes the window, so the switch is the way out until it has been used for a
  while.

## The licence (2026-12-08)

- **GPL-3.0-or-later**, chosen by the user on Claude's recommendation: DHD is an application,
  not a library, so copyleft costs users and distributions nothing and keeps changed versions
  open; it is what Dolphin, Nautilus and Thunar use; and every dependency (MIT, Apache-2.0,
  two MPL-2.0 crates) is compatible with it. The alternative weighed was MIT OR Apache-2.0.
  `LICENSE`, the Cargo manifests, the PKGBUILD and the README carry it.
- Everything in the repository is under it, the example plugins, built-in themes and example
  config included. Putting those under MIT, so nobody wonders about a theme they copied, was
  suggested and not decided.

## Additions while the user was away (2026-12-08, evening)

The user asked for work to go on unattended: add what a file manager needs, note it for going
through later, and start the documentation as a wiki. Everything here is **(Claude)**; the list
to go through is in `MORNING.md` under "While you were out".

**Links, names, marks**

- `P` (`ctrl+shift+v`) pastes symbolic links to what was copied or cut. Each link holds the full
  path, so it still leads there after it is moved. A taken name gets a numbered one rather than
  a question: a link is cheap and nothing is lost. What was copied stays copied.
- `c n` (`ctrl+alt+c`) copies names, beside `c p` for paths.
- `*` (`ctrl+s`) marks by a pattern; `v` (`ctrl+shift+a`) turns the marks about. A pattern with
  a wildcard is the whole name, plain text any part of it, and it adds to the marks: marking
  `*.jpg` then `*.png` marks both. The matcher is the one the file dialog's type filters use.
- A click with `ctrl` marks or unmarks the row; with `shift`, from the cursor to the row. A
  plain click still only moves the cursor and leaves the marks, since in DHD the marks and the
  cursor are two things; other file managers clear the selection on a plain click.
  The modifier keys come by a message when they change, not one per mouse move.

**Properties** (`g i`, `alt+enter`, the foot of the right-click menu)

- A dialog, not a pane: it is looked at now and then, and the preview pane already shows the
  short version.
- What a folder holds is added up off the UI thread and can be stopped by closing the dialog.
  It adds file sizes, not blocks used on the drive.
- Permissions are nine switches, changed at once, with no Apply button: one fewer thing to
  forget, and each change is one `chmod`. **Not undoable with `u`**; the switch is the undo.
- A link shows and changes the permissions of what it leads to, which is what `chmod` does.
- Owner and group names are read from `/etc/passwd` and `/etc/group`; a number with no name
  there (a directory service, another machine's drive) stays a number. No new dependency.
- Not in it: changing owner or group, applying permissions to everything inside a folder,
  checksums, the special bits (setuid, sticky).
- Themes: `.dialog .switch` (`:on`, `:focused`, `:hover`).

**The desktop's clipboard** (`crates/dhd/src/clip.rs`)

- Copy and cut were DHD's own list. They now also go on the desktop's clipboard, and paste
  reads it, so files move between DHD and other file managers with the keys.
- **A connection of its own, by the data-control protocol** (`wl-clipboard-rs`, new
  dependency), not the window's. Setting the clipboard through the window needs the serial of
  a key press, which iced does not hand out; and a mistake on the window's connection closes
  the window, where a mistake here only leaves copy and paste as they were.
- Forms offered: `text/uri-list`, `x-special/gnome-copied-files` (which says copy or cut),
  KDE's `application/x-kde-cutselection`, and plain paths.
- **Which copy a paste means:** the clipboard's files, unless they are the ones DHD itself
  put there, in which case DHD's own record (it knows about the cut). Text on the clipboard is
  not files, so DHD's last copy still pastes. After cut files have moved, the clipboard is
  emptied, as Dolphin does.
- `[general] clipboard = false` turns it off. **Untried against a real compositor.**

**Drag and drop, further**

- Files can be dropped onto a folder's row, from outside or from DHD's own lists, so a drag
  within one list works without a split view. The row lights up (`.files .row:drop`).
- Which row is under the pointer is worked out from the window: the header, tab bar, pane title
  and column titles above the rows, then the scroll offset and the row height
  (`App::list_top`). A list only reports its own place once it is long enough to scroll, so
  that could not be relied on. Checked against headless renders in single, split and tabbed
  layouts.
- A drag of DHD's own may now always come back to the window; where nothing would take it
  (its own folder, a folder being dragged, the trash) the drop does nothing.
- The sidebar's lines take drops too: places, bookmarks, mounted drives, servers. Not the
  trash, not a drive that is not mounted. Found the same way, from the window and the order
  the lines are drawn in (`sidebar_lines`, `place_at`); the sidebar does not scroll. The lists
  stay where they are: a drop on Documents does not go there.
- **Tests cannot drop into a real folder.** A test's sidebar shows the real home's places, so
  under `cfg(test)` a place outside the temporary folder takes no drop at all.
- Still not: a picture under the mouse.

**Searching inside files** (`g /`, `ctrl+shift+f`; `dhd-core/src/grep.rs`)

- Asks for text, searches every file under the folder off the UI thread, and lists the lines in
  the same list the file finder uses: type to narrow, enter goes to the file.
- Plain text, not patterns; capitals make it exact, as in most editors. Not text (a zero byte
  near the start), over 4 MiB, hidden unless hidden files are shown: passed over. Links are not
  followed, `.gitignore` is not read, to match the file finder.
- 20 lines a file and 2,000 in all, so one log file cannot fill the list. Putting the list away
  stops the search.
- No new dependency. `ripgrep` would be faster on a big tree and is not assumed to be there.

**`dhd --check`, `dhd --properties`**

- `--check` reads the config, plugins, keymap and theme as the window would and prints every
  problem; exit 1 if any. The status bar shows one, and the second cannot be seen until the
  first is mended. It runs the plugins' own top-level code, as starting DHD does.
- `--properties` opens with the properties dialog over what was named. `dhd-portal` passes it
  for `FileManager1.ShowItemProperties`, which before only showed the item.

**A failed eject**

- Panes still leave a drive or server before it is let go, so that DHD is not what holds it.
  When it will not let go they are put back, by going back in their history, unless they have
  been taken elsewhere meanwhile. Before, they were left outside a drive that was still there.

**Menus**

- Paste is always in the row and folder menus: what there is to paste may be in another
  program, and asking the clipboard each time a menu opens would make menus wait on it.
- The folder menu ends with "Properties of this folder": of the folder shown, where `g i` is
  of the row under the cursor.

**A filter on names** (`, f`, `ctrl+i`)

- Search moves the cursor among all the names; a filter takes the others out of the list, so
  mark-all and what follows act on what is seen. Other file managers have both.
- Applied where a listing arrives, so everything that works on the list works on a filtered
  one without knowing. Per pane; gone when the folder is left, so a folder is never shown
  short without the reason on screen (the status bar says `only “…”`).
- Marks on hidden names are dropped: nothing is acted on unseen.
- Plain text is any part of the name, a wildcard makes it the whole name, case ignored: the
  same matcher as marking by a pattern and the file dialog's filters.
- `esc` clears the filter before marks or what was copied: it is the newest thing on screen.

**Plugin commands in the menu**

- `dhd.command` takes `menu`: `true` for the menu of every file and folder, or a list of
  endings for files that end so, written as a previewer's `extensions` are. One field on the
  thing that already exists, not a second kind of registration.
- With several marked, a command is offered only if it is for all of them. Not in the trash,
  on empty space, or while picking for another program.
- Not yet: a condition written in Lua (a function that says yes or no), submenus, the
  sidebar's menus.

**After a review of the whole change** (a separate session, given the code and not my view
of it; nine findings, all mended, listed in `MORNING.md` under "A second pair of eyes")

- `esc` on something copied or cut takes it off the desktop's clipboard as well, and DHD
  remembers what was called off, so a clipboard that still lists it is not pasted from.
- The clipboard is only ever emptied of what DHD knows it holds: it is read first, and left
  alone if it holds anything else.
- A finished move says which things it moved. Only a cut of those is used up.
- A paste's folder is fixed when the key is pressed. Reading the clipboard waits for a copy
  that is still on its way there.
- A button, on the mouse or in the header, does nothing while a menu or the properties are up.
- In the Miller layout the parent's column is not part of the list for a drop.
- A compressed SVG is not drawn: the renderer would unpack it without limit.

**Remembered servers, named bookmarks**

- The addresses of servers that were connected to are kept (`state/servers`, twenty, latest
  first), offered with up and down at the prompt and in the list of drives. Only on success:
  a mistyped address is not kept.
- **Never with a password.** `user:secret@host` is kept and shown as `user@host`. The status
  bar used to show the address as typed, password and all; it no longer does.
- No key to forget one: the file is a line an address. Worth a key if it comes up.
- A bookmark can be called something else and moved up and down, from its menu. The name goes
  after a tab in the same file, so files written before still read, and a bookmark that goes
  by its folder's name is written as before.

**Menus for drives and servers**

- A right click on a drive or server in the sidebar opens a menu with what the click and the
  button beside it already did, plus a new tab and the properties. Nothing new can be done to
  a drive from it: no formatting, no unlocking, no unmounting without powering off.
- A drive that is not mounted has one item, "Mount and open". A drive or server that has gone
  by the time of the click has no menu.

**The clipboard, again**

- Reading the desktop's clipboard waits a second and a half at most. The program that holds it
  is asked for its contents, and one that never answers would have swallowed the paste. After
  the wait, what was copied in DHD is pasted.

**SVG previews**

- Drawn in `dhd-core` with `resvg`, which iced already brings in, so the build gains nothing.
  Drawn to a picture off the UI thread and shown as any other picture, not handed to iced's
  SVG widget: that draws on the UI thread, and shows nothing at all for one it cannot read.
- Files a drawing links to are **not read**. Fonts are looked up only when it has words.
  Over 4 MiB, or not readable as SVG: shown as text, as before.
- No time limit on the drawing itself, where the helper programs get five seconds. A drawing
  built to be slow would hold up later previews until it is done.

**Smaller**

- The thumb buttons of a mouse go back and forward.
- The status bar says "Copied" in the conventional keymap, and "Yanked" only in vim's.
- `, p` (`f11`) hides and shows the preview pane for this run. The config's `panes` is what DHD
  starts with.
- Copies keep the date their source was last changed, files and folders, as `cp -p` and other
  file managers do. Before, every copy was dated now.
- A colour's alpha written as a percentage (`rgb(0 0 0 / 50%)`) was read as 50, so solid. Fixed.
- The example plugin asked for `c n`, now a built-in key. It became `copy-stem` on `c s`.
- PKGBUILD: installs `LICENSE`, lists `kio-fuse`.

**The wiki** (`wiki/`)

- **In the repository, not GitHub's wiki.** A change and its page go in one commit, pages are
  reviewed like code, and tests can read them. GitHub gives a private repository a wiki only on
  a paid plan, and a wiki repository cannot be made from the command line. `dist/publish-wiki.sh`
  copies the pages to a GitHub wiki when one is wanted; the pages are named and linked so that
  they work in both.
- Twenty pages: using DHD, configuring it, the theme and plugin references, how it is built.
  Written from the code by three background sessions and checked over; each claim was meant to
  be checkable in the source.
- **Three pages are tested** (`crates/dhd-config/tests/docs.rs`): every action has a row in
  `Keys.md` and is listed in `config.example.toml`; every part and state of the theme engine is
  in `Theme-reference.md`; every key of the example config is in `Configuration.md`; and no
  page links to one that is not there.

## Pictures in the README (2026-12-08) **(Claude)**

- The README's pictures are drawn by an ignored test, `renders_screenshots_for_the_readme`,
  with the software renderer and no window, and `dist/screenshots.sh` rounds their corners
  and puts them in `assets/screenshots/`. They are the same view code as the real window, so
  they stay true as it changes, and anyone can draw them again. They are not photographs of
  a running window: a shadow, the desktop behind and a pointer are not in them.
- They show a pretend home folder with a small project in it, built under the temporary
  folder. So that the path bar says "Home / Projects / …", every lookup of the home folder in
  the `dhd` crate now goes through one function, `app::home_dir()`, which a test can point
  elsewhere. Outside tests it is `dirs::home_dir()` as before.
- No picture of the properties dialog: it names the file's owner, which would be the account
  that drew it.

## Seven additions after v1 (from 2026-12-09)

The user chose seven features and answered eight questions about them on 2026-12-09; the
answers are in the table in `BRIEF.md` ("After v1: seven additions"). What follows is what was
left to me in each, marked **(Claude)**.

### Extract and trash **(Claude)**

- Keys: `ctrl+e` in the vim keymap, `alt+shift+e` in the conventional one (where `ctrl+e` is
  already plain extract). The action is `extract_trash`.
- An archive goes to the trash straight after it has come out, one archive at a time, so a
  stop part way through several leaves the later ones untouched and the earlier ones done.
- If the archive came out but could not be trashed (no trash on that drive, say), what came
  out stays and the status bar gives the trash's reason.
- Undo is one step, a new `Undo::Swap`: what came out goes to the trash and the archive comes
  back. Redo swaps them again, without unpacking a second time.
- There is no "extract to… and trash": "extract to" cannot be undone, and an archive trashed
  after it would be the one part of it that could.

### Notifications **(Claude)**

- Sent when an operation ends, the window is not the one in front, and the operation ran for
  `notify_after` seconds (5). `notify = false` turns them off. Every kind of operation counts,
  an undo too, and one that failed says "finished with problems".
- "Not in front" is the window not having the keyboard: behind another window, on another
  workspace or minimised all count.
- Sent with `notify-send`, not over D-Bus from DHD itself. I first wrote it with `zbus` and
  took that out: the architecture page says the file manager stays free of D-Bus, drives and
  servers already go through the desktop's tools for the same reason, and it kept a large
  library out of the program. The cost is one more optional tool (libnotify).
- No button on the notification ("Show", "Open folder"): a Wayland window cannot bring
  itself to the front without a token from the compositor, so the button would often do
  nothing.
- A plugin can still do its own with the `done` event, as the example in the plugin page does.

### Folder sizes **(Claude)**

- One folder is added up at a time, the list with the keyboard first and from the top, and
  none while a file operation runs. It is a walk of the whole tree, so it is kept from
  competing with a copy for the drive.
- What is shown is the size of the files (what `ls -l` adds up to), with hard links counted
  once and other drives mounted inside left out. The room taken on the drive (`du`) would
  differ for sparse and compressed files; the file sizes are what the column shows for files.
- "Not on servers and phones" is decided by the kind of filesystem (NFS, SMB, anything FUSE),
  not by where DHD thinks its servers are, so a share mounted from `/etc/fstab` is left alone
  too. A side effect: an NTFS drive mounted with the old `ntfs-3g` is FUSE and gets no sizes.
- A size is kept until DHD closes. It is added up again when one of DHD's own operations
  touched something in the folder, when the folder's own date changes, and on refresh. A change
  deep inside made by another program is not seen until a refresh: watching every folder under
  every folder listed would cost more than the sizes are worth.
- Sorted by size, the list is first shown with unknown folders counted as nothing, and put in
  order once when the last is known, not row by row as they arrive. A cursor that was left at
  the top stays at the top; one that was moved stays on what it was on.
- A folder that cannot be read shows a dash, not "0 B".

### Looking inside archives **(Claude)**

- A place inside an archive is an ordinary path that goes on past the archive's name
  (`~/pack.zip/docs`). Listing such a path lists the archive. So going up, history, tabs,
  bookmarks and the path bar needed no changes, and there is no second kind of location.
- Read-only, as chosen. Copying out is the one operation: it unpacks what was asked for
  beside where it is going and moves it in, so clashes and undo behave as for a paste.
- Previewing or opening a file inside unpacks that one file to `~/.cache/dhd/unpacked/<run>/`,
  read-only, and the folder goes when DHD closes. This is the first thing DHD keeps under
  `~/.cache`. The limit for a preview is 32 MiB; opening has none.
- The archive is listed with `bsdtar` writing it out as an `mtree` listing, which has sizes,
  dates and kinds in a form meant for programs. Parsing the listing meant for people
  (`bsdtar -tv`) breaks on names with spaces and arrows in them.
- `enter` does not go into `.jar`, `.iso`, `.deb` or `.rpm` files: opening one of those is
  for running, mounting or installing it. "Look inside" in the menu goes into any archive.
- Not gone into: an archive inside an archive, and any archive while a file is being picked
  for another program (there the archive is the file wanted).
- Things inside cannot be dragged out or put on the desktop's clipboard: they are not files
  until copied out, and another program would be handed paths that do not exist. Copying
  inside an archive therefore takes files off the desktop's clipboard, so that a paste means
  what was just copied.
- Refused inside, saying why: everything that writes, and "open with", the terminal,
  properties, find file and find in files, which need real files. "Open with" on a file
  inside could be done by unpacking first; left for later.
- Folder sizes are not shown inside archives, though the listing could give them cheaply.
- Listing gives up after a minute. There is no way to stop it sooner by leaving: the listing
  of a folder has no stop of its own yet.

### The grid **(Claude)**

- The view is a folder's own, as the sort order is: `, g` switches the folder in front and it
  stays switched (`~/.local/state/dhd/views`). `layout.view` says how the rest are shown.
  There is no "everywhere" scope for the keys, as sorting has: set `view = "grid"` for that.
- **`h` and `l` in a grid move along the row.** They cannot both do that and go up and in.
  Two new actions, `left_or_parent` and `right_or_open`, are what `h`, `l` and the arrows are
  bound to in the vim keys: left and right in a grid, up and in in a list. `enter` and
  `backspace` are open and parent everywhere. (vifm's `lsview` does the same.) In the
  conventional keys the arrows are bound to plain `cursor_left` and `cursor_right`, which do
  nothing in a list, so that `right` never opens anything there.
- A cell is a `.files .row` to themes, with the same states, so every theme works with the
  grid unchanged. The price: a theme cannot style cells apart from rows.
- Thumbnails follow the freedesktop thumbnail spec: `~/.cache/thumbnails/{normal,large,
  x-large}/<md5 of the file's address>.png`, with the address and the file's date inside.
  The size made is the smallest that is sharp at twice the icon's size, for HiDPI screens.
  MD5 is written out in `thumbs.rs` (40 lines, tested against the known answers) rather than
  adding a dependency for naming files.
- The spec's `fail/` folder (a note that a file cannot be thumbnailed) is not written. A file
  that fails is remembered for the run and tried again the next.
- Made three at a time, only for what is in sight, and not on slow filesystems (the same test
  folder sizes use) or inside archives. Pictures of folders no longer on screen are dropped
  from memory.
- The grid has a strip of three sort titles where a list has column headings, so that sorting
  by mouse works the same and the list begins at the same height either way.
- The size of the icons is for the run; `grid_icon_size` is where it starts. Not remembered
  between runs, and not per folder. *Changed by the user on 2026-12-09: remembered between
  runs.*
- Names take two lines at most and are cut off after that, without an ellipsis.
- DHD's own line-drawn icons are drawn at 60% of the cell's picture size: scaled to fill it
  they grow heavy. Icons from the desktop's theme fill it.

### As administrator **(Claude)**

- **A separate helper, `dhd-root`, not the window's own binary with a flag.** What runs as
  root is then some hundreds of lines over `dhd-core`, with no toolkit, no config, no plugins
  and no arguments.
- **One request, on its input; a line protocol of DHD's own** (`dhd_core::elevated`), with
  paths percent-escaped. Not on the command line, where length is limited. A request with
  any line the helper does not understand is refused whole. Only whole paths are taken.
- **`pkexec --disable-internal-agent`.** Without an agent, pkexec would ask on the terminal
  DHD was started from, where no one is looking; this way it fails and DHD says why.
- **The password every time** (`auth_admin`, not `auth_admin_keep`). With "keep", anything
  running as you could use the helper unasked for some minutes after. *Changed by the user
  on 2026-12-09: remembered. See "The decisions, gone through".*
- **Offered for:** copy and move (paste and drops), delete, rename, new file and new folder.
  **Not for:** the trash (root's trash is not yours), replacing on paste (what was replaced
  would have nowhere to go), extract, compress, links, bulk rename, undo. Those report the
  refusal as before. *Changed by the user on 2026-12-09: replacing is offered.*
- **Only what failed for want of permission is handed over**, not the whole operation again.
  A folder that was copied half way before something inside was refused is handed over
  whole, and with "keep both" would land beside its half-made self under a numbered name.
  I did not find a tidy answer to that in the time; it wants a look. *Changed by the user on
  2026-12-09: the half-made one is finished.*
- **Not undoable.** Undoing would need the administrator again, and the trash is not used.
  *Changed by the user on 2026-12-09: undoable, through the administrator.*
- **Files made this way are root's.** As `sudo cp` leaves them. Not changed to yours.
- **Stopping** is a line to the helper, or its input closing: DHD cannot signal a root
  process. If DHD dies, the helper sees its input close and stops.
- **The polkit action is `org.dhd.root`**, in `dist/org.dhd.root.policy`, installed by the
  package only. `install.sh` installs under your home and cannot add a policy without root,
  so there pkexec uses its own general wording ("Authentication is needed to run
  `…/dhd-root` as the super user"). `org.dhd` is not a domain anyone has registered for
  this; rename it if DHD gets a home on the web.
- With `install.sh`, `dhd-root` is a file of yours in `~/.local/bin`. That is no weaker than
  `sudo` running a program of yours: the password is still asked for each time.
- Editing a root-owned file in an editor is not part of this. `sudoedit` in a terminal, or
  an editor with its own support, is the way.

### Phones and cameras **(Claude)**

- **Found by reading the kernel and udev**, not by asking a desktop service: the USB devices
  in `/sys/bus/usb/devices`, and udev's notes on each in `/run/udev/data` (`ID_MTP_DEVICE`,
  `ID_GPHOTO2`, which libmtp's and gphoto2's rules set). Before udev has got to a device
  just plugged in, an interface called "MTP" or of the still-image class says the same. So
  a phone is listed whichever desktop is running, and nothing is asked of the phone to list
  it.
- **Listed as a drive that is never mounted** (a `Volume` whose filesystem is `mtp` or
  `ptp`), so the sidebar, the picker, the menu and the "press to open" path are the drives'
  own. Clicking one always asks the desktop again, which answers at once if it is open.
- **Opened as servers are**: KDE first (`mountUrl("mtp:/")` on kio-fuse, then into the one
  device folder there), then GVfs (`gio mount` on the address that `gio mount -li` gives
  for that USB device). On KDE the address is the top of `mtp:/` and not the device's own,
  because KDE names devices by a name DHD cannot work out from USB alone.
- **The mount also shows under "Network"**, since it is a kio-fuse or GVfs folder like any
  other. Listing it twice is a rough edge; hiding it there would have lost the only place
  to disconnect a GVfs one.
- **Noticing a phone plugged in**: the once-a-second check for drives now also looks at the
  names in `/dev/bus/usb/*`, which change whenever a device is plugged in or changes mode.
- A new icon, `phone`, drawn like the others; desktop icon themes are asked for
  `smartphone`, `phone`, `multimedia-player`.
- **I opened no phone.** None was plugged in, and I do not mount things on your machine.
  The two commands are the ones servers already use; what they answer for `mtp:/` is from
  how kio-fuse and gvfs are documented to behave, not from seeing it.

## A progress panel, and progress on the desktop (2026-12-09)

Asked for after the seven: "a panel inside of the app and a separate window that appears
like a notification like Dolphin does for example when the window isn't active. That way
you always know what's going on". Both were built. What follows I decided. **(Claude)**

- **"Like Dolphin does" is Plasma's own job popup**, not a window of DHD's. Dolphin draws
  nothing itself: it hands its jobs to Plasma (`org.kde.JobViewServerV2`), which shows the
  bar in its notifications and on the task bar. DHD now does the same, so its copies sit
  beside Dolphin's and look like them. A window of DHD's own could not be placed in a corner
  on Wayland without layer-shell, would take the keyboard when it opened, and on niri would
  arrive as a new column.
- **On niri and anywhere else without Plasma**, an ordinary notification replaced once a
  second, with the `value` hint that mako, dunst and swaync draw as a bar, and a "Stop"
  action.
- **It is done by `dhd-portal --progress`**, not by `dhd` and not by a new program. Plasma
  keeps a job only while whoever asked stays on the bus, so `busctl` a call at a time (how
  drives and servers are asked for) cannot do it. `dhd-portal` already holds the D-Bus
  library and is already installed beside `dhd`; `dhd` starts it and writes it lines. The
  file manager still links no D-Bus, and a fourth program was not worth it.
- **The interface was checked against KDE's source**, not taken from memory:
  `kuiserverv2jobtracker.cpp` in kjobwidgets and `job_p.cpp` / `jobsmodel_p.cpp` in
  plasma-workspace, and against what `plasmashell` on this machine introspects as. The second
  argument of `requestView` is the job's capabilities (1 = can be stopped), and error 1 on
  `terminate` is "stopped by the user", which Plasma says nothing about.
- **When the desktop shows a job**: after it has run `progress_after` seconds (2) with the
  window not in front. Then to the end, even if the window comes back in front: a popup
  frozen at 40% would be worse than one that goes on. How it ended is said there too, and
  the notify-send notification is not sent as well. That older notification stays for jobs
  the desktop never showed, and for when `dhd-portal` is missing.
- **The panel shows itself after the same two seconds and never takes the keyboard.** Most
  operations are over sooner and the status bar is enough for them. `, o` / `ctrl+shift+j`
  hides or shows it; hidden, it stays hidden until everything running has ended.
- **Percentages are of bytes where they can be**: a copy adds up its sources before it
  starts (a walk of the tree, as Dolphin does). Not for a folder on a server or a phone,
  which would be read through twice; there the bar goes by items, or from side to side.
  A move within one drive copies nothing and is counted by items.
- **Three config keys**: `progress_panel`, `desktop_progress`, `progress_after`.
- **Not done**: pausing (Plasma's pause button is not offered, since DHD cannot pause);
  a share of the whole for extracting (bsdtar does not say how far it is); an estimate that
  allows for many small files being slower than one big one.
- **Tested** against stand-ins for Plasma's job tracker and a notification daemon over a
  socket pair. The real program was started once here with nothing to show and answered
  `dhd-progress 1 plasma`, so it finds the session bus and Plasma. **No job was shown on
  the real desktop by me.**

## The decisions, gone through (2026-12-09)

The eight choices of mine listed in `MORNING.md` were put to the user, who kept four and
changed four. The headings say whose each decision is; how the changed ones were built is
mine. **(Claude)** marks that part.

### Kept by the user

- **`h` and `l` move along the row in a grid**; `enter` and `backspace` open and go up.
- **`.jar`, `.iso`, `.deb` and `.rpm` open in their program**, not as a folder.
- **No folder sizes or thumbnails on servers, phones and inside archives.**
- **Progress shows after two seconds.**
- **As administrator, never the trash.** The other three rules for the administrator were
  changed, below.

### Changed by the user: the administrator's password is remembered

- `auth_admin_keep` for someone at the machine (`allow_active`); `auth_admin` still for
  anyone else. **(Claude)**
- polkit keeps it about five minutes, for the process that asked, which is the DHD window
  (pkexec's parent). Neither is DHD's to set. A second window asks for itself. **(Claude)**
- **It takes effect only where DHD's rule is installed.** The package installs it. A DHD
  from `dist/install.sh` has no rule, because that needs root: `dist/admin-policy.sh enable`
  is the one step that does, and it is the user's to run. It writes a second action,
  `org.dhd.root.home`, for the helper in `~/.local/bin`, so that it can sit beside the
  package's. `uninstall.sh` does not remove it (no sudo in an uninstall); it says how.
  **(Claude)**
- The cost the first decision was avoiding still holds and is the user's to accept: for
  those minutes, that window can run the helper unasked.

### Changed by the user: the administrator may replace

- What is replaced is **deleted for good** by the helper. The alternatives were root's
  trash (not the user's, and never emptied by them) or moving it aside under another name
  (litter in system folders). The question says so before the password is asked for, and
  the status after: "1 item replaced and gone for good". **(Claude)**
- A refused replace used to come back from the trash crate as its own kind of error, which
  was not seen as a refusal. `ops` now calls it one when the folder may not be written to.
  **(Claude)**

### Changed by the user: what the administrator did can be undone

- **Undo is one more request to the helper**: delete what a copy or a "new" made; move back
  what a move or rename moved (a new request kind, `moveback`). The desktop asks for the
  password again unless it is still remembered. There is no separate question from DHD
  first: `u` was the asking. **(Claude)**
- **Redo** works for moves and renames. An undone copy or "new" cannot be redone: what undo
  deleted is gone. A delete as administrator is still not undoable. **(Claude)**
- **If the password is not given, the step stays** on the undo list to try again. A step
  that fails for another reason (what it would take back has since gone) is dropped, as
  any undo step is. **(Claude)**
- Undoing an ordinary step in a folder since closed to the user is not offered to the
  administrator. It could be; nothing asked for it. **(Claude)**

### Changed by the user: the grid's icon size is remembered

- One size for every grid, kept in `~/.local/state/dhd/views` beside the folders' views, as
  a `size` line. **(Claude)**
- Only a size chosen with the keys is written. Changing `grid_icon_size` in the config
  starts again from the new number and forgets the remembered one: otherwise the key would
  seem to do nothing after the first `+`. **(Claude)**

### Changed by the user: an opened phone is listed once

- The folder the desktop shows a phone or camera as is left out of "Network" when it is
  known to belong to a device listed under "Drives", and that entry then shows as open.
  **(Claude)**
- **Known how:** the device was opened from this window; or there is exactly one device of
  that kind and exactly one such folder. With two phones opened elsewhere, neither folder
  is claimed and both stay under "Network": a wrong pairing would send a click on one
  phone into the other. **(Claude)**
- **Disconnect** is on the Drives entry (button and menu) for GVfs only, as for servers.
  kio-fuse offers no way to let go of one mount. **(Claude)**
- A phone's folder with no phone listed (udev did not mark it, or it was just unplugged)
  is not hidden, so it is never unreachable. **(Claude)**

### Changed by the user: a half-made copy is finished

- A copy or move that fails part of the way now notes what it had begun (`Report::begun`).
  The request to the administrator carries those pairs, and the helper goes on with each
  where it is, whatever the paste was told to do about names: the folder in the way is the
  operation's own. **(Claude)**
- Inside it, a file already there **with the same length is taken as copied** and left; one
  of another length is reported as in the way, not overwritten. Contents are not compared:
  that would read everything twice. **(Claude)**
- Undo of the finished copy removes the whole folder, the part the first attempt made
  included. **(Claude)**

### Not tried for real

Nothing here was run as root, no password was asked for, and no phone was plugged in. The
helper's new requests were run end to end as an ordinary user; the window's side against
the stand-in for polkit; the policy script against a scratch folder. `MORNING.md` says what
to try.

## The theme editor (2026-12-09)

Asked for: "a separate app to help with themeing the application … show like a sample window
and let the user make edits". The user agreed to a first version: the ten colours and the
other settings, a live sample, saving a theme file; editing rules for single parts to come
after it has been used. What follows I decided. **(Claude)**

- **One program, two names.** The editor is `dhd` run as `dhd-theme` (a link) or with
  `--theme-editor`, with a launcher entry and window class of its own. To the desktop it is
  a separate app. A second binary would have been another 36 MB holding the same code,
  since the sample has to be DHD's own window.
- **The sample is the real window**, a real `App` over a made-up home folder in the cache,
  not a mock-up. It cannot drift from DHD, and new parts of the window show up in it for
  free. The price was three small hooks in the app (a pretend home folder, restyle now, a
  pretend running job).
- **The sample is inert.** Everything it would do about a click or a key is dropped, and its
  timers are not run. So it never lists the real drives, reads the real config, or acts on
  a file. Its drives, server, bookmark and jobs are made up. Its states are chosen with
  buttons. A sample you could click around in was the alternative; it would be a second
  file manager on a pretend folder, with the question of what Delete does in it.
- **Twelve states** over the sample: files, marked and found, grid, two panes, prompt,
  warning, menu, command palette, key hints, progress, error, properties. Each starts the
  sample afresh, so none leaks into the next.
- **Hue, saturation and lightness sliders and a hex field**, no colour square. iced has no
  colour picker and its canvas is not compiled in; three sliders over strips of colour
  needed neither. An opacity slider was added the same day; see below.
- **Seven colours can be left out**, as in a theme file, and the editor shows what DHD
  works out for them. That keeps a theme made here as short as one written by hand.
- **A contrast warning** (WCAG's ratio) for text on background, surface and selection, and
  muted and accent on background. It warns and does not stop a save. It already has
  something to say about catppuccin-latte's muted text (2.8 to 1).
- **The editor rewrites only files it made**, known by their first line and by holding
  nothing it would not have written. A hand-written theme with rules is imported by the new
  one. This is the cheap answer to round-tripping CSS, and it loses nothing of the user's.
- **A theme of the same name made here earlier** is replaced only on a second Save.
  Beginning from another theme, or closing, with edits unsaved is said once first.
- **"Save and use" writes the same note the theme picker writes** (`state/theme`), so new
  windows wear it. It does not edit the config file. A window already open is not told:
  that would need a way to reach it, which DHD does not have. It follows saves to a theme
  it already wears, because it watches the file.
- **The config's `[theme]` pins are listed, not applied to the sample.** The sample shows
  the theme; DHD may differ where the config insists.
- **The editor's own look is fixed** (DHD's dark colours), so its controls stay readable
  while the theme being edited is made unreadable.
- **Not in it yet:** rules for single parts, a font list (the font is typed), starting from the desktop's colours (`auto`), and undo within the editor.
- **Not seen in a real window.** It was drawn headless and looked at in both a dark and a
  light theme, and its tests drive every control and scene. The real program was run only
  as far as `--help`.

## Opacity in the theme editor, and see-through windows (2026-12-09)

Asked for: "could we add some opacity sliders at all?" **(Claude)** for what follows.

- **An Opacity slider on every colour**, under the other three, with its percentage. It
  sets the colour's alpha, which themes could already carry (`#rrggbbaa`); nothing new in
  the theme format.
- **A see-through background now shows the desktop in the real window.** Before, it did so
  only by accident, in a window opened see-through for its round corners; in a tiled or
  decorated window the alpha was thrown away. A slider that did nothing on niri would have
  been a poor answer, so the window is now opened see-through when the theme it starts in
  has a background that is not solid.
- **Decided when the window opens, not after.** A window cannot be made see-through once
  open. I did not make every window see-through just in case: that changes how every
  window is composited on desktops where it is solid today, which I cannot try. So a
  see-through theme picked in a solid window stays solid and says so; the next window
  shows it. In a solid window the background is drawn solid, not as a darkened guess.
- **The sample sits on a made-up wallpaper while the background is see-through**, and on the
  plain desk otherwise, so solid themes are still judged against a neutral surround. The
  wallpaper is a gradient (dusk sky, two bands of hills). I tried a drawn SVG first; the
  software renderer neither clipped nor stretched it to its area, so I did not trust it.
- **Contrast is judged with thin colours laid over what is under them**, the background
  taken as solid. With a see-through background the editor adds that how things read also
  depends on what is behind the window.
- **No blur**, at first: see the next section.
- Not seen in a real window, on either desktop.

## Blur behind a see-through window (2026-12-09)

Asked for: "to make the opacity a little more usable we should add a blur as well".
**(Claude)** for what follows.

- **The desktop blurs; DHD asks.** A window cannot blur what is behind it itself. It asks
  with `ext-background-effect-v1`, which this machine's KWin (6.8.3) and niri (26.04) both
  offer. KWin here does not offer the older `org_kde_kwin_blur`, which is the only one the
  window toolkit knows, so its own `blur` setting would have done nothing. DHD speaks the
  protocol itself, on the window's own connection, as drag and drop already does
  (`crates/dhd/src/blur.rs`).
- **On unless the theme says off.** `--blur: off` in a theme, `blur = false` under
  `[theme]` in the config. A see-through theme that says nothing is blurred, since that is
  what makes one usable; wanting the wallpaper sharp is the exception to spell out.
- **On or off only.** The protocol has no strength: how blurred is the desktop's setting.
- **Blurred behind the window's own shape.** Where DHD rounds its corners the region is
  built a row at a time through the corners, so nothing is blurred outside them. It is
  redone when the window is resized or maximised, and when the theme changes.
- **Asked for once, when first wanted.** A second asking for the same window is a protocol
  error that ends the program, so it is guarded. Where the desktop does not offer it,
  nothing happens and nothing is said.
- **The sample imitates it.** The editor cannot borrow the desktop's blur, so its wallpaper
  is drawn two ways: sharp (a sun, stars, hard-edged hills) or as blur would leave it.
- **Not seen in a real window.** The shape is tested; the asking can only be tried for
  real. This is the least-tried thing in the editor work: if a DHD window dies on opening
  with a see-through theme, `blur = false` under `[theme]` is the way round it, and I would
  want to hear.

## Each colour's opacity its own (2026-12-09)

Reported after trying it: "the opacity of the background seems to impact the opacity of
everything else … if the Background opacity is 100% then the Surface Opacity can be 0% but
it doesn't seem to change". True: the window drew its background edge to edge and every
part over that, so a thin surface only tinted the background. **(Claude)** for the fix.

- **Nothing is drawn under the parts that cover the window.** The header, tab bar, sidebar,
  file list, parent column, preview, status bar and pick bar are each filled for
  themselves. One with no background of its own takes the window's, which is how the file
  list gets `--background` and how `.window { background: … }` in a hand-written theme
  still colours it.
- **This changes what `transparent` means on one of those parts.** It used to show the
  window's background; it now shows the desktop, in a window that can be seen through. To
  match the file list, a theme says `background: var(--background)`. I judged that the
  right price: "what a part is filled with is what is between you and the desktop there"
  is the rule the sliders need, and there are no themes in the wild yet.
- **A split pane's title is above its list, not over it**, for the same reason.
- **Still layered:** what is inside a part (rows, buttons, the active tab), and the panels
  that float (menus, dialogs, palette, hints, progress). A thin surface makes those thin
  over the files; a rule gives them a colour of their own.
- **A window opens see-through if any of those parts, or the lines between them, is not
  solid**, not the background alone.
- Checked by drawing: with the surface at 0% the bars are clear beside a solid list, and
  the other way about; and with everything all but solid, no pixel of three scenes shows
  the wallpaper, so nothing of the window is left unfilled.

## A colour for what floats over the window (2026-12-09)

Asked for, with a picture of the properties dialog thin over the file list: "Could we add
separate values for popups … it can look a bit off taking the opacity from other areas".
**(Claude)** for the shape of it.

- **An eleventh colour, `--popup`** (`popup` under `[theme]`, "Popups" in the editor), for
  the menus, the dialogs, the command palette and the other pickers, the key hints and the
  list of running operations. They took the surface colour before, and its opacity with it.
- **Left out, it is the surface made solid.** Nothing changes for a solid theme, and a
  see-through one gets readable popups without being told. A theme that wants them thin
  says so.
- **One colour for all of them, not one each.** They are the same kind of thing, and a rule
  (`.menu { background: … }`) still sets one apart.
- **Following the desktop**, it is libadwaita's `popover_bg_color`, then `dialog_bg_color`.
- **A thin popup does not make the window see-through:** the window is under it.
- The dimming behind a dialog is unchanged: black at 45% over the whole window, which in a
  see-through window darkens the desktop showing through as well. That looked right in the
  picture, so I left it.

## Where what floats comes up (2026-12-09)

Asked for: "could we do positioning? For example moving stuff like the Key hints etc."
**(Claude)** for what can be moved and how it is said.

- **Three things can be placed:** the key hints, the list of running operations, and the
  picker (command palette and finders). Each goes in one of nine places: the corners, the
  middle of each side, and the centre. Dialogs stay in the middle and menus stay where
  they were asked for; the sidebar and the panes are layout, and were not what was asked.
- **Said like `--blur`:** a theme writes `--hints-position: top-left`, the config's
  `hints_position` under `[theme]` wins over it, and the editor has "Where things come
  up", a little window of nine places for each. Clicking one brings that thing up in the
  sample, since there is nothing to see of it otherwise.
- **They keep clear of the header, the tab bar and the status bar**, wherever they go.
- **The picker's place is that of its full list.** It hangs from the top of that room, so
  where you type stays put as the list grows and shrinks, at the bottom as at the top.
- **Hints and progress still share a corner out of the box**, and the progress steps aside
  for the hints only while they are in the same place.
- Not done: placing by pixels or dragging. Nine places cover it, and survive a window
  being resized.

## Pictures of the theme editor in the README (2026-12-09)

Asked for. **(Claude)** for which and how.

- Three, drawn like the others by an ignored test (`renders_the_theme_editor_for_the_readme`)
  and put in place by `dist/screenshots.sh`: a colour being changed, a see-through theme
  with a menu over it, and the foot of the controls where the floating panels are placed.
- Their corners are left square. The editor has the desktop's own frame, and what is drawn
  is the inside of it.
- None shows the properties dialog, which names the file's owner: the account that drew it.

## Moving pictures in the README (2026-12-09)

Asked: "Are you able to make gifs in a headless window? If so could we add some gifs showing
features that would be better shown like that?" Yes, and five were added. **(Claude)** for
which and how.

- **A film is frames.** A test puts the window in one state after another and draws each
  (`crate::film`, test-only), with a list of how long each frame is shown.
  `dist/screenshots.sh` makes a GIF of each with ffmpeg, which it now needs as well as
  ImageMagick. So they are drawn from the code like the stills, with no window, and anyone
  can draw them again.
- **What they cannot show:** a pointer, typing as it happens, anything that glides. A frame
  is the window after something was done to it.
- **The five:** finding a file as its name is typed, keys that say what can follow them,
  trying themes on, and in the theme editor the opacity of two colours and where things
  come up. Two replace stills in "A look round" (finding, keys) and two replace the
  editor's smaller stills; the themes one is new.
- **ffmpeg, one palette a film, a regular dither.** ImageMagick's GIFs were smaller for flat
  frames but broke the sample wallpaper's gradients into bands; ffmpeg's were clean there
  and close in size. 1000 pixels wide; between 0.4 and 0.9 MB each, 2.7 MB together.
- **Rounded corners are cut out as in the stills**, with GIF's all-or-nothing transparency.
- The stills were redrawn by the same run of the script, so they are of today's code.
