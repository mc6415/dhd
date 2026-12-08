#!/bin/sh
# Draws the pictures in the README again, into assets/screenshots/.
#
# Nothing here opens a window or touches your files: the pictures are drawn
# by a test (renders_screenshots_for_the_readme), in memory, of a pretend
# home folder under the temporary folder. They are then given the window's
# rounded corners and made smaller.
#
# Needs ImageMagick (magick).
set -eu

cd "$(dirname "$0")/.."

command -v magick >/dev/null || {
    echo "ImageMagick is needed: its 'magick' command was not found" >&2
    exit 1
}

rm -f target/screenshots/readme-*.png
ICED_TEST_BACKEND=tiny-skia cargo test -p dhd -- --ignored renders_screenshots_for_the_readme

out=assets/screenshots
mkdir -p "$out"
rm -f "$out"/*.png

# The window is drawn at twice its size with a corner radius of 10.
radius=20
for drawn in target/screenshots/readme-*-tiny-skia.png; do
    name=$(basename "$drawn" -tiny-skia.png)
    name=${name#readme-}
    case $name in
        hero) width=2560 ;;
        theme-*) width=1280 ;;
        *) width=1600 ;;
    esac
    size=$(magick identify -format '%wx%h' "$drawn")
    magick "$drawn" \
        \( -size "$size" xc:black -fill white \
           -draw "roundrectangle 0,0 %[fx:w-1],%[fx:h-1] $radius,$radius" \) \
        -alpha off -compose CopyOpacity -composite \
        -resize "${width}x" -strip -define png:compression-level=9 \
        "$out/$name.png"
done

ls -l "$out"
