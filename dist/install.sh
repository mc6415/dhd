#!/bin/sh
# Installs DHD for the current user: nothing outside the home folder, no root.
#
#   dist/install.sh             build, then install
#   dist/install.sh --no-build  install what is already in target/release
#
# Puts in place the three programs, the launcher entry, the icon, and the files
# that let DHD answer Open/Save dialogs and "Show in folder". Those last two
# stay switched off until you run:
#
#   dist/portal.sh enable                 Open/Save dialogs through DHD
#   dist/default-file-manager.sh enable   folders and "Show in folder" open DHD
#
# dist/uninstall.sh takes it all out again.
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
prefix=${PREFIX:-$HOME/.local}
data=${XDG_DATA_HOME:-$HOME/.local/share}
bin=$prefix/bin

if [ "${1:-}" != "--no-build" ]; then
    (cd "$here" && cargo build --release -p dhd -p dhd-portal -p dhd-root)
fi
for program in dhd dhd-portal dhd-root; do
    if [ ! -x "$here/target/release/$program" ]; then
        echo "install.sh: target/release/$program is missing; run without --no-build" >&2
        exit 1
    fi
done

mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/scalable/apps" \
    "$data/xdg-desktop-portal/portals" "$data/dbus-1/services"

# Replaced by renaming, so a DHD that is running is not written over.
# dhd-root is what does one thing as administrator when you say so; polkit
# asks for the password each time. It is an ordinary file of yours here,
# with no special rights of its own.
for program in dhd dhd-portal dhd-root; do
    cp "$here/target/release/$program" "$bin/$program.new"
    mv "$bin/$program.new" "$bin/$program"
done
# The theme editor is dhd under another name.
ln -sf dhd "$bin/dhd-theme"

sed "s|^Exec=dhd |Exec=$bin/dhd |" "$here/dist/dhd.desktop" > "$data/applications/dhd.desktop"
sed "s|^Exec=dhd-theme|Exec=$bin/dhd-theme|" "$here/dist/dhd-theme.desktop" \
    > "$data/applications/dhd-theme.desktop"
cp "$here/dist/dhd.svg" "$data/icons/hicolor/scalable/apps/dhd.svg"
cp "$here/dist/dhd.portal" "$data/xdg-desktop-portal/portals/dhd.portal"
cat > "$data/dbus-1/services/org.freedesktop.impl.portal.desktop.dhd.service" <<SERVICE
[D-BUS Service]
Name=org.freedesktop.impl.portal.desktop.dhd
Exec=$bin/dhd-portal
SERVICE

if [ -z "${DHD_SKIP_REFRESH:-}" ]; then
    # The session bus reads who answers to which name when it starts, and
    # dbus-broker does not notice a new file by itself: ask it to look again.
    busctl --user call org.freedesktop.DBus /org/freedesktop/DBus \
        org.freedesktop.DBus ReloadConfig >/dev/null 2>&1 || true
    command -v update-desktop-database >/dev/null 2>&1 &&
        update-desktop-database "$data/applications" >/dev/null 2>&1 || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 &&
        gtk-update-icon-cache -q -t "$data/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "Installed dhd, dhd-portal and dhd-root in $bin, and the theme editor as dhd-theme"
case ":$PATH:" in
*":$bin:"*) ;;
*) echo "Note: $bin is not in your PATH." ;;
esac
echo "Next, if you want them:"
echo "  dist/portal.sh enable                 Open/Save dialogs through DHD"
echo "  dist/default-file-manager.sh enable   folders and \"Show in folder\" open DHD"
echo "  dist/admin-policy.sh enable           the administrator's password is remembered"
echo "                                        for a few minutes (asks for it once, to set up)"
