# File dialogs

DHD can stand in for the Open and Save dialogs of other programs, and answer their "Show in
folder". This page says how that works, how to switch it on and off, and what it cannot do yet.

## How it fits together

An XDG desktop portal is the service a program asks when it wants something from the desktop
without doing it itself: "let the user choose a file" is one such request. The desktop hands
each kind of request to a backend, and the backend for file choosing is what puts the dialog on
screen.

DHD's part is two programs:

- **`dhd --pick`** is the ordinary DHD window, started to choose something. It ends by printing
  what was chosen instead of opening it.
- **`dhd-portal`** is the backend. It serves `org.freedesktop.impl.portal.FileChooser` on the
  session bus under the name `org.freedesktop.impl.portal.desktop.dhd`. For each request it
  runs `dhd --pick` with the request turned into options, waits, and passes the answer back.

`dhd-portal` is small on purpose. It keeps the file manager free of D-Bus, and a dialog that
goes wrong cannot take the service down with it. It is started by D-Bus when first asked, not
by you.

## Switching it on

Install first ([Installing](Installing.md)): the portal has to be able to find
`dhd.portal` and the service file. Then:

```sh
dist/portal.sh enable        # for the desktop you are in now
dist/portal.sh enable kde niri   # or for the ones you name
dist/portal.sh status
dist/portal.sh disable
```

With the package, the script is `/usr/share/dhd/portal.sh`.

A desktop is named as in `XDG_CURRENT_DESKTOP`, in lower case: `kde`, `niri`, `gnome`. With no
name given, it is the desktop you are in, and niri as well if niri is installed.

What `enable` does: xdg-desktop-portal reads
`~/.config/xdg-desktop-portal/<desktop>-portals.conf` to choose who answers what. The script
writes that file as a copy of the system's one for that desktop, with one line changed:

```ini
org.freedesktop.impl.portal.FileChooser=dhd
```

and then restarts `xdg-desktop-portal` for your session. If that cannot be done it tells you to
log out and in. Where the system has no file for that desktop, it writes a short one of its own:
`default=gtk` and that line.

The file it writes is marked on its first line as DHD's. `disable` removes a file with that
mark and nothing else. **A file you wrote yourself is never touched**: `enable` prints the line
for you to add under `[preferred]`, and `disable` tells you to take it out by hand.

### Which programs use it

Programs ask the portal in their own time, and not all do:

| Program | Uses the portal's dialog |
| --- | --- |
| Firefox, Chromium | yes |
| GTK 3 programs | with `GTK_USE_PORTAL=1` in their environment |
| GTK 4 programs | with `GDK_DEBUG=portals` in their environment |
| KDE's own programs | no: they keep KDE's dialog |

## Using the dialog

The dialog is DHD: the same window, keys, sidebar, search, fuzzy finder and preview. Three
things are different.

**A bar above the status bar** says what is being asked for: the program's own title, or "Open
file", "Open files", "Choose folder", "Choose folders" or "Save file". When saving it also
shows the name. On the right are the keys that accept, a Cancel button and the accept button,
labelled as the program asked ("Open", "Choose" or "Save" otherwise).

**Only what can be chosen is listed.** Folders are always shown. Files are shown when files are
wanted and the file type on show lets them through. When folders are being chosen, no files are
listed at all.

**Opening a file chooses it** instead of opening it.

| Key | Does |
| --- | --- |
| `enter` on a folder (`l` too, in the vim keys) | goes into it, as always |
| `enter` on a file | chooses that file (when saving: offers its name to save over) |
| `ctrl+enter` | accepts: see below |
| `alt+f`, or a click on the file type in the bar | shows the next file type the program offered |
| `esc` | backs out one step: ends a search, then takes off a filter, then clears marks, then forgets what was copied or cut, then cancels the dialog |
| the quit key (`q` in the vim keys), or the Cancel button | cancels |

`ctrl+enter` and `alt+f` are the actions `choose` and `next_filter`, the same in both presets,
and can be rebound like any other: see [Keys](Keys.md).

What accepting chooses:

- **One file or several files:** what is marked, or with nothing marked the file under the
  cursor. Mark with the usual key to choose several. If only one may be chosen and more are
  marked, or a folder is among them, the status bar says so and nothing is chosen.
- **A folder or folders:** the marked folders, or with nothing marked **the folder being
  shown**. So go into the folder you want and accept.
- **Saving:** it asks for the name in the status line, with the name the program offered
  filled in and everything before the extension selected. A name cannot contain `/`: go to the
  folder first. If the name is taken it asks before going on. DHD writes nothing itself; it
  only tells the program where to save.
- **Saving several files at once:** a program that has the names already asks only where.
  It is the folder dialog, and the files go into the folder chosen under the program's names.
- **From Recent** (`g L` / `ctrl+shift+h`) a file can be chosen like any other. Recent itself
  is a list and not a folder, so it cannot be the folder chosen, and nothing is saved into
  it: go to a folder first.

When a program names no folder to start in, the dialog opens where that program last chose
something, and failing that in your home folder. This is remembered for as long as
`dhd-portal` keeps running, not across logins.

If a copy or move you started inside the dialog is still running, the dialog does not close on
it: it says "Still working" and stays.

## From a script

`dhd --pick` is useful on its own:

```sh
dhd --pick file|files|folder|folders|save [OPTIONS] [DIRECTORY]
```

| Option | What it does |
| --- | --- |
| `--title <TEXT>` | what the window says it is asking for |
| `--accept <TEXT>` | the label of the button that accepts |
| `--filter <NAME:GLOBS>` | a file type to offer, such as `"Images:*.png,*.jpg"`. May be given several times; the first is shown to begin with. Without a name, the patterns serve as one |
| `--filter-index <N>` | which filter to begin with, counting from 0 |
| `--name <NAME>` | the name offered when saving. A name, not a path |
| `--print0` | end each path with a NUL instead of a new line |

It prints what was chosen, one path a line, once the window has closed, and exits with 0. When
nothing was chosen it prints nothing and exits with 1. A mistake in the options exits with 2.
`--pick` takes at most one folder to start in.

```sh
picture=$(dhd --pick file --title "Wallpaper" --filter "Images:*.png,*.jpg,*.webp" ~/Pictures) &&
    swaybg -i "$picture"

dhd --pick files --print0 ~/Music | xargs -0 mpv
```

Tabs are not restored and the session is not saved in picking mode.

## "Show in folder"

This is separate from the portal. When a browser offers "Show in folder" for a download, it
calls a file manager through the D-Bus name `org.freedesktop.FileManager1`.

```sh
dist/default-file-manager.sh enable
```

makes `dhd-portal --file-manager` the program that answers to that name (and makes folders open
in DHD: see [Installing](Installing.md)). Each call opens one DHD window with a tab for each
path. For a file, the tab shows the file's folder with the cursor on the file, and hidden files
are shown if it is one.

"Show properties", the third thing that interface can be asked for, shows the item with its
[properties](Files-and-folders.md#properties) open over the window. It is what `dhd --properties
FILE` does.

Only one program can hold that name at a time. A file manager that is already running keeps it
until its windows are closed: see [Troubleshooting](Troubleshooting.md).

## Limits

- **The dialog is not tied to the window that asked for it.** It opens as a window of its own,
  and the compositor places it like any other. The toolkit DHD is built on cannot attach a
  window to another program's yet.
- **Extra choices are ignored.** Some programs add controls of their own to a dialog (an
  encoding, "open read-only"). DHD shows none of them and reports none back.
- **The file type on show at the end is not reported back.** A program that decides the format
  to save in from the chosen type, and not from the name, will not learn it.
- **File types given as MIME types are matched by name.** A type such as `image/png` is turned
  into name patterns from the system's MIME database, so a PNG without `.png` in its name is
  not shown under it. A type the database knows nothing about shows every file.
- **Each dialog is a new DHD process**, so it takes as long to appear as DHD takes to start.
- **Which `dhd` is run:** the one named with `dhd-portal --dhd <program>`, else `$DHD_BIN`, else
  the `dhd` beside `dhd-portal`, else the one in `PATH`.
