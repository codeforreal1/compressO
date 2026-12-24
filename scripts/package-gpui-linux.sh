#!/usr/bin/env bash
# Build all four formats from the same native tree. Keep graphics drivers,
# Wayland/X11 and audio libraries on the host.
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-unknown-linux-gnu
version=$(node scripts/version.mjs)
node -e "require('node:assert/strict').equal(require('./tool-bundle/manifest.json').target, '$target')"
out="$PWD/target/release/bundle"
mkdir -p "$out"/{deb,appimage}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tree="$work/root"
app="$tree/usr/lib/CompressO"
mkdir -p "$app" "$tree/usr/bin" "$tree/usr/share/applications"
install -m755 "target/$target/release/CompressO" "$app/"
install -m755 "binaries/compresso-cli-$target" "$app/compresso-cli"
for exe in "$app"/{CompressO,compresso-cli}; do
  readelf -h "$exe" | grep -q 'Advanced Micro Devices X86-64'
  ldd "$exe" > "$work/libs"
  if grep -E 'not found|libwebkit' "$work/libs"; then exit 1; fi
done
cp -R tool-bundle LICENSES THIRD_PARTY_NOTICES.md "$app/"
test -x "$app/tool-bundle/bootstrap/lrzip"
test -s "$app/tool-bundle/tools.tar.lrz"
ln -s ../lib/CompressO/CompressO "$tree/usr/bin/compressO"
ln -s ../lib/CompressO/compresso-cli "$tree/usr/bin/compresso-cli"
ln -s compresso-cli "$tree/usr/bin/compresso"
for size in 32 64 128 256; do
  icon="${size}x${size}"
  source="$icon"
  if [ "$size" = 256 ]; then source=128x128@2x; fi
  install -Dm644 "assets/app-icons/$source.png" "$tree/usr/share/icons/hicolor/$icon/apps/CompressO.png"
done
desktop="$tree/usr/share/applications/CompressO.desktop"
mime=$(node -p "[...new Set(require('./packaging/file-associations.json').map(a=>a.mimeType))].join(';')")
cat > "$desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=CompressO
Exec=compressO %F
Icon=CompressO
Terminal=false
Categories=AudioVideo;Video;
MimeType=$mime;audio/x-wav;
DESKTOP
desktop-file-validate "$desktop"
chmod -R a+rX "$tree"
mkdir "$tree/DEBIAN"
cat > "$tree/DEBIAN/control" <<CONTROL
Package: compress-o
Version: ${version//-/\~}
Architecture: amd64
Maintainer: Code For Real <noreply@users.noreply.github.com>
Section: video
Priority: optional
Installed-Size: $(du -sk "$tree/usr" | cut -f1)
Depends: libc6 (>= 2.35), libgcc-s1, libasound2, libdbus-1-3, libfreetype6, libxkbcommon0, libxkbcommon-x11-0, libxcb1, libxcb-randr0, libxcb-util1, libxcb-xkb1, libvulkan1
Recommends: xdg-desktop-portal, xdg-utils
Description: CompressO media and document compressor
CONTROL
deb="$out/deb/CompressO_${version}_amd64.deb"
dpkg-deb -Zxz -z9 --root-owner-group --build "$tree" "$deb"
dpkg-deb --extract "$deb" "$work/deb"
"$work/deb/usr/bin/compresso" --help >/dev/null
cmp "$app/CompressO" "$work/deb/usr/bin/compressO"
bash scripts/linux/package-native.sh "$version" "$deb" "$work/deb" "$out" "$work"

rm -r "$tree/DEBIAN"
cp "$desktop" "$tree/CompressO.desktop"
cp "$tree/usr/share/icons/hicolor/256x256/apps/CompressO.png" "$tree/CompressO.png"
ln -s CompressO.png "$tree/.DirIcon"
cat > "$tree/AppRun" <<'APP'
#!/bin/sh
set -eu
bin="$(dirname "$0")/usr/bin"
if [ "${1:-}" = --cli ]; then
  shift
  exec "$bin/compresso-cli" "$@"
fi
exec "$bin/compressO" "$@"
APP
chmod 755 "$tree/AppRun"
# Type 2 AppImage = runtime followed by a SquashFS filesystem.
curl --fail --location --retry 3 -o "$work/runtime" \
  https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  $work/runtime" | sha256sum -c -
# Keep blocks small for random reads when running directly from the AppImage.
mksquashfs "$tree" "$work/root.sqfs" -noappend -all-root -comp zstd -Xcompression-level 19 -no-progress
image="$out/appimage/CompressO_${version}_amd64.AppImage"
cat "$work/runtime" "$work/root.sqfs" > "$image"
chmod 755 "$image"
cd "$work"
"$image" --appimage-extract >/dev/null
cmp "$app/CompressO" squashfs-root/usr/bin/compressO
cmp "$app/tool-bundle/tools.tar.lrz" squashfs-root/usr/lib/CompressO/tool-bundle/tools.tar.lrz
squashfs-root/AppRun --cli --help >/dev/null
