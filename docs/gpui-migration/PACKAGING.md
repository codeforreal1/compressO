# Native GPUI packaging

For current Windows and Linux build commands and release checks, see the
[migration tracker](../../gpui-app/MIGRATION_TRACKER.md#linux-desktop-and-release-packaging).
The [release workflow](../../.github/workflows/release-build.yml) builds the
GPUI executable on all platforms. Windows uses the Tauri CLI only for NSIS
packaging and signing. Its missing `__TAURI_BUNDLE_TYPE` warning refers to
the Tauri updater plugin. CompressO uses the native GPUI updater.

### First GPUI launch

Packaged builds extract into `tools/<target>/gpui-v1-<archive SHA-256>/`.
Even when Tauri installed the same archive, its unprefixed directory cannot
satisfy GPUI startup. The app verifies the archive, bootstrap and extracted
tools before publishing the new directory and pruning older installations.
Later launches check the marker, file sizes and executable permissions.
The tool generation is independent of app versions and WebStorage migration.
Unpackaged development builds continue to use pinned sidecars.

The following notes describe the earlier migration prototype.

# Packaging prep — GPUI app (v37 item C, no cutover)

Inventory of everything a shipped `gpui-app` binary needs, and the
simulated installed layout verified in `/tmp/opencode/pkg-test/`.
No cutover: the Tauri app remains the shipping product; this is
prep evidence only.

## Runtime pieces

| Piece | Source | Notes |
|---|---|---|
| Release binary | `gpui-app` (`cargo build --release`, nightly pin in `gpui-app/rust-toolchain.toml`) | ~71 MB (v26 measure); links X11/Wayland + ALSA via system libs |
| Local lib symlinks (dev only) | `gpui-app/local-libs/` (`libxcb-randr.so` etc.) | Build-machine workaround via `RUSTFLAGS=-L …`; NOT shipped — release hosts provide system libs |
| Bundled sidecars (linux x86_64) | `src-tauri/bin/compresso_*-x86_64-unknown-linux-gnu` | ffmpeg (82M), ffprobe (81M), heif-dec/enc (11M ea), cjxl (7.4M), djxl (4.7M), jxlinfo (2.3M), pngquant (1.4M), gifski (1.1M), jpegoptim (884K) — ~202 MB total |
| Tool bundle archive | `src-tauri/tool-bundle/{tools.tar.lrz, manifest.json, licenses/, bootstrap/}` | Backend-side verified installation source; GPUI spike uses sidecars directly for spike-local ffmpeg work (thumbnails/stream) |
| Backend (today) | Tauri app binary (dev build used in spike) | GPUI spike talks to it over the CLI bridge socket (`cli.sock`, protocol 3); a future in-process GPUI host would link core with plain host resolvers (v33/v34) |

## Sidecar resolution (gpui-app)

`bridge::spike_ffmpeg()` candidates, in order:

1. `/home/niraj/Documents/compressO/src-tauri/bin/compresso_ffmpeg-…` (dev-machine absolute — REMOVE for packaging)
2. `src-tauri/bin/compresso_ffmpeg-…` (repo-relative dev)
3. *exe-relative* `compresso_ffmpeg-<target triple>` next to the
   running binary (packaged layout — added v37)
4. `/usr/bin/ffmpeg` (system fallback; packaging should prefer bundled)

The Tauri backend resolves tools via `tool_bundle` (verified
installation under app-local-data `tools/<target>/<sha256>/`,
release resources from `resource_dir/tool-bundle`); the plain-host
path (`prepare_tools_plain`) takes an explicit resource dir
(exe-relative fallback is the caller's job) — see
`core/host.rs` + `core/tool_bundle.rs` (v33/v34).

## Data-dir layout

| Mode | Identifier | Data dir |
|---|---|---|
| Prod (Tauri release) | `com.compresso.app` (`src-tauri/tauri.conf.json`) | `$XDG_DATA_HOME/com.compresso.app/` (socket `cli.sock`, `tools/`, `history.json`, `settings.json`, logs) |
| Dev (Tauri dev conf) | `com.compresso.dev` (`tauri.dev.conf.json`) | `$XDG_DATA_HOME/com.compresso.dev/` |
| Spike isolated | env `COMPRESSO_DATA_DIR` (bridge client override, `bridge.rs`) | any dir containing `cli.sock` of the target backend |

Simulated install (v37): release binary + sidecars under
`/tmp/opencode/pkg-test/`, backend + spike pointed at isolated
`XDG_DATA_HOME=/tmp/opencode/pkg-xdg` — bridge connect and one
UI-driven compress verified from the copy (screenshot
`90-packaged.png` in `screens/after/`).

## Known packaging gaps (honest)

- Hardcoded dev-machine absolute path in `spike_ffmpeg()` (being
  removed in favor of exe-relative + bundled layout).
- Icons/theme: spike uses text glyphs (⚙/♪/✎) instead of shipped
  icon assets; no `.desktop`/AppImage/deb packaging for gpui-app yet.
- i18n embeds en+de only (v36); remaining 14 locales use the same
  `include_str!` path per locale file (no codegen of copies).
- Updater/autostart/menu bar remain Tauri-shell-only (v34 plugin
  inventory); a shipped GPUI build needs its own decisions there.

## v38 deb build (tmp only, NOT installed)

`dpkg-deb --build` of the tree above ->
`/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` (68,344,132 bytes;
Installed-Size 281252 KB). Control: Package compresso-gpui,
Version 0.1.0 (gpui-app/Cargo.toml; no nsh.json exists),
Architecture amd64, Maintainer "Code For Real" (package.json
author). Extract-launch verified: `dpkg-deb -x` to
`/tmp/opencode/compresso-gpui-extract/`, binary ran vs isolated
XDG backend, compress 4/4 (shot 92-installed.png). No
`dpkg -i`/sudo was used; installing remains a user decision.

## v40 deb refresh

Release rebuilt (incl. v39 OfficeConvert; native-text in
debug only at deb time), deb rebuilt:
`/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
68,363,640 bytes (v38: 68,344,132; +19,508). Extract-launch
e2e 4/4 vs isolated XDG (shot 96-installed-v40.png) from
`/tmp/opencode/compresso-gpui-extract-v40/`. Still NOT
installed (no dpkg -i/sudo).

## v41 lifecycle addendum

gpui-app now supervises its backend (spawn exe-relative
`compressO` if socket unreachable, reuse if answering;
holder connection + PDEATHSIG + parked probe thread;
reap on close/SIGTERM). Proof: packaged-layout run alone
self-spawned, compressed 1/1, quit reaped clean
(98-lifecycle.png). GAP: the deb does not yet ship the
backend binary in usr/bin/ — add release `compressO`
there for installed self-spawn (size impact TBD at
release; debug binary is ~540MB and not shippable).

## v42 deb: backend + tool-bundle included

`make rust.build.release` (cargo-gc) backend = 62,968,136B.
Deb tree now also ships `usr/bin/compressO` (backend,
exe-relative self-spawn) and `usr/lib/CompressO/tool-bundle/`
(32MB; Linux resource_dir = <exe>/../lib/CompressO canonical
first — without it the release backend fell back to a stale
/usr/lib/CompressO install and failed bootstrap checksum).
`/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
114,630,940B, Installed-Size 374836KB. Extract-launch alone:
self-spawn + tools ready + compress 1/1 + clean reap
(shot 101-installed-lifecycle.png). Still NOT installed.

## v44 deb refresh (v43 code)

Both releases rebuilt (backend cargo-gc release 63,111,344B;
GPUI release from gpui-app cwd 76,652,736B). Deb =
114,700,828 bytes (v42: 114,630,940; +69,888), Installed-Size
375036KB. Extract-launch self-spawn e2e proven (shot
105-deb-v43.png). Note: deb backend release predates the v44
additive chapters inspect field (debug-only live proof in
106); absent field is safe (GPUI shows "No chapters").

## v45 final deb (through v45, NOT installed)

Rebuilt: backend release 63,163,056B + GPUI release
76,760,944B (sequential, jobs=2). Deb:
`/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
114,807,080 bytes (v44: 114,700,828; +106,252),
Installed-Size 375192KB. Layout unchanged (usr/bin both
binaries + 10 sidecars, usr/lib/CompressO/tool-bundle
refreshed from repo). Extract-launch proof x2 from
`/tmp/opencode/compresso-gpui-extract-v45/`: GPUI alone
self-spawns backend, tools from bundle, chapters inspect
live (110), tiny e2e 1/1 = 25202B, both SIGTERM ps-clean.
No dpkg -i/sudo.

## v46 deb refresh (through v46, NOT installed)

GPUI release rebuilt 76,760,584B; backend release REUSED
(v45 payload 63,163,056B sha256 d1dc2add...; no backend
source change in v46, git diff HEAD -- src-tauri empty).
Deb `/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
114,804,104 bytes (v45: 114,807,080; -2,976),
Installed-Size 375192KB, tool-bundle refreshed from repo.
Extract-launch from `/tmp/opencode/compresso-gpui-extract-v46/`:
GPUI alone self-spawned backend, tiny e2e 1/1 = 25202B,
SIGTERM ps-clean (shot 113-deb-v46.png). No dpkg -i/sudo.

## v47 deb refresh (through v47, NOT installed)

GPUI release rebuilt 76,852,312B (portal picker + single-
instance + zip); backend release REUSED (sha256
d1dc2add7becbc1a3baf6335cc2511bbe28ef77d82f3f3d98008521303fb3f6a
= v46 payload; git status src-tauri = 0 lines at HEAD 9a537a4).
Deb `/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
114,860,008 bytes (v46: 114,804,104; +55,904), Installed-Size
375280KB, tool-bundle refreshed from repo. Extract-launch
from `/tmp/opencode/compresso-gpui-extract-v47/`: GPUI alone
self-spawned extracted backend (exe-relative), tiny e2e 1/1 =
25202B saved, SIGTERM reaped both ps-clean (shot
116-deb-v47.png). Single-instance socket lives in
XDG_RUNTIME_DIR at runtime (not packaged state). No dpkg -i.

## v48 deb refresh (through v48, NOT installed)

GPUI release rebuilt 76,914,928B (portal response poll fix,
prep_ready argv gate, status rendering); backend release
REUSED (sha256 d1dc2add7bec... = v47 payload; git status
src-tauri = 0 lines). Deb
`/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
114,884,600 bytes (v47: 114,860,008; +24,592), 58 entries.
Extract alone from `/tmp/opencode/compresso-gpui-extract-v48/`:
self-spawned backend, argv tiny1s auto-imported with NO input
(gap fixed), compress 1/1 = 25202B saved, SIGTERM ps-clean
(shot 119-deb-v48.png). No dpkg -i.

## v49 deb refresh (through v49, NOT installed)

GPUI release rebuilt 76,932,128B (product shell mode);
backend release REUSED (sha256 d1dc2add7bec... = v48 payload;
git status src-tauri = 0 lines at HEAD fabc1dd); tool-bundle
refreshed from repo. Deb
`/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
114,902,428 bytes (v48: 114,884,600; +17,828), 58 entries.
Extract alone from `/tmp/opencode/compresso-gpui-extract-v49/`:
GPUI with COMPRESSO_GPUI_PRODUCT=1 + argv tiny1s self-spawned
backend, argv auto-import NO INPUT, compress 1/1 = 25202B,
clean product window (shot 122-deb-v49.png), SIGTERM
ps-clean. No dpkg -i/sudo.

## v50 .desktop note

Installed launch entry now product-first:
`Exec=env COMPRESSO_GPUI_PRODUCT=1 compresso-gpui %F`
(desktop-file-validate EXIT 0; only pre-existing Categories
hint). Deb v50 = 114,902,460B (v49 114,902,428; +32),
Installed-Size 375360, binaries reused sha256-identical to
v49 (GPUI 1f055a6d..., backend d1dc2add...). Extract-launch
via the Exec line alone proven (shot 124; SIGTERM ps-clean).
Still no dpkg -i performed.

## v51 deb refresh (through v51, NOT installed)

GPUI release rebuilt 76,943,776B (sha256 74cf6695806c...,
autostart toggle); backend REUSED sha256-identical
(d1dc2add7bec... = v50 payload; backend tracked diff vs
HEAD c8e46e9 = zero, fixture asset untracked only).
Deb `/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
114,905,004 bytes (v50: 114,902,460; +2,544),
Installed-Size 375364, 59 entries. Extract alone via Exec
simulation from `/tmp/opencode/compresso-gpui-extract-v51/`:
self-spawned backend, argv tiny1s auto-import, compress
1/1 = 25202B saved, SIGTERM ps-clean (shot 126-deb-v51.png).
No dpkg -i/sudo.

## v52 deb refresh (through v52, NOT installed)

GPUI release rebuilt 76,939,104B (sha256 d0701d1c...; window
state + shortcuts); backend REUSED sha256-identical
(d1dc2add... = v51 payload; tracked backend diff vs HEAD
zero). Deb `/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
114,906,568 bytes (v51: 114,905,004; +1,564), Installed-Size
375364, 59 entries. Extract alone via Exec simulation from
`/tmp/opencode/compresso-gpui-extract-v52/` (product env +
tiny1s argv): self-spawned backend, argv auto-import,
compress 1/1 = 25202B saved, SIGTERM ps-clean (both GPUI and
spawned backend gone; shot 130-deb-v52.png). No dpkg -i/sudo.
Tray: no API in gpui-fast 0.1.22 (see HANDOVER v52).

## v53 deb refresh (through v53, NOT installed)

GPUI release rebuilt 76,941,408B (sha256 8589647d...; window-
close quit + CLI clipboard copy); backend REUSED sha256
d1dc2add7becbc1a (identical to v51/v52 payload; tracked
backend diff vs HEAD zero). Deb
`/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
114,897,220 bytes (v52: 114,906,568; -9,348). Extract alone
via Exec simulation from
`/tmp/opencode/compresso-gpui-extract-v53/` (product env +
%F tiny1s): self-spawned extracted backend, argv auto-import,
compress 1/1 = 25202B saved (shot 133-deb-v53.png).
Window-close quit step env-blocked (WM-less session — see
HANDOVER v53); SIGTERM cleanup ps-clean via PDEATHSIG.
No dpkg -i/sudo.

## v54 deb refresh

gpui release rebuilt (sha 6db2e1dc..., incl. updater
About wiring); backend release rebuilt (sha a1d77679...,
incl. additive checkForUpdate bridge op). Deb =
114,914,612 bytes (v53 114,897,220; +17,392), 59 entries.
Extract-launch Exec simulation e2e 25202B (shot
135-deb-v54.png). Window-close step: SIGTERM cleanup
(nested-WM proof partial — see HANDOVER v54). NOT installed.

## v55 deb refresh (close-exit fix)

GPUI release rebuilt (sha 7e9305f6...; close-exit fix:
should_close/on_window_closed/watchdog cleanup -> quit +
1s exit backstop); backend REUSED (clean vs HEAD 766e5bf,
release sha a1d77679... identical). Deb =
114,951,860B (v54 114,914,612; +37,248), 59 entries.
Extract alone (/tmp/opencode/compresso-gpui-extract-v55):
Exec e2e 25202B + window-close exit proven in extracted run
(876ms nested decoration, 1282ms :0 watchdog-destroy).
Still NOT installed (no dpkg -i/sudo).

## v56 addendum — product-mode default by layout

`product_mode()` (gpui-app/src/main.rs): explicit
`COMPRESSO_GPUI_PRODUCT` wins (`1/true` product, `0/false`
spike). Env unset -> product iff a sibling `compressO`
backend sits next to `current_exe` (this deb layout:
`usr/bin/compresso-gpui` + `usr/bin/compressO`), else spike.
So the extracted binary launched directly (no .desktop/env)
opens in clean product mode; dev `target/debug` runs stay
spike. Deb v56: 114,943,752B (backend reused a1d77679...,
gpui release bb52d59c...), extract-alone Exec e2e + close-exit
1283ms proven (shots 138-140). Acceptance findings: tray
popover unreachable in product mode (toggle in spike-only
header row); gear only in empty state (Ctrl+, reaches
Settings). Still NOT installed.

## v57 deb refresh

GPUI release rebuilt through v57 (sha 7f14601b...; tray
opener + populated gear). Backend unchanged vs HEAD
(ff93ce2) — pkg backend reused (sha256 a1d77679..., same as
v55/v56). Deb `/tmp/opencode/compresso-gpui_0.1.0_amd64.deb`
= 114,987,848 bytes (v56: 114,943,752; +44,096), 59 entries.
Extract-alone Exec e2e 25202B; window-close exit 1458ms,
ps-clean. Still NOT installed (no dpkg -i/sudo).

## v58 clone deb (reproducibility proof)

Deb rebuilt ENTIRELY from a fresh SSH clone
(/tmp/opencode/clone-v58, HEAD d39832f): clone GPUI release
(sha 94488acc...), clone backend release (sha 8360bf1f...;
binaries not byte-identical to main-tree builds — fresh
target paths — source identical), clone sidecars, and
tool-bundle GENERATED IN CLONE via
`node scripts/prepare-tools.mjs` (manifest byte-identical to
main tree; backend release build REQUIRES it — build.rs
fails without the archive in a fresh clone (registered gap)).
Deb = 114,996,136B (v57: 114,987,848; +8,288), Installed-Size
375448, 58 entries (v57: 59; delta = tool-bundle/.gitkeep
only). Extract-launch Exec e2e 25202B + close-exit 1536ms
(shot 145-clone-deb.png). Still NOT installed.
