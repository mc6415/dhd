# DHD: File Manager Brief

As of 2026-12-07. Working folder: `~/Projects/dhd`.

## Summary

DHD is a keyboard-first, fully themeable, scriptable file manager for Wayland, written in Rust
with iced. It replaces Dolphin and Nautilus for daily use on KDE Plasma and niri.

It is a personal tool first, with a public release possible later. A picker mode with an
xdg-desktop-portal FileChooser backend follows once the file manager is usable, so the same app also
becomes the system Open/Save dialog.

## Problem

Dolphin, Nautilus, yazi and ranger each fall short in at least one of three ways:

- **Rigid look and layout.** They can't be properly restyled or have their panes rearranged, and toolkit
  theming is inconsistent between KDE and niri.
- **Poor extensibility.** Adding custom actions, previewers or automation means patching or awkward
  service menus.
- **Weak keyboard flow.** Navigation, selection and jumping to a location take too many steps and too
  much mousing.

Speed was not named as a pain point. It is a constraint (stay responsive), not a differentiator.

## Goals

1. Every action is reachable from the keyboard, and every binding is remappable, including modal and
   chorded bindings.
2. Look and layout are defined in config: colours, fonts, density, which panes exist and where. Changes
   apply live.
3. Lua plugins can add actions, commands and previewers without touching the app's source.
4. Interaction is hybrid: a traditional pane layout by default, with a fuzzy/command overlay on a
   keypress.
5. The core has no UI code, so picker mode and the portal backend can be added without a rewrite.

## Non-goals for v1

- X11 support.
- The portal backend and picker mode (planned for after v1).
- Packaging, documentation or compatibility work for other people's setups.
- First-class support for Wayland compositors other than KDE Plasma and niri (best effort only).

## Decisions

| Area | Decision | Notes |
| --- | --- | --- |
| Name | DHD | After the Stargate Dial-Home Device; binary `dhd` |
| Scope | Full file manager | Replaces Dolphin/Nautilus for daily use |
| Interaction | Hybrid, switchable | Traditional panes plus a fuzzy/command overlay |
| Default layout | Sidebar + list + preview | Miller columns and dual pane selectable in config |
| Stack | Rust + iced | Pure-Rust UI with full control over look and feel |
| Config | TOML with live reload | Keymap, theme, layout |
| Keymap | Vim-style modal by default | Conventional preset (arrows, Ctrl+C/V, F2) one config line away; all bindings remappable |
| Plugins | Lua 5.4 (mlua) | Custom actions, commands, previewers |
| Previews | Hybrid | Built-in images and highlighted text; external tools for video and PDF; Lua previewers for the rest |
| Remote locations | Reuse system mounts | gvfs or kio-fuse mounts browsed as local folders; no SFTP/SMB code in the core |
| Platforms | Wayland only | KDE Plasma and niri first-class, others best effort |
| Audience | Personal, maybe public later | No packaging or docs until it is proven |
| Open/Save dialog | After v1 | xdg-desktop-portal FileChooser backend plus picker mode |

## v1 features

| Group | Includes |
| --- | --- |
| Basics | Browse, copy, move, delete, trash |
| Fuzzy find and jump | Fuzzy filename search, frecency-ranked directory jumping, command palette |
| Preview pane | Image and video thumbnails, syntax-highlighted text, PDF, archive listing |
| Tabs and split panes | Tabs, dual pane, Miller columns |
| Bulk ops and devices | Bulk rename, archive create/extract, removable drives, SFTP/SMB via system mounts |

Default layout (others selectable in config):

```
┌────────┬──────────────────┬──────────┐
│ Places │ ~/Projects       │ Preview  │
│ Home   │ > src/           │          │
│ Docs   │   Cargo.toml     │  (file   │
│ USB    │   README.md      │ contents)│
└────────┴──────────────────┴──────────┘
```

## Architecture (proposed)

A Cargo workspace with a UI-free core, so the file manager window and the later picker share everything
below the UI.

```
┌──────────────────────── Front ends (iced) ────────────────────────┐
│  File manager window              Picker mode + portal backend    │
│  panes, tabs, preview, palette    (later) FileChooser over D-Bus  │
└───────┬──────────────────────┬──────────────────────┬─────────────┘
        ▼                      ▼                      ▼
┌───────────────┐   ┌──────────────────────┐   ┌──────────────────┐
│ Config (TOML) │   │ Core (no UI code)    │◄──│ Plugin host (Lua)│
│ keymap, theme,│   │ file model, op queue,│   │ actions, commands│
│ layout; live  │   │ search + frecency,   │   │ previewers       │
│ reload        │   │ devices, remotes,    │   │                  │
│               │   │ trash                │   │                  │
└───────────────┘   └──────────┬───────────┘   └──────────────────┘
                               ▼
┌───────────────────── Operating system services ───────────────────┐
│ Filesystem, trash, UDisks2 devices, thumbnail cache, remote mounts│
└───────────────────────────────────────────────────────────────────┘
```

- **Core:** file model, a queue for copy/move/delete/trash, search and frecency index, devices and
  remotes. No UI dependency.
- **Config:** TOML schema for keymap, theme and layout, reloaded on save.
- **Plugin host:** embedded Lua exposing an API for actions, commands and previewers. Plugins call the
  core, never the UI toolkit directly.
- **Front ends:** the iced file manager window now; picker mode and the portal backend later.

## Phasing

Status on 2026-12-08: all five phases are built and covered by automated tests that drive the
real update loop. Phases 1 to 4 have had a first hands-on check; phase 5 has not been tried
against the real desktop, and is switched on by scripts in `dist/` that have yet to be run.
Decisions made while building are in `DECISIONS.md`.

1. **Skeleton (built).** Workspace, iced window, default layout, browse, copy/move/delete/trash,
   TOML config with keymap and theme. Done when it handles basic browsing with a custom keymap and
   theme.
2. **Keyboard flow and layouts (built).** Fuzzy find, frecency jump, command palette, tabs, dual
   pane and Miller columns, plus an in-folder `/` search. Done when navigation needs no mouse.
3. **Preview and plugins (built).** Preview pane and the Lua plugin host with custom previewers, actions and
   commands. Done when a previewer can be added as a plugin.
4. **Bulk ops and devices (built).** Bulk rename, archives, removable drives, SFTP/SMB. Done when it replaces
   Dolphin day to day (v1).
5. **Picker mode and portal backend (built, not yet switched on).** FileChooser portal implementation launching the app in picker
   mode. Done when Open/Save dialogs in portal-aware apps use it.

Added after the phases, at the user's asking (2026-12-08): a "go to path" prompt, "extract to",
a borderless window with its own header, icons and rounded highlights, colours that follow the
desktop (Matugen), and themes as CSS files with a live theme picker.

Added overnight and on the first day of use (2026-12-08), each logged in `DECISIONS.md`: key
hints, sorting from the keys with an order remembered per folder, bookmarks, "open with" for
files and for the folder in front, undo for file operations, optional tab restoring, the
desktop's icon theme as an option, and a wider plugin API (questions, events, status-bar text,
sidebar places).

Changed after going through those choices with the user (2026-12-08, "The review" in
`DECISIONS.md`): themes take rules for parts of the window as well as colours, and say what is
wrong with a rule; a theme can name its icons; a PKGBUILD sits beside the install scripts
(packaging was a non-goal, taken up for a distribution of the user's own); new files and
folders take paths; lettered marks; redo; a terminal and copy-path built in; places and drives
on separate keys; plugin commands that wait for their answers.

## After v1: seven additions

Seven features follow v1, asked for on 2026-12-09 and built in this order, smallest first. Each
is committed on its own and pushed only after a try in a real window.

| # | Feature | What it does | Decided |
| --- | --- | --- | --- |
| 1 | Extract and trash | Extracts an archive, then moves the archive to the trash | Its own action and menu line beside Extract. The archive is trashed only when everything came out, and undo brings it back. |
| 2 | Copy notifications | A desktop notification when a long operation finishes out of sight | Sent when the window is not in front and the operation took more than a few seconds. A config key turns them off. |
| 3 | Folder sizes | The size column shows what each folder holds | On by default. Measured in the background and remembered for the run; not on servers or phones. A config key turns it off. |
| 4 | Browsing archives | Going into an archive as if it were a folder | `open` goes inside, read-only: look, preview, copy things out. "Open with" still starts the archive application. A config key brings back the old behaviour. |
| 5 | Grid view | Icons and thumbnails in a grid, beside the list and Miller columns | Thumbnails are kept in the shared freedesktop cache, `~/.cache/thumbnails`, which Dolphin and Gwenview also use. |
| 6 | Doing things as root | Operations refused for want of rights can be done as administrator | Offered when refused: "Do it as administrator?", then a small helper run through polkit for that one operation. The window never runs as root. |
| 7 | Phones and cameras (MTP) | A plugged-in phone is listed with the drives | Through the desktop's helpers (kio-fuse or GVfs), as servers are. No MTP code in DHD. |

Notifications, root and MTP cannot be proved by the tests alone: no test sends a real
notification, runs anything as root or mounts a device. They need a try by hand.

**Status, 2026-12-09:** all seven are built, each a commit on `main`, none pushed. The tests
pass. Notifications, root and MTP have not been tried by hand yet; `MORNING.md` says how to
try each, and `DECISIONS.md` ("Seven additions after v1") has what was decided on the way.

**An eighth, asked for the same day: progress.** A panel in the window lists what is running,
each operation with a bar, its speed and the time left. While the window is not the one in
front the desktop shows the same: on Plasma a job in the notifications, as Dolphin's copies
are, and elsewhere a notification with a bar. Built and committed, not pushed; the desktop
half has not been seen on a real desktop yet.

**The open decisions, settled the same day.** Kept: `h`/`l` along the row in a grid, the
archive exceptions, no folder sizes or thumbnails in slow places, progress after two seconds,
and never the trash as administrator. Changed, and built: the administrator's password is
remembered for a few minutes, a paste as administrator may replace, what the administrator
did can be undone, a copy left half-made is finished where it is, the grid's icon size is
remembered between runs, and an opened phone is listed once. `DECISIONS.md` ("The decisions,
gone through") has the detail. Committed, not pushed.

**A theme editor, asked for the same day.** `dhd-theme` opens a window with the theme's
colours, font and sizes on one side and a sample DHD window wearing them on the other; saving
writes a theme file. First version: variables only, no rules for single parts yet.

**See-through themes and placement, asked for over the same day** as the editor was tried
in a real window. Each colour has an opacity. Nothing is drawn under the parts that cover
the window, so each colour's opacity is its own: a solid file list can sit between clear
bars. The desktop is asked to blur what shows through (KWin and niri), which a theme or the
config can turn off. What floats over the window (menus, dialogs, palette, key hints,
running operations) has an eleventh colour, `--popup`, solid unless a theme says otherwise.
The key hints, the running operations and the command palette can each be put in one of
nine places. All of it is in the editor, in theme files and under `[theme]`. Built and
committed, not pushed; the blur and the placement have been drawn headless and not yet seen
in a real window.

## Risks

- **Scope.** All four feature groups are in v1, which is a large build. The phasing keeps it usable
  from phase 1.
- **iced maturity.** It has fewer ready-made widgets than GTK or Qt. Large-directory list
  virtualisation, drag and drop between apps, and accessibility need an early spike.
- **Plugin API churn.** The Lua API will change while the core settles, so early plugins will break.
- **Remote mounts depend on system services.** SFTP/SMB only works where gvfs or kio-fuse is installed
  and running, and errors and progress come through the mount, not from DHD.
- **External preview tools.** Video and PDF previews need ffmpegthumbnailer and pdftoppm installed;
  the pane must degrade cleanly when they are missing.
