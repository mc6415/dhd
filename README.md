<div align="center">

<img src="dist/dhd.svg" width="112" alt="DHD's icon: a folder with a dial on it, three of its seven keys lit">

# DHD

**A keyboard-first file manager for Wayland, written in Rust with iced.**

Named after the Stargate Dial-Home Device.<br>
Built for KDE Plasma and niri; other Wayland desktops are best effort.

<img src="https://img.shields.io/badge/Rust-2024_edition-b7410e?logo=rust&logoColor=white&style=flat-square" alt="Written in Rust, 2024 edition">
<img src="https://img.shields.io/badge/iced-0.14-3645ff?logo=iced&logoColor=white&style=flat-square" alt="Drawn with iced 0.14">
<img src="https://img.shields.io/badge/plugins-Lua_5.4-2c2d72?logo=lua&logoColor=white&style=flat-square" alt="Plugins in Lua 5.4">
<img src="https://img.shields.io/badge/themes-CSS-663399?logo=css&logoColor=white&style=flat-square" alt="Themes in CSS">
<br>
<img src="https://img.shields.io/badge/Linux-222222?logo=linux&logoColor=white&style=flat-square" alt="For Linux">
<img src="https://img.shields.io/badge/Wayland-only-ffbc00?logo=wayland&logoColor=black&style=flat-square" alt="Wayland only">
<img src="https://img.shields.io/badge/made_on-KDE_Plasma_·_niri-1d99f3?logo=kdeplasma&logoColor=white&style=flat-square" alt="Made on KDE Plasma and niri">
<a href="LICENSE"><img src="https://img.shields.io/badge/licence-GPL--3.0--or--later-3da639?logo=gnu&logoColor=white&style=flat-square" alt="Licence: GPL 3.0 or later"></a>

[Features](#features) · [A look round](#a-look-round) · [Install](#install) · [Keys](#keys) ·
[Configure](#configure) · [Themes](#themes) · [Plugins](#plugins) · [The manual](wiki/Home.md)

</div>

<p align="center">
  <img src="assets/screenshots/hero.png" alt="DHD showing a project's source folder: places, bookmarks and drives on the left, three tabs, two files marked, and a syntax-highlighted preview of the Rust file under the cursor">
</p>

## Features

<table>
  <tr>
    <td width="27%"><b>Every action has a key</b></td>
    <td>And every key can be rebound. Vim-style keys by default, a conventional set (arrows, Ctrl+C/V, F2) one config line away.</td>
  </tr>
  <tr>
    <td><b>Themes are small CSS files</b></td>
    <td>A few colours to begin with, rules for any part of the window when you want more. Thirteen come built in, and by default DHD follows your desktop's colours (Matugen and the like) with no setup.</td>
  </tr>
  <tr>
    <td><b>Lua plugins</b></td>
    <td>Add commands, previewers, places in the sidebar, items in the menus and letters beside entries (git's <code>M</code> and <code>?</code>, say).</td>
  </tr>
  <tr>
    <td><b>Finding things</b></td>
    <td>Fuzzy file finding, search inside files, frecency jumping, the files opened lately, a filter on names, a command palette.</td>
  </tr>
  <tr>
    <td><b>Careful with files</b></td>
    <td>Undo and redo, a long copy that can be paused, stopped and gone on with after a full disk, a list of all that an operation left out, SHA-256 checksums, and a comparison of two folders side by side.</td>
  </tr>
  <tr>
    <td><b>Room to work</b></td>
    <td>Tabs, split panes, Miller columns, a grid of thumbnails, previews of text, code, pictures, PDFs, video and archives.</td>
  </tr>
  <tr>
    <td><b>Part of the desktop</b></td>
    <td>Drives and servers, the trash, drag and drop, a clipboard shared with other programs. It can stand in for the system's Open and Save dialogs. A long copy shows its progress in the window, and in Plasma's notifications (or your notification program's) when the window is behind another.</td>
  </tr>
</table>

## A look round

<table>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/find.gif" alt="Moving: a list of every file under the folder comes up, 'dial' is typed a letter at a time and the list narrows to two files with the matched letters lit, and the window goes to the first">
      <p><b>Find a file</b> under the folder you are in by typing bits of its name (<kbd>f</kbd>).</p>
    </td>
    <td width="50%">
      <img src="assets/screenshots/palette.png" alt="The command palette with 'tab' typed: New tab, Close tab, Next tab and more, each with its keys on the right">
      <p><b>The command palette</b> lists everything DHD can do, with the keys for it (<kbd>:</kbd>).</p>
    </td>
  </tr>
  <tr>
    <td>
      <img src="assets/screenshots/keys.gif" alt="Moving: a comma is pressed and a panel lists the keys that can follow it, s sorts the list by size; then g is pressed, the panel lists what can follow that, and h goes to the home folder">
      <p><b>Keys that explain themselves</b>: press the first of two and DHD shows what can follow. Here <kbd>,</kbd> <kbd>s</kbd> sorts by size and <kbd>g</kbd> <kbd>h</kbd> goes home.</p>
    </td>
    <td>
      <img src="assets/screenshots/picture.png" alt="A Pictures folder with an SVG under the cursor and the drawing shown in the preview pane">
      <p><b>Previews</b> of pictures and drawings, code, PDFs, video and what is inside an archive.</p>
    </td>
  </tr>
  <tr>
    <td>
      <img src="assets/screenshots/split.png" alt="Two file lists side by side, Downloads and a source folder, with a preview of a Markdown file">
      <p><b>Two lists side by side</b> (<kbd>w</kbd>), to copy, move or drag between.</p>
    </td>
    <td>
      <img src="assets/screenshots/miller.png" alt="The parent folder in a column of its own beside the file list">
      <p><b>Miller columns</b>: the folder you came from stays in view beside the one you are in.</p>
    </td>
  </tr>
</table>

### In other colours

<p align="center">
  <img src="assets/screenshots/themes.gif" width="80%" alt="Moving: the theme picker is opened and stepped down through nine themes, the whole window changing colour with each, and the last is kept">
</p>

<kbd>T</kbd> tries each theme on as you move through the list, and <kbd>enter</kbd> keeps one.

<table>
  <tr>
    <td width="33%"><img src="assets/screenshots/theme-catppuccin-mocha.png" alt="DHD in the Catppuccin Mocha theme"><p align="center">catppuccin-mocha</p></td>
    <td width="33%"><img src="assets/screenshots/theme-tokyo-night.png" alt="DHD in the Tokyo Night theme"><p align="center">tokyo-night</p></td>
    <td width="33%"><img src="assets/screenshots/theme-gruvbox-dark.png" alt="DHD in the Gruvbox dark theme"><p align="center">gruvbox-dark</p></td>
  </tr>
  <tr>
    <td><img src="assets/screenshots/theme-nord.png" alt="DHD in the Nord theme"><p align="center">nord</p></td>
    <td><img src="assets/screenshots/theme-catppuccin-latte.png" alt="DHD in the Catppuccin Latte theme"><p align="center">catppuccin-latte</p></td>
    <td><img src="assets/screenshots/theme-solarized-light.png" alt="DHD in the Solarized light theme"><p align="center">solarized-light</p></td>
  </tr>
</table>

Six of the thirteen; the first picture on this page is `dhd-dark`. [A theme of your
own](#themes) is a few lines of CSS, or a few minutes in the theme editor.

The pictures, moving ones included, are drawn by the test suite from the same code that draws
the window, of a pretend home folder. `dist/screenshots.sh` draws them again.

## Install

### Build and run

```sh
cargo build --release
./target/release/dhd            # or: dhd ~/Projects ~/Downloads   (a tab each)
```

### For yourself

Everything goes under your home folder, and nothing needs root.

```sh
dist/install.sh                        # programs, launcher entry, icon
dist/portal.sh enable                  # optional: Open/Save dialogs through DHD
dist/default-file-manager.sh enable    # optional: folders and "Show in folder" open DHD
dist/uninstall.sh                      # takes it all out again
```

Each script says at the top exactly what it changes. `portal.sh status` and
`default-file-manager.sh status` show where things stand.

### As a pacman package

For the whole system, on Arch and its relatives.

> [!NOTE]
> Install it this way or with the scripts above, not both.

```sh
cd dist && makepkg -si                 # builds, runs the tests, installs with pacman
/usr/share/dhd/portal.sh enable        # the same two switches, each for the user who runs it
/usr/share/dhd/default-file-manager.sh enable
```

`dist/PKGBUILD` builds from the checkout it sits in; its first lines say how to point it at a
published release instead, for a package repository or a distribution of your own.

### What else it can use

All optional: each gives what is beside it, and DHD does without where it is missing.

| With | DHD can |
| --- | --- |
| polkit (`pkexec`) and a polkit agent | do what was refused, as administrator. `dist/admin-policy.sh enable` has the password remembered for a few minutes |
| UDisks2 | mount, unmount and eject drives |
| gvfs or kio-fuse | go to network places |
| kio-extras with kio-fuse, or gvfs-mtp | open phones and cameras |
| `bsdtar` | extract, compress and look inside archives, and preview them |
| `pdftoppm` | preview PDFs |
| `ffmpegthumbnailer` | preview video |

## Documentation

This page is the short version. The manual is the wiki, in [`wiki/`](wiki/Home.md).

| To | Read |
| --- | --- |
| get it going | [Installing](wiki/Installing.md), then [First steps](wiki/First-steps.md) |
| use it day to day | [Getting around](wiki/Getting-around.md), [Files and folders](wiki/Files-and-folders.md), [Opening things](wiki/Opening-things.md), [The mouse](wiki/Mouse.md), [Drives and servers](wiki/Drives-and-servers.md), [File dialogs](wiki/File-dialogs.md) |
| make it yours | [Configuration](wiki/Configuration.md) (every config key), [Keys](wiki/Keys.md) (every action), [Themes](wiki/Themes.md), [Theme reference](wiki/Theme-reference.md), [Icons](wiki/Icons.md) |
| write a plugin | [Plugins](wiki/Plugins.md), [Plugin API](wiki/Plugin-API.md), [Plugin examples](wiki/Plugin-examples.md) |
| see how it is put together | [Architecture](wiki/Architecture.md) |
| put something right | [Troubleshooting](wiki/Troubleshooting.md) |

## Keys

Press <kbd>:</kbd> for the command palette: it lists every action with its keys. Press a
prefix key such as <kbd>g</kbd> and wait a moment to see what can follow it. The vim preset,
to begin with:

| Keys | Does |
| --- | --- |
| `h j k l`, arrows | move; `l` or `enter` opens, `h` goes up a folder |
| `5 j`, `3 k`, `12 G` | a number first goes that far: five down, three up, to the twelfth item |
| `/`, `f`, `z` | search this folder; find a file under it (fuzzy); jump to a folder you have visited |
| `space`, `y`, `x`, `p` | mark, copy, cut, paste |
| `d`, `u`, `U` | trash; undo the last file operation, and do it again |
| `r`, `a`, `A` | rename, new folder, new file |
| `t`, `w`, `tab` | new tab, split the view, switch pane |
| `T`, `q` | choose a theme; quit |

<details>
<summary><b>All of the vim preset</b></summary>
<br>

| Keys | Does |
| --- | --- |
| `h j k l`, arrows | move; `l` or `enter` opens, `h` goes up a folder |
| `g g`, `G`, `ctrl+d`, `ctrl+u` | first, last, a page down, a page up |
| `5 j`, `3 k`, `12 G` | a number first goes that far: five down, three up, to the twelfth item |
| `, #` | number the entries: how far each is from the cursor, its place from the top, or not at all |
| `H`, `L` | back, forward (the thumb buttons of a mouse do the same) |
| `/`, `n`, `N` | search this folder |
| `, f` | show only the names that fit what you type (`*.jpg` works too); `esc` shows everything |
| `f`, `g /` | find a file under this folder (fuzzy); search inside the files under it |
| `z` | jump to a folder you have visited |
| `g R` | go to a file opened lately, here or in another program |
| `g L` | the files opened lately as a list: open, copy from, leave out |
| `g l` or `ctrl+l` | go to a path you type (`tab` completes) |
| `g h`, `g p`, `g d`, `g c` | home, a place or bookmark, a drive or server, connect to a server |
| `b` | bookmark this folder, or remove its bookmark |
| `m` + a letter, `'` + a letter | give this folder a letter; go to the folder with that letter |
| `g e` | unmount or eject the drive this folder is on, or disconnect its server |
| `g s`, `c p`, `c n` | open a terminal here; copy the path, or the name, of what is marked or under the cursor |
| `O`, `g o` | open with another application; open this folder with one (an IDE, say) |
| `space`, `ctrl+a`, `v`, `*` | mark, mark all, turn the marks about, mark by a pattern (`*.jpg`) |
| `y`, `x`, `p`, `P` | copy, cut, paste, paste as links |
| `d`, `D` | trash, delete for good |
| `g b`, `R`, `g X` | go to the trash; put back what is under the cursor or marked there; empty it |
| `g m` | the menu for what is under the cursor (a right click brings up the same) |
| `g i` | properties: size, dates, owner, and who may read, write and run it |
| `g #` | SHA-256: check a download against the checksum its page gives, or have it worked out |
| `u`, `U` | undo the last file operation, and do it again |
| `r`, `a`, `A` | rename (several marked: bulk rename), new folder, new file. Both take a path: `notes/todo.txt` makes the folder too, and a name ending in `/` is a folder |
| `e`, `alt+e`, `E` | extract here, extract to…, compress |
| `t`, `ctrl+w`, `]` or `g t`, `[` or `g T` | new tab, close tab, next, previous |
| `w`, `tab`, `g =` | split the view, switch pane; mark what the two panes do not have alike |
| `.`, `, p` | show hidden files; show or hide the preview pane |
| `, g`, `+`, `-` | show this folder as a grid of icons, or as a list again; bigger and smaller icons |
| `ctrl+r`, `ctrl+c`, `ctrl+z` | refresh (both panes of a split); stop the file operation that is running; pause it, or let it go on |
| `, o` | show or hide the list of running operations |
| `g r`, `g f` | read all that the last operation failed on or left out; go on with a copy or a move that could not finish |
| `, n` `, s` `, m` `, r` | sort this folder by name, size, date; reverse. It is remembered |
| `T` | choose a theme |
| `q` | quit |

</details>

`[keymap] preset = "conventional"` swaps these for arrows, `ctrl+c/x/v`, `delete`, `f2`, `f5`.
Every action and how to rebind it is in [Keys](wiki/Keys.md).

### How it behaves

**Running programs.** Opening a program (a binary, an AppImage, a runnable script, a
`.desktop` launcher) asks before running it, in a dialog over the window: `enter` or `y` runs
it, `t` runs it in a terminal that waits to be read, `n` or `esc` leaves it, and the buttons
do the same. A downloaded AppImage that is not yet marked as runnable is marked when you say
yes. `[general] programs = "run"` skips the question.

**The clipboard.** What is copied or cut also goes on the desktop's clipboard, so it can be
pasted in another file manager, and files copied there are pasted here with `p`.
`[general] clipboard = false` keeps copy and paste inside DHD. `P` pastes links to the files in
place of the files themselves, and a copy keeps the date its source was last changed.

**A name that is taken.** Pasting where a name is taken asks what to do: keep both (`enter`),
replace (`r`), skip (`s`) or cancel (`n`). What is replaced goes to the trash, and a folder
pasted onto a folder is merged into it.

**The trash** is a place in the sidebar. It lists what is in every drive's trash under the
names the things had, and says where the one under the cursor was. There `R` puts things back
and `d` deletes them for good, after asking.

**The mouse.** A right click on a file, on the empty part of a list, or on a folder, drive or
server in the sidebar brings up a menu of what can be done there, each item with its key. A
click with `ctrl` held marks or unmarks the row, and one with `shift` marks everything from
the cursor to it.

**Properties.** `g i` shows the properties of what is under the cursor or marked: what it is,
where, how much a folder holds, its dates and owner, and nine switches for who may read, write
and run it. `h j k l` move over the switches and `space` changes one, at once.

**Drag and drop.** Files can be dragged out of the window, into a browser's upload box or
another file manager, and files dropped on the window are copied into the list they are
dropped on, or into the folder whose row they are dropped on. Dragging one of several marked
files takes them all. Files can also be dragged within the window, onto a folder in the list,
a place or bookmark in the sidebar or, with the view split, the other pane: where they would
land is lit, and a small menu where they are dropped asks whether to move or copy.
`[general] drag_and_drop = false` turns it off.

## Configure

`~/.config/dhd/config.toml`; every key is optional and edits apply while DHD runs.

- [`config.example.toml`](config.example.toml) lists every key with its default: sorting, the
  panes and their order and widths, the layout (single, dual, Miller), the window frame, the
  sidebar's places, the keymap.
- `dhd --check` prints everything wrong with the config, its keys, the theme and the plugins.

## Themes

### The theme editor

`dhd-theme` (or `dhd --theme-editor`) opens the theme editor: the colours with an opacity
for each, the font and sizes, and where the key hints and the command palette come up, on
one side; a sample window wearing them on the other. Click anything in the sample to
change the colour it is painted with, and see how well each pair of colours reads as you
go. Any change can be taken back (`ctrl+z`). Or write one by hand.

<p align="center">
  <img src="assets/screenshots/editor.png" alt="The theme editor: on the left the theme's name with buttons to save and undo, three pages of controls, and the list of colours with the accent colour open, showing a hex box, a square of every shade of its hue to pick in, and labelled sliders for hue, saturation, lightness and opacity; on the right a sample DHD window in those colours, with two files marked and a search lit">
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/editor-see-through.gif" alt="Moving: the background's opacity slider is drawn down and a sunset wallpaper shows through the sample's file list; then the surface's, and it shows through the bars as well; then a right-click menu comes up, solid over both">
      <p><b>See-through</b>: every colour has an opacity of its own, and menus stay solid. The sample sits on a pretend wallpaper.</p>
    </td>
    <td width="50%">
      <img src="assets/screenshots/editor-places.gif" alt="Moving: in the editor's little window of nine places the key hints are sent along the foot of the sample window and round its top, and then the command palette down its middle">
      <p><b>Where things come up</b>: click one of nine places for the key hints, the progress list and the command palette.</p>
    </td>
  </tr>
</table>

### By hand

A theme is a CSS file of custom properties:

```css
:root {
  --background: #2e3440;
  --text: #d8dee9;
  --accent: #88c0d0;
}
```

Those three are enough: colours left out are worked out from the three that are there.
Colours may be `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` or `hsl()`.

<details>
<summary><b>Everything a theme can set</b></summary>
<br>

| Property | What it colours |
| --- | --- |
| `--background` | the file list |
| `--surface` | header, sidebar, preview pane, status bar |
| `--text` | names and other main text |
| `--muted` | sizes, dates, hints, icons |
| `--accent` | folder icons, the active place |
| `--selection` | the row under the cursor |
| `--marked` | marked entries |
| `--search` | behind the part of a name that matches a search |
| `--border` | the lines between panes |
| `--danger` | errors and destructive prompts |
| `--popup` | what floats over the window: menus, dialogs, the command palette, key hints |
| `--font`, `--font-size`, `--row-height` | the font and the density of the list |
| `--radius` | how round highlights and buttons are; `0` is square |
| `--syntax` | the colours for code in the preview, by name |
| `--hints-position`, `--jobs-position`, `--picker-position` | where the key hints, the running operations and the command palette come up: `top-left`, `bottom`, `center` and so on |
| `--blur` | `off` to leave the desktop sharp behind a see-through window |

</details>

`var(--name)` works, so a file can define its own palette and refer to it, and so does
`@import`. GTK's `@define-color` lines under libadwaita's names are read too, so a colour file
made for GTK 4 is a DHD theme as it stands.

**Icons** are DHD's own drawings, tinted by the theme. `icons = "desktop"` under `[theme]` in
the config uses your desktop's icon theme for files, folders and places instead, and
`icons = "Papirus"` any installed theme by name. A theme can name the icons that go with it,
`--icons: Papirus;`, which the config's word overrides.

**See-through windows.** A colour that is not solid lets what is under it show:
`--background: #1a1b26cc` clears the file list to the desktop, `--surface` the header,
sidebar, preview and status bar, each for itself. The desktop blurs what shows where it can
(KWin, niri 26.04 and later). Menus and dialogs stay solid unless `--popup` says otherwise.
[Themes](wiki/Themes.md#see-through-windows) has the detail.

### Where themes go, and picking one

- Save yours as `~/.config/dhd/themes/<name>.css`. Start from a built-in one:
  `dhd --print-theme nord > ~/.config/dhd/themes/mine.css`. `dhd --themes` lists them all.
- Press `T` to try themes on and keep one, or write `name = "<name>"` under `[theme]` in the
  config. Theme files are reread as you save them.
- `name = "auto"`, the default, follows the desktop: `~/.config/dhd/theme.css` if there is one,
  else the GTK 4 colours in `~/.config/gtk-4.0/gtk.css`, else the built-in `dhd-dark`.
- Anything written under `[theme]` in the config (a colour, the font, a size, where the key
  hints come up) wins over the theme, so you can pin your font across all of them.

Built in: `dhd-dark`, `dhd-light`, `catppuccin-mocha`, `catppuccin-latte`, `gruvbox-dark`,
`gruvbox-light`, `nord`, `tokyo-night`, `dracula`, `rose-pine`, `solarized-dark`,
`solarized-light`, `everforest`. [`docs/themes.png`](docs/themes.png) shows them side by side.

### Rules for parts of the window

The properties above set colours for the whole window. For more, a theme can restyle one part
at a time with ordinary CSS rules:

```css
.sidebar { background: #1b2530; }
.files .row:selected { background: transparent; border: 2px solid var(--accent); }
.files .row:folder .name { font-weight: bold; }
.files .row .date { font-style: italic; font-size: 11px; }
.status { background: var(--accent); color: var(--background); }
```

**`dhd --print-theme base`** prints the rules every theme starts from. It is the list of every
part and state there is, and the place to copy a rule from; a rule of yours always wins over
one of those for the same part. The [Theme reference](wiki/Theme-reference.md) describes each.

<details>
<summary><b>What a rule may say</b></summary>
<br>

- A selector is one or more of DHD's parts from the outside in, each with the states it must be
  in: `.files .row:selected .size`. Several may share a rule, separated by commas.
- A rule may set `background`, `color`, `border` (`2px solid <colour>`), `border-color`,
  `border-width`, `border-radius`, `font-size`, `font-weight` (`normal`, `bold`) and
  `font-style` (`normal`, `italic`). `color` and the font properties pass down to the parts
  inside, as in CSS.
- Colours are as above, and also the common names (`red`, `white`, …), `transparent`, and
  `color-mix(in srgb, <colour> <percent>, <colour>)`. `var()` reaches the theme's eleven colours
  as they ended up (`var(--accent)`), `--radius`, `--font-size`, `--row-height`, and any
  property of your own.
- A selector, state or property DHD does not have is said in the status bar, with the file and
  line; the rest of the theme still applies. Spare custom properties are never complained of.
- Sizes and spacing are not a theme's to set: this is DHD's parts restyled, not a layout
  engine. Where three floating panels come up is the one thing of that kind there is, with
  the `--…-position` properties above. Text fields (the prompt, the picker's search) keep the look the colours give them.

</details>

### Matugen

Out of the box DHD follows the colours Matugen's GTK template writes. For exact control, use the
template in [`dist/matugen/dhd.css`](dist/matugen/dhd.css), which writes
`~/.config/dhd/theme.css`; the steps are at the top of that file.

## Plugins

Lua files in `~/.config/dhd/plugins/`. They add commands (bound to keys by name, listed in the
palette, and with `menu = true` offered in the right-click menu) and previewers. A command can
ask for a line of text or for a choice from a list, and simply wait for the answer:

```lua
local name = dhd.prompt("Name:", "untitled")   -- nil if escape was pressed
local kind = dhd.pick("Kind:", { "note", "script" })
```

A plugin can also:

- be told when the folder in front changes or is read again, when the cursor moves, a file is
  opened or an operation ends;
- put text in the status bar and letters beside entries (`dhd.tag`), and mark files;
- add folders to the sidebar, among your places or under a heading of its own
  (`dhd.place { group = "Work", … }`);
- leave a program running: a build, a sync, anything that takes a while. It is listed with the
  file operations that are running, it can be stopped, and what it prints can be read as it
  comes (`dhd.job`).

[`examples/plugins/`](examples/plugins/) has six to copy:

| Plugin | What it does |
| --- | --- |
| `example.lua` | copies a name, previews a database, and names every function in a comment |
| `terminal.lua` | a terminal here, as a plugin (DHD has its own on `g s`) |
| `templates.lua` | a new file from `~/Templates`, on `g n` |
| `git-branch.lua` | the git branch in the status bar |
| `git-status.lua` | git's `M`, `A` and `?` beside the entries |
| `claude.lua` | press `g a`, ask [Claude Code](https://claude.com/claude-code) a question about the folder being shown, and read the answer as it is written |

> [!NOTE]
> `claude.lua` may read the folder and nothing more, and it is only there if you copy it in;
> [what it sends and what it may do](wiki/Plugin-examples.md#claudelua) is written down.

## Picking files for other programs

```sh
dhd --pick file|files|folder|folders|save [--title …] [--filter "Images:*.png,*.jpg"] [dir]
```

prints what was chosen, one path a line, and exits with 1 when nothing was. `dhd-portal` wraps
this as an xdg-desktop-portal file chooser; `dist/portal.sh enable` switches it on.

## Licence

Copyright (C) 2026 Michael Coombes

DHD is free software: you can redistribute it and/or modify it under the terms of the GNU
General Public License as published by the Free Software Foundation, either version 3 of the
License, or (at your option) any later version. It is distributed in the hope that it will be
useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
FITNESS FOR A PARTICULAR PURPOSE. The full text is in `LICENSE`.
