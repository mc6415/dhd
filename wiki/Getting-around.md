# Getting around

How to get to a folder quickly and keep several in view: tabs, panes, typed paths, search,
bookmarks, letters, and the lists that take you places. Keys are given as vim / conventional;
[Keys](Keys.md) has the full tables.

## Back, forward, up, home

| Keys | Does |
| --- | --- |
| `h` / `backspace` | up to the parent folder, with the cursor on the folder you came out of |
| `H` / `alt+left` | back to where you were before |
| `L` / `alt+right` | forward again |
| `g h` / `alt+home` | your home folder |

The three buttons at the left of the header do back, forward and up, and a mouse's back and
forward thumb buttons do the first two. The path beside them is a row of buttons: click a step
to go to it. Each pane keeps its own history.

## Tabs

| Keys | Does |
| --- | --- |
| `t` / `ctrl+t` | a new tab, on the folder you are in, with the cursor where it was |
| `ctrl+w` | close the tab |
| `]` or `g t` / `ctrl+tab` | next tab |
| `[` or `g T` / `ctrl+shift+tab` | previous tab |

The tab bar only appears once there are two tabs. A tab is named after its folder. Click a tab
to switch to it; middle-click it to close it. The menu on a folder (right-click, or `g m`) has
"Open in a new tab".

Closing the last tab closes the window. `dhd one two three` starts with a tab for each folder.

## Two panes

`w` (`f6`) splits the tab into two file lists side by side. The second starts on the same folder
as the first. `tab` moves the keyboard to the other pane, and so does a click on one of its
rows. `w` again goes back to one pane, keeping the one that has the keyboard.

Each pane has its own folder, cursor, marks and history, and its folder's path is written above
it. The pane with the keyboard has its path picked out, in the accent colour unless your
theme says otherwise.

What you copy or cut is shared between the panes, so copying across is `y` in one, `tab`, `p`
in the other. "Extract to" offers the other pane's folder. With the mouse you can drag files
from one pane to the other; see [Mouse](Mouse.md).

### What two folders do not have alike

`g =` (`ctrl+alt+m`) compares the two panes and marks what differs, in both:

- what one folder has and the other has not;
- of two files with one name, the newer;
- two files with one name and one date but not one size: both, since there is no telling
  which is wanted;
- a folder in one that is a file in the other: both.

The status bar says how many of each: "2 only here, 1 only there, 3 in both but not alike:
marked 4 here and 2 there". So bringing a backup up to date is `g =`, `y`, `tab`, `p`, and
"Replace" when asked.

It goes by the lists as they are shown and reads nothing else, so it is done at once:

- Dates within two seconds of each other are the same date, which is as near as a USB stick
  keeps them.
- Folders are alike if they have the same name. What is in them is not looked at: go into
  them and compare again.
- Two files of one size and date are taken for the same, whatever is in them.
- Hidden files count when they are shown, and with a filter on, only what it lets through.

The marks it makes take the place of the ones that were there. `esc` clears those of the pane
you are in.

A split tab is marked with `⫽` in the tab bar. To have every new tab start split:

```toml
[layout]
mode = "dual"
```

## The parent beside the list

```toml
[layout]
mode = "miller"
parent_width = 200
```

This puts a column to the left of the file list showing the folder above the one you are in,
with your folder picked out in it. Click another folder in the column to go there. The column
has no cursor of its own and does not scroll: it shows the stretch around where you are. A split
tab does not show it.

Changing `mode` in the config rearranges the open tabs at once.

## Going to a path you type

`g l` (or `ctrl+l` in either keymap) opens a "Go to:" prompt in the status bar. It starts with
the current folder's path, selected, so typing replaces it and an arrow key keeps it to add to.

| You type | You get |
| --- | --- |
| `/etc` | that folder |
| `~` or `~/Projects` | your home folder, or a folder in it |
| `src/app` | a folder under the one you are in |
| `../other` | a folder beside the one you are in |
| the path of a file | the file's folder, with the cursor on the file |

`tab` completes a folder's name as far as the folders there agree. When several fit, they are
listed beside the prompt. Capitals only matter when something matches with them: `doc` finds
`Documents` unless there is a `doc…` too. Hidden folders are offered once you type the dot.

A path that is not there keeps the prompt open and says so, so you can put it right.

## Searching the folder you are in

`/` (`ctrl+f`) searches the names in the current folder as you type. The cursor jumps to the
first match at or after where it was. The matching part of every name is highlighted.

- Lower-case text ignores capitals. Type a capital and the match must be exact.
- The text is matched as it stands, anywhere in the name. There are no wildcards.
- `enter` keeps the search. `esc` while typing drops it and puts the cursor back.
- `n` and `N` (`f3`, `shift+f3`) step to the next and previous match, wrapping round at the
  ends. The status bar says `Match 2 of 5 for "text"`.
- `esc` later clears the highlight.

The search is shown at the right of the status bar as `/text`. It is one search for every tab
and pane: `n` in another folder looks for the same text there.

## Showing only some of the names

`, f` (`ctrl+i`) asks for some text and shows only the names that have it in them. The list
follows as you type. `enter` keeps it; `esc` while typing shows everything again.

| You type | Shown |
| --- | --- |
| `report` | names with "report" anywhere in them |
| `*.jpg` | names that end in `.jpg`: with `*`, `?` or `[…]` the pattern is the whole name |
| `2024-??-*` | `2024-03-notes.md`, `2024-11-plan.txt` |

Case is ignored. Where search (`/`) moves the cursor among all the names, a filter takes the
others out of the list, so what you then mark, copy or delete is only what you can see: `, f`,
`*.tmp`, `enter`, `ctrl+a`, `d` trashes the temporary files and nothing else.

- The status bar says a filter is on: `only “report”`.
- `esc` takes it off, once any search has been cleared and before the marks. `, f` again brings back what you typed, to
  change it.
- It belongs to the folder it was typed in and goes when you leave. Each pane of a split has
  its own.
- Marks on names that the filter hides are dropped, so nothing is ever acted on unseen.
- New files that fit appear as they are made; the filter stays through a refresh.

## Finding a file below this folder

`f` (`ctrl+p`) lists everything under the current folder, however deep, and narrows the list as
you type. Matching is fuzzy: `apprs` finds `src/app.rs`. `enter` goes to the chosen item's
folder and puts the cursor on it; it does not open it.

- Hidden files, and everything inside hidden folders, are left out unless hidden files are
  shown.
- Links to folders are listed but not gone into.
- Nearer levels come first. The list stops at 100,000 entries and says so.
- `.gitignore` is not read: you see what is on disk.

## Finding text inside files

`g /` (`ctrl+shift+f`) asks for some text and looks for it inside every file under the current
folder. The lines that have it are listed, nearest folders first, each as
`folder/file.txt:12  the line itself`. Type to narrow the list down, as in any other list;
`enter` goes to the file's folder and puts the cursor on the file. It does not open it.

- Without capitals in what you type, case is ignored. With one, the search is exact: `gate`
  finds `Gate`, `Gate` does not find `gate`.
- It is plain text, not a pattern: what you type is looked for as it is.
- Files that are not text, and files over 4 MiB, are passed over.
- Hidden files and folders are left out unless hidden files are shown, and links are not
  followed. `.gitignore` is not read.
- At most 20 lines of any one file are listed, and 2,000 in all; a list cut short says so.
- `esc` puts the list away and stops a search that is still running.

## Folders you have been to

`z` (`ctrl+g`) lists every folder you have visited, most used and most recent first, and narrows
as you type. `enter` goes there.

DHD counts a visit each time you go into a folder, and weighs recent visits more: four times
within the hour, twice within a day, half within a week, a quarter after that. A folder that is
no longer there is dropped from the list when you try to go to it. Opening a tab or splitting
the view does not count as a visit.

The list is DHD's own, kept in `~/.local/state/dhd/frecency.tsv`.

## Files opened lately

`g R` (`ctrl+alt+r`) lists the files opened lately, the newest first, each with when. Type to
narrow it; `enter` goes to the one chosen: its folder, with the cursor on it, ready to be
opened again or copied somewhere.

The list is two lists put together:

- what the desktop's programs say they have opened, which is the "recent files" of your
  other applications and file dialogs (`~/.local/share/recently-used.xbel`: GTK and KDE
  programs both write it). DHD reads it and never writes it;
- what you opened from DHD, which is kept apart in `~/.local/state/dhd/recent-files`, since
  not every program tells the desktop: a video player or an editor in a terminal may not.
  The last 200 are kept.

A file that is no longer there is left out, and so is anything not on this machine's disks
as a path: a document a program opened straight from a server.

### "Recent" in the sidebar

The same files are a place: **Recent** in the sidebar, above the trash, or `g L`
(`ctrl+shift+h`). (With the sidebar's places written out in the config it is not in the
sidebar unless you list it, and the key goes there all the same.) There they are a list like a folder's, the newest first, to move about in,
filter, preview, mark and look at as a grid. The date beside each is when it was opened, and
the status bar says which folder the one under the cursor is in, which tells two files of
one name apart.

It is a list and not a folder, and the files are where they are:

- `enter` opens one. `h` or `backspace` goes to where it is, with the cursor on it.
- `y` copies it, to paste somewhere else. So do "open with", the path, properties and the
  checksum: they are all of the file itself.
- **`d` leaves it out of the list, and does nothing to the file.** Nothing is asked, since
  nothing is lost. It is back in the list the next time it is opened. Only DHD leaves it
  out: your other programs' own lists of recent files are not changed.
- Nothing is renamed, cut, pasted, made, extracted or compressed here. Go to where the file
  is for that, and for what needs a folder: a terminal, finding files, a bookmark, a letter.
- `, n` and the other sort keys put it in another order, which it keeps; `, m` is back to
  newest first.

When another program asks DHD for a file to open, Recent is there to choose from too.

## Bookmarks

`b` (`ctrl+d`) bookmarks the folder you are in. It appears in the sidebar under "Bookmarks",
named after the folder. `b` in a bookmarked folder removes the bookmark; so does "Remove the
bookmark" in the bookmark's right-click menu.

A bookmark's right-click menu also has:

- **Rename the bookmark…**, to call it something else in the sidebar. The folder keeps its
  name. With nothing typed, the bookmark goes by the folder's name again.
- **Move up** and **Move down**, to put the bookmarks in the order you want.

A folder that is already one of the sidebar's places cannot be bookmarked as well. Bookmarks are
kept in `~/.local/state/dhd/bookmarks`, one path a line in their order, with the name after a
tab where you gave one.

## Letters

A letter is a quicker bookmark that does not take up room in the sidebar.

- `m` then a letter (`ctrl+shift+m`) gives the folder you are in that letter.
- `'` then the letter (`ctrl+m`) goes to it.

After `m` or `'` a panel lists the letters in use and their folders. Digits work as well as
letters, and `a` and `A` are different. Giving a folder the letter it already has takes the
letter away. Giving a letter that another folder has moves it. Letters are kept between runs.

## Places, drives and servers by keyboard

| Keys | Lists |
| --- | --- |
| `g p` / `ctrl+b` | the sidebar's places, your bookmarks, and places plugins have added |
| `g d` / `ctrl+shift+d` | drives and network locations |

Type to narrow the list, `enter` to go. Picking a drive that is not mounted mounts it first.

To have one list with everything in the sidebar's order on `g d`:

```toml
[general]
all_destinations = true
```

The places at the top of the sidebar are yours to set; see `[sidebar]` in
[Configuration](Configuration.md). [Drives and servers](Drives-and-servers.md) covers the rest.

## Sorting

| Keys | Sorts by |
| --- | --- |
| `, n` / `ctrl+1` | name, A first |
| `, s` / `ctrl+2` | size, largest first |
| `, m` / `ctrl+3` | date modified, newest first |
| `, r` / `ctrl+0` | the same thing, turned round |

Asking for the order a folder already has turns it round. A click on a column title does the
same as the key. The title sorted by carries an arrow.

**The order belongs to the folder.** Sort your Downloads by date and it stays sorted by date,
this run and the next, while other folders keep the usual order. Putting a folder back to the
usual order forgets it. The orders are kept in `~/.local/state/dhd/sorts`.

The usual order, and whether folders come before files, are set in the config:

```toml
[general]
sort = "name"            # "name", "size" or "modified"
sort_reverse = false
dirs_first = true
sort_scope = "folder"    # "everywhere": one order for every folder, until DHD closes
```

## The grid

`, g` (`ctrl+shift+g`) shows the folder you are in as a grid of icons instead of a list, and
again turns it back. "Show as a grid" in the folder's menu does the same. A folder you switch
stays switched, this run and the next: a folder of photos can be a grid while the rest are
lists. The folders switched are kept in `~/.local/state/dhd/views`. To have every folder start
as a grid:

```toml
[layout]
view = "grid"
grid_icon_size = 96
```

**Pictures of what files hold.** Pictures and drawings show themselves, a PDF its first page,
a video a frame (PDFs need `pdftoppm`, videos `ffmpegthumbnailer`). Everything else has its
icon. The pictures are made in the background for what is in sight, and kept in
`~/.cache/thumbnails`: the store your desktop's other programs use, so one that Dolphin or
Gwenview made is not made again, and the other way round. None are made on servers and
phones, where reading every file would be slow, nor inside archives.
`[general] thumbnails = false` turns them off.

**Size.** `+` and `-` (`ctrl+=`, `ctrl+-`) step the icons through 48, 64, 96, 128, 192 and
256 pixels, and the size you leave them at is remembered for the next run, one size for
every grid. `grid_icon_size` is where they start; change it in the config and the grid
starts again from there.

**Keys.** A grid has left and right as well as up and down:

| | Vim | Conventional |
| --- | --- | --- |
| Along the row | `h`, `l`, `left`, `right` | `left`, `right` |
| Up and down a row | `k`, `j`, `up`, `down` | `up`, `down` |
| Open, or go into a folder | `enter` | `enter` |
| Up to the parent folder | `backspace` | `backspace`, `alt+up` |

So in the vim keys `h` and `l` change their meaning in a grid: there they move along the row,
and `backspace` and `enter` do what `h` and `l` do in a list. The end of a row leads on to
the start of the next. Everything else is as in a list: marks, search, filter, the menus,
dragging, and sorting, by the keys or by the three titles above the grid.

A grid shows names only. Sizes and dates are in the preview pane and the status bar.

## Folder sizes

The size column says what each folder holds: the sizes of every file in it, all the way down,
added together. They are worked out in the background, one folder at a time from the top of
the list, and each fills in as it is done; `…` stands there until then. Sorted by size, folders
go by what they hold, and the list is put in order once the last one is known.

- A size is remembered until DHD closes, so coming back to a folder shows them at once.
- A folder is added up again when DHD copies, moves, deletes or unpacks something in it, and
  when its own date changes. Something that changed deep inside it by another program's doing
  is not noticed: `ctrl+r` (`f5`) adds up the folders in front of you again.
- Leaving a folder stops the adding up that was going on for it, and nothing is begun while a
  copy or another operation runs.
- It is the size of the files, not the room they take on the drive. A file with several names
  (hard links) is counted once, and another drive mounted inside the folder is left out.
- A link to a folder shows `—`: links are not followed.
- Folders on a server or a phone, in the trash, in Recent and inside an archive are not
  added up and show `—`. Walking
  every folder of a network share can take minutes.

The preview pane gives the size of the folder under the cursor too, once it is known. To have
dashes for folders as before:

```toml
[general]
folder_sizes = false
```

## Hidden files

`.` (`ctrl+h`) shows or hides files whose names start with a dot. It is one switch for every tab
and pane, and the status bar says "hidden shown" while it is on. `[general] show_hidden = true`
starts DHD with them shown.

## Picking up where you left off

```toml
[general]
restore_tabs = true
```

With this, DHD started without a folder (from a launcher, say) opens the tabs and splits it
closed with, with the same tab in front. `dhd some/folder` always opens just that folder.

## Keeping up with changes

The folders on screen are watched: a file that appears or goes while you look is shown within
about a second. A tab in the background catches up when you turn to it. `ctrl+r` (`f5`) reads
the folder again by hand, in both panes of a split. While a file operation is running the lists wait until it ends.
