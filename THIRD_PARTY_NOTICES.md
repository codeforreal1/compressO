# Third Party Notices

This project bundles and uses third-party software.

---

## GPUI renderers

CompressO includes modified [gpui-fast-apple, gpui-fast-d3d11, gpui-fast-linux and gpui-fast-wgpu](https://github.com/longbridge/gpui-fast) version 0.1.22 from Longbridge, derived from Zed GPUI. These renderers use the [Apache License 2.0](LICENSES/gpui-fast/LICENSE). CompressO adds backdrop blur on macOS and Windows and NV12 playback shaders on Windows and Linux. The Linux backend also supports dragging layer surfaces and unmanaged popups.

---

## WebStorage migration

CompressO reads existing WebKit profiles with [rusqlite and libsqlite3-sys](LICENSES/webstorage/rusqlite-0.37.0.txt) (MIT) and the bundled public-domain SQLite engine. WebView2 migration uses [rusty-leveldb](LICENSES/webstorage/rusty-leveldb-4.0.2.txt) (MIT) and [snap](LICENSES/webstorage/snap-1.1.2.txt) (BSD). Migration errors use [anyhow](LICENSES/webstorage/anyhow-1.0.105.txt) (MIT).

---

## Linux audio playback

CompressO uses [PipeWire and SPA headers](LICENSES/pipewire) (MIT). Linux builds load the system PipeWire client library when available and fall back to ALSA through CPAL.

---

## Linux AppImage

The AppImage includes [AppImage type 2 runtime 20251108](https://github.com/AppImage/type2-runtime/tree/20251108). See the [runtime license and linked library notices](LICENSES/appimage-runtime/LICENSE).

---

## Linux system tray

The Linux GPUI app uses [zbus 5.19.0](https://crates.io/crates/zbus/5.19.0) under the [MIT license](LICENSES/zbus/LICENSE) to register the system tray icon over D-Bus and [futures-util](LICENSES/futures-util/LICENSE-MIT) under the MIT license to monitor the tray host.

---

## Linux power management

The Linux GPUI app uses [dbus 0.9.12](https://crates.io/crates/dbus/0.9.12) and [libdbus-sys 0.2.7](https://crates.io/crates/libdbus-sys/0.2.7) under the [MIT license](LICENSES/dbus/LICENSE-MIT) to communicate with the system D-Bus library.

---

## Windows notification area

The Windows GPUI app uses [tray-icon 0.21.2](https://github.com/tauri-apps/tray-icon) and [muda 0.17.2](https://github.com/tauri-apps/muda) for the system tray and its menu. Both are distributed under the [MIT license](LICENSES/tray-icon/LICENSE-MIT).

---

## tinyoffice

CompressO uses [tinyoffice 0.1.1](https://github.com/OuterSpacee/tinyoffice) for native Office previews and PDF exports.
Copyright 2026 OuterSpacee. Distributed under the [Apache License 2.0](LICENSES/tinyoffice/LICENSE).
See the [upstream notice](LICENSES/tinyoffice/NOTICE).

## tempfile

CompressO uses tempfile 3.27.0 for temporary viewer caches.
Copyright 2015 Steven Allen. Distributed under the [MIT License](LICENSES/tempfile/LICENSE-MIT).

## FFmpeg

This software includes FFmpeg & FFprobe.

Copyright (C) 2000-2024 Fabrice Bellard, et al.

Licensed under the GNU General Public License (GPL) v2 or later, and GNU Lesser General Public License (LGPL) v2.1 or later.

You may obtain the source code for FFmpeg at:
https://ffmpeg.org/
https://github.com/FFmpeg/FFmpeg

A copy of the license is provided in this repository or can be found at:
https://www.gnu.org/licenses/gpl-2.0.html
https://www.gnu.org/licenses/lgpl-2.1.html

---

## pngquant

This software includes pngquant.

Copyright (C) 2009-2024 Kornel Lesiński

Licensed under the GNU General Public License (GPL) v3 or later.

You may obtain the source code for pngquant at:
https://pngquant.org/
https://github.com/kornelski/pngquant

A copy of the license is provided in this repository or can be found at:
https://www.gnu.org/licenses/gpl-3.0.html

---

## jpegoptim

This software includes jpegoptim.

Copyright (C) 1996-2024 Timo Kokkonen

Licensed under the GNU General Public License (GPL) v3 or later.

You may obtain the source code for jpegoptim at:
https://github.com/tjko/jpegoptim

A copy of the license is provided in this repository or can be found at:
https://www.gnu.org/licenses/gpl-3.0.html

---

## gifski

This software includes gifski.

Copyright (C) 2019-2024 ImageOptim LLC, Kornel Lesiński

Licensed under the GNU Affero General Public License (AGPL) v3 or later.

You may obtain the source code for gifski at:
https://gif.ski/
https://github.com/ImageOptim/gifski/

A copy of the license is provided in this repository or can be found at:
https://www.gnu.org/licenses/agpl-3.0.html

---

## gpui-pdf

This software includes a modified copy of gpui-pdf 0.8.3
(`src/ui/pdf_viewer/`), adapted for the GPUI desktop app.

Copyright (c) 2026 Will Lehnertz

Licensed under the MIT License.

A copy of the license is provided in this repository at
`LICENSES/gpui-pdf/LICENSE` or can be found at:
https://crates.io/crates/gpui-pdf

---

## hayro

This software includes hayro (and its companion `hayro-*` crates) for PDF
rendering.

Copyright (c) The Hayro Authors

Licensed under the Apache License, Version 2.0 or the MIT License, at your
option.

License copies are provided in this repository at
`LICENSES/hayro/LICENSE-APACHE` and `LICENSES/hayro/LICENSE-MIT`, or can be
found at:
https://github.com/LaurenzV/hayro

---

## lopdf

This software includes lopdf for PDF manipulation.

Copyright (c) 2016 Junfeng Liu and contributors

Licensed under the MIT License.

A copy of the license is provided in this repository at
`LICENSES/lopdf/LICENSE` or can be found at:
https://github.com/J-F-Liu/lopdf

---

## DPDFNet / fast-dpdfnet

This software includes voice noise removal model weights and DSP/architecture logic
derived from fast-dpdfnet and Ceva-IP/DPDFNet.

- fast-dpdfnet by Suyash Singh
- DPDFNet by Daniel Rika, Nino Sapir, and Ido Gus (Ceva, Inc.)

Licensed under the Apache License, Version 2.0.

You may find the upstream projects at:
https://github.com/ceva-ip/DPDFNet

A copy of the license is provided in this repository under LICENSES/fast-dpdfnet or can be found at:
https://www.apache.org/licenses/LICENSE-2.0

The embedded Rust inference engine uses the following FFT dependencies under the MIT license.
The corresponding license texts are in `LICENSES/`.

- [realfft](https://github.com/HEnquist/realfft) (`LICENSES/realfft`)
- [RustFFT](https://github.com/ejmahler/RustFFT) (`LICENSES/rustfft`)
- [primal-check](https://github.com/huonw/primal) (`LICENSES/primal-check`)
- [strength_reduce](https://github.com/ejmahler/strength_reduce) (`LICENSES/strength_reduce`)
- [transpose](https://github.com/ejmahler/transpose) (`LICENSES/transpose`)
