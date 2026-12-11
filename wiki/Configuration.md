# Configuration

Every key of `~/.config/dhd/config.toml`, with its type, its default and what it does. The keys
themselves are in [Keys](Keys.md) and themes in [Themes](Themes.md); this page covers the file.

## The file

DHD reads `~/.config/dhd/config.toml` (`$XDG_CONFIG_HOME/dhd/config.toml`), or the file named
with `dhd --config <file>`. The file is optional and so is every key in it: what is left out
has the default below. `config.example.toml` in the repository is a copy of all of them to
start from.

The folder the config file is in is also where your themes, plugins and replacement icons are
looked for, so `--config` moves those too.

```toml
[general]
show_hidden = true
terminal = "kitty"

[layout]
mode = "dual"

[keymap.bind]
"ctrl+q" = "quit"
```

### Edits apply while DHD runs

The file is checked for changes about once a second. Save it and the open window takes the
new settings, and says "Config reloaded" in the status bar. Two things wait for the next
start: `decorations` under `[window]`, and turning `drag_and_drop` off.

### When there is a mistake

- A mistake in the file (a typo in a key, a value of the wrong kind, a number out of range)
  is shown in the status bar with the file's name. **The whole file is refused**, not just the
  wrong line: a DHD that is running keeps the last good config, and one that is starting uses
  the defaults.
- A key DHD does not know is a mistake too. That catches typos, and it also means a key that
  belongs to a newer DHD stops an older one reading the file.
- A binding under `[keymap.bind]` that cannot be read, or that names an action there is not,
  is different: it is reported in the status bar and left out, and the rest of the file
  applies. Only the first such problem is shown.
- A theme, an icon theme or a plugin with a problem is reported the same way and never stops
  the config being read. See [Troubleshooting](Troubleshooting.md).

## `[general]`

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `show_hidden` | true/false | `false` | Show dotfiles when DHD starts. The key for it changes it while running. |
| `dirs_first` | true/false | `true` | List folders before files. |
| `sort` | `"name"`, `"size"`, `"modified"` | `"name"` | The order folders are listed in. |
| `sort_reverse` | true/false | `false` | Turn that order round. |
| `sort_scope` | `"folder"`, `"everywhere"` | `"folder"` | What sorting from the keys or a column title applies to. `"folder"` sorts the folder you are in and remembers it for that folder; `"everywhere"` sorts every folder until DHD closes. |
| `archive_format` | text | `"zip"` | What "compress" makes unless you type another ending. One of `zip`, `7z`, `tar`, `tar.gz`, `tgz`, `tar.bz2`, `tar.xz`, `tar.zst`. |
| `key_hints` | true/false | `true` | After the first key of a longer binding (`g`, say), show what can follow in a corner of the window. `hints_position` under [`[theme]`](#theme) says which. |
| `key_hint_delay` | whole number, milliseconds | `350` | How long to wait before showing them, so keys typed from memory bring nothing up. `0` shows them at once. |
| `restore_tabs` | true/false | `false` | Started without a folder (from a launcher, say), open the tabs and splits the last run closed with. `dhd some/folder` always opens just that. |
| `all_destinations` | true/false | `false` | `false`: "go to a drive or server" lists drives and servers, and "go to a place" your places and bookmarks. `true`: one list of all of them on the drives key. |
| `terminal` | text | `""` | What "open a terminal here" starts, with any arguments it needs: `"kitty"`, `"konsole --new-tab"`. Empty looks for one: `$TERMINAL`, then `xdg-terminal-exec`, `kitty`, `foot`, `ghostty`, `alacritty`, `wezterm`, `konsole`, `gnome-terminal`. |
| `programs` | `"ask"`, `"run"`, `"open"` | `"ask"` | What opening a program does (a compiled one, an AppImage, a script marked as runnable, a `.desktop` launcher). `"ask"` asks first; `"run"` runs it, though one not yet marked as runnable is still asked about; `"open"` hands it to the desktop like any other file. |
| `drag_and_drop` | true/false | `true` | Files can be dragged out of the window and dropped into it. Turning it off takes hold at the next start. |
| `clipboard` | true/false | `true` | Files copied and cut go on the desktop's clipboard as well, and files copied in another file manager are pasted. `false` keeps copy and paste inside DHD. See [Files and folders](Files-and-folders.md#other-file-managers). |
| `notify` | true/false | `true` | Ask the desktop to show a notification when a copy, a move or any other operation finishes while DHD's window is not the one in front. See [Files and folders](Files-and-folders.md#when-it-ends). |
| `notify_after` | whole number, seconds | `5` | An operation must have run at least this long to send one. `0` sends one for every operation that ends out of sight. |
| `progress_panel` | true/false | `true` | List what is running in a panel in the corner of the window (`jobs_position` under [`[theme]`](#theme) says which), each operation with a bar, its speed and the time left. `false` shows it only when its key (`toggle_progress`) asks. See [Files and folders](Files-and-folders.md#the-panel). |
| `desktop_progress` | true/false | `true` | While DHD's window is not the one in front, have the desktop show what is running as well: Plasma's job popup, or a notification with a bar elsewhere. Needs `dhd-portal` beside `dhd`. See [Files and folders](Files-and-folders.md#when-dhd-is-out-of-sight). |
| `progress_after` | whole number, seconds | `2` | An operation must have run at least this long to be shown in the panel or by the desktop. `0` shows every one from its start. |
| `thumbnails` | true/false | `true` | The grid shows pictures of what files hold, kept in `~/.cache/thumbnails`, which other file managers and viewers share. `false` shows icons only. See [Getting around](Getting-around.md#the-grid). |
| `offer_admin` | true/false | `true` | When something is refused for want of permission, DHD asks whether to do it as administrator. `false` only reports the refusal. See [Files and folders](Files-and-folders.md#as-administrator). |
| `folder_sizes` | true/false | `true` | The size column says what each folder holds, added up in the background. `false` shows a dash for folders. See [Getting around](Getting-around.md#folder-sizes). |
| `archives` | `"browse"`, `"open"` | `"browse"` | What opening an archive does. `"browse"` goes inside it as into a folder, to look round and copy things out; `"open"` starts the desktop's application for archives. See [Files and folders](Files-and-folders.md#looking-inside-an-archive). |

With `sort_scope = "everywhere"`, an order chosen while running holds until `sort`, `sort_reverse` or `sort_scope` is changed in the file.

## `[theme]`

`name` picks the theme. Everything else under `[theme]` is an override: **a key written here
wins over whatever the theme says**, and a key left out is the theme's to set. So the usual
`[theme]` is one line, or one line and a font. [Themes](Themes.md) explains themes themselves.

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `name` | text | `"auto"` | The theme: `"auto"` to follow the desktop, the name of a file in the `themes` folder beside the config (without `.css`), or a built-in theme. `dhd --themes` lists them. A theme picked in the theme picker is remembered until a `name` is written here. |
| `font` | text | `""` | Font family. Empty uses the default font. |
| `font_size` | number, 6 to 72 | `14` | Size of text. |
| `row_height` | number, 12 to 200 | `28` | Height of a row in the file list and the sidebar: the density. |
| `radius` | number, 0 to 24 | `7` | How round highlights and buttons are. `0` is square. |
| `icons` | text | `"dhd"` | Where icons of files, folders and places come from: `"dhd"` for DHD's own drawings, tinted by the theme; `"desktop"` for your desktop's icon theme; or an installed theme by the name of its folder, such as `"breeze"` or `"Papirus"`. See [Icons](Icons.md). |
| `hints_position` | a place | `"bottom-right"` | Where the key hints come up. One of `"top-left"`, `"top"`, `"top-right"`, `"left"`, `"center"`, `"right"`, `"bottom-left"`, `"bottom"`, `"bottom-right"`. A theme may say for itself (`--hints-position`), which this overrides. |
| `jobs_position` | a place | `"bottom-right"` | Where the list of running operations comes up. In the same place as the key hints, it steps aside while they are up. |
| `picker_position` | a place | `"top"` | Where the command palette, the finders and the theme picker come up. See [Where things come up](Themes.md#where-things-come-up). |
| `blur` | true/false | `true` | Where a theme lets the desktop show through the window, ask the desktop to blur it. `false` leaves it sharp. A theme may say for itself (`--blur`), which this overrides. See [See-through windows](Themes.md#see-through-windows). |
| `syntax` | text | `"auto"` | Colours for code in the preview pane. `"auto"` picks a dark or a light set to suit the surface colour; or name one, such as `"Nord"` or `"Dracula"`. A wrong name lists them all in the status bar. |

The eleven colours, each `#rgb`, `#rrggbb` or `#rrggbbaa`. The last pair of `#rrggbbaa` is
how solid the colour is, and a background or surface that is not solid lets the desktop show
through: see [See-through windows](Themes.md#see-through-windows). The defaults shown are the
built-in dark theme's:

| Key | Default | What it colours |
| --- | --- | --- |
| `background` | `"#14181d"` | the file list |
| `surface` | `"#1a2027"` | header, sidebar, preview pane and status bar |
| `text` | `"#d7dde5"` | names and other main text |
| `muted` | `"#7d8896"` | sizes, dates, hints, icons |
| `accent` | `"#4fb3d9"` | folder icons and the active place |
| `selection` | `"#24384a"` | the row under the cursor |
| `marked` | `"#e0af68"` | marked entries |
| `search` | `"#5c4a1f"` | behind the part of a name that matches the search |
| `border` | `"#2a323c"` | the lines between panes |
| `danger` | `"#e06c75"` | errors and destructive prompts |
| `popup` | `"#1a2027"` | what floats over the window: menus, dialogs, the command palette, key hints, running operations |

A theme may also name its own icons and code colours; `icons` and `syntax` written here win
over those too.

## `[window]`

`buttons` and `corner_radius` take effect when the file is saved. `decorations` is asked of
the desktop when the window opens, so the desktop's title bar comes or goes at the next start.

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `decorations` | true/false | `false` | `false`: no title bar; DHD's header is dragged to move the window and its edges to resize it. `true` brings the desktop's title bar back. |
| `buttons` | `"auto"`, `"none"`, `"close"`, `"all"` | `"auto"` | The window buttons in DHD's header. `"auto"` shows none where windows are tiled (niri, sway, Hyprland, river, i3), close alone on GNOME, and all three elsewhere. With `decorations = true`, `"auto"` shows none, since the title bar has them. |
| `corner_radius` | number, 0 to 32 | `10` | Rounded corners for the window, where the desktop leaves the window's shape to the window. `0` is square. Tiling desktops round windows themselves, and a maximised window is square. |

## `[layout]`

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `panes` | list | `["sidebar", "files", "preview"]` | The panes from left to right. Leave one out to hide it, reorder to move it. `"files"` is required, and none may be listed twice. The preview can also be hidden and shown while DHD runs, with `, p` (`f11`); this list is what each run starts with. |
| `mode` | `"single"`, `"dual"`, `"miller"` | `"single"` | How the files pane is arranged. `"single"`: one file list. `"dual"`: two independent lists side by side, and new tabs start split. `"miller"`: the parent folder in a column beside the list. |
| `sidebar_width` | number, 60 to 2000 | `180` | Width of the sidebar. |
| `preview_width` | number, 60 to 2000 | `300` | Width of the preview pane. |
| `parent_width` | number, 60 to 2000 | `200` | Width of the parent column in `"miller"` mode. |
| `view` | `"list"`, `"grid"` | `"list"` | How a folder is shown until you switch it: a line for each thing, or a grid of icons. A folder switched with `, g` (`ctrl+shift+g`) stays switched. See [Getting around](Getting-around.md#the-grid). |
| `numbers` | `"off"`, `"relative"`, `"absolute"` | `"off"` | Numbers beside the entries of a list, to go by when [a number is typed before a key](Keys.md#a-number-first). `"relative"`: how far each entry is from the cursor, with the entry under the cursor showing its place in the list. `"absolute"`: each entry's place, counted from the top. `, #` (`ctrl+alt+l`) steps through the three for the run. A grid has none. |
| `grid_icon_size` | number, 32 to 512 | `96` | How many pixels across the icons of the grid start out. `+` and `-` (`ctrl+=`, `ctrl+-`) change it, and the size they leave is remembered between runs. Changing this number starts again from it. |

Changing `mode` to or from `"dual"` splits or unsplits the tabs that are open. A single view
can also be split at any time with the split key, whatever `mode` says.

```toml
[layout]
panes = ["files", "preview"]    # no sidebar
mode = "miller"
preview_width = 420
```

## `[sidebar]`

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `places` | list of tables | not set | The places at the top of the sidebar, in order. Not set, they are Home, the desktop's usual folders that exist (Desktop, Documents, Downloads, Music, Pictures, Videos), the root, the files opened lately ("Recent") and the trash. |

Each place has a `path`, and may have a `name`. `~` stands for the home folder. A place without
a name is listed under its folder's.

```toml
[sidebar]
places = [
  { name = "Home", path = "~" },
  { path = "~/Projects" },
  { name = "Football", path = "~/Dev/NUFC" },
]
```

A list written here is taken as written: the trash and Recent are not added to it (`g b`
and `g L` still go to them). Bookmarked folders are
listed under the places either way, and so are places that plugins add.

## `[keymap]`

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `preset` | `"vim"`, `"conventional"` | `"vim"` | The set of keys to start from: modal and `hjkl`, or arrows, `ctrl+c`/`ctrl+v` and `f2`. |

## `[keymap.bind]`

Your own bindings on top of the preset. Each line is a key sequence and the action it runs.

```toml
[keymap.bind]
"g d" = "go_home"       # a sequence: g, then d
"ctrl+q" = "quit"
"q" = "none"            # take a preset binding away
"c s" = "copy-stem"     # a plugin's command, by its name
```

- A key is a character (`j`, `G`, `.`) or a name: `enter`, `esc`, `backspace`, `delete`,
  `tab`, `space`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown`, `f1` to
  `f24`. Put `ctrl+`, `alt+` or `shift+` in front. The keys of a sequence are separated by
  spaces.
- The action is one of the action names, a plugin command's name, or `"none"` to remove what
  the preset binds there.

[Keys](Keys.md) lists every action name with what it does and its keys in both presets, and the
command palette lists them in the running program.

## A complete example

```toml
[general]
show_hidden = false
sort = "modified"
sort_reverse = true
archive_format = "tar.zst"
terminal = "foot"
programs = "ask"

[theme]
name = "nord"
font = "Inter"
font_size = 13

[window]
buttons = "close"
corner_radius = 0

[layout]
panes = ["sidebar", "files", "preview"]
mode = "single"
sidebar_width = 200

[sidebar]
places = [
  { path = "~" },
  { path = "~/Projects" },
  { name = "Scratch", path = "/tmp" },
]

[keymap]
preset = "vim"

[keymap.bind]
"ctrl+q" = "quit"
```
