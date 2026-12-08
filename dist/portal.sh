#!/bin/sh
# Switches Open/Save dialogs to DHD, or back.
#
#   dist/portal.sh enable [DESKTOP...]
#   dist/portal.sh disable [DESKTOP...]
#   dist/portal.sh status
#
# DESKTOP is a name as in XDG_CURRENT_DESKTOP, lower case: kde, niri, …
# Left out, it is the desktop you are in now, and niri if it is installed.
#
# How it works: xdg-desktop-portal reads ~/.config/xdg-desktop-portal/
# <desktop>-portals.conf to choose who answers what. "enable" writes that
# file as a copy of the system's one with the file chooser given to DHD;
# "disable" removes it again. A file you wrote yourself is never touched.
#
# Run dist/install.sh first, or install the package (dist/PKGBUILD).
# Programs ask the portal in their own time:
# Firefox and Chromium do; GTK programs do with GTK_USE_PORTAL=1 (GTK 3) or
# GDK_DEBUG=portals (GTK 4); KDE's own programs keep KDE's dialog.
set -eu

config=${XDG_CONFIG_HOME:-$HOME/.config}/xdg-desktop-portal
data=${XDG_DATA_HOME:-$HOME/.local/share}
system=${DHD_SYSTEM_PORTALS:-/usr/share/xdg-desktop-portal}
mark="# Written by DHD's dist/portal.sh; \"dist/portal.sh disable\" removes it."
key=org.freedesktop.impl.portal.FileChooser

desktops() {
    if [ "$#" -gt 0 ]; then
        echo "$@"
        return
    fi
    names=$(echo "${XDG_CURRENT_DESKTOP:-}" | tr 'A-Z:' 'a-z ')
    case " $names " in
    *" niri "*) ;;
    *) [ -e "$system/niri-portals.conf" ] && command -v niri >/dev/null 2>&1 && names="$names niri" ;;
    esac
    echo "$names"
}

restart() {
    [ -n "${DHD_SKIP_REFRESH:-}" ] && return 0
    systemctl --user try-restart xdg-desktop-portal.service 2>/dev/null ||
        echo "Log out and in again for the change to take hold."
}

action=${1:-status}
[ "$#" -gt 0 ] && shift

case $action in
enable)
    # Installed for this user by install.sh, or for everyone by the package.
    if [ ! -e "$data/xdg-desktop-portal/portals/dhd.portal" ] &&
        [ ! -e "$system/portals/dhd.portal" ]; then
        echo "portal.sh: DHD is not installed yet; run dist/install.sh first" >&2
        exit 1
    fi
    names=$(desktops "$@")
    if [ -z "$names" ]; then
        echo "portal.sh: no desktop to set up; name one, such as: portal.sh enable kde" >&2
        exit 1
    fi
    mkdir -p "$config"
    for desktop in $names; do
        file=$config/$desktop-portals.conf
        if [ -e "$file" ] && ! grep -qF "$mark" "$file"; then
            echo "$file is your own, so it is left alone. Add this line under [preferred]:"
            echo "  $key=dhd"
            continue
        fi
        {
            echo "$mark"
            if [ -e "$system/$desktop-portals.conf" ]; then
                # The system's choices, minus any for the file chooser.
                grep -v "^$key=" "$system/$desktop-portals.conf"
            else
                echo "[preferred]"
                echo "default=gtk"
            fi
            echo "$key=dhd"
        } > "$file.new"
        mv "$file.new" "$file"
        echo "$desktop: Open/Save dialogs go to DHD ($file)"
    done
    restart
    ;;
disable)
    for desktop in $(desktops "$@"); do
        file=$config/$desktop-portals.conf
        if [ -e "$file" ] && grep -qF "$mark" "$file"; then
            rm "$file"
            echo "$desktop: back to the system's dialogs"
        elif [ -e "$file" ] && grep -q "^$key=dhd" "$file"; then
            echo "$file is your own; take the $key=dhd line out by hand"
        else
            echo "$desktop: was not switched to DHD"
        fi
    done
    restart
    ;;
status)
    found=
    for file in "$config"/*-portals.conf "$config"/portals.conf; do
        [ -e "$file" ] || continue
        if grep -q "^$key=dhd" "$file"; then
            echo "$(basename "$file"): Open/Save dialogs go to DHD"
            found=1
        fi
    done
    [ -n "$found" ] || echo "Open/Save dialogs are not going to DHD."
    ;;
*)
    echo "usage: portal.sh enable|disable|status [DESKTOP...]" >&2
    exit 2
    ;;
esac
