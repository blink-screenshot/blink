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
rm -f "$HOME/Library/LaunchAgents/$id.plist"
echo '{"after_capture_open_editor": false, "after_capture_copy": true, "start_with_windows": true}' > "$support/config.json"
size() { # the size of the picture on the clipboard
    osascript -e 'set f to open for access POSIX file "/tmp/clip.png" with write permission' -e 'set eof f to 0' \
        -e 'write (the clipboard as «class PNGf») to f' -e 'close access f' > /dev/null 2>&1 || return 1
    sips -g pixelWidth -g pixelHeight /tmp/clip.png | awk '/pixel/ { printf "%s ", $2 }'
}
is() { [ "$(size)" = "$1 " ]; }
empty() { osascript -e 'set the clipboard to "-"'; }

gone() { ! pgrep -f -- "$1" > /dev/null; }
running() { pgrep -f -- "$1" > /dev/null; }
text_has() { pbpaste | grep -q "$1"; }
taller() { # than $1, for the picture on the clipboard
    local s
    s=$(size) || return 1
    [ "$(echo "$s" | awk '{ print $2 }')" -gt "$1" ]
}

# Presses a key by its code: 18 to 29 are the digits, 53 is Esc. ("keystroke" of System Events
# types a letter, which no hotkey answers to.)
cat > /tmp/press.swift <<'EOF'
import CoreGraphics
import Foundation
let args = CommandLine.arguments.dropFirst()
let source = CGEventSource(stateID: .hidSystemState)
var flags: CGEventFlags = []
func send(_ key: CGKeyCode, _ down: Bool) {
    let e = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: down)!
    e.flags = flags
    e.post(tap: .cghidEventTap)
    usleep(40000)
}
// The modifiers go down and up like on a keyboard, or they stay "held".
if args.contains("cmd") { flags.insert(.maskCommand); send(55, true) }
if args.contains("shift") { flags.insert(.maskShift); send(56, true) }
send(CGKeyCode(args.first!)!, true)
send(CGKeyCode(args.first!)!, false)
if args.contains("shift") { flags.remove(.maskShift); send(56, false) }
if args.contains("cmd") { flags.remove(.maskCommand); send(55, false) }
EOF
swiftc -O -o /tmp/press /tmp/press.swift
press() { /tmp/press "$@"; }

for i in $(seq 1 90); do echo "Line $i: the quick brown fox jumps over the lazy dog"; done > /tmp/lines.txt

open "$app" || no "start"
wait_for 20 "Blink runs" grep -q region "$support/hotkey_status.json"
cat "$support/hotkey_status.json"
echo
wait_for 5 "starts at login" plutil -lint "$HOME/Library/LaunchAgents/$id.plist"
sleep 1
shot tray
open -a TextEdit /tmp/lines.txt
sleep 3

# macOS 15 asks once a month whether an app may still see the whole screen.
"$blink" --capture screen
sleep 4
shot monthly-question
cliclick c:511,368
sleep 1

empty
press 18 cmd shift
wait_for 10 "hotkey: the whole screen on the clipboard" is "1024 768" && shot after-screen

empty
"$blink" --capture region
sleep 2.5
cliclick m:300,300
sleep 0.5
shot overlay
cliclick dd:120,130 w:100 dm:260,240 w:100 dm:420,330 w:100 du:420,330
wait_for 10 "overlay: a region on the clipboard" is "301 201" && shot after-region

"$blink" --capture region
sleep 2.5
running "--shoot" || no "the overlay is open"
press 53
wait_for 5 "Esc closes the overlay" gone "--shoot"

empty
"$blink" --capture window
wait_for 10 "the active window on the clipboard" taller 300
window=$(size | awk '{ print $2 }')

empty
"$blink" --capture scrolling
sleep 2.5
shot overlay-scrolling
cliclick m:330,300 w:200 c:330,300
wait_for 40 "a scrolling capture, taller than the window ($window)" taller 1150
echo "scrolled: $(size)"
wait_for 30 "the scrolling capture is done" gone "--shoot"
cp /tmp/clip.png "$out/scrolled.png"

empty
"$blink" --capture text
sleep 2.5
cliclick m:200,200
sleep 8
shot overlay-text
cliclick c:200,200
wait_for 15 "text from the screen" text_has "quick brown fox"
echo "text: $(pbpaste)"
[ "$(pbpaste | grep -c .)" = 1 ] || no "only the line that was clicked"

"$blink" --popup capture &
sleep 2.5
shot menu
press 53
wait_for 5 "Esc closes the menu" gone "--popup"

"$blink" --settings &
sleep 4
shot settings
running "--settings" || no "the settings window is open"
press 13 cmd
wait_for 5 "Cmd+W closes the settings" gone "--settings"

empty
"$blink" "$out/scrolled.png" &
sleep 4
shot editor
lsappinfo info -only name "$(lsappinfo front)"
press 8 cmd
wait_for 10 "the editor copies with Cmd+C" taller 1150
press 13 cmd
wait_for 8 "Cmd+W closes the editor" gone scrolled.png

# With a drawing that is not saved, it asks first.
"$blink" "$out/scrolled.png" &
sleep 4
cliclick dd:440,300 w:100 dm:500,400 w:100 dm:560,480 w:100 du:560,480
sleep 1
press 12 cmd
sleep 2
shot unsaved
if running scrolled.png; then ok "Cmd+Q asks about unsaved work"; else no "Cmd+Q asks about unsaved work"; fi
pkill -f scrolled.png

before=$(stat -f %i "$app")
cp dist/Blink-macOS.dmg /tmp/update.dmg
"$blink" --install-update /tmp/update.dmg
changed() { [ -d "$app" ] && [ "$(stat -f %i "$app")" != "$before" ]; }
wait_for 20 "the update is in place" changed
sleep 3
running "$blink" || no "Blink runs again after the update"
shot after-update
ls -a /Applications | grep -i "\.blink" && no "the old version is gone"
"$blink" --quit
wait_for 5 "Blink quits" gone "$blink"
exit $failed
