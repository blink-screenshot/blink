#!/usr/bin/env bash
# Builds dist/Blink-macOS.dmg: one app for Apple silicon and Intel. Run it on a Mac:
#
#     ./tools/package_mac.sh
#
# MAC_SIGN_IDENTITY: the name of a certificate in the keychain to sign with. Without it the app
# is signed "ad hoc": it runs, but macOS warns about it after downloading, and forgets its
# permissions at every update (see docs/DEVELOPMENT.md).
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
identity=${MAC_SIGN_IDENTITY:--}
export MACOSX_DEPLOYMENT_TARGET=12.0

for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release --target "$target"
done

stage=target/mac
rm -rf "$stage"
app=$stage/dmg/Blink.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist
lipo -create -output "$app/Contents/MacOS/Blink" \
    target/aarch64-apple-darwin/release/Blink target/x86_64-apple-darwin/release/Blink
sed "s/@VERSION@/$version/g" packaging/mac/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
cp packaging/mac/Blink.icns LICENSE THIRD-PARTY-NOTICES.md "$app/Contents/Resources/"
if [ "$identity" = "-" ]; then
    codesign --force --sign - "$app"
else
    codesign --force --options runtime --timestamp --sign "$identity" "$app"
fi
codesign --verify --strict --verbose=2 "$app"

ln -s /Applications "$stage/dmg/Applications"
rm -f dist/Blink-macOS.dmg
# hdiutil now and then finds the folder busy (Spotlight looks at it).
for try in 1 2 3; do
    if hdiutil create -volname Blink -srcfolder "$stage/dmg" -fs HFS+ -format UDZO dist/Blink-macOS.dmg; then
        break
    fi
    [ "$try" = 3 ] && exit 1
    sleep 5
done
ls -l dist/Blink-macOS.dmg
