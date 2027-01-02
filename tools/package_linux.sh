#!/usr/bin/env bash
# Builds dist/Blink-x86_64.AppImage and dist/Blink-amd64.deb. Needs squashfs-tools, dpkg and
# curl. Build on the oldest Ubuntu to support: the result needs at least its glibc.
#
#     ./tools/package_linux.sh
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
id=io.github.blink_screenshot.Blink
# What an AppImage starts with: it mounts the rest of the file and runs it.
runtime_url=https://github.com/AppImage/type2-runtime/releases/download/@TAG@/runtime-x86_64
runtime_sha256=@SHA@

cargo build --release
stage=target/linux
rm -rf "$stage"
mkdir -p dist

# The files both packages have, below $1.
files() {
    install -Dm755 target/release/Blink "$1/usr/bin/blink"
    install -Dm644 "packaging/linux/$id.desktop" "$1/usr/share/applications/$id.desktop"
    install -Dm644 assets/blink.png "$1/usr/share/icons/hicolor/256x256/apps/$id.png"
    install -Dm644 assets/blink.svg "$1/usr/share/icons/hicolor/scalable/apps/$id.svg"
    install -Dm644 THIRD-PARTY-NOTICES.md "$1/usr/share/doc/blink-screenshot/THIRD-PARTY-NOTICES.md"
    install -Dm644 LICENSE "$1/usr/share/doc/blink-screenshot/LICENSE"
}

# ---- AppImage
dir=$stage/Blink.AppDir
files "$dir"
ln -s usr/bin/blink "$dir/AppRun"
cp "packaging/linux/$id.desktop" "$dir/$id.desktop"
cp assets/blink.png "$dir/$id.png"
ln -s "$id.png" "$dir/.DirIcon"
runtime=target/appimage-runtime-${runtime_sha256:0:12}
if [ ! -f "$runtime" ]; then
    curl -fsSL --retry 3 -o "$runtime.part" "$runtime_url"
    echo "$runtime_sha256  $runtime.part" | sha256sum -c -
    mv "$runtime.part" "$runtime"
fi
mksquashfs "$dir" "$stage/app.squashfs" -root-owned -noappend -comp zstd -Xcompression-level 19 -no-progress -quiet
cat "$runtime" "$stage/app.squashfs" > dist/Blink-x86_64.AppImage
chmod +x dist/Blink-x86_64.AppImage

# ---- .deb
deb=$stage/deb
files "$deb"
mv "$deb/usr/share/doc/blink-screenshot/LICENSE" "$deb/usr/share/doc/blink-screenshot/copyright"
mkdir -p "$deb/DEBIAN"
sed -e "s/@VERSION@/$version/" -e "s/@SIZE@/$(du -sk "$deb/usr" | cut -f1)/" packaging/linux/control > "$deb/DEBIAN/control"
chmod -R u=rwX,go=rX "$deb"
dpkg-deb --root-owner-group --build "$deb" dist/Blink-amd64.deb
ls -l dist
