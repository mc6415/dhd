# Theme reference

Everything a theme file can say: the variables, the parts of the window and their states, the
properties a rule can set, and how rules win over each other. For how to pick and install
themes, see [Themes](Themes.md).

A theme is a CSS file with two kinds of thing in it:

```css
/* Variables: colours and sizes for the whole window. */
:root {
  --background: #2e3440;
  --text: #d8dee9;
  --accent: #88c0d0;
}

/* Rules: one part of the window at a time. */
.sidebar { background: #272c36; }
```

Only the variables are needed. `dhd --print-theme base` prints the rules every theme starts
from, which is the same list as on this page with each part's usual look.

## Variables

Written as custom properties, `--name: value;`. They are usually put in `:root { }`, but DHD
reads them wherever they are in the file, and the last one written wins.

### Colours

| Variable | What it colours | Left out, it is |
| --- | --- | --- |
| `--background` | the file list | needed |
| `--text` | names and other main text | needed |
| `--accent` | folder icons, the active place, focus | needed |
| `--surface` | header, sidebar, preview pane, status bar | the background, 5% of the way to the text |
| `--muted` | sizes, dates, hints, icons | the text, 42% of the way to the background |
| `--selection` | the row under the cursor | the background, 24% of the way to the accent |
| `--marked` | marked entries | amber: `#e0af68` on a dark background, `#9a6700` on a light one |
| `--search` | behind the part of a name that matches a search | the background, 35% of the way to `--marked` |
| `--border` | the lines between panes | the background, 12% of the way to the text |
| `--danger` | errors and destructive prompts | red: `#e06c75` on a dark background, `#ba1a1a` on a light one |
| `--popup` | what floats over the window: menus, dialogs, the command palette and other pickers, key hints, running operations | the surface, made solid |

A variable's colour may be written as:

| Form | Example |
| --- | --- |
| hex | `#abc`, `#aabbcc`, `#aabbccdd` (the last pair is alpha) |
| `rgb()`, `rgba()` | `rgb(46, 52, 64)`, `rgb(46 52 64)`, `rgba(46, 52, 64, 0.5)`, `rgb(46 52 64 / 50%)` |
| `hsl()`, `hsla()` | `hsl(220, 16%, 22%)`, `hsl(220deg 16% 22%)` |
| a name | `black`, `white`, `red`, `lime`, `blue`, `yellow`, `aqua`, `cyan`, `fuchsia`, `magenta`, `gray`, `grey`, `silver`, `maroon`, `green`, `navy`, `olive`, `teal`, `purple`, `orange` |
| another variable | `var(--nord0)`, `var(--nord0, #2e3440)` |

Alpha is a number from 0 to 1, or a percentage. `transparent` and `color-mix()` work in rules,
but not in these eleven variables.

The last pair of a hex colour, or the alpha of `rgb()`, is how solid the colour is. Each
colour's is its own: see [See-through windows](Themes.md#see-through-windows).

### Sizes, font and the rest

| Variable | What it sets | Values |
| --- | --- | --- |
| `--font` (or `--font-family`) | the font family | a name, quoted or not |
| `--font-size` | the size of text | `14px` or `14`; from 6 to 72 |
| `--row-height` | the height of a row in the lists; sets the density | `28px` or `28`; from 12 to 200 |
| `--radius` | how round highlights and buttons are; `0` is square | `7px` or `7`; from 0 to 24 |
| `--syntax` | the colours for code in the preview | `auto`, or a name such as `Nord`, `Dracula`, `gruvbox-dark`. A wrong name lists them all in the status bar |
| `--icons` | the icons that go with the theme | `dhd`, `desktop`, or an icon theme's name. See [Icons](Icons.md) |
| `--hints-position` | where the key hints come up | one of `top-left`, `top`, `top-right`, `left`, `center`, `right`, `bottom-left`, `bottom`, `bottom-right`; `bottom-right` if nothing is said. The two words may be written with a space and either way round: `left top` |
| `--jobs-position` | where the list of running operations comes up | the same; `bottom-right` if nothing is said |
| `--picker-position` | where the command palette and the finders come up | the same; `top` if nothing is said |
| `--blur` | whether the desktop is asked to blur what shows through a background that is not solid | `on` (as it is if nothing is said) or `off`. See [See-through windows](Themes.md#see-through-windows) |

Anything written under `[theme]` in the config wins over the same variable in a theme.

### Your own variables

Any other `--name` is yours to define and use:

```css
:root {
  --nord0: #2e3440;
  --background: var(--nord0);
}
.sidebar { background: var(--nord0); }
```

A variable may point at another, up to eight steps deep. One that leads nowhere is a mistake
when it is one of the eleven colours, and is said in the status bar.

### GTK colour files

`@define-color name value;` lines are read as well, and `@name` refers to one. Under
libadwaita's names they stand in for DHD's colours where a theme does not give its own:

| DHD's colour | Taken from the first of these that is there |
| --- | --- |
| `--background` | `view_bg_color`, `window_bg_color` |
| `--surface` | `sidebar_bg_color`, `headerbar_bg_color`, `card_bg_color` |
| `--text` | `view_fg_color`, `window_fg_color` |
| `--accent` | `accent_color`, `accent_bg_color` |
| `--danger` | `destructive_color`, `error_color`, `destructive_bg_color`, `error_bg_color` |
| `--marked` | `warning_color`, `warning_bg_color` |
| `--popup` | `popover_bg_color`, `dialog_bg_color` |

So a colour file made for GTK 4 is a DHD theme as it stands.

### Imports

```css
@import "palette.css";
@import url("palette.css");
```

The file is looked for beside the one that imports it, and read where the line stands, so the
order of lines decides which value wins. Imports may nest six deep. Addresses on the web
(`https://…`) are not fetched.

## Parts and states

A selector is one or more parts from the outside in, each with the states it must be in:

```css
.files .row:selected .size { color: var(--text); }
```

- Parts are written `.name`. `:root` is another way to write `.window`.
- States are written `:state` after the part, and several may be asked at once:
  `.row:selected:unfocused`.
- Parts need not follow each other directly. `.files .size` reaches the size inside a row.
- The outer parts may be left off. `.row:hover` is the row of the file list, the sidebar, the
  parent column and the picker all at once.
- Several selectors may share a rule, separated by commas.

"Box" below means the part has a background and a border to style. The others are text or an
icon: only `color` and the font properties do anything on them, and DHD says so if you try.

### The window

| Part | Box | States | What it is |
| --- | --- | --- | --- |
| `.window` | yes | | The whole window. Its `color` and font pass down to everything. `border-color` is the window's own edge. Its `background` fills any of `.header`, `.tabs`, `.sidebar`, `.files`, `.parent`, `.preview`, `.status` and `.pick` that has none of its own; out of the box that is `.files` |
| `.separator` | yes | | The hairlines between the parts |

### Header and tabs

| Part | Box | States | What it is |
| --- | --- | --- | --- |
| `.header` | yes | | The bar at the top |
| `.header .button` | yes | `hover` | Back, forward, up, minimise, maximise |
| `.header .close` | yes | `hover` | The close button |
| `.header .path` | | | The path, as a whole |
| `.header .path .step` | yes | `hover`, `current` | One folder of the path. `current` is the last: the folder being shown |
| `.tabs` | yes | | The row of tabs |
| `.tabs .tab` | yes | `active` | One tab. `active` is the one in front |

### Sidebar

| Part | Box | States | What it is |
| --- | --- | --- | --- |
| `.sidebar` | yes | | The sidebar |
| `.sidebar .heading` | | | A heading over a group of rows |
| `.sidebar .row` | yes | `hover`, `active`, `dimmed`, `drop` | A place, bookmark, drive or server. `active` is the one being shown; `dimmed` is a drive that is not mounted; `drop` is the one files being dragged would go into |
| `.sidebar .row .icon` | | | Its icon |
| `.sidebar .button` | yes | `hover` | The eject button beside a drive |

### File list

| Part | Box | States | What it is |
| --- | --- | --- | --- |
| `.files` | yes | `drop` | A file list. `drop` is while files being dragged would land in the folder it shows. Over a folder's row it is the row that has `drop`, not the list |
| `.files .title` | yes | `focused` | The folder's path over each list of a split tab. `focused` is the pane with the keyboard |
| `.files .heading` | | `sorted` | A column title. `sorted` is the column the list is sorted by |
| `.files .note` | | | "Empty folder" |
| `.files .row` | yes | `hover`, `selected`, `unfocused`, `marked`, `folder`, `drop` | One entry: a row of a list, or a cell of a [grid](Getting-around.md#the-grid), which has no size or date. `selected` is the row under the cursor; `unfocused` goes with it in the pane without the keyboard; `drop` is a folder's row while files being dragged would go into that folder |
| `.files .row .number` | | | The number beside it, when the entries are numbered (`, #`) |
| `.files .row .icon` | | | Its icon |
| `.files .row .name` | | | Its name |
| `.files .row .size` | | | Its size |
| `.files .row .date` | | | Its date |
| `.files .row .tag` | | | The letters a plugin put beside it with [`dhd.tag`](Plugin-API.md#dhdtag), such as git's `M` |
| `.files .row .match` | yes | | Behind the part of a name that matches the search |
| `.parent` | yes | | The parent folder's column in the `miller` layout |
| `.parent .row` | yes | `hover`, `current`, `folder` | One entry of it. `current` is the folder you are in |

### Preview pane

| Part | Box | States | What it is |
| --- | --- | --- | --- |
| `.preview` | yes | | The preview pane |
| `.preview .title` | | `folder` | The name of what is previewed |
| `.preview .label` | | | "Kind", "Size", "Modified" |
| `.preview .value` | | | What stands beside a label |
| `.preview .note` | | | A plain note, such as "Binary file" |
| `.preview .entry` | | `folder` | One line of a folder's contents |
| `.preview .text` | | | The text of a file |

### Status bar

| Part | Box | States | What it is |
| --- | --- | --- | --- |
| `.status` | yes | | The bar at the foot |
| `.status .message` | | `error` | What DHD last said |
| `.status .progress` | | | The progress of a running operation |
| `.status .prompt` | | `danger` | A question asked in the bar. `danger` is one that destroys something |
| `.status .keys` | | | The keys pressed so far of a longer binding, and a number typed before a key |
| `.status .facts` | | | The right-hand side: plugins' text, the item count, free space |

### What floats over the window

Out of the box the background of `.picker`, `.dialog`, `.menu`, `.hints` and `.jobs` is
`--popup`. Where the picker, the key
hints and the running operations come up is not a rule's to say but a variable's:
`--picker-position`, `--hints-position`, `--jobs-position`.

| Part | Box | States | What it is |
| --- | --- | --- | --- |
| `.picker` | yes | | The command palette, the finders, the theme picker |
| `.picker .row` | yes | `hover`, `selected` | One row of it |
| `.picker .row .detail` | | | The dimmed text beside a row's label |
| `.picker .row .match` | yes | | Behind the letters that match what was typed |
| `.picker .note` | | | "Nothing matches" and the like |
| `.dialog` | yes | | A dialog: bulk rename, "run this program?", a name already taken, properties |
| `.dialog .title` | | | Its heading |
| `.dialog .button` | yes | `hover`, `primary` | A button. `primary` is the one `enter` presses |
| `.dialog .button .key` | | | The key written on a button |
| `.dialog .switch` | yes | `hover`, `on`, `focused` | A switch that is on or off, as in the properties dialog. `focused` is the one the keyboard is on |
| `.dialog .label` | | | The label of a field in bulk rename |
| `.dialog .old` | | | A name as it is now |
| `.dialog .new` | | `unchanged`, `problem` | The name it would get |
| `.dialog .note` | | `problem` | A note under the dialog's text |
| `.menu` | yes | | The right-click menu |
| `.menu .item` | yes | `hover`, `active`, `danger` | One item. `active` is the one the keyboard is on; `danger` is one that destroys something |
| `.menu .item .key` | | | The key beside an item |
| `.hints` | yes | | The key hints shown after a prefix such as `g` |
| `.hints .key` | | | A key |
| `.hints .title` | | | What the key does |
| `.hints .heading` | | | The heading over the list |
| `.jobs` | yes | | The panel of running operations |
| `.jobs .title` | | | What an operation is doing: "Copying 3 of 12 to Backup" |
| `.jobs .note` | | | The file it is on, the percentage, the figures under the bar, and the keys at the foot |
| `.jobs .bar` | yes | | The whole of a bar: its `background` is the part not yet done |
| `.jobs .bar .done` | yes | | The part of a bar that is done |
| `.jobs .button` | yes | `hover` | The × that stops an operation. `color` is the ×'s |

### The bar for other programs' file dialogs

Shown when DHD is choosing a file for another program. See [File dialogs](File-dialogs.md).

| Part | Box | States | What it is |
| --- | --- | --- | --- |
| `.pick` | yes | | The bar |
| `.pick .title` | | | What is being asked for |
| `.pick .name` | | | The name being saved under |
| `.pick .note` | | | The hint about keys |
| `.pick .button` | yes | `hover`, `primary` | A button. `primary` is the one that accepts |

## Properties

A rule may set these nine and no others:

| Property | Values | Passes down |
| --- | --- | --- |
| `background` (or `background-color`) | a colour; `transparent` or `none` for no background. Nothing is drawn under the parts that cover the window (see `.window`), so on one of those a colour that is not solid lets the desktop show: see [See-through windows](Themes.md#see-through-windows) | no |
| `color` | a colour. It colours text and DHD's own icons | yes |
| `border` | a width, a colour and `solid`, in any order: `1px solid #333`. `none` is no border | no |
| `border-color` | a colour | no |
| `border-width` | a size | no |
| `border-radius` | a size | no |
| `font-size` | a size from `6px` to `48px` | yes |
| `font-weight` | `normal`, `bold`, `bolder`, or a number: 600 and up is bold | yes |
| `font-style` | `normal`, `italic`, `oblique` | yes |

"Passes down" is as in CSS: a `color` on `.files .row:marked` reaches the name inside the row,
unless the name has a colour of its own.

Sizes are `4px` or plain `4`. There are no other units.

### Colours in rules

Everything a variable's colour may be (see above), and also:

| Form | Example |
| --- | --- |
| `transparent` | `background: transparent;` |
| `color-mix()` | `color-mix(in srgb, var(--accent) 30%, var(--selection))` |
| `var()` | `var(--accent)`, `var(--mine, #abcdef)` |

`color-mix` takes two colours, each with or without a share. One share given, the other gets
the rest; none given, it is half and half. A colour mixed with `transparent` is only thinned.
The mixing is always done in sRGB.

`var()` in a rule reaches:

- the eleven colours **as they ended up**, with what the theme left out worked out and what the
  config pinned in place;
- `--radius`, `--font-size` and `--row-height`, the same way;
- any custom property of your own.

## Which rule wins

1. **A rule of yours always wins over a base rule** for the same part, however either is
   written.
2. Among your own rules, **the more particular wins**: the one that names more parts and
   states.
3. Between two as particular as each other, **the later one wins**.

A rule only overrides the properties it sets. The rest stay as the base rules have them.

Point 1 has a consequence worth knowing. The base rules say:

```css
.files .row:selected { background: var(--selection); }
.files .row:selected:unfocused { background: var(--border); }
```

If your theme restyles `.files .row:selected` and nothing else, your rule wins over both, and
the cursor looks the same in the pane without the keyboard. Write both:

```css
.files .row:selected { background: #3b4252; }
.files .row:selected:unfocused { background: #2e3440; }
```

The same goes for `:hover` beside `:selected`.

## What is not there

This is DHD's parts restyled, not a layout engine.

- **Selectors:** no element names, ids, attributes, `*`, `>`, `+`, `~`, `:not()` or any
  pseudo-class that is not one of the states above.
- **Sizes and spacing:** no `padding`, `margin`, `width` or `height`. The density of the lists
  is `--row-height`.
- **Position:** no `position`, `top` or `left`. Three things can be put in one of nine places
  with the `--…-position` variables; everything else is where DHD puts it.
- **Decoration:** no shadows, gradients, images, transitions or animations, and no `opacity`
  property: a part is made see-through with a colour that is not solid. Borders are solid
  and the same on all four sides.
- **Fonts:** one family for the whole window (`--font`). A rule can change the size, weight
  and style of a part's text, not its family.
- **Units and sums:** `px` only. No `calc()`, `em` or `%`.
- **At-rules:** `@import` and GTK's `@define-color` are read. Any other, such as `@media`, is
  passed over together with what is inside it.
- **`!important`** is read past and changes nothing.
- **Text fields** (the prompt, the picker's search box) keep the look the colours give them.

A selector, state or property DHD does not have is said in the status bar with the file and
the line. The rest of the theme still applies.

## See also

- [Themes](Themes.md): picking, installing and writing themes.
- [Icons](Icons.md): `--icons` and replacing icons.
- [Configuration](Configuration.md): the `[theme]` section.
