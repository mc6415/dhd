#!/bin/sh
# Has the administrator's password remembered for a few minutes when DHD does
# things as administrator, for a DHD installed in your home folder with
# dist/install.sh.
#
#   dist/admin-policy.sh enable
#   dist/admin-policy.sh disable
#   dist/admin-policy.sh status
#
# You do not need this for "as administrator" to work. Without it pkexec asks
# under its own general rule: every time, and in its own words. The package
# (dist/PKGBUILD) installs the same rule for /usr/bin/dhd-root by itself.
#
# How it works: polkit decides what pkexec may run, and how it asks, from the
# files in /usr/share/polkit-1/actions. "enable" puts dist/org.dhd.root.policy
# there as org.dhd.root.home.policy, with the path of your dhd-root in it.
# That folder is the system's, so this one step asks for your password (sudo).
# From then on polkit asks in DHD's words, and keeps a password that was
# given for about five minutes, for the DHD that asked.
#
# What you are agreeing to: your dhd-root is an ordinary file of yours, and
# this rule lets it be run as the administrator after the password. That is
# so without the rule too; the rule adds the five minutes.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
prefix=${PREFIX:-$HOME/.local}
helper=$prefix/bin/dhd-root
actions=${DHD_POLKIT_ACTIONS:-/usr/share/polkit-1/actions}
policy=$actions/org.dhd.root.home.policy

# As the administrator only where that is needed to write there.
as_admin() {
    if [ -w "$actions" ] || [ "$(id -u)" = 0 ]; then
        "$@"
    else
        echo "This writes to $actions, which needs the administrator:"
        echo "  sudo $*"
        sudo "$@"
    fi
}

case "${1:-}" in
enable)
    if [ ! -x "$helper" ]; then
        echo "admin-policy.sh: $helper is not there; run dist/install.sh first" >&2
        exit 1
    fi
    if [ ! -d "$actions" ]; then
        echo "admin-policy.sh: $actions is not there; is polkit installed?" >&2
        exit 1
    fi
    made=$(mktemp)
    trap 'rm -f "$made"' EXIT
    # Its own name, so that it sits beside the package's rule if both are
    # installed, and its own path.
    sed -e 's|<action id="org.dhd.root">|<action id="org.dhd.root.home">|' \
        -e "s|>/usr/bin/dhd-root<|>$helper<|" \
        -e 's|Installed by the package, for the helper at /usr/bin/dhd-root.|Installed by dist/admin-policy.sh, for the helper in a home folder.|' \
        "$here/org.dhd.root.policy" > "$made"
    if ! grep -q ">$helper<" "$made" || ! grep -q 'id="org.dhd.root.home"' "$made"; then
        echo "admin-policy.sh: dist/org.dhd.root.policy is not as expected; nothing written" >&2
        exit 1
    fi
    as_admin install -m 644 "$made" "$policy"
    echo "Written: $policy"
    echo "DHD now asks for the administrator's password in its own words, and"
    echo "polkit keeps one that was given for about five minutes."
    ;;
disable)
    if [ ! -e "$policy" ]; then
        echo "Nothing to remove: $policy is not there."
        exit 0
    fi
    as_admin rm -f "$policy"
    echo "Removed: $policy"
    ;;
status)
    if [ -e "$policy" ]; then
        echo "enabled: $policy"
        grep -o 'exec.path">[^<]*' "$policy" | sed 's|.*">|  for |'
    else
        echo "not enabled: pkexec asks under its general rule, every time"
    fi
    ;;
*)
    sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
