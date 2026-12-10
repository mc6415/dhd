# Troubleshooting

Things that go wrong, what causes them and what to do. At the foot is what to send when you
report a problem.

DHD tells you most things in the **status bar**, at the bottom of the window. Errors there are
in the theme's danger colour. If something did not happen, read that line first.

## The window

### The window closes when I drag a file

Drag and drop is the one part of DHD that talks to the compositor by hand over the window's own
connection, and a mistake there is a protocol error: the compositor closes the window. Turn it off and carry on:

```toml
[general]
drag_and_drop = false
```

It takes hold the next time DHD starts. Then please report it: which desktop, and whether you
were dragging out of DHD, into it, onto a folder in a list, or from one pane to the other.

### The corners or the shadow look wrong

Without a title bar DHD rounds its own corners, which needs a see-through window. If your
desktop draws that badly, make the window square:

```toml
[window]
corner_radius = 0
```

or give the window back the desktop's own title bar with `decorations = true`. Both are read
when the window opens, so restart DHD. On tiling desktops (niri, sway, Hyprland, river, i3)
DHD never rounds the window: the compositor does.

### There are no window buttons, or the wrong ones

`buttons = "auto"` under `[window]` shows none where windows are tiled, close alone on GNOME and
all three elsewhere. DHD goes by `XDG_CURRENT_DESKTOP`. Say what you want instead: `"none"`,
`"close"` or `"all"`.

### The window is blank, slow or garbled

DHD draws on the graphics card when it can. To rule the graphics driver out, start it drawing
on the processor:

```sh
ICED_BACKEND=tiny-skia dhd
```

`ICED_BACKEND` belongs to iced, the toolkit DHD is built on, not to DHD.

### Nothing happens when DHD is started

DHD is Wayland only. Under X11 it will not open a window. Start it from a terminal to see why.

## Keys

### Keys do nothing

Something is waiting for an answer and has the keyboard:

- a question in the status bar (a name to type, or y/n);
- a dialog over the dimmed window (running a program, a paste where names are taken, doing
  something as administrator);
- a menu, or the list of a picker.

`esc` puts any of them away. In these dialogs a key that is being held down is ignored on
purpose, so a held `enter` cannot answer a question it has just raised: let go and press again.

If it is one key that does nothing, look it up in the command palette (`:` in the vim keys),
which lists every action with the keys it is on now. A key that is the start of a longer binding waits for
the rest; with `key_hints` on, a panel shows what can follow.

### My binding in the config is ignored

The status bar says why when you save the file: "keymap: unknown action …" for a name that is
not an action or a plugin command, or what is wrong with the key. Only the first problem is
shown, so fix it and save again, or see them all with `dhd --check`. See [Configuration](Configuration.md) and [Keys](Keys.md).

A plugin's own key gives way to yours and to the preset's: if the key is taken, or is the start
or the continuation of one that is, the plugin's command gets no key. Bind it by name under
`[keymap.bind]`.

## The config

### Seeing everything that is wrong at once

The status bar has room for one problem. In a terminal,

```sh
dhd --check
```

reads the config, its key bindings, the theme and the plugins as the window would, prints
every problem it finds, and opens no window:

```
config   /home/you/.config/dhd/config.toml
plugins  2 commands, 1 previewer, 0 places
theme    mine (themes/mine.css)

- keymap: unknown action "no_such_action" for "q"
- mine.css:2: .nope: there is no part called .nope. There are: …

2 things to mend.
```

It ends with 1 when something is wrong and 0 when nothing is, so a script can ask. It goes
with `--config` to check a file that is not yet in use. A config file that cannot be read at
all is one problem: what is inside it is not looked at until it can.

### I changed the config and nothing happened

- A mistake anywhere in the file means **none of it** is taken: DHD keeps the last good config
  and puts the error in the status bar, with the file's name. A key DHD does not know counts as
  a mistake.
- `[window]` and turning `drag_and_drop` off wait for the next start.
- Check DHD is reading the file you are editing: `~/.config/dhd/config.toml`, unless it was
  started with `--config`.

### A theme has a mistake

A selector, a state or a property DHD does not have is named in the status bar with the file
and the line. The rest of the theme still applies, so the window may look nearly right. Theme
files are reread as you save them. `dhd --print-theme base` prints every part and state there
is. See [Themes](Themes.md) and [Theme reference](Theme-reference.md).

A theme name that does not exist is reported with the names that do; `dhd --themes` lists them.
`dhd --check` prints every mistake in the theme, not only the first.

### A colour or font from my theme is not applied

Anything written under `[theme]` in the config wins over the theme. Look for a colour, `font`,
`font_size`, `row_height`, `radius`, `blur` or a `…_position` pinned there. The [theme
editor](Themes.md#the-theme-editor) lists what your config pins.

### A see-through theme is solid

A window is see-through or solid from the moment it opens, and cannot change after.

- **Picked in a window that opened solid**, a see-through theme is drawn solid there and the
  status bar says so. Open a new window, or restart DHD.
- **The config may pin the colour solid.** A `background` or `surface` written under
  `[theme]` wins over the theme's.
- **Each area has its own colour.** Lowering the background's opacity clears the file list
  only; the header, sidebar, preview and status bar are the surface. See [See-through
  windows](Themes.md#see-through-windows).
- With the desktop's own title bar (`decorations = true`), the title bar is the desktop's
  and stays as it draws it.

### Nothing is blurred behind a see-through window

The blur is the desktop's, done for windows that ask. DHD asks unless `blur = false` is
under `[theme]` or the theme says `--blur: off`.

- **KDE Plasma:** the Blur effect must be on, under System Settings, Desktop Effects. Its
  strength is set there too.
- **niri:** 26.04 or later. How strong it is belongs to the `blur { }` section of niri's
  config.
- **Elsewhere** the desktop has to offer `ext-background-effect-v1`. Where it does not,
  nothing is blurred and nothing is said. `wayland-info | grep background_effect` shows
  whether yours does.

In the [theme editor](Themes.md#the-theme-editor) the sample's wallpaper is a drawing, made
soft or sharp to match: it is not your desktop's blur.

### A block of colour shows behind a see-through window on niri

niri draws the focus ring or border as a block behind the whole window unless told
otherwise, and a see-through window shows it. `prefer-no-csd` in niri's config, or a window
rule with `draw-border-with-background false`, draws it around the window only.

### A menu or a dialog is hard to read over the files

What floats over the window has a colour of its own, `--popup` (`popup` under `[theme]`,
"Popups" in the theme editor). Out of the box it is the surface made solid. If your theme
or config gives it a thin colour, the files show through it, and the desktop's blur does not
reach it: make it more solid.

### The key hints or the command palette are in the way

They can be moved, and so can the list of running operations: `hints_position`,
`picker_position` and `jobs_position` under `[theme]`, or in the theme editor. See [Where
things come up](Themes.md#where-things-come-up).

### The theme I picked is not the one I get

A theme picked in the theme picker is remembered until `name` is written under `[theme]`. Once
the config names a theme, the config's is used.

### `auto` does not follow my wallpaper

`name = "auto"` looks, in order, for `~/.config/dhd/theme.css`, then the GTK 4 colours in
`~/.config/gtk-4.0/gtk.css`, then falls back to the built-in dark theme. If neither file is
being written, nothing changes when the wallpaper does. `dist/matugen/dhd.css` is a Matugen
template that writes the first; the steps are at the top of that file.

### Icons look wrong

- `icons = "desktop"` with no icon theme to be found, or `icons = "<name>"` with no such theme
  installed, says so in the status bar and uses DHD's own drawings. The name is the theme's
  folder name, such as `Papirus` or `breeze`.
- When the setting takes, the status bar says which theme it turned out to be: "Icons from the
  … theme".
- Replacements for DHD's own icons go in `~/.config/dhd/icons/<name>.svg`, where the name is
  one of: `folder`, `file`, `image`, `audio`, `video`, `archive`, `code`, `text`, `check`,
  `home`, `desktop`, `documents`, `downloads`, `music`, `pictures`, `videos`, `drive`,
  `phone`, `network`, `trash`, `recent`, `eject`, `back`, `forward`, `up`, `minimize`, `maximize`, `close`. They
  are read once, so restart DHD after adding or changing one. See [Icons](Icons.md).

### A plugin has an error

A plugin that fails to load is named in the status bar: `plugin <name>: <what went wrong>`.
Only the first problem is shown; `dhd --check` shows them all. Fix the file and save: plugins are reloaded when any file in
the plugins folder changes, and the status bar says "Plugins reloaded" when all is well.

A plugin is stopped if it takes too long: 2 seconds to load, 10 for a command, 2 for an event's
handlers, 3 for a preview. See [Plugins](Plugins.md).

## Opening and running

### A program will not run, or KDE says "launching executables is not allowed in this context"

That message is KDE's opener refusing to start a program it was handed as if it were a
document. DHD avoids it by running programs itself: opening a compiled program, an AppImage, a
runnable script or a `.desktop` launcher asks first, in a dialog, and then starts it.

If you see KDE's message from DHD, `programs = "open"` is set under `[general]`, which hands
programs to the desktop like any other file. Set it to `"ask"` or `"run"`.

Other reasons a program does not start:

- **A script opens in an editor.** A script counts as a program only if it begins with `#!`
  *and* is marked as runnable. Mark it (`chmod +x`), or open it and run it yourself.
- **"Could not mark … as a program."** A fresh download is not yet marked as runnable; DHD marks
  it when you say yes. That fails on a read-only drive or one that does not keep permissions.
  Copy the file to your home folder first.
- **"Could not start …"** with the system's reason after it: a missing interpreter, or a drive
  mounted so that nothing on it may be run.
- **It starts and nothing shows.** Answer the question with `t` to run it in a terminal, which
  stays up until you press enter so the output can be read.

### The wrong terminal opens, or none

"Open a terminal here" and "run in a terminal" try, in order: `$TERMINAL`,
`xdg-terminal-exec`, `kitty`, `foot`, `ghostty`, `alacritty`, `wezterm`, `konsole`,
`gnome-terminal`. The first that starts is used. To choose:

```toml
[general]
terminal = "konsole"
```

With that set, only that one is tried. "No terminal was found; name one as terminal under
[general]" means none of the list is installed.

### A file opens in the wrong application

Opening a file hands it to the desktop (`xdg-open`), so the desktop's default is used. "Open
with" lists the others and leads with the default; changing the default is done in your
desktop's settings, not in DHD.

### Files copied in another file manager do not paste, or DHD's do not paste there

Copying and cutting in DHD puts the files on the desktop's clipboard, and a paste in DHD takes
files that another file manager put there. DHD reaches the clipboard the way clipboard managers
do, over the `ext-data-control` protocol or wlroots' older one. This has not yet been tried on
a real desktop.

- If your compositor has neither protocol, nothing is said: copy and paste simply stay inside
  DHD, as they would with `[general] clipboard = false`. Check that setting first.
- A paste means what was copied **last**. If DHD pastes something other than what you copied in
  it, something was copied in another program since. Copy again in DHD.
- If the clipboard holds text and not files, DHD pastes what was last copied in DHD.
- To hand files across without the clipboard, drag them.

When you report it, say which desktop, which other file manager, and which way round it failed.

## "Show in folder" and file dialogs

### "Show in folder" still opens the old file manager

Only one program at a time can answer "Show in folder", and one that is already running keeps
answering.

1. `dist/default-file-manager.sh status` should say `"Show in folder" opens DHD`. If not, run
   `dist/default-file-manager.sh enable`.
2. Close every window of the other file manager. `enable` names the one that is holding on.
   You can look yourself:

   ```sh
   busctl --user list | grep FileManager1
   ```

3. If it still goes to the old one, log out and in. The session bus reads who answers to which
   name when it starts. The script asks it to look again, and says so when it could not.

### Folders still open in another file manager

```sh
xdg-mime query default inode/directory     # should print dhd.desktop
```

If it does not, run `dist/default-file-manager.sh enable`.

### A program still shows its old Open/Save dialog

- `dist/portal.sh status` should say the dialogs go to DHD for your desktop.
- Not every program asks the portal. Firefox and Chromium do. GTK 3 programs need
  `GTK_USE_PORTAL=1`, GTK 4 programs `GDK_DEBUG=portals`, and KDE's own programs keep KDE's
  dialog.
- If you had a `<desktop>-portals.conf` of your own, the script left it alone and printed a
  line for you to add.
- The change needs `xdg-desktop-portal` restarted. The script tries; log out and in if it said
  it could not.

More in [File dialogs](File-dialogs.md).

## Drives and servers

### A drive does not show

- "Could not list the drives: lsblk is not installed": DHD lists drives with `lsblk`, from
  util-linux.
- **Encrypted volumes are not listed.** A LUKS volume has to be unlocked elsewhere first; the
  unlocked volume inside it then shows. The same goes for members of LVM and RAID sets.
- Filesystems the running system is on (`/`, `/boot`, `/home`, `/usr`, `/var` and the like) are
  reached through the folder tree and are not listed as drives. Nor are the firmware's and the
  installer's partitions.

### A drive shows but will not mount or eject

Mounting and ejecting go through UDisks2, by way of `udisksctl`: "udisksctl is not installed"
says it is missing. Otherwise the status bar gives UDisks2's own reason. A drive that will not
eject is usually busy: a terminal, another program or a running copy is still in it. The panes
that stepped out of it to let it go are put back where they were. Some card
readers and enclosures cannot be powered off; they are unmounted and safe to unplug all the
same.

### A phone shows but will not open

The status bar gives both desktops' reasons, KDE's and GVfs's. The usual ones:

- **The phone is locked, or still set to "charging only".** Unlock it, pull down its
  notification about USB and choose file transfer, then click it in DHD again. Changing that
  setting makes the phone unplug and plug itself in again, so it may blink out of the list.
- **Neither helper is installed.** KDE needs `kio-extras` and `kio-fuse`; elsewhere,
  `gvfs-mtp`. See [Drives and servers](Drives-and-servers.md#phones-and-cameras).
- **Another program has it.** MTP lets one program talk to a phone at a time. If Dolphin, a
  photo importer or the other desktop's helper got there first, close it and try again.

To see what the desktop itself makes of the phone: `kioclient ls mtp:/` on KDE, or
`gio mount -li` elsewhere. If the phone is not in DHD's list at all, `lsusb` says whether the
computer sees it; a cable that only charges is the commonest cause.

### Connecting to a server fails

DHD speaks no network protocol itself. It asks KDE's kio-fuse first, then GVfs (`gio mount`),
to show the server as a folder. "Could not connect. KDE: …. GVfs: …" gives each one's reason.
One of the two has to be installed, with the part for the kind of server (gvfs-smb and so on).
GVfs only works from DHD when no password has to be typed: keys, an agent, a saved password or
a guest share.

### A preview is missing

Previews of PDFs need `pdftoppm`, of videos `ffmpegthumbnailer`, of archives `bsdtar`. Without
the tool, the preview pane says so.

### A file in the grid has an icon and no picture

Pictures are made for pictures and drawings, PDFs (with `pdftoppm`) and videos (with
`ffmpegthumbnailer`), and not on servers or phones, nor inside archives. A file that could not
be read as a picture keeps its icon until it changes. `[general] thumbnails = false` in the
config turns them all off.

### "Do it as administrator?" and then nothing is done

- **"Not done: it was not authorised. Is a polkit agent running?"** Something has to ask for
  the password. KDE Plasma runs an agent itself. On niri, start one with the session, for
  example `/usr/lib/polkit-kde-authentication-agent-1`.
- **"pkexec was not found"**: install polkit.
- **"dhd-root … is not installed beside dhd"**: the helper is a separate program, installed by
  `dist/install.sh` and the package next to `dhd`. A `dhd` run straight from `target/` needs
  `cargo build -p dhd-root` to have been run too.
- **"Not done: the password was not given"**: the question was dismissed.

### The administrator's password is asked for every time

It is remembered, for about five minutes, only where DHD's rule for polkit is installed. The
package installs it. After `dist/install.sh`, run `dist/admin-policy.sh enable` once
([Installing](Installing.md#remembering-the-administrators-password));
`dist/admin-policy.sh status` says whether it is there. A `dhd` run straight from `target/`
has no rule and always asks.

With the rule in place the password is kept for the DHD window that asked, not for others: a
second window asks for itself. Some polkit agents also have a setting of their own for this.

### No progress from the desktop while DHD is behind another window

A job is shown by the desktop only once it has run for `progress_after` seconds (two unless
changed) with DHD's window not the one in front, and only if `desktop_progress` is on.

- **`dhd-portal` has to be beside `dhd`**, or in `/usr/lib/dhd` or `/usr/bin`: it is what talks to the desktop.
  A `dhd` run from the checkout uses the one in the same `target` folder, so build both:
  `cargo build --release -p dhd -p dhd-portal`. An older `dhd-portal` that does not know
  `--progress` counts as missing.
- **On Plasma**, job popups can be switched off: System Settings, Notifications, "Application
  progress". With "Do not disturb" on, the job is in the notifications list and not popped up.
- **Elsewhere** it is an ordinary notification, so something has to show those: see below.
  Whether there is a bar or a "Stop" on it is up to that program.

To see what the desktop does with it, without copying anything:

```sh
(printf 'job\t1\t42\t440401920\t1048576000\t52428800\t3\t12\t8000\tCopying\t3 of 12\t/tmp\n'
 sleep 6
 printf 'end\t1\tdone\tCopying finished\tCopied 12 items\n'; sleep 1) | dhd-portal --progress
```

A job at 42% should show for six seconds and then finish. The first line printed says which
way it is being shown: `plasma` or `notifications`. When it is missing, DHD falls back to the
notification at the end, as below.

### No notification when a long copy ends

DHD sends one only when its window is not the one in front and the job ran for `notify_after`
seconds (five unless changed in the config). It needs `notify-send` (libnotify) installed. Try
`notify-send test` in a terminal to see whether your desktop shows notifications at all: on
niri, a program such as mako or swaync has to be running for that.

## Reporting a problem

Please include:

- `dhd --version`, and whether it was built from the checkout, installed with
  `dist/install.sh` or from the package;
- the desktop or compositor and its version (`echo $XDG_CURRENT_DESKTOP`);
- what you did, key by key, and what happened instead of what you expected;
- the text in the status bar, word for word;
- your `config.toml`, and the theme or plugin if one is involved;
- what DHD printed: see below.

To see what DHD prints, start it from a terminal:

```sh
dhd 2>&1 | tee dhd.log
```

DHD has no log file and no debug switch of its own, and normally prints nothing. What does
appear there comes from underneath it, and is exactly what is wanted when the window vanished:

```sh
RUST_BACKTRACE=1 dhd             # if it crashed: where
WAYLAND_DEBUG=1 dhd 2> wayland.log   # if the window was closed on a drag: every message to and from the compositor
```

`RUST_BACKTRACE` is Rust's and `WAYLAND_DEBUG` is the Wayland library's. The second is long;
the lines just before the end are the ones that matter.

To check whether your config is involved, start with none of it:

```sh
mkdir /tmp/dhd-clean
dhd --config /tmp/dhd-clean/config.toml --state-dir /tmp/dhd-clean/state
```

A config file that does not exist gives the defaults. Themes, plugins and replacement icons
are looked for beside the config file, so an empty folder leaves all of yours out, and a state
folder of its own leaves out your history and bookmarks. The `auto` theme still follows the
desktop's GTK colours.

For the Open/Save dialog and "Show in folder", the program to look at is `dhd-portal`, which
D-Bus starts in the background. What it prints usually ends up in the journal:

```sh
journalctl --user -b | grep dhd-portal
```
