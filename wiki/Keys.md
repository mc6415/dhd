# Keys

Every action DHD has, with the name it goes by in the config file and its keys in both keymaps.
The second half of the page says how to change them.

You do not have to learn this page. The command palette (`:`, or `ctrl+shift+p` in the
conventional keymap) lists every action with the keys it has right now, your own changes
included, and pressing the first key of a pair and waiting shows what can follow it.

## Reading the tables

- `g g` is two keys pressed one after the other. `ctrl+d` is two keys held together.
- A capital letter is the letter with shift: `G` is `shift+g`.
- Where an action has several keys they are separated by commas.
- **Vim** is the keymap DHD starts with. **Conventional** is the one you get with
  `[keymap] preset = "conventional"`.

## Moving the cursor

| Action | Does | Vim | Conventional |
| --- | --- | --- | --- |
| `cursor_down` | Move down | `j`, `down` | `down` |
| `cursor_up` | Move up | `k`, `up` | `up` |
| `cursor_top` | Go to the first item | `g g`, `home` | `home` |
| `cursor_bottom` | Go to the last item | `G`, `end` | `end` |
| `page_down` | A page down | `ctrl+d`, `pagedown` | `pagedown` |
| `page_up` | A page up | `ctrl+u`, `pageup` | `pageup` |
| `cursor_left` | Move left, in a [grid](Getting-around.md#the-grid). Nothing in a list | | `left` |
| `cursor_right` | Move right, in a grid. Nothing in a list | | `right` |
| `left_or_parent` | In a grid, move left. In a list, go up to the parent folder | `h`, `left` | |
| `right_or_open` | In a grid, move right. In a list, go into the folder or open the file | `l`, `right` | |

### A number first

Type a number and then one of these keys, as in vim, and it goes that far:

| Keys | Does |
| --- | --- |
| `5 j`, `5 down` | five down; `5 k` or `5 up`, five up |
| `3 ctrl+d` | three pages down; `3 ctrl+u`, three up |
| `12 G`, `12 g g` | to the twelfth item |
| `4 l`, `4 h` | in a grid, four along the row |

- The number shows at the right of the status bar while it waits for its key. `esc` takes it
  back and does nothing else.
- `, #` (`ctrl+alt+l`) numbers the entries so that there is nothing to count by eye: each has
  how far it is from the cursor, and the one under the cursor its place in the list, which is
  the number for `G`. Press it again for places counted from the top, and again for none.
  `numbers` under `[layout]` in the [config](Configuration.md#layout) says how DHD starts.
- Further than there is to go stops at the first or the last item.
- It works in both keymaps: `5 down` and `12 home` in the conventional one.
- Any other key is done once and the number is dropped. `5 d` trashes one thing, not five.
- A digit you bind to something yourself is that, and no longer begins a number.

## Going places

| Action | Does | Vim | Conventional |
| --- | --- | --- | --- |
| `open` | Go into the folder under the cursor, or open the file | `enter` (and `l`, `right` in a list) | `enter` |
| `parent_dir` | Go up to the parent folder | `backspace` (and `h`, `left` in a list) | `backspace`, `alt+up` |
| `back` | Go back to where you were | `H` | `alt+left` |
| `forward` | Go forward again | `L` | `alt+right` |
| `go_home` | Go to your home folder | `g h` | `alt+home` |
| `go_to` | Go to a folder by typing its path | `g l`, `ctrl+l` | `ctrl+l` |
| `places` | Pick a place or bookmark from a list | `g p` | `ctrl+b` |
| `devices` | Pick a drive or server from a list | `g d` | `ctrl+shift+d` |
| `connect` | Connect to a server by its address | `g c` | `ctrl+k` |
| `eject` | Unmount or eject the drive this folder is on | `g e` | `ctrl+shift+u` |
| `go_trash` | Go to the trash | `g b` | `ctrl+shift+b` |
| `go_recent` | Go to the files opened lately, as a list to work from | `g L` | `ctrl+shift+h` |
| `bookmark` | Bookmark this folder, or remove its bookmark | `b` | `ctrl+d` |
| `set_letter` | Give this folder a letter to come back by | `m` then the letter | `ctrl+shift+m` then the letter |
| `go_to_letter` | Go to the folder that has a letter | `'` then the letter | `ctrl+m` then the letter |
| `jump` | Pick from the folders you have visited | `z` | `ctrl+g` |
| `recent` | Pick from the files opened lately, and go to one | `g R` | `ctrl+alt+r` |
| `find_file` | Find a file or folder under this one by typing part of its name | `f` | `ctrl+p` |
| `find_in_files` | Search inside the files under this folder for some text | `g /` | `ctrl+shift+f` |

## Searching this folder

| Action | Does | Vim | Conventional |
| --- | --- | --- | --- |
| `search` | Search the names in this folder as you type | `/` | `ctrl+f` |
| `search_next` | Go to the next match | `n` | `f3` |
| `search_prev` | Go to the previous match | `N` | `shift+f3` |
| `filter` | Show only the names that have what you type in them | `, f` | `ctrl+i` |

## Marking

| Action | Does | Vim | Conventional |
| --- | --- | --- | --- |
| `toggle_mark` | Mark or unmark the item under the cursor, and move down | `space` | `space` |
| `mark_all` | Mark everything; with everything marked, unmark it all | `ctrl+a` | `ctrl+a` |
| `invert_marks` | Mark what is not marked, and unmark what is | `v` | `ctrl+shift+a` |
| `mark_pattern` | Mark the names that fit a pattern you type, such as `*.txt` | `*` | `ctrl+s` |

## Files and folders

| Action | Does | Vim | Conventional |
| --- | --- | --- | --- |
| `yank` | Copy: remember what is marked, to paste later | `y` | `ctrl+c` |
| `cut` | Cut: remember what is marked, to move later | `x` | `ctrl+x` |
| `paste` | Paste what was copied or cut, here or in another file manager, into this folder | `p` | `ctrl+v` |
| `paste_link` | Paste links to what was copied or cut, in place of the things themselves | `P` | `ctrl+shift+v` |
| `copy_path` | Copy the path to the clipboard, as text | `c p` | `ctrl+shift+c` |
| `copy_name` | Copy the name to the clipboard, as text | `c n` | `ctrl+alt+c` |
| `rename` | Rename; with two or more marked, rename them together | `r` | `f2` |
| `new_dir` | New folder | `a` | `ctrl+shift+n` |
| `new_file` | New empty file | `A` | `ctrl+alt+n` |
| `trash` | Move to the trash | `d` | `delete` |
| `delete` | Delete for good, after asking | `D` | `shift+delete` |
| `restore` | In the trash: put back where it was | `R` | `ctrl+shift+r` |
| `empty_trash` | Empty the trash, after asking | `g X` | `ctrl+shift+delete` |
| `undo` | Undo the last file operation | `u` | `ctrl+z` |
| `redo` | Redo what was undone | `U` | `ctrl+shift+z`, `ctrl+y` |
| `extract` | Extract an archive beside itself | `e` | `ctrl+e` |
| `extract_to` | Extract an archive to a folder you name | `alt+e` | `ctrl+alt+e` |
| `extract_trash` | Extract an archive beside itself, then move the archive to the trash | `ctrl+e` | `alt+shift+e` |
| `compress` | Pack what is marked into an archive | `E` | `ctrl+shift+e` |
| `properties` | Properties: size, dates, owner, and who may do what | `g i` | `alt+enter` |
| `checksum` | SHA-256 of what is marked or under the cursor: work it out, or check it against one you paste | `g #` | `ctrl+alt+h` |

## Opening

| Action | Does | Vim | Conventional |
| --- | --- | --- | --- |
| `open_with` | Open with an application you pick | `O` | `ctrl+shift+o` |
| `open_folder_with` | Open this folder with an application (an editor, say) | `g o` | `ctrl+alt+o` |
| `terminal` | Open a terminal in this folder | `g s` | `shift+f4` |
| `menu` | The menu for what is under the cursor | `g m` | `shift+f10` |

## Tabs and panes

| Action | Does | Vim | Conventional |
| --- | --- | --- | --- |
| `new_tab` | New tab, on the folder you are in | `t` | `ctrl+t` |
| `close_tab` | Close the tab; the last one closes the window | `ctrl+w` | `ctrl+w` |
| `next_tab` | Next tab | `g t`, `]` | `ctrl+tab` |
| `prev_tab` | Previous tab | `g T`, `[` | `ctrl+shift+tab` |
| `toggle_split` | Split the view into two panes, or back into one | `w` | `f6` |
| `switch_pane` | Move to the other pane | `tab` | `tab` |
| `compare` | Mark, in each pane, what the other lacks or has older | `g =` | `ctrl+alt+m` |

## The view

| Action | Does | Vim | Conventional |
| --- | --- | --- | --- |
| `toggle_hidden` | Show or hide hidden files | `.` | `ctrl+h` |
| `toggle_preview` | Show or hide the preview pane, for this run | `, p` | `f11` |
| `toggle_grid` | Show this folder as a grid of icons, or as a list again | `, g` | `ctrl+shift+g` |
| `toggle_numbers` | Number the entries of a list: from the cursor, from the top, or not at all. For this run | `, #` | `ctrl+alt+l` |
| `grid_bigger` | Bigger icons in the grid; the size is remembered | `+`, `=` | `ctrl++`, `ctrl+=` |
| `grid_smaller` | Smaller icons in the grid; the size is remembered | `-` | `ctrl+-` |
| `sort_name` | Sort by name; again to turn it round | `, n` | `ctrl+1` |
| `sort_size` | Sort by size; again to turn it round | `, s` | `ctrl+2` |
| `sort_modified` | Sort by date modified; again to turn it round | `, m` | `ctrl+3` |
| `sort_reverse` | Turn the sort order round | `, r` | `ctrl+0` |
| `refresh` | Read the folder again, in both panes of a split | `ctrl+r` | `f5` |
| `themes` | Choose a theme | `T` | `ctrl+alt+t` |

## Everything else

| Action | Does | Vim | Conventional |
| --- | --- | --- | --- |
| `command_palette` | List every action, and run one | `:` | `ctrl+shift+p` |
| `toggle_progress` | Show or hide the panel of running operations | `, o` | `ctrl+shift+j` |
| `results` | Show all that the last operation failed on or left out | `g r` | `ctrl+shift+l` |
| `go_on` | Go on with what the last copy or move did not finish | `g f` | `ctrl+alt+g` |
| `pause` | Pause the file operation that is running, or let it go on | `ctrl+z` | `ctrl+alt+p` |
| `stop` | Stop the file operation that is running; with none, the newest program a plugin left running | `ctrl+c` | `shift+esc` |
| `cancel` | Clear one thing: the search, then the filter, then the marks, then what was copied or cut | `esc` | `esc` |
| `quit` | Quit | `q` | `ctrl+q` |
| `choose` | When picking for another program: choose this | `ctrl+enter` | `ctrl+enter` |
| `next_filter` | When picking for another program: show the next file type | `alt+f` | `alt+f` |

The last two only do something when DHD is acting as another program's Open or Save dialog; see
[File dialogs](File-dialogs.md).

## Keys that are not in the keymap

Some keys belong to what is on screen and cannot be rebound.

| Where | Keys |
| --- | --- |
| A text prompt (rename, new folder, go to, search, mark by a pattern) | `enter` accepts, `esc` leaves. In "go to" and "extract to", `tab` completes a folder's name |
| A yes or no question in the status bar | `y` or `enter` for yes, `n` or `esc` for no |
| The "run this program?" dialog | `enter` or `y` runs it, `t` runs it in a terminal, `o` opens a script as text, `n` or `esc` leaves it |
| The "already there" dialog when pasting | `enter` or `k` keeps both, `r` replaces, `s` skips, `n` or `esc` cancels |
| A list to pick from (palette, find, jump, themes, open with) | `down` `up`, `ctrl+n` `ctrl+p`, or `tab` `shift+tab` move; `enter` chooses; `esc` leaves; anything else is typed into the filter |
| A menu | `j` `k` or the arrows move (`tab` moves down), `enter`, `l`, `right` or `space` chooses, any other key puts it away |
| Properties | `h` `j` `k` `l` or the arrows move over the nine switches, `tab` goes to the next, `space` or `x` changes the one the keyboard is on, `esc`, `enter`, `q` or `n` closes |
| Bulk rename | `tab` moves between "Find" and "Replace", `enter` renames, `esc` leaves |
| The list of what an operation failed on (`g r`), and what a plugin's program printed | `j` `k` or the arrows scroll; `space` or `pagedown`, and `pageup`, by the page; `g` or `home`, `G` or `end`, to either end; `y` copies the text; `q` or `esc` closes; `ctrl+c` stops a program that is still running |
| The "Connect to:" prompt | `up` and `down` go through the servers connected to before |
| After `m` or `'` | the letter or digit itself; `esc` leaves |

## Changing keys

Keys live in the `[keymap]` table of `~/.config/dhd/config.toml`. Edits apply while DHD runs.

Pick the set to start from:

```toml
[keymap]
preset = "vim"            # or "conventional"
```

Then add your own on top, under `[keymap.bind]`. Each line is `"keys" = "action"`:

```toml
[keymap.bind]
"ctrl+q" = "quit"         # a second key for quit
"g w" = "go_to"           # a two-key sequence
"f4" = "terminal"
"q" = "none"              # take the preset's q away
```

What you bind is added to the preset. The preset's own key for that action still works unless
you take it away with `"none"`.

### Writing a key

- A character stands for itself: `j`, `G`, `.`, `/`, `'`.
- Other keys go by name: `enter` (or `return`), `esc` (or `escape`), `backspace`, `delete` (or
  `del`), `tab`, `space`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup` (or `pgup`),
  `pagedown` (or `pgdn`), and `f1` to `f24`.
- Put `ctrl+`, `alt+` or `shift+` in front for modifiers, in any combination: `ctrl+shift+n`.
- Shift with a letter is the capital: `shift+g` and `G` are the same key.
- A sequence is its keys with spaces between them: `"g g"`, `", n"`.
- The digits are bound to nothing, so that [a number can come first](#a-number-first). Bind
  one (`"1" = "sort_name"`) and it stops beginning numbers.

### What can go wrong

DHD keeps going with the bindings that are right, and shows the first problem in the status bar
when the config is read. `dhd --check` in a terminal lists them all.

- **An unknown action or key.** That line is skipped.
- **A key that hides a sequence.** If `g` on its own is bound, `g g` and every other `g`
  sequence could never be typed. DHD says which binding "can never fire". Take one of the two
  away.

### Plugin commands

A command that a plugin adds is bound by its name, the same way as an action. This gives the
example plugin `templates.lua` a key of your choosing:

```toml
[keymap.bind]
"ctrl+n" = "new-from-template"
```

A plugin may suggest a key of its own. It gets it only if the key is free: the preset and your
own bindings come first. See [Plugins](Plugins.md).
