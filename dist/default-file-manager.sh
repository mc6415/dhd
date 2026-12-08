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
# Run dist/install.sh first.
set -eu

prefix=${PREFIX:-$HOME/.local}
data=${XDG_DATA_HOME:-$HOME/.local/share}
state=${XDG_STATE_HOME:-$HOME/.local/state}/dhd
service=$data/dbus-1/services/org.freedesktop.FileManager1.service
before=$state/file-manager-before

case ${1:-status} in
enable)
    if [ ! -x "$prefix/bin/dhd-portal" ] || [ ! -e "$data/applications/dhd.desktop" ]; then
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
Exec=$prefix/bin/dhd-portal --file-manager
SERVICE
    echo "Folders and \"Show in folder\" now open DHD."
    echo "A file manager that is already running keeps answering until it is closed"
    echo "or you log out and in."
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
