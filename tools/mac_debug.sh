out=target/smoke; mkdir -p $out /tmp/B.app/Contents/MacOS
cp target/debug/Blink /tmp/B.app/Contents/MacOS/Blink
sed "s/@VERSION@/1.9.0/g" packaging/mac/Info.plist > /tmp/B.app/Contents/Info.plist
codesign --force --sign - /tmp/B.app
blink=/tmp/B.app/Contents/MacOS/Blink
sed -n '/^cat > \/tmp\/press.swift/,/^swiftc/p' tools/smoke_mac.sh > /tmp/mk.sh; bash /tmp/mk.sh
open -a TextEdit README.md; sleep 3
try() { # name, keys...
    name=$1; shift
    BLINK_DEBUG=1 "$blink" site/img/promo.png > $out/$name.log 2>&1 &
    p=$!
    sleep 4
    screencapture -x $out/$name-before.png
    for k in "$@"; do echo "key $k" >> $out/$name.log; /tmp/press $k; sleep 1.2; done
    sleep 2
    lsappinfo front; lsappinfo info "$(lsappinfo front)" | head -5
    if kill -0 $p 2>/dev/null; then echo "$name: STILL OPEN"; sample $p 1 -file $out/$name.sample > /dev/null; kill -9 $p; else echo "$name: closed"; fi
    echo "--- $name"; cat $out/$name.log
}
try close "13 cmd"
try copyclose "8 cmd" "13 cmd"
try quit "12 cmd"
"$blink" --settings > $out/s.log 2>&1 & p=$!; sleep 4; screencapture -x $out/settings.png; /tmp/press 13 cmd; sleep 2; kill -0 $p && echo settings open || echo settings closed
