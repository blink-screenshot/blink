#!/usr/bin/env bash
# Tries a built Blink for real on a virtual X11 screen: hotkey, overlay, clipboard, windows.
#
#     ./tools/smoke_linux.sh target/release/Blink [folder for pictures] [.tar.gz to update from]
#
# Needs xvfb, openbox, dbus, xdotool, xclip and imagemagick.
set -euo pipefail
blink=$(realpath "$1")
out=$(mkdir -p "${2:-target/smoke}" && realpath "${2:-target/smoke}")
archive=${3:+$(realpath "$3")}

if [ -z "${BLINK_SMOKE_BUS:-}" ]; then
    export BLINK_SMOKE_BUS=1
    exec dbus-run-session -- "$0" "$blink" "$out" ${archive:+"$archive"}
fi

home=$(mktemp -d)
export HOME=$home XDG_RUNTIME_DIR=$home/run DISPLAY=:97 LIBGL_ALWAYS_SOFTWARE=1 LC_ALL=C.UTF-8
unset WAYLAND_DISPLAY XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME
mkdir -pm700 "$XDG_RUNTIME_DIR" "$HOME/.config/Blink"
echo '{"after_capture_open_editor": false, "after_capture_copy": true}' > "$HOME/.config/Blink/config.json"

Xvfb :97 -screen 0 1280x800x24 > "$out/xvfb.log" 2>&1 &
pids=$!
# shellcheck disable=SC2064
trap 'kill $pids 2>/dev/null || true; rm -rf "$home"' EXIT
wait_for() { # seconds, what, command...
    local n=$(($1 * 10)) what=$2
    shift 2
    until "$@" > /dev/null 2>&1; do
        n=$((n - 1))
        if [ $n -le 0 ]; then
            echo "FAILED: $what" >&2
            import -window root "$out/failed.png" || true
            cat "$out/blink.log" >&2 || true
            exit 1
        fi
        sleep 0.1
    done
    echo "ok: $what"
}
wait_for 10 "screen" xdotool getdisplaygeometry
openbox > "$out/openbox.log" 2>&1 &
pids="$pids $!"
xsetroot -solid '#336699'
sleep 1

"$blink" > "$out/blink.log" 2>&1 &
pids="$pids $!"
wait_for 20 "Blink runs" grep -q region "$HOME/.config/Blink/hotkey_status.json"
# Not at the moment the window manager is busy with a new window: then it has the keyboard.
sleep 1.5
xdotool mousemove 200 200 key shift+Print
size() { [ "$(xclip -selection clipboard -t image/png -o 2>/dev/null | identify -format '%wx%h' - 2>/dev/null)" = "$1" ]; }
wait_for 20 "hotkey: the whole screen on the clipboard" size 1280x800

# Once more while the notification about that one is open: it is not in the picture.
picture() { xclip -selection clipboard -t image/png -o > "$out/$1.png"; }
picture first
sleep 2
import -window root "$out/notice.png"
xclip -selection clipboard -i /dev/null
sleep 0.5
xdotool key shift+Print
wait_for 20 "a second time" size 1280x800
picture second
different=$(compare -metric AE "$out/first.png" "$out/second.png" null: 2>&1) || true
[ "${different%% *}" = 0 ] || { echo "FAILED: the notification is in the picture ($different pixels)" >&2; exit 1; }
echo "ok: without the notification"

"$blink" --capture region
sleep 3
xdotool mousemove 300 300
sleep 0.5
import -window root "$out/overlay.png"
xdotool mousemove 120 130 mousedown 1 mousemove 260 240 mousemove 420 330
sleep 0.3
xdotool mouseup 1
wait_for 20 "overlay: a region on the clipboard" size 301x201

"$blink" --settings > "$out/settings.log" 2>&1 &
pids="$pids $!"
wait_for 30 "settings window" xdotool search --name 'Blink.*[Ss]ettings'
sleep 2
import -window root "$out/settings.png"

if [ -n "$archive" ]; then
    before=$(stat -c %i "$blink")
    cp "$archive" "$home/update.tar.gz"
    "$blink" --install-update "$home/update.tar.gz"
    [ "$(stat -c %i "$blink")" != "$before" ] || { echo "FAILED: the update is in place" >&2; exit 1; }
    echo "ok: the update is in place"
    xclip -selection clipboard -i /dev/null
    sleep 1
    xdotool mousemove 200 200 key shift+Print
    wait_for 20 "after the update: a hotkey works" size 1280x800
fi
"$blink" --quit
echo "All good."
