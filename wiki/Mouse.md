# Mouse

DHD is built for the keyboard, but everything you would expect of a mouse works too. This page
lists what each part of the window does when clicked, the right-click menus, and drag and drop.

## The file list

| You do | It does |
| --- | --- |
| Click a row | moves the cursor to it. In a split view it also gives that pane the keyboard |
| `ctrl` and click a row | marks it, or unmarks it if it was marked |
| `shift` and click a row | marks every row from the cursor to the one clicked, both included |
| Double-click a row | opens it: goes into a folder, opens a file |
| Right-click a row | brings up the menu for it |
| Right-click the empty space under the rows, or an empty folder | brings up the menu for the folder |
| Press on a row and move | starts dragging it; see [Drag and drop](#drag-and-drop) |
| Turn the wheel | scrolls the list. The cursor stays where it is |
| Click a column title | sorts by that column; again to turn the order round |
| Press a mouse's back or forward thumb button | goes back, or forward again, as `H` and `L` do |

A plain click never marks and never unmarks: marks are the keyboard's (`space`), and the two
clicks above add to them. A `shift` click works upwards as well as down, and both clicks move
the cursor to the row clicked. Clicking with a modifier has not yet been tried in a real window.

The row under the mouse is tinted. The tint goes when you press a key, so it never competes
with the cursor.

While DHD is asking something in the status bar (a new name, a yes or no), clicks on rows and
places are ignored until you answer or press `esc`.

## The header

| You do | It does |
| --- | --- |
| Click the three buttons on the left | back, forward, up |
| Click a step of the path | goes to that folder |
| Drag the header | moves the window |
| Double-click the header | fills the screen with the window, or puts it back |
| Click the buttons on the right | minimise, maximise, close |

The header stands in for a title bar, which DHD does not have. Which window buttons are shown
depends on the desktop: none where windows are tiled (niri, sway, Hyprland), close alone on
GNOME, all three elsewhere. `[window] buttons` overrides that with `"none"`, `"close"` or
`"all"`, and `[window] decorations = true` brings the desktop's own title bar back; then the
header is no longer a handle. See [Configuration](Configuration.md).

## Resizing

Where DHD draws its own frame, the outermost few pixels of the window are grips: drag an edge
or a corner to resize. The pointer changes shape over them. On tiling desktops, and when the
window fills the screen, there are no grips; the desktop does the resizing.

The dividers between the sidebar, the file list and the preview cannot be dragged. Their widths
are set in `[layout]`.

## Tabs

| You do | It does |
| --- | --- |
| Click a tab | switches to it |
| Middle-click a tab | closes it |

The tab bar is only there with two or more tabs. A new tab is made with `t` (`ctrl+t`), or with
"Open in a new tab" in the menu on a folder.

## The sidebar

| You do | It does |
| --- | --- |
| Click a place or bookmark | goes there |
| Click a drive | goes to it. A drive that is not mounted (shown dimmed) is mounted first |
| Click a network location | goes to it |
| Click the eject button beside a drive or network location | unmounts or disconnects it; a removable drive is powered off as well |
| Right-click a place, bookmark, drive or network location | brings up its menu |

See [Drives and servers](Drives-and-servers.md) for which drives and network locations get an
eject button.

With `[layout] mode = "miller"`, the column showing the parent folder is clickable too: click a
folder in it to go there.

## Right-click menus

A menu opens where the mouse is and stays inside the window. Each item shows its key on the
right, so the menu also teaches the keyboard. Click an item to do it. Click anywhere else, or
press any key that is not one of the menu's own, to put it away. With the keyboard, `j` `k` or
the arrows move along it and `enter` chooses.

`g m` (`shift+f10`) brings up the same menu for the item under the cursor without the mouse.

### On a file or folder

| Item | Shown |
| --- | --- |
| Open | always |
| Open in a new tab | on a folder, with nothing else marked |
| Open with… | on a file |
| Cut, Copy | always |
| Paste | always: what there is to paste may have been copied in another file manager |
| Copy the path | always |
| Rename… (Rename together… with several marked) | always |
| Look inside | on an archive |
| Extract here, Extract to…, Extract and trash the archive | on an archive |
| Compress… | always |
| Move to trash, Delete permanently | always |
| What plugins offer | commands that asked to be in the menu of this kind of thing; see [Plugin API](Plugin-API.md#dhdcommand) |
| SHA-256… | always, except when DHD is another program's dialog; see [Files and folders](Files-and-folders.md#checksums) |
| Properties | always; see [Files and folders](Files-and-folders.md#properties) |

A right click on a row that is **not marked** is about that row alone: the marks are dropped. A
right click on one of several **marked** rows is about all of them.

### On the empty part of a list

New folder…, New file…, Paste, Paste as links (when something copied or cut in DHD is
waiting), Open a terminal here, Open this folder with…, Bookmark this folder (or Remove the
bookmark), Mark all items, Mark by a pattern…, Show (or Hide) hidden files, Show as a grid
(or as a list), Refresh, and
Properties of this folder: of the folder the list shows, not of the row the cursor is on.

### In the trash

On a row: Put back, Delete for good, Copy, Copy the path to the clipboard, Empty the trash. On
the empty part: Empty the trash, Refresh.

### In Recent

On a row: Open, Open with… (on a file), Go to where it is, Copy, Copy the path to the
clipboard, Leave out of this list, Properties. On the empty part: Refresh. See
[Getting around](Getting-around.md#recent-in-the-sidebar).

### Inside an archive

On a row: Open, Copy, Copy the path to the clipboard. On the empty part: Leave the archive,
Refresh.

### On a place or bookmark in the sidebar

Open, Open in a new tab, Properties. A bookmark also has Rename the bookmark…, Move up, Move
down and Remove the bookmark; see [Getting around](Getting-around.md#bookmarks). The Trash has
Empty the trash in place of Properties, and Recent has only Open and Open in a new tab.

### On a drive or server in the sidebar

A mounted drive: Open, Open in a new tab, Eject or Unmount (if it can be), Properties. One
that is not mounted: Mount and open; a phone or a camera: Open. A server: Open, Open in a new
tab, Disconnect (if DHD or the desktop connected it), Properties. See
[Drives and servers](Drives-and-servers.md#the-menu).

## Lists and dialogs

- In a list to pick from (the command palette, find, jump, themes, open with), click an item to
  choose it and click outside the list to close it.
- In a dialog (run this program? already there? do it as administrator?) click a button, or
  click outside the dialog for "no".
- In the panel of running operations, the × beside one stops it, and a click on a program a
  plugin left running shows what it has said.
- The list of what an operation failed on (`g r`), like a plugin program's output, has
  buttons to copy it and to close it, and to stop the program while it runs. A click outside
  closes it.
- In the properties, click one of the nine switches to change it, and "Close" or anywhere
  outside to put the dialog away.
- When DHD is another program's Open or Save dialog, a bar above the status bar has the buttons
  to accept and to cancel; see [File dialogs](File-dialogs.md).

## Drag and drop

Drag and drop has been tested inside DHD but not yet tried in a real window on a real desktop,
so treat it as new. If a drag ever closes the window, turn it off (see the end of this section)
and please report it.

### Dragging out

Press on a row and move the mouse a little (8 pixels). You are now dragging that file or
folder. If the row is one of several marked rows, you are dragging all of them.

Drop them on another program: a browser's upload box, another file manager, an email. A
terminal or a text editor gets their paths as text. The program you drop on decides whether it
copies or moves them.

Nothing is drawn under the mouse while you drag.

### Dropping in

Files dragged from another program and dropped on DHD are **copied**. Where they go depends on
what is under the pointer when you let go:

| Dropped on | They go into |
| --- | --- |
| A folder's row in a list | that folder. The row lights up while they are over it |
| A file's row, the empty space under the rows, or the parent's column in the Miller layout | the folder the list is showing. The whole list is tinted |
| A place, a bookmark, a mounted drive or a server in the sidebar | that folder. Its line lights up. The lists stay where they are |
| Anywhere else (the preview, the header, the sidebar off its lines) | the folder of the list that has the keyboard |

It is always a copy, never a move: a stray drop should not be able to take files away from
where they were. The trash and Recent in the sidebar take nothing, and nor does a drive that is
not mounted.

If a name is taken, the same dialog comes up as for a paste: keep both, replace, skip or cancel.
Undo takes a drop back like any other copy.

Three things are refused, with a note in the status bar: a drop while DHD is asking you
something else, a drop into the trash, and a drop into Recent, which is a list and not a
folder.

### Within the window

Files dragged out of one of DHD's own lists can be dropped back on the window: onto a folder in
the same list, onto a place or bookmark in the sidebar, or, with the view split (`w`, or `f6`),
onto the other pane or a folder in it.

1. Press on a row and drag. Over a folder's row or a line of the sidebar, it lights up; over
   the other pane, off its folders, the whole pane is tinted. Each shows where the files would
   go. Where nothing lights up, a drop does nothing.
2. Let go. A small menu opens where you dropped:

   | Item | Key | Does |
   | --- | --- | --- |
   | Move here | `enter` | moves them |
   | Copy here | | copies them |
   | Cancel | `esc` | nothing |

   Dropped on a folder's row or a line of the sidebar, the items name it: "Move into photos",
   "Copy into photos".

3. Once you choose to move or copy, the pane you dropped on has the keyboard.

DHD asks, and does not guess, because it cannot count on modifier keys during a drag to tell a
move from a copy. Name clashes get the usual dialog, and `u` undoes the move or the copy.

A drop does nothing where it would change nothing: back on the list the drag started in (off
its folders), on a pane showing the same folder, or on the row of a folder that is itself being
dragged, since a folder cannot go into itself. Things cannot be dragged out of the trash or
out of Recent to somewhere else in the window: put them back with `R`, or copy them with `y`.
(To another program they can.) What is inside an archive cannot be dragged at all: copy it
out with `y`.

Which row is under the pointer is worked out from the window's size and layout, not asked of
the desktop, and has only been checked in drawings of the window so far. If the row that lights
up is not the one you are pointing at, please report it with your theme and window size.

### Turning it off

```toml
[general]
drag_and_drop = false
```

This takes hold the next time DHD starts.

## What the mouse does not do

- There is no rubber band: dragging on empty space does not select.
- Tabs cannot be reordered by dragging.
- Pane dividers cannot be dragged.
