# Files and folders

Working on files: marking, copying and moving, links, making and renaming, the trash, undo,
archives, and properties. Keys are given as vim / conventional; [Keys](Keys.md) has the full
tables.

## What a key acts on

Every action on this page works on **the marked items, or the item under the cursor when
nothing is marked**.

| Keys | Does |
| --- | --- |
| `space` | mark or unmark the item under the cursor, and move down |
| `ctrl+a` | mark everything; with everything marked, unmark it all |
| `v` / `ctrl+shift+a` | turn the marks about: mark what is not marked, unmark what is |
| `*` / `ctrl+s` | mark the names that fit a pattern you type |
| `esc` | clear the marks |

With the mouse, `ctrl` and a click marks or unmarks the row clicked, and `shift` and a click
marks everything from the cursor to the row clicked. A plain click only moves the cursor; see
[Mouse](Mouse.md).

`*` asks "Mark names like:" in the status bar. What you type is matched against the names in
this folder, and whatever fits is added to the marks; nothing already marked is unmarked.
Capitals do not matter.

| You type | Marks |
| --- | --- |
| `*.txt` | every name ending in `.txt` |
| `IMG_????.jpg` | `IMG_` then any four characters, then `.jpg` |
| `[a-c]*` | names beginning with a, b or c; `[!a-c]*` for the rest |
| `report` | every name with `report` anywhere in it |

With a `*`, a `?` or a `[` in it, the pattern has to fit the whole name. Plain text fits any
part of one. "Mark by a pattern…" in the menu of a list's empty part does the same.

A marked row shows a tick in place of its icon. The status bar counts the marks and adds up the
sizes of the marked files ("3 marked (1.2 MiB)"); folders are not added up. Marks belong to the
pane they were made in, and going to another folder drops them.

`esc` clears one thing at a time: first a search highlight, then a filter, then the marks,
then whatever is waiting to be pasted.

## Copy, cut, paste

| Keys | Does |
| --- | --- |
| `y` / `ctrl+c` | copy ("yank"): remember these to paste later |
| `x` / `ctrl+x` | cut: remember these to move later |
| `p` / `ctrl+v` | paste into the folder you are in |

The status bar shows what is waiting: "2 yanked" ("2 copied" in the conventional keymap) or
"2 cut". It is shared by every tab and pane, so you copy in one folder, go to another any way
you like, and paste there. A copy can be pasted as many times as you want. A cut is used up
once everything has moved.

Pasting a copy into the folder it came from makes a duplicate, named `report (1).pdf`. A
name already as long as a name may be (255 bytes) gives up its end to the number, and keeps
its extension.

A file with gaps in it, as the image of a disk has, is copied gaps and all: the copy takes no
more room than the file does, however long the file says it is.

A copy of a link is a link to the same place. Of the things in a folder that are not files
at all: a named pipe or a socket is made again under its name, with nothing read from it, and
a device (what `/dev` is full of) is not copied, which DHD says.

`c p` (`ctrl+shift+c`) copies the path of what is marked or under the cursor as text, and `c n`
(`ctrl+alt+c`) its name: several go a line each.

### Other file managers

What you copy or cut also goes on the desktop's clipboard, so it can be pasted in another file
manager; and files copied or cut in another file manager can be pasted in DHD with the same
`p` (`ctrl+v`).

- **A paste means what was copied last.** If you copy in DHD and then copy other files
  somewhere else, a paste in DHD brings those, and DHD forgets its own.
- **A cut says it was a cut.** Other file managers move what DHD cut, and DHD moves what they
  cut. Once cut files have moved, the clipboard is emptied of them.
- **`esc` calls it off everywhere.** What you copied or cut and then let go of with `esc` is
  taken off the clipboard too, unless something else has been copied there since.
- **A paste goes where you asked for it.** The clipboard takes a moment to answer; the files
  land in the folder that was in front when you pressed the key.
- **Text is not files.** If the clipboard holds text, a path you copied with `c p` say, a paste
  still brings what you last copied or cut in DHD.
- Files that have gone since they were copied are not pasted: "What was copied is no longer
  there".

The files travel in the forms other programs expect: a list of `file://` addresses
(`text/uri-list`), GNOME's `x-special/gnome-copied-files`, KDE's mark for a cut, and the paths
as plain text, so a paste into a terminal or an editor gives the paths.

This needs a compositor that lets a program reach the clipboard without having the keyboard
(the `ext-data-control` protocol, or wlroots' older one), as clipboard managers do. Where
there is neither, copy and paste go on working inside DHD and nothing is said. It has not yet
been tried against a real desktop. To keep copy and paste inside DHD on purpose:

```toml
[general]
clipboard = false
```

To hand files to a program that does not paste files, drag them; see [Mouse](Mouse.md).

### When a name is taken

If something with the same name is already there, a dialog asks what to do before anything is
copied. One answer covers the whole paste.

| Answer | Key | What happens |
| --- | --- | --- |
| Keep both | `enter` or `k` | the newcomer gets a number: `report (1).pdf` |
| Replace | `r` | what was there goes to the trash, and the newcomer takes its name |
| Skip | `s` | what was there stays; only the things whose names were free are pasted |
| Cancel | `n`, `esc` or a click outside | nothing is pasted |

A folder pasted onto a folder with "Replace" is merged into it: what only the old folder held
stays, and only the files inside that clash are replaced. Nothing is deleted by a paste; what
gives way is in the trash.

Holding `enter` down does not answer the dialog. It waits for a fresh press.

### Pasting links

`P` (`ctrl+shift+v`) pastes links to what was copied or cut, in place of the things themselves.
Each is a symbolic link that says where its target is in full, so it still leads there if the
link is moved.

- Nothing happens to the targets, cut or not, and they stay copied: you can go on to paste
  them, or more links, somewhere else.
- A link whose name is taken goes in beside what is there under a numbered name,
  `report (1).pdf`. There is no question.
- The status bar says "Linked 2 items". Undo moves the links to the trash and leaves what they
  lead to alone.

"Paste as links" is in the menu of a list's empty part once something has been copied or cut in
DHD.

## New files and folders

| Keys | Does |
| --- | --- |
| `a` / `ctrl+shift+n` | new folder |
| `A` / `ctrl+alt+n` | new empty file |

Type a name and press `enter`. Both take a path, and make the folders on the way:

| You type at "New file:" | You get |
| --- | --- |
| `todo.txt` | the file |
| `notes/2026/plan.txt` | `notes`, `notes/2026` and the file in it |
| `drafts/` | a folder: a name ending in `/` is always a folder |

Nothing that is already there is written over. Undo takes back everything the one key press
made, the folders on the way included.

## Renaming

`r` (`f2`) asks for the new name in the status bar. The name is there to edit, with the part
before the extension selected, so typing replaces the name and keeps the ending. Rename will not
take a name that is already in use, and a name cannot have a `/` in it: moving is done with cut
and paste.

### Several at once

With two or more items marked, `r` opens the bulk rename dialog. It has two boxes, "Find" and
"Replace" (`tab` moves between them), and under them every old name beside the name it would
get. Nothing is renamed until you press `enter`.

**With "Find" empty**, "Replace" is a pattern for the whole name. The extension is kept.

| In "Replace" | Stands for |
| --- | --- |
| `{n}` | a count from 1, in the order of the list |
| `{n:03}` | the count padded with noughts: 001, 002 |
| `{name}` | the old name without its extension |
| `{ext}` | the old extension |

So `trip-{n:02}` turns `IMG_7.jpg`, `IMG_8.jpg` into `trip-01.jpg`, `trip-02.jpg`.

**With something in "Find"**, every match of it in each name is replaced by what is in
"Replace". "Find" is a regular expression, so `IMG_(\d+)` with `photo-$1` turns `IMG_7.jpg` into
`photo-7.jpg`. As in the folder search, lower-case text ignores capitals. The `{…}` pieces work
here too.

A name that would be invalid, used twice, or already taken in the folder is marked, and `enter`
is refused until it is put right. Names can be swapped or shifted along (`a` to `b` and `b` to
`a`) in one go. Nothing is ever written over.

## Trash and delete

| Keys | Does |
| --- | --- |
| `d` / `delete` | move to the trash, without asking |
| `D` / `shift+delete` | delete for good, after a yes or no question |

The trash is your desktop's: what DHD trashes shows up in other file managers' trash, and theirs
in DHD's. `u` straight after brings a trashed thing back.

In [Recent](Getting-around.md#recent-in-the-sidebar), the list of files opened lately, the
same two keys only leave a file out of the list: the file stays where it is. Nothing is
pasted, made, renamed or cut there either.

### Looking in the trash

`g b` (`ctrl+shift+b`) goes to the trash, and so does "Trash" at the foot of the places in the
sidebar. It is one list of everything in the trash of every drive, shown under the names the things had. It is
an ordinary file list: you can sort it, search it, mark things and see them in the preview. For
the item under the cursor the status bar says where it was and when it went.

| Keys | Does, in the trash |
| --- | --- |
| `R` / `ctrl+shift+r` | put back where it was |
| `d` or `D` / `delete` or `shift+delete` | delete for good, after asking |
| `y` / `ctrl+c` | copy, to paste somewhere else |
| `g X` / `ctrl+shift+delete` | empty the trash, after asking. This one works from any folder |

Something cannot be put back while its old place is taken by something of the same name; DHD
says so and leaves it in the trash.

Nothing is changed inside the trash: no pasting, new files, renaming, cutting, extracting or
compressing there. You can go into a trashed folder to look, but putting back and deleting are
done from the trash itself, on the whole folder.

If you list the sidebar's places yourself under `[sidebar]`, the trash is not added for you.
`g b` still goes there.

## Undo and redo

| Keys | Does |
| --- | --- |
| `u` / `ctrl+z` | take back the last file operation; again for the one before |
| `U` / `ctrl+shift+z` or `ctrl+y` | do again what was just taken back |

DHD remembers the last twenty operations of this run. Doing something new empties the redo list.

| Operation | Undo |
| --- | --- |
| Copy (paste of a copy) | moves what the copy made to the trash |
| Move (paste of a cut, a drag to another pane or onto a folder) | moves the things back |
| Paste as links | moves the links to the trash |
| Rename, bulk rename | gives the old names back |
| New file, new folder | moves what was made to the trash |
| Trash | restores from the trash |
| Put back from the trash | moves it to the trash again |
| Extract | moves what was unpacked to the trash |
| Extract and trash | moves what was unpacked to the trash, and brings the archive back from it |
| Compress | moves the archive to the trash |

**Undo never deletes.** Whatever an operation made goes to the trash, in case you have changed
it since.

**An undo that is stopped is not used up.** Putting a big folder back from another drive
takes as long as moving it there did, and `ctrl+c` (`shift+esc`) stops it as it stops anything. What it had
put back by then stays put back, and can be redone; what it had not got to is still there to
undo, with `u` again. The same goes for a redo.

What cannot be undone:

- Deleting for good, and deleting from or emptying the trash.
- "Extract to": the folder may have held other things before.
- A change to who may read, write or run something, made in its properties. Change it back
  there.
- What a paste **replaced**. Undo takes the pasted things away again, but the things they
  replaced stay in the trash for you to put back with `R`.
- Anything from before DHD was last closed.

## Archives

DHD packs and unpacks with `bsdtar` (from libarchive). Without it installed, these keys say so
in the status bar.

| Keys | Does |
| --- | --- |
| `e` / `ctrl+e` | extract here |
| `alt+e` / `ctrl+alt+e` | extract to a folder you name |
| `ctrl+e` / `alt+shift+e` | extract here, then move the archive to the trash |
| `E` / `ctrl+shift+e` | compress |

They act on the marked archives, or the one under the cursor. `enter` on an archive does none
of these: it [goes inside](#looking-inside-an-archive).

**Extract here** unpacks beside the archive, into a new folder named after it, so loose files
never scatter and nothing is written over. An archive that holds just one file or folder is
unpacked to that alone, without a folder round it.

**Extract and trash** does the same, and then moves the archive to the trash, so a folder of
downloads does not fill up with archives you have finished with. An archive goes only once
everything in it has come out: one that fails or is stopped part way stays where it is. The
status bar says what went, and `u` puts things as they were: the archive back, what came out
of it in the trash. It is in the menu on an archive as "Extract and trash the archive".

**Extract to** asks where. It offers a folder named after the archive: in the other pane's
folder when the view is split, otherwise in this one. Type any path in its place; `~` and `tab`
work as in "go to", and a folder that is not there is made. One archive's contents go straight
into the folder you name. Each of several archives gets a folder of its own inside it. Nothing
already in the folder is replaced: a file whose name is taken is left out, and the status bar
says how many were.

**Compress** asks for the archive's name, with the part before the ending selected. One item
lends the archive its name; several take the folder's. The ending decides the format:

`.zip` `.7z` `.tar` `.tar.gz` `.tgz` `.tar.bz2` `.tar.xz` `.tar.zst`

The ending offered comes from the config:

```toml
[general]
archive_format = "zip"
```

An existing file is never replaced.

These can be unpacked:

`.zip` `.7z` `.rar` `.tar` `.tar.gz` `.tgz` `.tar.bz2` `.tbz2` `.tar.xz` `.txz` `.tar.zst`
`.tzst` `.tar.lz` `.tar.lz4` `.jar` `.iso` `.deb` `.rpm` `.cab` `.cpio`

A file that is only compressed, such as `notes.gz`, is not treated as an archive. There is no
password prompt: an archive that needs one fails with `bsdtar`'s message.

The preview pane lists what is inside an archive without unpacking it.

### Looking inside an archive

`enter` (or `l`, or a double click) on an archive goes into it as if it were a folder. The path
bar goes on past the archive's name, `Downloads / photos.zip / 2024`, and the status bar says
"in an archive". Everything for getting around works: folders inside, back and forward, `h` to
come out again (the cursor lands on the archive), tabs, search, filter, sorting and marks.

What you can do in there:

- **Look.** The preview pane shows files inside as it shows any other, and `enter` on a file
  opens it. For both, DHD unpacks a copy of that one file to a place of its own and shows or
  opens the copy. The copy is read-only: changes made to it would not reach the archive.
  Files over 32 MiB are not unpacked just for a preview.
- **Copy things out.** Mark what you want, copy (`y` / `ctrl+c`), go to a real folder and paste.
  Folders come out whole. A name that is taken is asked about as for any paste, and `u` takes
  the copy back.

Nothing inside an archive is changed: there is no paste, rename, delete, cut or new file in
there, and the keys for those say so. Nor can things be dragged out or dropped in, and "open
with", the terminal, properties and the two finds need real files: copy out first, or extract
the archive.

- An archive inside an archive is not gone into: `enter` opens it with its application, from
  an unpacked copy.
- `.jar`, `.iso`, `.deb` and `.rpm` files are archives that are something else first: a
  program, a disc, a package. `enter` on one opens it as your desktop would. "Look inside" in
  its menu (right click, or `g m` / `shift+f10`) goes into it.
- An archive is read through once to list it, which for a large `.tar.gz` takes a moment the
  first time. One that takes more than a minute is given up on: extract it.
- When another program asks DHD for a file ([File dialogs](File-dialogs.md)), `enter` on an
  archive chooses it as a file.

To have `enter` start the application for archives as it used to:

```toml
[general]
archives = "open"
```

## Properties

`g i` (`alt+enter`) shows what there is to know about the item under the cursor, in a dialog
over the window. "Properties" at the foot of a file's right-click menu does the same. In an
empty folder it is the folder itself.

| Line | Says |
| --- | --- |
| Kind | file, folder, a link to a file or a folder, a link to something that is not there, or "Not a file" for a device, a socket or a pipe |
| Leads to | for a link, where it points |
| In | the folder it is in |
| Size | a file's size. For a folder the line is "Holds": the sizes of everything inside added up, and how many files and folders that is |
| Modified, Opened, Created | when. "Created" is left out where the file system does not keep it |
| Owner | the owner and the group |
| May | who may do what, as `rw-r--r--  (644)` |

What a folder holds is added up in the background, so the dialog is there at once and says
"Adding up…" until the sum arrives. Links inside are counted as themselves and not followed. A
folder that cannot be read is left out, and the line says how many were.

Under the lines are nine switches: Owner, Group and Others down the side, and Read, Write and
Run along the top. For a folder they read List, Change and Enter, which is what those three
mean there. A switch that is off says so: "No write".

| Keys | Does |
| --- | --- |
| `h` `j` `k` `l`, or the arrows | move over the switches |
| `tab` | the next switch |
| `space` or `x` | turn the switch the keyboard is on the other way |
| `esc`, `enter`, `q` or `n` | close |

A click on a switch changes it, and a click outside the dialog or on "Close" closes it.

**A switch acts at once.** There is no "apply", and `u` does not take it back: flip the switch
again. If the change is refused, because the file is not yours say, the reason is shown in the
dialog and nothing changes.

- For a link, the permissions shown and changed are those of what it leads to.
- In the trash the dialog opens, but the switches change nothing.
- **Several marked:** the dialog gives how many there are, the folder they are in, and what
  they hold between them. There are no switches.

There is no changing the owner or the group, and a folder's switches change the folder alone,
not what is inside it.

## Checksums

`g #` (`ctrl+alt+h`, or "SHA-256…" in the right-click menu) asks for a SHA-256 to check
against, for what is marked or under the cursor.

- **Paste the one the download page gives** and press `enter`: the status bar says
  "ubuntu.iso matches the checksum", or that it does NOT, with what the file's is. It may be
  pasted as pages and `sha256sum` print it: in capitals, with spaces about it, with the
  file's name after it.
- **Press `enter` with nothing typed** and the checksum is worked out and shown, a line for
  each file as `sha256sum` writes them (`y` copies it, `esc` puts it away, `g r` brings it
  back).
- With several files marked and a checksum pasted, the one that matches is named.

A big file takes as long as reading it does: it is a job like any other, with a bar, and it
can be [paused](#pausing) and [stopped](#stopping). A folder has no checksum; mark the files
in it. Nor has a device, a socket or a pipe: "only a file has a checksum".

## As administrator

Some folders are not yours to change: `/etc`, `/usr`, another person's home. A paste, a new
file or folder, a rename or a delete that is refused there for want of permission brings up a
question: **Do it as administrator?**

Say yes (`enter` or `y`) and your desktop asks for the administrator's password, as it does
when you install software. Given it, that one operation is done, and the status bar says so:
"Copied 1 item, as administrator". Say no (`n` or `esc`) and it stays refused.

What to know:

- **Only what was refused is done again.** Of ten files pasted where three were refused, the
  three are what the administrator copies.
- **A folder that got part of the way is finished where it is.** If a copy made the folder
  and some of what is in it before something inside was refused, the administrator goes on
  with that folder: what is already there is left, the rest is added. No second copy is made
  beside it.
- **`u` takes it back, as administrator.** A copy or a new file or folder is taken back by
  deleting what was made; a move or a rename by putting things back, and `U` does it again.
  Your desktop asks for the password again unless it still remembers it. A delete done as
  administrator cannot be taken back.
- **Nothing goes to the trash.** Moving to the trash is never done as administrator, since
  the administrator's trash is not yours. To remove something you may not, delete it for
  good (`D` / `shift+delete`), and say yes. The same holds for undo: taking back a copy
  deletes the copy for good.
- **Replacing deletes what was there.** A paste told to replace what is in the way is done as
  administrator too, and the question says so: what is replaced is not put in the trash, it
  is gone, and undo does not bring it back. What is there already with the same size and
  date as what would replace it is left as it is.
- **What it makes belongs to the administrator**, as anything made in such a folder does.
- **The password is remembered for about five minutes**, by your desktop, for the DHD window
  that asked. DHD does not see it and keeps nothing. This needs DHD's rule for polkit, which
  the package installs; installed with `dist/install.sh`, run `dist/admin-policy.sh enable`
  once ([Installing](Installing.md#remembering-the-administrators-password)). Without the
  rule everything works, and the password is asked for every time.
- Stopping works as for any long job (`ctrl+c` / `shift+esc`).

DHD's window never runs as administrator. The work is done by a small separate program,
`dhd-root`, which is started through polkit (`pkexec`), does the one thing it was handed, and
ends. So this needs polkit, and a polkit agent running to ask for the password: KDE Plasma
has one; on niri start one yourself (`polkit-kde-agent`, `polkit-gnome` or the like).

Not offered: anything in the trash, extracting and compressing, links, and renaming several
at once. Undoing something you did yourself, in a folder that has since been closed to you,
is refused and not offered either. To never be asked:

```toml
[general]
offer_admin = false
```

## Long jobs

Copying, moving, deleting, extracting and compressing run in the background, so the window
stays usable. While one runs the status bar shows how far it is:

```
Copying 2 of 5 (1.3 GiB)…  ·  ctrl+c to stop
```

With more than one running it shows the newest and "+1 more".

### The panel

A job that has run for two seconds gets more room: a panel comes up in the bottom right corner
of the window, over the files, and lists what is running. (`jobs_position` under `[theme]`
puts it [somewhere else](Themes.md#where-things-come-up).)

```
Copying 3 of 12 to Backup                    ×
holiday-2024-part-two.mp4
━━━━━━━━━━━━━━━━━━━━────────────────      53%
2.1 GiB of 3.9 GiB  ·  84.0 MiB/s  ·  22 s left
```

For each job it says what is being done and where to, the file it is on, how far along it
is, how fast it is going and how long is left. It shows the newest four, and how many more
there are. It never takes the keyboard: go on browsing, and it goes when the last job ends.

- **The bar and the percentage** are a share of the bytes for a copy, a move to another
  drive, or a checksum: what there is to read is added up before the first file is. For anything else they
  are a share of the items: 10 of 40 deleted is 25%.
- **A piece of the bar going from side to side** means there is no telling: one archive being
  unpacked, one big folder being deleted. A copy from a server or a phone has it too when it
  is of a folder, which would have to be read through twice to be added up.
- **The ×** beside a job stops that one. `ctrl+c` (`shift+esc`) stops the newest, and
  `ctrl+z` (`ctrl+alt+p`) [pauses](#pausing) it.
- `, o` (`ctrl+shift+j`) puts the panel away, and brings it back, sooner than two seconds if
  you like. Put away, it stays away until everything running has ended.

```toml
[general]
progress_panel = true     # false: only when its key asks for it
progress_after = 2        # seconds a job runs before it is shown; 0 for at once
```

### When DHD is out of sight

When the window is not the one in front, a job that has run for those two seconds is shown
by the desktop too, so there is always somewhere to see how it is going:

- **On Plasma** it is a job in the notifications, exactly as Dolphin's copies are: a popup
  with a bar, the speed and the time left, a stop button, and the progress on DHD's entry in
  the task bar. When it ends, the popup says what came of it, with a button to open the
  folder things went to.
- **Elsewhere** (niri with mako, dunst or swaync, say) it is a notification that is brought up
  to date once a second, with a bar where the program draws one and a "Stop" action where it
  has actions. When the job ends it is replaced by what came of it.

Once the desktop is showing a job it goes on doing so until the job ends, wherever DHD's
window is by then. The stop button there does what `ctrl+c` (`shift+esc`) does here.

This is the one thing in the file manager's day that needs a program kept on the desktop's
bus, so it is done by `dhd-portal`, started as `dhd-portal --progress` the first time there
is something to show. It has to be installed beside `dhd`, as `dist/install.sh` and the
package leave it. To turn it off:

```toml
[general]
desktop_progress = false
```

### Stopping

`ctrl+c` (`shift+esc` in the conventional keymap) stops the newest job. Plain `esc` does not, so
clearing a search can never stop a copy by accident.

- A stopped copy removes the item it was half-way through, also where that is the copy of a
  folder that may not be written to. Items already done stay.
- A stopped move keeps the cut, so you can paste again to finish it.
- A stopped extract or compress leaves nothing behind.

### Pausing

`ctrl+z` (`ctrl+alt+p`) pauses the newest job, and the same key lets it go on: for when a big
copy is slowing down something else that wants the drive or the network for a minute.

- It waits where it is, in the middle of a file if that is where it was. Nothing is undone
  and nothing is left to tidy: let go on, it carries on from the same byte.
- The panel and the status bar say "paused" and give no speed.
- Extracting and compressing pause too, and so do undo and redo, renaming several at once,
  checksums, and what is done as administrator.
- A paused job can be stopped (`ctrl+c` / `shift+esc`); it stops as any other does.
- While anything is paused the lists do not bring themselves up to date, as while anything
  runs. `ctrl+r` (`f5`) does it by hand.
- DHD does not quit with a job paused, as it does not with one running: let it go on, or
  stop it.

The key pauses the newest job. With one paused already, it lets that one go on, whatever has
been started since, so a paused job is never out of reach behind a newer one.

### When the drive fills up, or goes

A copy that cannot go on (no room left, a stick pulled out, a server gone quiet) says which
thing it failed on and why, in the status bar, and carries on with the others.

The status bar has room for the first thing that went wrong. `g r` (`ctrl+shift+l`) lists
all of them, each with why: what failed, what was left out of a folder, and what was left
part-made. It is read as the output of a program is (`j` `k` to move, `y` to copy it, `esc`
to put it away) and is kept until another operation leaves something undone, or a checksum
is worked out.

- **A file is all there or not there.** One that was part-written when it went wrong is taken
  away again, so nothing under a file's name is ever less than the file.
- **A folder is left as far as it got**, every file in it whole.
- **`g f` (`ctrl+alt+g`) goes on with it**, once there is room again or the drive is back:
  what is there already is left as it is, what is missing is added, and what never began is
  begun. The status bar says so when there is something to go on with. It is one copy when
  it is done, and undone as one. Pasting again instead makes a second copy beside the
  first, `Photos (1)`; and starting any other copy or move lets this one go. If going on
  fails again, or you stop it, `g f` goes on once more from where that got to.
- **After "Replace", what went across already is left alone.** Going on puts nothing in
  the trash a second time: a file that is there with the length and the date of the one
  coming is taken to be the one that went across the first time, and stays. That is how
  it differs from pasting again with Replace, which replaces everything whatever it is.
  A move reads both files through before it takes the one it came from away. Undo takes
  the two tries back one at a time.
- **A move takes nothing away until all of it is across.** What failed is still where it was.
- **Permissions stay behind where the drive has none.** A stick or a card in FAT, and a phone,
  cannot be told who may read or run a file. The files go across all the same and get what
  the drive gives everything. Dates are kept as near as the drive can write them, which in
  FAT is to two seconds.

### What a drive cannot keep

A stick or a card in FAT or exFAT has no links and no pipes, and no room for some names: one
with any of `? : * " \ < > |` or a line break in it, one that is not text and, in FAT, one
that ends in a space. Nothing of the kind can be made there, by anyone.

- **A folder goes without them.** Everything else in it is copied, and the status bar says
  how many things were left out and what the first was: "Copied 1 item, leaving out 2 things
  inside: …/Photos/latest: a link cannot be kept there". `g r` lists them all. The originals
  are where they were.
- **One by itself fails**, saying the same, and what was pasted with it carries on.
- **A move of a folder that cannot all be kept there moves none of it.** A move that left
  half a folder behind would be two halves to look after, so the folder stays where it was,
  whole, and nothing of it is left on the drive. Copy it instead, and what can go will.
- **The administrator is not offered.** No password gets a link onto such a drive.
- **Two names that differ only in capitals** are one name there. The second to arrive is
  kept beside the first, as `notes (1).txt`.

### When it ends

A job the desktop was showing ends there, as above. Any other job that ran for five seconds
or more and ends while DHD's window is not the one in front gets a notification: "Copying
finished" and under it what the status bar says, or "finished with problems" when something
failed. That covers a job that ended just as you looked away, and every job when
`desktop_progress` is off or `dhd-portal` is not there. Nothing is sent for a window you are
looking at. This needs `notify-send` (libnotify) installed and something that shows
notifications, as Plasma does; on niri that is a program such as mako or swaync. To change the
five seconds or turn it off:

```toml
[general]
notify = true
notify_after = 5
```

The window will not close while a job runs. Quit, closing the last tab and the close button all
say "Still working" and wait.

Copies keep permissions and the date the original was last modified, for files and folders
alike: a copy of an old photo is still an old photo.
