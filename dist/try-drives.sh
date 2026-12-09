#!/bin/sh
# Tries DHD's copying and moving on drives of other kinds than the one you
# build on: FAT and exFAT, as sticks and cards are, and ext4.
#
#   dist/try-drives.sh [KIND...]      vfat, exfat, ext4; all three if none
#
# Run it as yourself, not with sudo: it needs no password, and as root it
# would try something else than what DHD does for you, with root's tools.
#
# What it does, for each kind in turn, and undoes again:
#
#   1. makes a 64 MiB file in a new folder under $TMPDIR (or /tmp);
#   2. writes an empty file system of that kind into the file. This touches
#      nothing but the file, and needs no password;
#   3. asks UDisks to treat the file as a drive and mount it, as plugging a
#      stick in would. While the test runs it shows in file managers as a
#      drive called DHDTRY;
#   4. runs the one test that is made for this, with what it found printed;
#   5. unmounts the drive, lets go of the file and deletes it.
#
# Nothing else is mounted, unmounted or written to, and nothing is done as
# root. If UDisks wants a password for any of it, this stops and says so
# rather than ask. Stopped with ctrl+c, it still does step 5.
#
# What the test holds any drive to: copying ends; what is said to be done
# is there, byte for byte; what the drive would not take is said; no part
# of a file is left when the drive fills up; a move that fails leaves the
# original. What each kind of drive makes of permissions, dates, links and
# odd names is printed for you to read, and is not judged.
#
# Needs udisksctl (udisks2), and for each kind its maker: mkfs.vfat
# (dosfstools), mkfs.exfat (exfatprogs), mkfs.ext4 (e2fsprogs). A kind
# whose maker is not installed is passed over.
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
size=64M
label=DHDTRY
work=
loop=
mounted=

tidy() {
    if [ -n "$mounted" ]; then
        udisksctl unmount --block-device "$loop" --no-user-interaction >/dev/null 2>&1 ||
            echo "Could not unmount $loop: do it from your file manager." >&2
        mounted=
    fi
    if [ -n "$loop" ]; then
        udisksctl loop-delete --block-device "$loop" --no-user-interaction >/dev/null 2>&1 ||
            echo "Could not let go of $loop: udisksctl loop-delete -b $loop" >&2
        loop=
    fi
    if [ -n "$work" ]; then
        rm -rf "$work"
        work=
    fi
}
trap tidy EXIT
trap 'exit 130' INT TERM

make() {
    case "$1" in
    vfat) mkfs.vfat -n "$label" "$2" ;;
    exfat) mkfs.exfat -L "$label" "$2" ;;
    # Yours from the start, as a stick's files are.
    ext4) mkfs.ext4 -q -L "$label" -E "root_owner=$(id -u):$(id -g)" "$2" ;;
    *)
        echo "Not a kind this knows: $1 (vfat, exfat, ext4)" >&2
        return 2
        ;;
    esac
}

try() {
    kind=$1
    if ! command -v "mkfs.$kind" >/dev/null 2>&1; then
        echo "== $kind: passed over, mkfs.$kind is not installed"
        return 0
    fi
    echo "== $kind"
    # Each step is looked at: called as it is below, a step that fails
    # does not stop the ones after it by itself.
    work=$(mktemp -d "${TMPDIR:-/tmp}/dhd-try-drives.XXXXXX") || return 1
    image=$work/drive.img
    truncate -s "$size" "$image" || return 1
    make "$kind" "$image" >/dev/null || {
        echo "mkfs.$kind could not make a file system in $image" >&2
        return 1
    }

    # "Mapped file … as /dev/loop3."
    said=$(udisksctl loop-setup --file "$image" --no-user-interaction) || {
        echo "UDisks would not take the file as a drive without a password." >&2
        return 1
    }
    loop=$(echo "$said" | sed -n 's|.* as \(/dev/[^ .]*\)\.*$|\1|p')
    if [ -z "$loop" ]; then
        echo "Could not tell which drive UDisks made of it: $said" >&2
        return 1
    fi
    # The desktop may have mounted it already, seeing a drive appear.
    udisksctl mount --block-device "$loop" --no-user-interaction >/dev/null 2>&1 || true
    at=
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        at=$(findmnt --noheadings --first-only --output TARGET --source "$loop" 2>/dev/null || true)
        [ -n "$at" ] && break
        sleep 0.3
    done
    if [ -z "$at" ]; then
        echo "The drive was made but not mounted: UDisks may want a password for that." >&2
        return 1
    fi
    mounted=yes

    (cd "$here" && DHD_TRY_DRIVE=$at cargo test --quiet -p dhd-core --lib -- \
        --ignored --nocapture a_drive_of_another_kind)
}

[ "$#" -gt 0 ] || set -- vfat exfat ext4
if [ "$(id -u)" = 0 ]; then
    echo "Run this as yourself, without sudo: it needs no password." >&2
    echo "As root nothing a drive refuses you would be refused, and the build is not root's." >&2
    exit 1
fi
command -v udisksctl >/dev/null 2>&1 || {
    echo "udisksctl is not installed (udisks2): nothing to try drives with." >&2
    exit 1
}
# The test is built before any drive is made, so that a build that fails
# is not taken for a drive that did not hold.
echo "Building the test..."
(cd "$here" && cargo test --quiet -p dhd-core --lib --no-run) || {
    echo "The test could not be built, so no drive was made or tried." >&2
    exit 1
}

wrong=
for kind in "$@"; do
    try "$kind" || wrong="$wrong $kind"
    # Whether it held or not, before the next is made.
    tidy
done
if [ -n "$wrong" ]; then
    echo "Something did not hold on:$wrong" >&2
    exit 1
fi
echo "All of it held."
