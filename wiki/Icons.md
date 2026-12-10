# Icons

The small pictures in the header, the sidebar and the file lists: what they are called, how to
replace one, and how to use your desktop's icon theme in their place.

## DHD's own icons

DHD draws its own icons: 16 by 16 line drawings, each tinted with the theme's colours where it
is used. A folder's icon takes the accent, a marked row's the marked colour, the rest the
muted colour. A theme can change those tints with rules for `.files .row .icon` and
`.sidebar .row .icon`; see the [Theme reference](Theme-reference.md).

There are 28, each with a name:

| Name | Used for |
| --- | --- |
| `folder` | a folder, and any place without an icon of its own |
| `file` | a file of no known kind |
| `image` | pictures: `png`, `jpg`, `gif`, `webp`, `svg`, raw camera files and the like |
| `audio` | sound: `mp3`, `flac`, `ogg`, `opus`, `wav` and the like |
| `video` | film: `mp4`, `mkv`, `webm`, `mov` and the like |
| `archive` | archives and packages: `zip`, `7z`, `tar`, `gz`, `iso`, `deb`, `rpm`, `appimage` |
| `code` | source and config files: `rs`, `py`, `js`, `lua`, `json`, `toml`, `yaml`; also `Makefile`, `Dockerfile`, `Justfile`, `CMakeLists.txt`, `PKGBUILD` |
| `text` | documents: `txt`, `md`, `pdf`, `odt`, `docx`, `csv`; also `README`, `LICENSE`, `COPYING`, `AUTHORS`, `CHANGELOG` |
| `check` | the tick on a marked row |
| `home` | the place called Home |
| `desktop` | Desktop |
| `documents` | Documents |
| `downloads` | Downloads |
| `music` | Music |
| `pictures` | Pictures |
| `videos` | Videos |
| `drive` | a drive, and the place called Root |
| `phone` | a phone or a camera among the drives |
| `network` | a server |
| `trash` | Trash |
| `recent` | Recent, the files opened lately |
| `eject` | the eject button beside a drive |
| `back`, `forward`, `up` | the arrows in the header |
| `minimize`, `maximize`, `close` | the window's buttons |

A file gets its icon by the ending of its name, whatever case it is written in. The contents
are never read for it.

A place in the sidebar gets its icon by its name: a place you call "Downloads" gets the
downloads icon wherever it points. Any other name gets the folder.

## Replacing an icon

Put an SVG called `<name>.svg` in `~/.config/dhd/icons/`, with a name from the table:

```
~/.config/dhd/icons/folder.svg
~/.config/dhd/icons/trash.svg
```

- It is tinted like the built-in one, so draw it in a single colour. The colour you draw in
  does not matter.
- The built-in ones are drawn on a 16 by 16 grid with a 1.3 wide round-ended line:

  ```xml
  <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000"
       stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round">
    <path d="M2 7.6 8 2.3l6 5.3"/>
  </svg>
  ```

- A file that is not an SVG is passed over and the built-in drawing is used.
- The folder is read once, when DHD starts. Restart DHD to see a change.

`documents`, `music`, `pictures` and `videos` start out as the same drawings as `text`,
`audio`, `image` and `video`, but each is replaced on its own.

## Your desktop's icon theme

Under `[theme]` in the config:

```toml
[theme]
icons = "desktop"    # the icon theme your desktop is set to
# icons = "Papirus"  # or any installed theme, by the name of its folder
# icons = "dhd"      # DHD's own drawings: the default
```

With a desktop theme, files, folders, places and drives are drawn with its icons, in their own
colours rather than the theme's tint.

What changes and what does not:

| Drawn with the desktop's theme | Always DHD's own |
| --- | --- |
| files, by the kind of file the name says it is | the arrows in the header |
| folders | the window's buttons |
| Home, Desktop, Documents, Downloads, Music, Pictures, Videos, Recent, Trash | the tick on marked rows |
| drives and servers | the eject button |

Where the theme has no icon for something, DHD's own is used for it.

### How `desktop` finds the theme

DHD reads the name from your desktop's settings:

- KDE: `Theme` under `[Icons]` in `~/.config/kdeglobals`.
- GTK: `gtk-icon-theme-name` under `[Settings]` in `~/.config/gtk-4.0/settings.ini`, then
  `~/.config/gtk-3.0/settings.ini`.

On KDE the KDE file is asked first; elsewhere the GTK ones are. The first of them that names
a theme decides. If that theme is not installed, or none names one, `breeze` is tried, then
`Adwaita`.

Themes are looked for in `~/.local/share/icons`, `~/.icons`, and the `icons` folder of each
entry in `$XDG_DATA_DIRS` (`/usr/local/share` and `/usr/share` when that is not set). A theme
falls back on the themes it inherits from, and last on `hicolor`, as on the rest of the
desktop. A drawing (SVG) is preferred over a picture (PNG) of the same size.

Which icon a file gets goes by the shared MIME database: the kind its name says it is, then
the icon that kind shares with others, then the family's general icon (`text-x-generic`).

### When it is not found

The status bar says so and DHD's own icons are used:

```
There is no icon theme called "Papyrus"; using DHD's own icons
```

## Icons from a theme

A theme file can name the icons that go with it:

```css
:root {
  --icons: Papirus;
}
```

The value is the same as in the config: `dhd`, `desktop`, or a theme's name. Trying a theme on
in the picker tries its icons on too. `icons` in the config wins over a theme's `--icons`.

## See also

- [Themes](Themes.md) and the [Theme reference](Theme-reference.md).
- [Configuration](Configuration.md): the `[theme]` section.
