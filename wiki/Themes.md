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

There are two ways to make one: the theme editor, below, or a text editor. To start a file by
hand, copy a built-in one:

```sh
mkdir -p ~/.config/dhd/themes
dhd --print-theme nord > ~/.config/dhd/themes/mine.css
```

## The theme editor

```sh
dhd-theme            # or: dhd --theme-editor
dhd-theme nord       # begin from a theme by name
```

It is also in the launcher as "DHD Themes". On the left are the controls; on the right a
sample DHD window wearing the theme as you change it. The sample is the real window, drawn
over a made-up home folder: what you see is what DHD will look like. Keys do nothing in it,
and a click does one thing: **click anything in the sample to open the colour it is painted
with**. A name opens Text, a folder's icon Accent, the row under the cursor Selection, an
empty stretch of the list Background, and so on. What is not in one of the theme's colours
(code in the preview, a picture) opens what it is drawn on.

The top of the panel stays put: the theme's **Name**, what it began from, the buttons to
save it, and **Undo** and **Redo**. Beside "Theme" it says whether what you see is saved.
Under that are three pages, **Colours**, **Text and shape** and **Placement**; click one to
turn to it.

**Begin from** any theme, built in or yours. It starts from the one DHD wears. A built-in
theme is copied, under a name such as `my-nord`; change the name in **Name**.

**Undo** (`ctrl+z`) takes the last change back, and **Redo** (`ctrl+shift+z`, or `ctrl+y`)
makes it again, as far back as the theme was begun from. A slider dragged is one change
however far it went. Saving does not take away what can be taken back.

**Colours.** The eleven colours a theme has. Click one to open it, or click what it paints
in the sample. Then type a colour as hex; or drag in the square, which is every shade of
the colour's hue, stronger to the right and brighter towards the top; or move the sliders
for hue, saturation and lightness, each with what it stands at beside it. **Reset** puts
the colour back as it was when the theme was opened or last saved. Only background, text
and accent have to be given. The other eight can be left for DHD to work out from those:
"Work it out" does that, and the row then says "worked out" and shows what it came to.

**How well it reads.** Under the colours is a line for each pair that is written one on the
other: text on the background, on the surface, on the selection and on popups, and muted
text and the accent on the background. Each shows the pair as it looks and its contrast, as
so many to 1. Text reads comfortably from 4.5, and dim text and icons from 3; a pair under
that is marked "hard to read". The figures follow as you change a colour.

**Opacity.** The fourth slider under each colour makes it thin: at 100% it is solid, and
below that what is under it shows through. Each colour's opacity is its own, whatever the
others are.

- Under **Background** (the file list) and **Surface** (header, sidebar, preview, status
  bar) is your desktop. See [See-through windows](#see-through-windows).
- Under **Popups**, the last colour, is the window. It is the colour of what floats over
  the window: menus, dialogs, the command palette, key hints and the list of running
  operations. Left to be worked out it is the surface made solid, so those stay readable
  over a window that is see-through.
- While any of the window is see-through the sample is drawn over a made-up wallpaper, so
  there is something to see through to.
- **Blur what shows through the window**, under the colours, is whether the desktop is
  asked to blur it. The sample's wallpaper is drawn soft or sharp to match, which is a
  likeness of your desktop's blur and not the thing itself.

**Text and shape.** The font, text size, row height, how round the corners are, the colours
for code in the preview, and the icons. Each has a box: ticked, the theme sets it; unticked,
the theme says nothing and it is as your config has it.

The font is chosen from a list of the fonts installed. Click it and type a few letters to
narrow the list ("mono", "noto sans"), then click a font or press `enter` on it; the sample
wears it at once. The list is what `fc-list` (fontconfig) gives; where that is not installed
the font is typed instead. A theme that names a font this machine does not have keeps the
name, and the editor says under it that the desktop's font is drawn in its place.

**Placement.** The key hints, the list of running operations ("Progress") and
the command palette with the finders ("Commands") each have a little window of nine places.
Click one and that thing comes up there, and the sample shows it. Ticked, the theme says
where; unticked, it is where your config has it. See [Where things come
up](#where-things-come-up).

**The buttons over the sample** put it in the states a theme has a say in: files marked and a
search found, the grid, two panes, a prompt, a warning, a menu, the command palette, key
hints, operations in progress, an error, and the properties of a file.

**Save** (`ctrl+s`) writes `~/.config/dhd/themes/<name>.css`. A DHD that is wearing that theme
follows every save without being restarted. **Save and use** also has DHD wear it from the
next window it opens; in a window that is open, choose it in the theme picker (`T` /
`ctrl+alt+t`). If your config names its theme under `[theme]`, that wins, and the editor says
what to write there.

What it will and will not touch:

- **It rewrites only files it made.** They begin with a line that says so. Open one and it
  is edited in place.
- **A theme you wrote by hand is never rewritten.** One that is only variables is copied.
  One with rules is built on: the new theme imports yours and says what differs, so your
  rules, your own variables and your comments stay where they are, in your file.
- **Edit a file it made by hand, and it is yours**: from then on the editor treats it as
  written by hand.
- **It does not edit rules.** Restyling one part of the window (a rule such as
  `.sidebar { … }`) is still done in a text editor; see the three steps below and the
  [Theme reference](Theme-reference.md).
- What your config pins under `[theme]` is not shown in the sample: the sample shows the
  theme. The editor lists what is pinned, since DHD will keep those as the config has them.
- `auto` (following the desktop) is not a theme to edit. With `auto` in use the editor
  begins from the built-in look.

Closing with changes unsaved says so once; closing again drops them.

## See-through windows

Give the background or the surface a colour that is not solid and the desktop shows through
that part of the window:

```css
:root {
  --background: #1a1b26cc;   /* the last pair is opacity: cc is 80% */
  --surface: #16161e99;
}
```

In the [theme editor](#the-theme-editor) that is the Opacity slider under each colour.

- **Each colour is as solid as it says, whatever the others are.** The background fills the
  file list; the surface fills the header, the sidebar, the preview and the status bar; the
  border is the lines between them. None is drawn over another. So a solid file list can
  sit between bars the desktop shows through, or the other way about.
- Things *inside* those are drawn over them: the row under the cursor, buttons, the active
  tab. A selection that is not solid is seen over the file list's background.
- **What floats over the window has a colour of its own**, `--popup`: menus, dialogs, the
  command palette, key hints and the list of running operations. Left out, it is the
  surface made solid, so they stay readable however thin the surface is. Give it an opacity
  and the files under them show through; the desktop's blur is behind the window and does
  not reach them.
- **A rule's background counts the same way.** `.sidebar { background: #16161e80; }` lets
  the desktop through the sidebar, and `background: transparent` on one of those areas
  leaves nothing there but the desktop. To give an area the file list's colour, write
  `background: var(--background)`.
- **A window is see-through or solid from the moment it opens.** Choose a see-through theme
  in a window that opened solid and DHD says so in the status bar and stays solid; the next
  window shows it. A window that rounds its own corners is already see-through, so there it
  shows at once.
- **What shows through is blurred**, where the desktop can do that for a window that asks:
  KWin and niri (26.04 and later) both can. It makes text over a busy wallpaper readable at
  an opacity that would not be otherwise. How strong the blur is belongs to the desktop:
  Plasma's is under Desktop Effects, niri's in its `blur { }` section. A theme that wants
  the desktop sharp says `--blur: off`, and `blur = false` under `[theme]` in the config
  turns it off for every theme. On a desktop that does not blur for windows that ask,
  nothing is blurred and nothing is said.
- On niri the focus ring or border may be drawn as a block behind the whole window, and
  then shows through it. niri's `prefer-no-csd`, or a window rule with
  `draw-border-with-background false`, draws it around the window only.

If a see-through theme stays solid, or nothing is blurred, see
[Troubleshooting](Troubleshooting.md#a-see-through-theme-is-solid).

## Where things come up

Three things that float over the window can be put somewhere else in it:

| Variable | What it places | Where it is if nothing is said |
| --- | --- | --- |
| `--hints-position` | the key hints | `bottom-right` |
| `--jobs-position` | the list of running operations | `bottom-right` |
| `--picker-position` | the command palette, the finders and the theme picker | `top` |

Each takes one of nine places:

| | | |
| --- | --- | --- |
| `top-left` | `top` | `top-right` |
| `left` | `center` | `right` |
| `bottom-left` | `bottom` | `bottom-right` |

```css
:root {
  --hints-position: top-left;
  --picker-position: center;
}
```

In the [theme editor](#the-theme-editor) that is "Where things come up", at the foot of the
controls. To have it the same in every theme, write it in the config instead, which wins
over the theme:

```toml
[theme]
hints_position = "top-left"
```

- Wherever they go, they keep clear of the header, the tab bar and the status bar.
- The box you type into in the command palette stays where it is while the list under it
  grows and shrinks, at the bottom of the window as at the top.
- With the key hints and the running operations in the same place, the operations step
  aside while the hints are up. In different places both show.
- Dialogs stay in the middle of the window, and a menu comes up where it was asked for.

## What the config pins

Anything written under `[theme]` in the config wins over the theme: a colour, the font, a
size, the icons, whether to blur, where things come up. So you can keep your font across
every theme:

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
mine.css:12: .sidbar: there is no part called .sidbar. There are: bar, button, close, …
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

The other eight colours are worked out from those three. Add any you want to choose yourself:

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
