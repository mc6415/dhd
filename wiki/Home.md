# DHD

DHD is a file manager for Linux that is driven from the keyboard. It runs on Wayland, is made
on KDE Plasma and niri, and is written in Rust. This wiki is its manual: how to use it, how to
make it look and behave as you like, and how it is put together.

New here? Read [Installing](Installing.md), then [First steps](First-steps.md). Ten minutes
with those and the command palette (`:`) is enough to get about.

## Using DHD

| Page | What is in it |
| --- | --- |
| [Installing](Installing.md) | Building it, installing it, making it the default file manager |
| [First steps](First-steps.md) | The window, moving about, the command palette, key hints |
| [Getting around](Getting-around.md) | Tabs, two panes and comparing them, search, filtering, finding text inside files, files opened lately, bookmarks, letters, sorting, the grid, folder sizes |
| [Files and folders](Files-and-folders.md) | Marking, copy and paste, rename, trash, undo, archives, properties, checksums, doing it as administrator, long jobs: pausing, stopping, going on |
| [Opening things](Opening-things.md) | Open with, running programs, a terminal here, previews |
| [The mouse](Mouse.md) | Clicks, right-click menus, drag and drop |
| [Drives and servers](Drives-and-servers.md) | USB drives, phones, SFTP and SMB |
| [File dialogs](File-dialogs.md) | DHD as the Open and Save dialog of other programs |
| [Troubleshooting](Troubleshooting.md) | What to do when something is not right, and `dhd --check` |

## Making it yours

| Page | What is in it |
| --- | --- |
| [Configuration](Configuration.md) | Every key of `config.toml` |
| [Keys](Keys.md) | Every action and its keys, and how to change them |
| [Themes](Themes.md) | Choosing a theme and writing your own |
| [Theme reference](Theme-reference.md) | Every part of the window a theme can restyle |
| [Icons](Icons.md) | The icons, and replacing them |
| [Plugins](Plugins.md) | Writing a plugin in Lua |
| [Plugin API](Plugin-API.md) | Everything a plugin can call |
| [Plugin examples](Plugin-examples.md) | The examples that come with DHD, and a few recipes |

## Working on DHD

| Page | What is in it |
| --- | --- |
| [Architecture](Architecture.md) | The crates, how the pieces fit, how it is tested |

## About these pages

They live in the `wiki/` folder of the source, so a change to DHD and the page that describes
it go in together. Three of them are checked by the tests: [Keys](Keys.md) must name every
action, [Theme reference](Theme-reference.md) every part of the window and its states, and
[Configuration](Configuration.md) every key of the config file. If a page says something DHD
does not do, the page is wrong: say so.

DHD is free software under the GPL, version 3 or later.
