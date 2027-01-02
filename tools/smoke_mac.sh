#!/usr/bin/env bash
# Tries the packaged app for real: installs dist/Blink-macOS.dmg and takes screenshots with it.
# For CI machines: it changes the privacy settings of the Mac it runs on.
#
#     ./tools/smoke_mac.sh [folder for pictures]
set -uo pipefail
cd "$(dirname "$0")/.."
out=${1:-target/smoke}
mkdir -p "$out"
id=io.github.blink_screenshot.Blink
app=/Applications/Blink.app
[ "${CI:-}" = true ] || { echo "Only for CI machines: this changes the privacy settings of the Mac."; exit 1; }
blink=$app/Contents/MacOS/Blink
failed=0

ok() { echo "ok: $1"; }
no() { echo "FAILED: $1"; failed=1; shot "failed-$(date +%s)"; }
shot() { screencapture -x "$out/$1.png"; }
wait_for() { # seconds, what, command...
    local n=$(($1 * 5)) what=$2
    shift 2
    until "$@" > /dev/null 2>&1; do
        n=$((n - 1))
        [ $n -le 0 ] && { no "$what"; return 1; }
        sleep 0.2
    done
    ok "$what"
}

hdiutil attach -nobrowse -readonly -mountpoint /tmp/blink-dmg dist/Blink-macOS.dmg > /dev/null
rm -rf "$app"
ditto /tmp/blink-dmg/Blink.app "$app"
hdiutil detach /tmp/blink-dmg > /dev/null

# What a user does in System Settings.
for db in "/Library/Application Support/com.apple.TCC/TCC.db" "$HOME/Library/Application Support/com.apple.TCC/TCC.db"; do
    for service in ScreenCapture PostEvent Accessibility ListenEvent; do
        sudo sqlite3 "$db" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier, flags) VALUES ('kTCCService$service', '$id', 0, 2, 3, 1, 'UNUSED', 0);" || true
    done
done

support="$HOME/Library/Application Support/Blink"
mkdir -p "$support"
echo '{"after_capture_open_editor": false, "after_capture_copy": true}' > "$support/config.json"
size() { # the size of the picture on the clipboard
    osascript -e 'set f to open for access POSIX file "/tmp/clip.png" with write permission' -e 'set eof f to 0' \
        -e 'write (the clipboard as «class PNGf») to f' -e 'close access f' > /dev/null 2>&1 || return 1
    sips -g pixelWidth -g pixelHeight /tmp/clip.png | awk '/pixel/ { printf "%s ", $2 }'
}
is() { [ "$(size)" = "$1 " ]; }
empty() { osascript -e 'set the clipboard to "-"'; }
keys() { osascript -e "tell application \"System Events\" to keystroke \"$1\" using {command down, shift down}"; }

screen=$(system_profiler SPDisplaysDataType | grep -i resolution | head -1)
echo "$screen"
open "$app" || no "start"
wait_for 20 "Blink runs" grep -q region "$support/hotkey_status.json"
sleep 1
shot tray
open -a TextEdit README.md
sleep 3

empty
keys 1
sleep 4
shot after-screen
echo "clipboard: $(size)"

empty
"$blink" --capture region
sleep 3
cliclick m:300,300
sleep 0.5
shot overlay
cliclick dd:120,130 w:100 dm:260,240 w:100 dm:420,330 w:100 du:420,330
sleep 3
shot after-region
wait_for 10 "overlay: a region on the clipboard" is "301 201"

empty
"$blink" --capture region
sleep 2
osascript -e 'tell application "System Events" to key code 53'
sleep 1.5
shot after-escape

"$blink" --capture window
sleep 4
shot after-window
echo "clipboard: $(size)"

"$blink" --popup capture &
sleep 3
shot menu
osascript -e 'tell application "System Events" to key code 53'

"$blink" --settings &
sleep 4
shot settings
osascript -e 'tell application "System Events" to keystroke "w" using command down'
sleep 1

cp /tmp/clip.png "$out/clip.png"
"$blink" "$out/clip.png" &
sleep 4
shot editor
"$blink" --quit
exit $failed
