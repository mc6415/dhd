# First steps

Your first ten minutes with DHD: what the window is made of, how to move about and open things,
and how to find a key you do not know yet. It assumes DHD is installed; see
[Installing](Installing.md) if it is not.

## Starting it

```sh
dhd                 # the folder you are in
dhd ~/Projects      # that folder
dhd a b c           # one tab for each folder
dhd notes/todo.txt  # the file's folder, with the cursor on the file
```

Started from a launcher, DHD opens the folder the launcher starts it in, which is usually your
home folder.

## The window

From top to bottom:

| Part | What it is |
| --- | --- |
| Header | Back, forward and up buttons, then the path of the folder you are in as a row of steps. Each step is a button. Your home folder shows as "Home", the trash as "Trash" and the files opened lately as "Recent". The header is also the title bar: drag it to move the window. |
| Tab bar | Only there once you have two tabs. |
| Sidebar | Your places (Home, Desktop, Documents, Downloads, Music, Pictures, Videos, Root, Recent, Trash), then bookmarks, then drives and network locations when there are any. |
| File list | The folder's contents: name, size, date modified. A narrow list drops the date, then the size, so names stay readable. |
| Preview | What the cursor is on: its kind, size, date and permissions, and under them the start of a text file, a picture, the names in a folder, and so on. |
| Status bar | On the left, the last thing DHD did, or a question it is asking. On the right, the keys you have pressed so far and facts about the folder: how many items, how many marked, what is waiting to be pasted, free space. |

The row with the highlight is under the **cursor**. Nearly every key acts on that row, or on the
rows you have **marked** if there are any.

Which panes there are, their order and their widths are yours to choose: see `[layout]` in
[Configuration](Configuration.md).

## Moving about

These are the vim keys, which DHD starts with. The arrow keys work as well.

| Keys | Does |
| --- | --- |
| `j` `k`, or `down` `up` | move the cursor |
| `l`, `right` or `enter` | open: go into a folder, or open a file |
| `h`, `left` or `backspace` | go up to the parent folder |
| `g g`, `G` | first item, last item |
| `ctrl+d`, `ctrl+u` | a page down, a page up |
| `H`, `L` | back and forward through where you have been |
| `g h` | home |

`g g` is two keys, one after the other. Keys written with a `+` are held together.

A number typed first goes that far, as in vim: `5 j` moves five down, `3 k` three up, and
`12 G` goes to the twelfth item. `, #` numbers the entries, so that you can see how far to
go. See [Keys](Keys.md#a-number-first).

## Opening things

`enter` on a file opens it with the application your desktop uses for that kind of file. `O`
lets you pick another one. A program is not started without asking first.
[Opening things](Opening-things.md) has the details.

## Finding a key: the command palette

Press `:`. A list of everything DHD can do comes up, each with its keys. Type a few letters to
narrow it (`ren` finds "Rename"), move with the arrows, and press `enter` to do it or `esc` to
leave. You never need to remember a key to use an action: the palette runs it, and reminds you
of the key for next time.

## Key hints

Many keys come in pairs that start the same way: `g h`, `g p`, `g d`. Press `g` and wait a
moment. A small panel in a corner of the window lists every key that can follow and what it
does. The same works for `,` (sorting) and `c`.

The wait is there so that keys you type from memory do not bring the panel up. `[general]
key_hint_delay` changes it and `key_hints = false` turns the panel off. `hints_position`
under `[theme]` says which corner, or side, it comes up in.

## A few things to try

1. `space` on two or three files to mark them, then `y` to copy them.
2. `a`, type a name, `enter`: a new folder. Go into it with `l` and press `p` to paste.
3. `u` takes the paste back. `U` does it again.
4. `/`, type part of a name: the cursor jumps to the first match as you type.
5. `w` splits the view into two panes; `tab` moves between them; `w` again closes the split.
6. `T` lists the themes. Move through the list and the window changes as you go.
7. Right-click a file. The menu lists what can be done with it, each item with its key.

## If you would rather not use vim keys

DHD has a second set of keys, with arrows, `ctrl+c` `ctrl+x` `ctrl+v`, `delete`, `f2` and `f5`,
as in most desktop file managers. Put this in `~/.config/dhd/config.toml`:

```toml
[keymap]
preset = "conventional"
```

The change applies at once, without restarting. [Keys](Keys.md) lists both sets side by side.
In the conventional set the command palette is on `ctrl+shift+p`.

## Where to go next

- [Getting around](Getting-around.md): tabs, panes, search, bookmarks, going straight to a
  folder.
- [Files and folders](Files-and-folders.md): copying, renaming, the trash, undo, archives.
- [Opening things](Opening-things.md): applications, programs, the terminal, previews.
- [Mouse](Mouse.md): everything the mouse does.
- [Drives and servers](Drives-and-servers.md): USB sticks, other disks, network shares.
- [Keys](Keys.md): every action and its keys, and how to change them.
- [Configuration](Configuration.md) and [Themes](Themes.md): making it yours.
