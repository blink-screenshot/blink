#!/usr/bin/env bash
# Builds dist/Blink-linux-x86_64.tar.gz and dist/Blink-amd64.deb. Needs dpkg. Build on the
# oldest Ubuntu to support: the result needs at least its glibc.
#
#     ./tools/package_linux.sh
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
id=io.github.blink_screenshot.Blink

cargo build --release
stage=target/linux
rm -rf "$stage"
mkdir -p dist

# ---- .tar.gz: Blink is one program, which adds itself to the app menu
dir=$stage/tar
install -Dm755 target/release/Blink "$dir/blink"
install -m644 LICENSE THIRD-PARTY-NOTICES.md "$dir"
tar -C "$dir" --owner=0 --group=0 --numeric-owner -cf - blink LICENSE THIRD-PARTY-NOTICES.md | gzip -9 > dist/Blink-linux-x86_64.tar.gz

# ---- .deb
# The files of the package, below $1.
files() {
    install -Dm755 target/release/Blink "$1/usr/bin/blink"
    install -Dm644 "packaging/linux/$id.desktop" "$1/usr/share/applications/$id.desktop"
    install -Dm644 assets/blink.png "$1/usr/share/icons/hicolor/256x256/apps/$id.png"
    install -Dm644 assets/blink.svg "$1/usr/share/icons/hicolor/scalable/apps/$id.svg"
    install -Dm644 THIRD-PARTY-NOTICES.md "$1/usr/share/doc/blink-screenshot/THIRD-PARTY-NOTICES.md"
    install -Dm644 LICENSE "$1/usr/share/doc/blink-screenshot/LICENSE"
}

deb=$stage/deb
files "$deb"
mv "$deb/usr/share/doc/blink-screenshot/LICENSE" "$deb/usr/share/doc/blink-screenshot/copyright"
mkdir -p "$deb/DEBIAN"
sed -e "s/@VERSION@/$version/" -e "s/@SIZE@/$(du -sk "$deb/usr" | cut -f1)/" packaging/linux/control > "$deb/DEBIAN/control"
chmod -R u=rwX,go=rX "$deb"
dpkg-deb --root-owner-group --build "$deb" dist/Blink-amd64.deb
ls -l dist
