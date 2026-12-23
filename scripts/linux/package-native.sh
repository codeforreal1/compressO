#!/usr/bin/env bash
# Called with the verified DEB and its extracted root. Use the same binaries
# in both packages, and build the direct Arch download with the AUR recipe.
set -euo pipefail
version=$1
deb=$2
payload=$3
out=$4
work=$5
here=$(cd "$(dirname "$0")" && pwd)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]
mkdir -p "$out"/{rpm,arch} "$work"/{rpmbuild,aur}

rpmbuild -bb --define "_topdir $work/rpmbuild" --define "payload $payload" \
  --define "app_version ${version//-/\~}" "$here/compresso.spec"
rpmfile="$out/rpm/CompressO_${version}_x86_64.rpm"
cp "$work"/rpmbuild/RPMS/x86_64/compresso-*.rpm "$rpmfile"
rpm -K "$rpmfile"
rpm -qp --requires "$rpmfile"
mkdir "$work/check-rpm"
rpm2cpio "$rpmfile" | (cd "$work/check-rpm" && cpio -idm --quiet)

archver=${version//-/_}
sed -e "s/@VERSION@/$version/g" -e "s/@PKGVER@/$archver/g" \
  -e "s/@SHA256@/$(sha256sum "$deb" | cut -d' ' -f1)/g" \
  "$here/PKGBUILD.in" > "$work/aur/PKGBUILD"
(
  cd "$work/aur"
  cp "$deb" .
  # Ubuntu 22.04 has no makepkg. Only expose the recipe and its verified
  # local input to the pinned Arch builder. No repository access is needed.
  builder=()
  if ! command -v makepkg >/dev/null; then
    builder=(docker run --rm --network none --platform linux/amd64
      --user "$(id -u):$(id -g)" --env HOME=/build
      --volume "$PWD:/build" --workdir /build
      archlinux:base-devel@sha256:77c25013573c376b92eb96021aa0e2920d7430c0cb81c44dcfe98838d4b05b4a)
  fi
  "${builder[@]}" makepkg --printsrcinfo > .SRCINFO
  "${builder[@]}" env PKGEXT=.pkg.tar makepkg --nodeps --clean --noconfirm
)
# Use the same compression level regardless of the builder's makepkg.conf.
archtar="compresso-bin-$archver-1-x86_64.pkg.tar"
archfile="$archtar.zst"
zstd -q -19 -T1 -c "$work/aur/$archtar" > "$out/arch/$archfile"
tar -C "$work/aur" -czf "$out/arch/compresso-bin-$version-aur.tar.gz" PKGBUILD .SRCINFO
mkdir "$work/check-arch"
bsdtar -xf "$out/arch/$archfile" -C "$work/check-arch"
for format in rpm arch; do
  root="$work/check-$format"
  test "$(cat "$root/usr/lib/CompressO/package-format")" = "$format"
  for file in usr/bin/{compressO,compresso,compresso-cli} usr/lib/CompressO/tool-bundle/{bootstrap/lrzip,tools.tar.lrz,manifest.json}; do
    cmp "$payload/$file" "$root/$file"
  done
  desktop-file-validate "$root/usr/share/applications/CompressO.desktop"
  "$root/usr/bin/compresso" --version
done
