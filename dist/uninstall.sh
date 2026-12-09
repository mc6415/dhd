#!/bin/sh
# Takes out what dist/install.sh put in, and switches off what portal.sh and
# default-file-manager.sh switched on. Your config (~/.config/dhd) and what
# DHD remembers (~/.local/state/dhd) are left; delete them yourself if you
# want them gone.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
prefix=${PREFIX:-$HOME/.local}
data=${XDG_DATA_HOME:-$HOME/.local/share}
config=${XDG_CONFIG_HOME:-$HOME/.config}/xdg-desktop-portal

# Every desktop that was switched over, not only the current one.
for file in "$config"/*-portals.conf; do
    [ -e "$file" ] || continue
    desktop=$(basename "$file" -portals.conf)
    "$here/portal.sh" disable "$desktop"
done
"$here/default-file-manager.sh" disable

rm -f "$prefix/bin/dhd" "$prefix/bin/dhd-portal" "$prefix/bin/dhd-root" \
    "$prefix/bin/dhd-theme" \
    "$data/applications/dhd.desktop" \
    "$data/applications/dhd-theme.desktop" \
    "$data/icons/hicolor/scalable/apps/dhd.svg" \
    "$data/xdg-desktop-portal/portals/dhd.portal" \
    "$data/dbus-1/services/org.freedesktop.impl.portal.desktop.dhd.service"

if [ -z "${DHD_SKIP_REFRESH:-}" ]; then
    busctl --user call org.freedesktop.DBus /org/freedesktop/DBus \
        org.freedesktop.DBus ReloadConfig >/dev/null 2>&1 || true
    command -v update-desktop-database >/dev/null 2>&1 &&
        update-desktop-database "$data/applications" >/dev/null 2>&1 || true
fi
echo "DHD is uninstalled. Config and history were kept."
if [ -e "${DHD_POLKIT_ACTIONS:-/usr/share/polkit-1/actions}/org.dhd.root.home.policy" ]; then
    echo "The rule for the administrator's password is still there. To remove it:"
    echo "  dist/admin-policy.sh disable"
fi
