# Installing

How to build DHD, put it in place for yourself or for the whole system, switch on the optional
parts, and take it out again. It also lists where everything ends up on disk.

## What it runs on

DHD is a Wayland program. It is made and used on KDE Plasma and niri; other Wayland desktops
are best effort. There is no X11 build.

The desktop decides two things about the window:

| Desktop | Window buttons (`buttons = "auto"`) | Rounded corners |
| --- | --- | --- |
| niri, sway, Hyprland, river, i3 | none | left to the compositor |
| GNOME | close | drawn by DHD |
| anything else (Plasma, …) | minimise, maximise, close | drawn by DHD |

DHD reads `XDG_CURRENT_DESKTOP` for this, and takes a `NIRI_SOCKET` in the environment as niri.
Both can be overridden under `[window]`: see [Configuration](Configuration.md).

## What you need

To build:

- A current stable Rust with `cargo`. The workspace is on the 2024 edition and the code uses
  `if let` chains, so nothing older than Rust 1.88 will do. No minimum is pinned in
  `Cargo.toml`; use what `rustup update stable` gives you.
- A C compiler. Lua, which plugins run in, is C and is built into `dhd` as part of the build.

Nothing else has to be installed to build: the Wayland libraries are loaded when DHD starts,
not linked when it is built.

To run:

| Needed | For |
| --- | --- |
| `libwayland`, `libxkbcommon` | the window and the keyboard |
| `xdg-open` (xdg-utils) | opening a file with its default application |
| `bsdtar` (libarchive) | extracting and compressing, and previews of archives |
| `lsblk` (util-linux) | listing drives |

Optional, each for one thing. Without it, that thing is missing and the rest works:

| Optional | For |
| --- | --- |
| a Vulkan loader and driver | drawing on the graphics card; without it DHD draws on the processor |
| `udisksctl` (UDisks2) | mounting and ejecting drives |
| kio-fuse (asked through `busctl`), or `gio` with gvfs | connecting to servers (SFTP, SMB, …) |
| kio-extras with kio-fuse, or gvfs-mtp | opening phones and cameras |
| `pdftoppm` (poppler) | previews of PDFs, and their pictures in the grid |
| `ffmpegthumbnailer` | previews of videos, and their pictures in the grid |
| `notify-send` (libnotify) | a notification when a long operation ends out of sight |
| `fc-list` (fontconfig) | the list of fonts to choose from in the theme editor; without it a font is typed |
| `pkexec` (polkit), and a polkit agent running | doing what was refused [as administrator](Files-and-folders.md#as-administrator) |
| xdg-desktop-portal | Open/Save dialogs of other programs through DHD |
| a terminal | "open a terminal here" and running a program in a terminal |
| Matugen | colours that follow the wallpaper |

## Build and try

```sh
git clone <repository> dhd
cd dhd
cargo build --release
./target/release/dhd                    # opens the folder you are in
./target/release/dhd ~/Projects ~/Downloads   # a tab each
./target/release/dhd ~/notes.txt        # the file's folder, cursor on the file
```

This changes nothing on your system. `dhd --help` lists the options.

## Install for yourself

Everything goes under your home folder and nothing needs root.

```sh
dist/install.sh             # build, then install
dist/install.sh --no-build  # install what is already in target/release
```

`dist/install.sh` puts in place:

| What | Where |
| --- | --- |
| `dhd`, `dhd-portal`, `dhd-root` | `~/.local/bin/` |
| `dhd-theme`, the [theme editor](Themes.md#the-theme-editor): a link to `dhd` | `~/.local/bin/` |
| the launcher entries, for DHD and for the theme editor | `~/.local/share/applications/dhd.desktop`, `dhd-theme.desktop` |
| the icon | `~/.local/share/icons/hicolor/scalable/apps/dhd.svg` |
| the portal definition | `~/.local/share/xdg-desktop-portal/portals/dhd.portal` |
| the D-Bus service file for the portal | `~/.local/share/dbus-1/services/org.freedesktop.impl.portal.desktop.dhd.service` |

The programs are replaced by renaming, so you can install over a DHD that is running; the
window that is open keeps running the old one until you close it. The script then asks the
session bus to reread its service files and refreshes the launcher and icon caches where the
tools for that are installed. If `~/.local/bin` is not in your `PATH`, it says so.

Installing changes no behaviour. Open/Save dialogs and "Show in folder" stay with whatever had
them until you switch them over, below.

Three environment variables change where things go:

| Variable | Default | Changes |
| --- | --- | --- |
| `PREFIX` | `~/.local` | where `bin/` is |
| `XDG_DATA_HOME` | `~/.local/share` | where the launcher, icon and service files go |
| `DHD_SKIP_REFRESH` | unset | set to anything, the scripts restart and refresh nothing |

Use the same values for the other scripts in `dist/`, or they will look in the wrong place.

## Install as a package

For Arch and its relatives there is `dist/PKGBUILD`. It installs for the whole system, under
`/usr`. Use this way or `dist/install.sh`, not both.

```sh
cd dist && makepkg          # builds dhd-<version>-<arch>.pkg.tar.zst here
cd dist && makepkg -si      # the same, then installs it (asks for root)
```

It builds from the checkout it sits in, with a target folder of its own so your
`target/` is left alone, and runs the whole test suite before packaging. The first lines of the
file say how to point it at a published release instead, for a package repository or a
distribution of your own.

As well as the three programs, the theme editor's link and launcher entry, DHD's launcher
entry, the icon and the portal files, the package installs:

| What | Where |
| --- | --- |
| the two switch scripts | `/usr/share/dhd/portal.sh`, `/usr/share/dhd/default-file-manager.sh` |
| what polkit says when DHD asks for the administrator, and that it remembers the password for a few minutes | `/usr/share/polkit-1/actions/org.dhd.root.policy` |
| the Matugen template | `/usr/share/dhd/matugen/dhd.css` |
| the README and the example config | `/usr/share/doc/dhd/` |
| the licence | `/usr/share/licenses/dhd/LICENSE` |
| the example plugins | `/usr/share/doc/dhd/plugins/` |
| these pages | `/usr/share/doc/dhd/wiki/` |

## Make DHD the default file manager

```sh
dist/default-file-manager.sh enable    # or /usr/share/dhd/default-file-manager.sh enable
dist/default-file-manager.sh disable
dist/default-file-manager.sh status
```

`enable` does two things, both for your user only:

- Folders open in DHD: `xdg-mime default dhd.desktop inode/directory`. The file manager that
  had them is noted in `~/.local/state/dhd/file-manager-before`.
- "Show in folder" in browsers and the like opens DHD. It writes
  `~/.local/share/dbus-1/services/org.freedesktop.FileManager1.service`, which starts
  `dhd-portal --file-manager` when a program asks.

`dhd-portal` is also what shows running operations in the desktop's notifications while
DHD's window is behind another. That needs nothing enabled: `dhd` starts the `dhd-portal`
beside it when there is something to show.

`disable` removes the service file and gives folders back to the file manager noted before. If
none was noted, it tells you how to choose one.

If another file manager is running when you enable, it keeps answering "Show in folder" until
its windows are closed; the script names it. See [Troubleshooting](Troubleshooting.md).

## Open/Save dialogs

```sh
dist/portal.sh enable      # or /usr/share/dhd/portal.sh enable
dist/portal.sh disable
dist/portal.sh status
```

This gives the Open and Save dialogs of other programs to DHD, for the desktop you are in
(and for niri, if it is installed), or for the desktops you name after `enable`.
Programs that ask the desktop for a dialog (Firefox, Chromium and others) then get a DHD
window to choose in. [File dialogs](File-dialogs.md) has the details and the limits.

## Remembering the administrator's password

```sh
dist/admin-policy.sh enable     # asks for your password once, to write the rule
dist/admin-policy.sh disable
dist/admin-policy.sh status
```

Only for a DHD installed with `dist/install.sh`. The package does this by itself.

Doing something [as administrator](Files-and-folders.md#as-administrator) works without it:
your desktop then asks for the password every time, in polkit's general words
("Authentication is needed to run … as the super user"). With the rule, it asks in DHD's
words and remembers a password that was given for about five minutes, for the DHD window
that asked, so that a paste, a rename and an undo in a row ask once.

`enable` writes one file, `/usr/share/polkit-1/actions/org.dhd.root.home.policy`, naming the
`dhd-root` in your `~/.local/bin`. That folder is the system's, which is why this step uses
`sudo`. `disable` removes the file. Nothing else is changed.

The five minutes are polkit's and not DHD's to set. To be asked every time with the rule
installed, change `auth_admin_keep` to `auth_admin` in that file.

## Uninstall

```sh
dist/uninstall.sh
```

It switches the Open/Save dialogs back for every desktop that was switched over, hands back
folders and "Show in folder", and removes everything `dist/install.sh` put in. Your config
(`~/.config/dhd`) and what DHD remembers (`~/.local/state/dhd`) are left; delete them yourself
if you want them gone.

If you ran `dist/admin-policy.sh enable`, run `dist/admin-policy.sh disable` as well: the rule
is in a system folder, and `uninstall.sh` leaves it and says so.

The package is removed with `pacman -R dhd`. Run the two `disable` commands first: the package
does not undo them.

## Where things are kept

Your own files, all optional. They sit beside the config file, so `dhd --config <file>` moves
the lot:

| Path | What |
| --- | --- |
| `~/.config/dhd/config.toml` | the config: see [Configuration](Configuration.md) |
| `~/.config/dhd/themes/<name>.css` | themes of your own: see [Themes](Themes.md) |
| `~/.config/dhd/theme.css` | what the `auto` theme wears first, usually written by Matugen |
| `~/.config/dhd/plugins/*.lua` | plugins: see [Plugins](Plugins.md) |
| `~/.config/dhd/icons/<name>.svg` | replacements for DHD's own icons: see [Icons](Icons.md) |

What DHD remembers between runs, in `~/.local/state/dhd/` (`$XDG_STATE_HOME/dhd`, or the folder
given with `--state-dir`). Each is a small text file and can be deleted at any time:

| File | What |
| --- | --- |
| `frecency.tsv` | the folders you have visited, for the jump list |
| `bookmarks` | bookmarked folders, and what you called them |
| `servers` | the addresses of servers you connected to, without passwords |
| `letters` | the folders given a letter |
| `sorts` | the sort order chosen for a folder |
| `views` | the folders switched to a grid, or to a list, and the size the grid's icons were last set to |
| `open-with` | the applications last chosen in "open with" |
| `recent-files` | the files opened from DHD, for the list of files opened lately |
| `recent-forgotten` | the files you asked to have left out of that list, and when |
| `recent/` | an empty folder that stands for "Recent" in the sidebar; nothing is ever put in it |
| `theme` | the theme picked in the theme picker |
| `session` | the tabs and splits the last run closed with; written only with `restore_tabs = true` |
| `file-manager-before` | written by `default-file-manager.sh`: who had folders before DHD |

Trashed files go to the desktop's trash (`~/.local/share/Trash`, and the trash of each drive),
not to a folder of DHD's own.

Files you look at or open from inside an archive are unpacked into `~/.cache/dhd/unpacked/`,
in a folder for each run of DHD that is emptied when that run ends (what a crash leaves is
cleared at the next start). The theme editor keeps its sample window's pretend folders in
`~/.cache/dhd/theme-editor/` the same way, for as long as it runs. Nothing else is cached
there.

The pictures the grid shows are kept in `~/.cache/thumbnails`, the desktop's shared store.
It belongs to every program that uses it, so uninstalling DHD leaves it alone.

`portal.sh enable` writes `~/.config/xdg-desktop-portal/<desktop>-portals.conf`, marked on its
first line as DHD's.
