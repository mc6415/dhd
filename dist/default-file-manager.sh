#!/bin/sh
# Makes DHD the file manager other programs open, or stops that.
#
#   dist/default-file-manager.sh enable
#   dist/default-file-manager.sh disable
#   dist/default-file-manager.sh status
#
# "enable" does two things, both for your user only:
#   - folders open in DHD (xdg-mime default dhd.desktop inode/directory);
#   - "Show in folder" in browsers and the like opens DHD, by answering to
#     the name org.freedesktop.FileManager1 before Dolphin or Nautilus do.
# "disable" hands "Show in folder" back, and gives folders back to the file
# manager that had them before.
#
# Run dist/install.sh first, or install the package (dist/PKGBUILD).
set -eu

prefix=${PREFIX:-$HOME/.local}
data=${XDG_DATA_HOME:-$HOME/.local/share}
state=${XDG_STATE_HOME:-$HOME/.local/state}/dhd
service=$data/dbus-1/services/org.freedesktop.FileManager1.service
before=$state/file-manager-before

# Installed for this user by install.sh, or for everyone by the package.
portal=$prefix/bin/dhd-portal
[ -x "$portal" ] || portal=$(command -v dhd-portal 2>/dev/null || true)
entry=$data/applications/dhd.desktop
[ -e "$entry" ] || entry=${DHD_SYSTEM_DATA:-/usr/share}/applications/dhd.desktop

# The session bus reads who answers to which name when it starts, and
# dbus-broker does not notice a new file by itself: ask it to look again.
reload_bus() {
    [ -n "${DHD_SKIP_REFRESH:-}" ] && return 0
    busctl --user call org.freedesktop.DBus /org/freedesktop/DBus \
        org.freedesktop.DBus ReloadConfig >/dev/null 2>&1 ||
        dbus-send --session --type=method_call --dest=org.freedesktop.DBus \
            /org/freedesktop/DBus org.freedesktop.DBus.ReloadConfig >/dev/null 2>&1 ||
        echo "Log out and in again for the change to take hold."
}

# The program answering "Show in folder" at this moment, if one is running.
answering() {
    busctl --user list --no-pager 2>/dev/null |
        awk '$1 == "org.freedesktop.FileManager1" && $3 != "-" { print $3 }'
}

case ${1:-status} in
enable)
    if [ -z "$portal" ] || [ ! -e "$entry" ]; then
        echo "default-file-manager.sh: DHD is not installed yet; run dist/install.sh first" >&2
        exit 1
    fi
    mkdir -p "$state" "$(dirname "$service")"
    current=$(xdg-mime query default inode/directory 2>/dev/null || true)
    if [ "$current" != dhd.desktop ]; then
        echo "$current" > "$before"
    fi
    xdg-mime default dhd.desktop inode/directory
    cat > "$service" <<SERVICE
[D-BUS Service]
Name=org.freedesktop.FileManager1
Exec=$portal --file-manager
SERVICE
    reload_bus
    echo "Folders and \"Show in folder\" now open DHD."
    other=$(answering)
    case $other in
    "" | dhd-portal) ;;
    *)
        echo "$other is running and answers \"Show in folder\" for now."
        echo "Close its windows, and DHD answers from the next time something asks."
        ;;
    esac
    ;;
disable)
    rm -f "$service"
    if [ "$(xdg-mime query default inode/directory 2>/dev/null || true)" = dhd.desktop ]; then
        previous=$(cat "$before" 2>/dev/null || true)
        if [ -n "$previous" ]; then
            xdg-mime default "$previous" inode/directory
            echo "Folders open in $previous again."
        else
            echo "Folders still open in DHD: there was no file manager before it to go back to."
            echo "Choose one with: xdg-mime default <name>.desktop inode/directory"
        fi
    fi
    rm -f "$before"
    reload_bus
    echo "\"Show in folder\" is back with the system's file manager."
    ;;
status)
    echo "Folders open in: $(xdg-mime query default inode/directory 2>/dev/null || echo unknown)"
    if [ -e "$service" ]; then
        echo "\"Show in folder\" opens DHD."
    else
        echo "\"Show in folder\" is with the system's file manager."
    fi
    ;;
*)
    echo "usage: default-file-manager.sh enable|disable|status" >&2
    exit 2
    ;;
esac
