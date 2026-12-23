Name: compresso
Version: %{app_version}
Release: 1
Summary: Offline media and document compressor
License: AGPL-3.0-only
URL: https://github.com/codeforreal1/compressO
ExclusiveArch: x86_64
Requires: alsa-lib, dbus-libs, freetype, libxcb, libxkbcommon, libxkbcommon-x11, xcb-util, vulkan-loader
Recommends: xdg-desktop-portal, xdg-utils

# The executable and bootstrap tool are prebuilt. In particular, modifying
# lrzip would invalidate the checksum checked during first-run extraction.
%global __os_install_post %{nil}
%global _build_id_links none
%global _binary_payload w9.xzdio

%description
Compress video, audio, images and documents with the CompressO desktop app and CLI.

%install
mkdir -p "%{buildroot}"
cp -a "%{payload}/usr" "%{buildroot}/"
echo rpm > "%{buildroot}/usr/lib/CompressO/package-format"

%files
%defattr(-,root,root,-)
/usr/lib/CompressO
/usr/bin/compressO
/usr/bin/compresso
/usr/bin/compresso-cli
/usr/share/applications/CompressO.desktop
/usr/share/icons/hicolor/*/apps/CompressO.png
