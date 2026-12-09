#!/bin/sh
# Draws the pictures in the README again, into assets/screenshots/.
#
# Nothing here opens a window or touches your files: the pictures are drawn
# by tests (those named ..._for_the_readme), in memory, of a pretend home
# folder under the temporary folder. They are then given the window's
# rounded corners and made smaller. The moving ones are drawn as frames
# (crates/dhd/src/film.rs) and put together here.
#
# Needs ImageMagick (magick), and ffmpeg for the moving pictures.
set -eu

cd "$(dirname "$0")/.."

for tool in magick ffmpeg; do
    command -v "$tool" >/dev/null || {
        echo "'$tool' is needed and was not found" >&2
        exit 1
    }
done

rm -f target/screenshots/readme-*.png target/screenshots/anim-*
ICED_TEST_BACKEND=tiny-skia cargo test -p dhd -- --ignored for_the_readme

out=assets/screenshots
mkdir -p "$out"
rm -f "$out"/*.png "$out"/*.gif

# The window is drawn at twice its size with a corner radius of 10.
radius=20

# Gives a picture of DHD's window its rounded corners.
rounded() {
    size=$(magick identify -format '%wx%h' "$1")
    magick "$1" \
        \( -size "$size" xc:black -fill white \
           -draw "roundrectangle 0,0 %[fx:w-1],%[fx:h-1] $radius,$radius" \) \
        -alpha off -compose CopyOpacity -composite "$2"
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

for drawn in target/screenshots/readme-*-tiny-skia.png; do
    name=$(basename "$drawn" -tiny-skia.png)
    name=${name#readme-}
    case $name in
        hero | editor) width=2560 ;;
        theme-*) width=1280 ;;
        *) width=1600 ;;
    esac
    case $name in
        # The theme editor has the desktop's own frame: what is drawn is
        # the inside of it, whose corners are not DHD's to round.
        editor*) cp "$drawn" "$work/still.png" ;;
        *) rounded "$drawn" "$work/still.png" ;;
    esac
    magick "$work/still.png" \
        -resize "${width}x" -strip -define png:compression-level=9 \
        "$out/$name.png"
done

# The moving pictures. Beside each film's frames is a list: on each line a
# frame's file and how many hundredths of a second it is shown.
for list in target/screenshots/anim-*.txt; do
    name=$(basename "$list" .txt)
    name=${name#anim-}
    frames="$work/$name"
    mkdir -p "$frames"
    {
        echo "ffconcat version 1.0"
        while read -r frame hundredths; do
            case $name in
                editor*) cp "target/screenshots/$frame" "$frames/$frame" ;;
                *) rounded "target/screenshots/$frame" "$frames/$frame" ;;
            esac
            echo "file '$frames/$frame'"
            echo "duration $(awk "BEGIN { print $hundredths / 100 }")"
            last=$frame
        done <"$list"
        # The last is named again, or its time is not kept.
        echo "file '$frames/$last'"
    } >"$frames/frames.ffconcat"
    # One palette for the whole film, and a regular dither: the gentlest on
    # the sample wallpaper's gradients, and what changes least from frame
    # to frame, which is what keeps the file small.
    ffmpeg -v error -y -f concat -safe 0 -i "$frames/frames.ffconcat" \
        -vf "scale=1000:-1:flags=lanczos,split[a][b];[a]palettegen=stats_mode=full:reserve_transparent=1[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle:alpha_threshold=128" \
        -fps_mode vfr "$out/$name.gif"
done

ls -l "$out"
