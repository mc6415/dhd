# Opening things

What happens when you open a file, how to choose the application, how programs are run, the
terminal, copying paths, and what the preview pane shows. Keys are given as vim / conventional;
[Keys](Keys.md) has the full tables.

## Opening a file

`enter` (or `l`, `right`, or a double click) on a file hands it to your desktop, which opens it
with the application it uses for that kind of file: the same one a double click in any other
file manager would start. DHD does this through the desktop's opener (`xdg-open`, from
`xdg-utils`), so that needs to be installed.

The status bar says "Opened …" when the file has been handed over. DHD does not wait for the
application and does not change which application is the default.

What is opened, here or with "open with", and a program that is run, is noted for the list of
files opened lately; see [Getting around](Getting-around.md#files-opened-lately).

On a folder, the same keys go into it. On an archive they go into it too, as if it were a
folder: see [Looking inside an archive](Files-and-folders.md#looking-inside-an-archive).
"Open with" still starts the application for archives.

## Open with

`O` (`ctrl+shift+o`) lists the applications that can open the file under the cursor. Type to
narrow the list, `enter` to start the one you want.

The order is:

1. the desktop's default for this kind of file, marked "default";
2. the applications you picked here before for this kind, the last used first, marked "last
   used" and "used before" (DHD remembers three per kind);
3. the other applications that say they take this kind;
4. every other application installed, marked "other application".

With several files marked, the application is started on all of them. One that takes a list of
files gets them in one go; one that takes a single file is started once for each. The kind of
the first marked file decides which applications are offered.

The kind of a file goes by its name, through the desktop's shared list of file types. The
applications come from the same `.desktop` files and `mimeapps.list` your desktop reads.

Choosing here does not change the desktop's default. It only moves your choice up this list for
next time. The list is kept in `~/.local/state/dhd/open-with`.

## Open this folder with

`g o` (`ctrl+alt+o`) does the same for the folder you are in, whatever the cursor is on. This is
the quick way to open a project in an editor or IDE: go to the folder, `g o`, pick the editor.
The applications you used before for folders lead the list.

## Programs

Opening a program does not hand it to the desktop, which on KDE refuses to start it and
elsewhere opens it in a text editor. DHD runs it itself, and asks first.

These count as programs:

| Kind | How DHD knows |
| --- | --- |
| A compiled program | by how the file starts, not by its name. Libraries (`.so`) are left out |
| An AppImage | the same way |
| A script | it starts with `#!` **and** is marked as runnable. A script that is not marked is a text file and opens as one |
| A launcher | a `.desktop` file that starts an application |

A photo on a USB stick where every file is marked as runnable is still a photo.

### The question

A dialog comes up over the window, with what the thing is and where it is. For a launcher it
shows the command the launcher would run.

| Answer | Key | What happens |
| --- | --- | --- |
| Run | `enter` or `y` | it is started |
| In a terminal | `t` | it is started in a terminal, which stays open afterwards until you press enter, so you can read what it wrote |
| Open as text | `o` | scripts only: open it in your editor |
| No | `n`, `esc` or a click outside | nothing |

A program or script is started in the folder it is in. A launcher is started in the folder it
names, if it names one, and in a terminal if it asks for one.

A compiled program that is not yet marked as runnable, as a freshly downloaded AppImage is not,
can still be run from here: saying yes marks it first. The dialog tells you when that is the
case.

Holding `enter` down a moment too long on a program does not answer the dialog it has just
raised. It waits for a fresh press.

### Without the question

```toml
[general]
programs = "ask"    # the default
```

| Value | Opening a program |
| --- | --- |
| `"ask"` | asks first |
| `"run"` | runs it. One that is not yet marked as runnable is still asked about |
| `"open"` | hands it to the desktop like any other file |

## A terminal here

`g s` (`shift+f4`) opens a terminal in the folder you are in.

Which terminal:

1. what `[general] terminal` names, if anything. It can carry arguments;
2. else what the `TERMINAL` environment variable names;
3. else the first of these that is installed: `xdg-terminal-exec`, `kitty`, `foot`, `ghostty`,
   `alacritty`, `wezterm`, `konsole`, `gnome-terminal`.

```toml
[general]
terminal = "kitty --single-instance"
```

The same choice is used for "In a terminal" when running a program. There DHD has to hand the
terminal a command, and terminals differ in how they take one: `xdg-terminal-exec`, `kitty` and
`foot` take it as plain words, `gnome-terminal`, `ptyxis` and `kgx` after `--`, and every other
terminal after `-e`.

If none is found the status bar says so and asks you to name one in the config.

## Copying a path

`c p` (`ctrl+shift+c`) puts the path of the item under the cursor on the clipboard, as text.
With several marked, it copies all their paths, one a line. In an empty folder it copies the
folder's own path.

`c n` (`ctrl+alt+c`) does the same with the name alone: `notes.txt`, not the folders that lead
to it.

## The preview pane

The pane on the right shows the item under the cursor. At the top are its name and a few facts:

| Fact | Shown for |
| --- | --- |
| Kind | file, folder, link, or link to folder |
| Contains | folders: how many items |
| Size | files; folders, once [their sizes are added up](Getting-around.md#folder-sizes) |
| Picture | pictures: width × height |
| Modified | everything. In Recent it reads "Opened": when the file was last opened |
| Mode | everything: the permissions, as `ls -l` writes them |
| Target | links: where they point |

Under them comes the preview itself:

| What it is | What you see | Needs |
| --- | --- | --- |
| A folder | the names in it, sorted as its list would be (the first 500) | |
| Text or code | the start of the file, coloured if DHD knows the language | |
| A picture: `png` `jpg` `jpeg` `gif` `webp` `bmp` `ico` `tif` `tiff` `qoi` | the picture | |
| A drawing: `svg` | the drawing, as large as the pane; one that cannot be drawn, or is over 4 MiB, is shown as its text | |
| A PDF | its first page | `pdftoppm`, from poppler |
| A video: `mkv` `mp4` `m4v` `webm` `mov` `avi` `mpg` `mpeg` `wmv` `flv` `ogv` | a frame from a little way in | `ffmpegthumbnailer` |
| An archive | the paths inside it | `bsdtar` |
| Anything else | text if it reads as text, a picture if it starts like one, otherwise "Binary file" | |

When one of the helper programs is missing, the preview says so. A helper that takes longer
than five seconds is given up on.

A text preview is the first 400 lines, or the first 256 KiB if that comes sooner. Very long
lines are cut at 400 characters, so a minified file does not swamp the pane. Code is coloured
going by the file's name, or by its first line when the name says nothing (`#!/bin/sh`). The
colours come from the `[theme] syntax` setting; see [Themes](Themes.md).

A link is previewed as what it points at. Pipes, sockets and devices are not read. An SVG can
name other files to show inside it; those are not read, so that looking at one file opens that
file alone. Pictures written into the SVG itself are shown.

Previews are worked out in the background, so moving the cursor never waits for one. A few
recent ones are kept ready for going back and forth.

Plugins can supply previews of their own for kinds of file DHD does not know; see
[Plugins](Plugins.md).

### Hiding it, moving it, resizing it

The preview is one of the three panes in `[layout]`:

```toml
[layout]
panes = ["sidebar", "files", "preview"]   # leave "preview" out to hide it
preview_width = 300
```

`, p` (`f11`) hides the preview and shows it again while DHD runs. The list takes the room, and
the preview comes back where it was among the panes. That is for this run: the `panes` list is
what DHD starts with, and saving the config goes back to it. Edits to the config apply at once.
