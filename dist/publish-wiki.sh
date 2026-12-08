#!/bin/sh
# Copies the pages in wiki/ to the project's GitHub wiki.
#
# The pages are written to be read in the repository, where they link to each
# other as `Page.md`. A GitHub wiki wants the links without the `.md`, so
# they are rewritten on the way.
#
# GitHub makes a wiki's repository the first time a page is saved through the
# website: open the repository's Wiki tab and save any page once, then run
# this. (A private repository has a wiki only on a paid plan.)
#
#   dist/publish-wiki.sh            the wiki of the "origin" remote
#   dist/publish-wiki.sh <url>      another wiki repository
#   dist/publish-wiki.sh --dry-run  build the pages in a folder and say where
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
dry=
url=
for arg in "$@"; do
    case $arg in
    --dry-run) dry=1 ;;
    -h | --help)
        sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *) url=$arg ;;
    esac
done

if [ -z "$url" ]; then
    origin=$(git -C "$root" remote get-url origin)
    url="${origin%.git}.wiki.git"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

build() {
    for page in "$root"/wiki/*.md; do
        # [text](Page.md) and [text](Page.md#part) lose the .md; links to
        # other places are left alone.
        sed -E 's/\]\(([A-Za-z0-9_-]+)\.md(#[^)]*)?\)/](\1\2)/g' "$page" >"$1/$(basename "$page")"
    done
}

if [ -n "$dry" ]; then
    out=$(mktemp -d)
    build "$out"
    echo "The pages as the wiki would have them are in $out"
    exit 0
fi

git clone --quiet "$url" "$work/wiki" || {
    echo "Could not fetch $url" >&2
    echo "Open the repository's Wiki tab on GitHub and save a first page, then try again." >&2
    exit 1
}
# Pages that are gone from wiki/ go from the wiki too.
rm -f "$work/wiki"/*.md
build "$work/wiki"
cd "$work/wiki"
git add -A
if git diff --cached --quiet; then
    echo "The wiki is already up to date."
    exit 0
fi
# Signed as the last commit of the source is, whatever this machine's own
# git identity may be.
git -c user.name="$(git -C "$root" log -1 --format=%an)" \
    -c user.email="$(git -C "$root" log -1 --format=%ae)" \
    commit --quiet -m "Pages from $(git -C "$root" rev-parse --short HEAD)"
git push --quiet
echo "Published $(ls ./*.md | wc -l) pages to $url"
