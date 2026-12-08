# Themes

How to pick a theme, where themes live, and how to write one of your own. The full list of
what a theme can set is in the [Theme reference](Theme-reference.md).

## Picking one

Press `T` (`ctrl+alt+t` in the conventional keymap) for the theme picker. Moving through the
list tries each theme on, so the window changes as you go. `enter` keeps the one you are on,
`esc` goes back to the one you had.

A pick made there is remembered for the next run, in `~/.local/state/dhd/theme`. It holds until
you write a `name` under `[theme]` in the config, which always wins. If the config already
names a theme, the picker says so: your pick lasts until DHD is closed.

Or name the theme in `~/.config/dhd/config.toml`:

```toml
[theme]
name = "nord"
```

From a terminal:

```sh
dhd --themes               # every theme there is, yours and the built-in ones
dhd --print-theme nord     # the CSS of a built-in theme
dhd --print-theme base     # the rules every theme starts from
```

## The built-in themes

Thirteen come with DHD:

| Dark | Light |
| --- | --- |
| `dhd-dark` | `dhd-light` |
| `catppuccin-mocha` | `catppuccin-latte` |
| `gruvbox-dark` | `gruvbox-light` |
| `solarized-dark` | `solarized-light` |
| `nord` | |
| `tokyo-night` | |
| `dracula` | |
| `rose-pine` | |
| `everforest` | |

`docs/themes.png` in the repository shows them side by side.

## Following the desktop: `auto`

`name = "auto"` is the default. It looks in three places and takes the first that is there:

1. `~/.config/dhd/theme.css`, a DHD theme like any other.
2. The GTK 4 colours in `~/.config/gtk-4.0/gtk.css`. DHD reads the `@define-color` lines under
   libadwaita's names (`window_bg_color`, `accent_color` and so on). Only the colours are
   taken; GTK's own rules mean nothing to DHD.
3. The built-in `dhd-dark`.

The files are watched. When the wallpaper changes and your desktop rewrites its colours, DHD
changes with them.

### Matugen

Out of the box DHD follows the colours Matugen's GTK template writes, through step 2 above.
For exact control, use the template in `dist/matugen/dhd.css`. Copy it to
`~/.config/matugen/templates/dhd.css` and add to `~/.config/matugen/config.toml`:

```toml
[templates.dhd]
input_path = "~/.config/matugen/templates/dhd.css"
output_path = "~/.config/dhd/theme.css"
```

It writes `~/.config/dhd/theme.css`, which `auto` finds first.

## Your own themes

A theme is a CSS file. Save yours as `~/.config/dhd/themes/<name>.css` and it shows up in the
picker and in `dhd --themes` under that name.

- A file of yours with the name of a built-in theme takes its place.
- A file called `auto.css` is passed over: that name is taken.
- Theme files are reread as you save them, and so is anything they `@import`. There is no need
  to restart.

The quickest start is a copy of a built-in one:

```sh
mkdir -p ~/.config/dhd/themes
dhd --print-theme nord > ~/.config/dhd/themes/mine.css
```

## What the config pins

Anything written under `[theme]` in the config wins over the theme: a colour, the font, a
size, the icons. So you can keep your font across every theme:

```toml
[theme]
font = "Inter"
font_size = 15
```

Colours in the config are `#rgb`, `#rrggbb` or `#rrggbbaa` only.

## When a theme has a mistake

DHD tells you in the status bar and carries on. There are two kinds of mistake:

- **The theme cannot be used at all.** It has no `--background`, `--text` or `--accent`, one
  of its colours is not a colour, a size is out of range, or there is no theme of that name.
  The status bar says what is wrong and DHD wears the built-in look until you fix it.
- **One rule is wrong.** A part that does not exist, a state that part does not have, a
  property a rule cannot set. The status bar names the file and the line, and how many more
  there are like it. Everything else in the theme still applies.

For example:

```
mine.css:12: .sidbar: there is no part called .sidbar. There are: button, close, …
```

Custom properties of your own are never complained of.

## Writing a theme in three steps

### 1. Colours only

Three colours are enough. Save this as `~/.config/dhd/themes/mine.css` and pick `mine` with
`T`:

```css
:root {
  --background: #1d1f21;
  --text: #c5c8c6;
  --accent: #81a2be;
}
```

The other seven colours are mixed from those three. Add any you want to choose yourself:

```css
:root {
  --background: #1d1f21;
  --surface: #25282c;
  --text: #c5c8c6;
  --accent: #81a2be;
  --selection: #373b41;
  --radius: 4px;
  --font: "Inter";
}
```

The [Theme reference](Theme-reference.md#variables) lists every variable.

### 2. A rule for one part

Variables colour the whole window. To change one part, add an ordinary CSS rule for it. The
parts are named in `dhd --print-theme base`.

```css
.sidebar { background: #16181a; }
.status { background: var(--accent); color: var(--background); }
```

`var(--accent)` gives the colour as it ended up, so a rule keeps working when you change the
palette above it.

### 3. States

Many parts have states: the row under the cursor is `:selected`, a folder's row is `:folder`,
the pane that would take a drop is `:drop`, and so is the row of a folder that would. Write
them after the part.

```css
/* An outline in place of a filled bar. */
.files .row:selected { background: transparent; border: 2px solid var(--accent); }
/* Folder names in bold. */
.files .row:folder .name { font-weight: bold; }
/* A stronger tint on the pane files are dragged over, and on a folder they would go into. */
.files:drop { background: color-mix(in srgb, var(--accent) 25%, var(--background)); }
.files .row:drop { background: color-mix(in srgb, var(--accent) 40%, var(--background)); }
.sidebar .row:drop { background: color-mix(in srgb, var(--accent) 40%, var(--background)); }
```

Save the file and the window changes. If a rule has a typo, the status bar says which line.

## See also

- [Theme reference](Theme-reference.md): every variable, part, state and property.
- [Icons](Icons.md): the icons a theme can name with `--icons`.
- [Configuration](Configuration.md): the `[theme]` section of the config.
