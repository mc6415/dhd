#!/bin/sh
# Tries DHD's copying and moving on drives of other kinds than the one you
# build on: FAT and exFAT, as sticks and cards are, and ext4.
#
#   dist/try-drives.sh [KIND...]      vfat, exfat, ext4; all three if none
#
# Run it as yourself, not with sudo. It asks for your password itself, once,
# because mounting anything takes root: UDisks, which mounts a stick for
# you without one, wants one before it will take a file for a drive. Two
# commands are run as root for each kind, `mount` and `umount`, and nothing
# else is: the build and the test are yours, as DHD is when you use it.
#
# What it does, for each kind in turn, and undoes again:
#
#   1. makes a 64 MiB file and an empty folder in a new folder under
#      $TMPDIR (or /tmp);
#   2. writes an empty file system of that kind into the file. This touches
#      nothing but the file, and needs no password;
#   3. mounts the file on the folder, as root, with the settings UDisks
#      gives a stick of that kind, so that the files on it are yours;
#   4. runs the one test that is made for this, with what it found printed;
#   5. unmounts it, as root, and deletes the file and the folder.
#
# Nothing else is mounted, unmounted or written to. Stopped with ctrl+c,
# it still does step 5.
#
# What the test holds any drive to: copying ends; what is said to be done
# is there, byte for byte; what the drive would not take is said; no part
# of a file is left when the drive fills up; a move that fails leaves the
# original. What each kind of drive makes of permissions, dates, links and
# odd names is printed for you to read, and is not judged.
#
# Needs sudo, and for each kind its maker: mkfs.vfat (dosfstools),
# mkfs.exfat (exfatprogs), mkfs.ext4 (e2fsprogs). A kind whose maker is
# not installed is passed over.
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
size=64M
label=DHDTRY
work=
at=

tidy() {
    if [ -n "$at" ]; then
        sudo umount "$at" ||
            echo "Could not unmount $at: sudo umount $at, then delete $work" >&2
        # Left where it is if that failed: deleting would reach into the drive.
        if mountpoint -q "$at" 2>/dev/null; then
            work=
        fi
        at=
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
    esac
}

# What UDisks mounts a stick of each kind with.
settings() {
    mine="uid=$(id -u),gid=$(id -g)"
    case "$1" in
    vfat) echo "nosuid,nodev,$mine,shortname=mixed,utf8=1,showexec,flush" ;;
    exfat) echo "nosuid,nodev,$mine,iocharset=utf8,errors=remount-ro" ;;
    ext4) echo "nosuid,nodev,errors=remount-ro" ;;
    esac
}

# 0: all of it held. 1: something did not. 2: the drive could not be made,
# so nothing was tried on it.
try() {
    kind=$1
    case "$kind" in
    vfat | exfat | ext4) ;;
    *)
        echo "== $kind: not a kind this knows (vfat, exfat, ext4)" >&2
        return 2
        ;;
    esac
    if ! command -v "mkfs.$kind" >/dev/null 2>&1; then
        echo "== $kind: passed over, mkfs.$kind is not installed"
        return 0
    fi
    echo "== $kind"
    # Each step is looked at: called as it is below, a step that fails
    # does not stop the ones after it by itself.
    work=$(mktemp -d "${TMPDIR:-/tmp}/dhd-try-drives.XXXXXX") || return 2
    image=$work/drive.img
    truncate -s "$size" "$image" || return 2
    mkdir "$work/drive" || return 2
    make "$kind" "$image" >/dev/null || {
        echo "mkfs.$kind could not make a file system in $image" >&2
        return 2
    }
    sudo mount -t "$kind" -o "loop,$(settings "$kind")" "$image" "$work/drive" || {
        echo "The $kind drive could not be mounted, so nothing was tried on it." >&2
        return 2
    }
    at=$work/drive

    (cd "$here" && DHD_TRY_DRIVE=$at cargo test --quiet -p dhd-core --lib -- \
        --ignored --nocapture a_drive_of_another_kind) || return 1
}

[ "$#" -gt 0 ] || set -- vfat exfat ext4
if [ "$(id -u)" = 0 ]; then
    echo "Run this as yourself, without sudo: it asks for your password itself." >&2
    echo "As root nothing a drive refuses you would be refused, and the build is not root's." >&2
    exit 1
fi
command -v sudo >/dev/null 2>&1 || {
    echo "sudo is not installed: there is nothing to mount the drives with." >&2
    exit 1
}
# The test is built before any drive is made, so that a build that fails
# is not taken for a drive that did not hold.
echo "Building the test..."
(cd "$here" && cargo test --quiet -p dhd-core --lib --no-run) || {
    echo "The test could not be built, so no drive was made or tried." >&2
    exit 1
}
echo "Mounting takes root: mount and umount are run with sudo, and nothing else is."
sudo -v || {
    echo "Without that no drive can be mounted, so none was made or tried." >&2
    exit 1
}

wrong=
untried=
for kind in "$@"; do
    held=0
    try "$kind" || held=$?
    case "$held" in
    0) ;;
    1) wrong="$wrong $kind" ;;
    *) untried="$untried $kind" ;;
    esac
    # Whether it held or not, before the next is made.
    tidy
done
[ -z "$untried" ] || echo "Could not be tried:$untried" >&2
[ -z "$wrong" ] || echo "Something did not hold on:$wrong" >&2
if [ -n "$wrong$untried" ]; then
    exit 1
fi
echo "All of it held."
