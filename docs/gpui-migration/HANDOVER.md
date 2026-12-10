# HANDOVER — GPUI migration spike (morning of 2026-12-10)

Branch `gpu-migration` (from `5.0.0`). PM commits/pushes each
round (HEAD `202db8a` == `github/gpui-migration` at v59).
Start with the test-drive section below, then `INDEX.md`
(every screenshot mapped) and `progress.md` (per-directive
reports; v19 section = audio-PTS design doc).

## TEST-DRIVE (v59 — for the returning user)

Exact commands used for final acceptance (v59 item 1, shot
146; replace the last path with any media file):

```
mkdir -p /tmp/opencode/v59-extract /tmp/opencode/v59-xdg
dpkg-deb -x /tmp/opencode/compresso-gpui_0.1.0_amd64.deb /tmp/opencode/v59-extract
DISPLAY=:0 XDG_RUNTIME_DIR=/run/user/1000 XDG_CURRENT_DESKTOP=KDE XDG_DATA_HOME=/tmp/opencode/v59-xdg COMPRESSO_OUT_DIR=/tmp/opencode/out /tmp/opencode/v59-extract/usr/bin/compresso-gpui /tmp/opencode/vf/tiny1s.mp4
```

What to expect: first launch self-spawns the bundled backend
and extracts tools (~15s), opens the product window (no spike
tab bar), auto-imports the file argument, Process compresses
1/1 and saves (25202B for tiny1s). Closing the window exits
app + backend (~1.5s measured). Notes: product mode is the
packaged default (sibling-backend layout); the installed
`.desktop` Exec is `env COMPRESSO_GPUI_PRODUCT=1 compresso-gpui %F`.
`COMPRESSO_OUT_DIR` above is the test stand-in the UI labels
as such (acceptance used it; unset uses backend preset save
settings — not separately acceptance-tested in v59). Nothing
was installed (`dpkg -i` never run).

What works today (evidence in INDEX/progress, v41–v59):
50/54 components FULL, 3 PARTIAL, 1 PLACEHOLDER. Self-contained
deb (114,996,136B: GPUI + backend + 10 sidecars + tool-bundle),
product mode by default, portal file/folder pickers, argv
auto-import, single-instance handling, autostart toggle
(isolated-XDG proven), X11 clipboard (byte-match proven),
settings/presets/queue/history/watch-folders/PDF (incl.
multipage hayro)/Office spike paths live against the real
backend, preview OFF by default on Linux per your ruling.

Known gaps, with reasons: OfficeViewer is placeholder-grade
(spike converter via SYSTEM soffice + native-light text
extraction exist; no bundled/native layout renderer — see
decision 2). VideoPlayer is muted by construction (unity
gain behind `COMPRESSO_AUDIO_GAIN`, default 0.0 — decision 3).
Timeline is sustained-playback partial. ErrorBoundary has no
upstream gpui 0.13 facility (simulated). System-tray popover
has no gpui API surface. Window-close exit is proven on this
:0 X11 session via xdotool (1534ms at v59 acceptance) — scope
is this desktop/session, not every WM.

Decisions awaiting you (explicit options):
1. **Install/cutover?** `sudo dpkg -i` the deb and launch from
   the desktop entry, or keep extract-and-run testing? The gpui
   deb has no updater wiring; the Tauri app stays installed
   either way.
2. **Office route?** (a) bundle LibreOffice ≈350MB
   (`/usr/lib/libreoffice` 275M + share 75M, before deps),
   (b) ship native-light text extraction only (current,
   no layout), (c) build a native layout renderer (unbuilt,
   large), or (d) open-externally only.
3. **Unmute audio?** Unity-gain path exists behind
   `COMPRESSO_AUDIO_GAIN` (default muted). Ship audible
   playback or stay muted by construction?
4. **Schema/stash?** Generated `linux-schema.json` vs the
   untouched `stash@{0}` — inspect-then-drop procedure in
   section (b)2 below; never blind-pop.
5. **ErrorBoundary?** Accept the simulated boundary, or wait
   for an upstream gpui facility before counting it?

## v58 update (2026-12-10, clone-verified)

- **Fresh-clone reproducibility PROVEN:** SSH clone of
  gpui-migration @ d39832f (depth 1, /tmp/opencode/clone-v58)
  built standalone: GPUI debug EXIT 0 (5m03s), GPUI release
  EXIT 0 (12m56s), backend rust.check EXIT 0, backend plain
  tests 5/5, gpui tests 5/5 — all from the clone only.
  Tracked lists main-vs-clone identical (1275 files).
- **One registered gap:** `src-tauri/tool-bundle/` is NOT
  tracked (only .gitkeep) — a fresh clone must run
  `node scripts/prepare-tools.mjs` before the backend
  release build (build.rs hard-fails without the archive).
  The script packs tracked sidecars deterministically
  (manifest byte-identical in clone vs main tree).
- **Deb from clone (145):** 114,996,136B (+8,288 vs v57),
  clone GPUI+backend releases (shas differ from main-tree
  builds — fresh target paths, source identical), clone
  sidecars + clone-generated bundle. Exec extract-launch:
  self-spawn, argv auto-import, 25202B e2e, window-close
  exit 1536ms ps-clean. NOT installed.
- **Sweep #22:** INDEX 0-missing (218 after + 32 before-real).
  Backend diff vs HEAD: none (gpui-app+docs only in v58).
- Supervised items unchanged: cutover approval, dpkg install,
  schema/stash, real-audio unmute, ErrorBoundary upstream,
  OfficeViewer bundling, Timeline/VideoPlayer partials.

## v57 update (2026-12-10, v56 findings CLOSED)

- **Product nav fixed (141/142):** tray queue popover now has
  a product-mode opener (toggle duplicated into a product
  header row; spike header unchanged). Populated Main
  (batch/single/completed) has the ⚙ Settings gear (same
  snippet/position as empty state). Both proven live in
  product mode: Pause flips to (Paused)/Resume mid-job with
  backend Paused/Resumed lines, Esc closes; gear -> Settings
  -> Back. Ctrl+, unchanged.
- **Acceptance rerun PASS (143):** extracted deb, env UNSET
  (packaged-layout product default), isolated data+config:
  Exec launch + tiny argv auto-import -> tray Pause BEFORE
  Process holds the lane (tiny waiting/Paused) -> Resume ->
  1/1 saved 25202B -> gear -> Settings autostart ON (isolated
  config file verified) -> Back -> completed card 36.39%.
  No spike-mode fallback; v56 findings (tray unreachable,
  gear empty-only) are CLOSED.
- **Deb through v57 (144):** 114,987,848B (+44,096 vs v56);
  backend reused (unchanged vs HEAD ff93ce2, sha a1d77679).
  Extract-alone Exec e2e + window-close exit 1458ms ps-clean.
  NOT installed.
- **Sweep #21:** gpui test 5/5; backend plain 5/5; INDEX
  0-missing (217 after + 32 before-real). Backend diff vs
  HEAD: NONE. Worker diff = gpui-app (main.rs/screens.rs) +
  docs/screens. Commits/pushes are PM's.
- Supervised items unchanged: cutover approval, dpkg install,
  schema/stash, real-audio unmute, ErrorBoundary upstream,
  OfficeViewer bundling, Timeline/VideoPlayer partials.

## v56 update (2026-12-10, supersedes v55 deb lines)

- **Packaged product default DONE (138/138b/138c):**
  `product_mode()` rule now: explicit env wins
  (`COMPRESSO_GPUI_PRODUCT=1/true` product, `0/false` spike);
  env unset -> product iff exe is in packaged layout (sibling
  `compressO` backend next to current_exe), else spike.
  Matrix: (a) extracted env-unset -> clean product window;
  (b) extracted + `=0` -> spike chrome back; (c) dev
  target/debug env-unset -> spike unchanged. Direct binary
  launch from the packaged layout now lands in product mode
  without the .desktop env.
- **Product acceptance (139) with 2 findings:** one continuous
  product run (Exec env+tiny1s argv): auto-import live,
  Settings via Ctrl+, -> autostart ON in isolated
  XDG_CONFIG (file created w/ extracted Exec), Back row,
  Process 1/1 saved 25202B completed card — all PASS.
  FINDINGS: (1) tray queue popover has NO opener in product
  mode (toggle inside the `!product_mode()` header row,
  main.rs:2404; popover renderer exists but unreachable;
  Pause/Resume + Queue screen unreachable in product today);
  (2) gear exists only in empty_state (screens.rs:625) —
  populated product Main has no gear (Ctrl+, works).
  Neither was hidden by a mid-run mode switch.
- **Deb v56 (140):** 114,943,752B (v55 114,951,860), backend
  reused (sha a1d77679, src clean vs HEAD), gpui release
  bb52d59c. Extract-alone Exec e2e 1/1; destroy-path
  close-exit 1283ms, backend reaped, state saved, ps-clean.
  NOT installed.
- **Sweep #20:** gpui test 5/5; backend plain 5/5; INDEX
  0-missing (213 after + 32 before-real). Backend diff vs
  HEAD: none (gpui-app main.rs + docs only).
- Supervised items unchanged: cutover approval, dpkg install,
  schema/stash, real-audio unmute, ErrorBoundary upstream,
  OfficeViewer bundling, Timeline/VideoPlayer partials.
  Commits/pushes are PM's.

## v54 update (2026-12-10, supersedes v53 updater/close lines)

- **Updater wired (134):** About "Check for updates" now runs
  a REAL check. No bridge surface existed, so one additive op
  was added (BEFORE-noticed): bridge `checkForUpdate` ->
  cli_ops::check_for_update -> existing
  `tauri_commands::updater::check_update(AppHandle)` (same
  configured endpoint/pubkey in tauri.conf.json; check-only,
  no download/install over bridge). Live proof: backend log
  "Update check: available=false current=5.0.0 latest=None";
  UI "Up to date: 5.0.0 is the latest version (checked via
  bridge)". Backend diff vs HEAD: exactly cli_ops.rs +23 /
  cli_server.rs +10.
- **Window-close retest under real WM — PARTIAL:** Xephyr
  absent; used throwaway Xvfb :99 + kwin_x11 (never touched
  :0). WM close destroyed the GPUI window and the spawned
  backend was SIGTERM'd (on_window_should_close cleanup
  signals proven delivered), BUT the GPUI process stayed
  alive >15s with zero windows — cx.quit() (v53 fix) does
  NOT exit the loop <=5s in this build. SIGTERM exits in
  ~250ms. Real-WM users may see the app linger windowless
  after close until quit via other paths — follow-up needed
  (true exit needs more than cx.quit in gpui-fast 0.13,
  e.g. std::process::exit after reap+save, or loop break).
- **Deb refreshed (135):** 114,914,612B (+17,392 vs v53);
  extract Exec e2e 25202B 1/1. NOT installed.
- **Sweep #18:** gpui test 5/5; backend plain 5/5; INDEX
  0-missing (206+32).
- Supervised items unchanged: cutover approval, dpkg install,
  schema/stash, real-audio unmute, ErrorBoundary upstream,
  OfficeViewer bundling. Commits/pushes are PM's.

## v53 update (2026-12-10, supersedes v52 window-close lines)

- **Window-close quit fix LANDED, proof env-blocked:**
  on_window_should_close now cx.quit() after stream-kill +
  reap_spawned_backend + window-state save (main.rs). In
  this WM-less Xorg session (no EWMH WM; _NET_SUPPORTED
  absent) xdotool windowclose destroys the surface without
  delivering protocol close, so the handler never fires
  here (diagnostic-confirmed; direct libxcb WM_DELETE sends
  also not acted on). Source-verified both gpui-fast
  backends invoke should_close on protocol close (X11
  client.rs:925, Wayland window.rs:1313) — fix is correct
  for real WM sessions; PDEATHSIG backstop + reap hook
  unchanged. Proven live instead: 131 pre-close shot,
  debounce save {80,60,600,433.3}, relaunch restore
  900x650@122,90. Re-test the <=5s exit proof under a real
  WM session when available.
- **CLI & AI Copy DONE (132):** both snippets have Copy
  buttons using gpui-fast write_to_clipboard (no shell-out);
  in-app readback MATCH + external X11 selection readback
  exact (MCP 78B, usage 53B) via libxcb harness.
- **Deb v53 (133):** 114,897,220B (backend reused d1dc2add);
  extract-alone Exec e2e 25202B. NOT installed.
- **Sweep #17:** gpui test 5/5; backend plain 5/5; INDEX
  0-missing (204+32). Backend diff vs HEAD: zero (PM
  commits landed); v53 touched gpui-app + docs only.
- Supervised items unchanged: cutover approval, dpkg
  install, schema/stash, real-audio unmute, ErrorBoundary
  upstream, OfficeViewer bundling, Timeline/VideoPlayer
  partials. Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1.

## v52 update (2026-12-10, supersedes v51 lines)

- **Window state DONE (127):** bounds persist to
  $XDG_CONFIG_HOME/compresso-gpui/window-state.json
  (debounced 600ms render poll + synchronous save in
  on_window_should_close), restored via
  WindowOptions.window_bounds (gpui-fast
  platform.rs:2800/2957; reporting Window::window_bounds
  window.rs:3149). Proof: 900x650@120,90 -> relaunch
  900x650@122,90 (2px WM frame). Global coords encode the
  last screen implicitly. No saved file = default unchanged.
  Found: cmd-q binding existed with NO Quit handler (inert)
  — keyboard quit now wired (below); windowclose leaves the
  gpui-fast process alive with zero windows (pre-existing).
- **Shortcuts DONE (128 + session proofs):** React audit ->
  wired Ctrl/Cmd+, Settings (Setting.tsx:177; macOS menu
  CmdOrCtrl+,, app_menu.rs:68), Esc Settings->Main,
  Ctrl/Cmd+Q save+quit, PDF ArrowLeft/Right paging.
  Ctrl+= zoom proven (360->420px; plain +/- kept as
  superset). Unmapped documented in Report v52 (no React
  Ctrl+O/Delete/Enter-process/pause globals exist; editor
  Escs + search-Enter + dropzone-Enter are component-local
  without GPUI equivalents; Quit *action* still unhandled).
- **Tray: NO API (documented absence, no 129 shot):** zero
  statusnotifier/tray/appindicator hits in gpui-fast 0.1.22,
  gpui-fast-linux, gpui-fast-platform, gpui-kit 0.13 source
  + Cargo.tomls. system_notifications.rs is XDG desktop
  notifications, not a tray item. v45 in-window popover stays.
- **Deb v52 (130):** 114,906,568B (+1,564 vs v51), GPUI
  release d0701d1c..., backend reused d1dc2add...,
  extract Exec e2e 1/1 25202B, SIGTERM ps-clean.
- **Sweep #16:** gpui 5/5, backend plain 5/5, INDEX
  0-missing (201+32). Backend diff vs HEAD: ZERO.
  Counts unchanged FULL 50/54, PARTIAL 3, PLACEHOLDER 1.
- Supervised unchanged: cutover, dpkg install, schema/stash,
  unmute, ErrorBoundary upstream, OfficeViewer bundling,
  Timeline/VideoPlayer partials. PM handles commits/pushes.

## v51 update (2026-12-10, supersedes v50 lines)

- **HDR fixture RESTORED (item 1):** the long-standing sole
  full-suite failure is FIXED. Diagnosis: gain-map.jpg was
  tracked (7be3e3e), accidentally deleted 2026-11-29 in
  278d780 "remove redundant files" (collateral with
  .vscode/settings.json); test never updated. Restored the
  exact blob (14,715B, sha256 bb197543...) to
  src-tauri/tests/fixtures/image-hdr/gain-map.jpg —
  UNTRACKED, PM to commit. Full suite now 105/0/9 EXIT0.
  No test weakened; no backend prod code touched.
- **Startup toggle WIRED (125):** backend open-at-login has
  NO bridge surface (Tauri-plugin invoke only, investigated)
  so GPUI writes the Linux user autostart file directly
  ($XDG_CONFIG_HOME/autostart/compresso-gpui.desktop,
  Exec=abs current_exe). ON/OFF/load-state proven live vs
  isolated config dir; desktop-file-validate EXIT0.
- **Deb v51 (126):** 114,905,004B (v50 +2,544), GPUI release
  rebuilt (sha 74cf6695...), backend reused sha-identical
  (d1dc2add...). Extract Exec-alone e2e 1/1 25202B, ps-clean.
- **Sweep #15:** gpui 5/5; backend plain 5/5; full suite
  105/0/9 (item 1 run). INDEX 0-missing (198+32).
  Backend diff vs HEAD (c8e46e9): tracked = ZERO; only
  untracked src-tauri/tests/ fixture. gpui-app diff =
  autostart (bridge/main/settings).
- Supervised items unchanged: cutover approval, dpkg
  install, schema/stash, real-audio unmute, ErrorBoundary
  upstream, OfficeViewer bundling, Timeline/VideoPlayer
  partials. PM handles commits/pushes.

## v50 update (2026-12-10, supersedes v49 deb lines)

- **Plain-host test flake FIXED (tests only):** host.rs test
  module now installs one shared plain host via
  `ensure_test_host()` (std::sync::Once, dirs satisfying all
  tests); the racy per-test installs + HOST_TEST_LOCK poison
  cascade are gone. Diff vs HEAD: host.rs #[cfg(test)] only
  (29+/41-), zero production lines. Evidence: `cargo gc test
  plain` 3 consecutive runs 5/5 EXIT 0. Broader full backend
  suite: 104 passed / 1 failed / 9 ignored — sole failure
  PRE-EXISTING: `gain_map_jpeg_keeps_its_sdr_rendition`
  (missing untracked fixture tests/fixtures/image-hdr/
  gain-map.jpg; fails standalone too; file untouched by v50).
- **Product desktop launch DONE (123/124):** .desktop Exec =
  `env COMPRESSO_GPUI_PRODUCT=1 compresso-gpui %F`
  (desktop-file-validate EXIT 0). Installed app now opens
  clean product window by default and routes file arguments
  through single-instance forwarding/auto-import. Spike
  default (env unset) unchanged. Deb v50 =
  114,902,460B (Installed-Size 375360; binaries reused,
  sha256-verified vs v49). Extract-launch via Exec alone:
  self-spawn + auto-import + e2e 1/1 25202B, SIGTERM ps-clean.
  Still NOT dpkg-installed (your call).
- **Sweep #14:** gpui cargo test 5/5; backend plain 3x5/5
  (item 1, not re-run); INDEX 0-missing (196+32).
- Supervised items unchanged: cutover approval, dpkg install,
  schema/stash, real-audio unmute, ErrorBoundary upstream,
  OfficeViewer bundling, Timeline/VideoPlayer partials.

## v49 update (2026-12-10, supersedes v47/v48 shell lines)

- **Product shell mode DONE (120/120b):**
  `COMPRESSO_GPUI_PRODUCT=1` hides proof chrome (tab bar +
  tray toggle, spike header, prep box); launches into Main
  like ref-01 (dropzone, gear bottom-left). Default unset =
  byte-identical spike (120b relaunch proves tabs back).
  Window title "CompressO" via TitlebarOptions in product
  mode only (wmctrl-verified). Gear->Settings reachable;
  product-only "Back to Compress" row added (return path).
- **Files picker live (121):** Import files -> real KDE
  portal Open File dialog; multi-select dummy-video.mp4 +
  dummy-image.png -> backend Inspected 2, live rows. Folder
  pick was v48; file pick now proven too. Env fallback
  remains labeled backup only.
- **Deb v49 (122):** GPUI release 76,932,128B; backend reused
  (sha d1dc2add..., src-tauri clean at HEAD fabc1dd); deb
  114,902,428B (+17,828 vs v48), 58 entries, tool-bundle
  refreshed. Extract-alone PRODUCT mode: self-spawn + argv
  auto-import no-input + e2e 25202B, clean window, SIGTERM
  ps-clean. NOT installed.
- **Sweep #13:** gpui cargo test 5/5. Backend plain tests:
  first run 3/5 (plain_host_resolves_dirs + constructors
  FAILED — OnceLock first-wins plain-host race: a data-less
  host installed by a sibling test wins, then lock-poison
  cascades), rerun 5/5 EXIT 0. Flaky ordering race in the
  v33-era host tests, NOT a v49 regression (no backend diff);
  recommend PM note for test isolation (per-test host dirs /
  serial install). INDEX 0-missing (194 after + 32 ref).
- Supervised items unchanged: cutover, dpkg install,
  schema/stash, real-audio unmute, ErrorBoundary upstream,
  OfficeViewer bundling. Worker diff gpui-app + docs only;
  PM handles commits/pushes on gpui-migration.

## v47 update (2026-12-10, supersedes v46 picker/single-instance lines)

- **Portal picker DONE as documented gap (114):** Import
  files/folder now call gpui-fast `prompt_for_paths` (ashpd
  portal) FIRST. On this desktop no dialog can appear:
  journal shows xdg-desktop-portal-gtk exiting status=1 and
  plasma kde portal unit masked (FileChooser backend absent);
  the request never resolves. Implemented honestly: 15s
  std-thread timeout polled by the stream timer -> labeled
  env fallback (COMPRESSO_IMPORT_PATHS/FOLDER walk), proven
  live (backend "Inspected 4"). On a desktop with a working
  portal backend the same code path delivers selections.
  Note: the awaited receiver uses cx.spawn-from-listener,
  whose completion was not itself proven (backend dead);
  timeout path is proven. Also fixed in passing:
  spawn_inspect queues into argv_import_pending when the
  single bridge slot is busy instead of dropping.
- **Single-instance DONE (115):** unix socket in
  XDG_RUNTIME_DIR (temp_dir per-user fallback documented);
  second launch forwards argv paths + FOCUS and exits (30ms
  measured), first instance imports via bridge and raises
  via Window::activate_window. One gpui process verified.
- **Deb v47 (116):** 114,860,008B; backend release reused
  (sha256 d1dc2add…, src-tauri clean at HEAD); GPUI release
  76,852,312B. Extracted-alone self-spawn e2e 1/1 = 25202B,
  SIGTERM ps-clean. Observed gap: argv auto-import poll did
  not land the row in the extracted run within ~90s (button
  fallback used); forwarding poll delivered fine in 115.
- **Sweep #11:** gpui cargo test 5/5; backend plain tests
  5/5; INDEX 0-missing (187 after + 32 before-real).
- Supervised items unchanged: cutover, dpkg install, unmute,
  schema/stash, ErrorBoundary upstream, OfficeViewer
  bundling decision; PM handles commits/pushes.

## v41 update (2026-12-10, supersedes v40 lifecycle lines)

- **Backend supervision DONE (98):** gpui-app startup probe
  now ensures a backend: hello-probe (first stream kept as
  holder — a --background backend auto-quits when its last
  CLI client disconnects), else spawns exe-relative
  `compressO --background` (env inherited, PDEATHSIG,
  parked probe thread as parent), waits <=90s for tools
  ready. Status line logs spawn/reuse + pid. Reuse verified
  by design (never spawns second when socket answers).
- **Clean quit DONE (98):** proof run packaged-layout alone
  -> self-spawn (ppid verified) -> tiny compress 1/1 ->
  SIGTERM gpui -> PDEATHSIG reaped backend, ps clean in
  <5s, no ffmpeg strays. Honest limit: WM window-close
  gestures (windowclose/alt+F4) do not reach this GPUI
  surface on this desktop, so the on_window_should_close
  reap hook (SIGTERM->wait->holder-drop->SIGKILL) is
  code-present but not GUI-exercised; SIGTERM path proven.
- **Packaging follow-up (decision):** the v38/v40 deb does
  NOT yet contain the `compressO` backend binary, so an
  installed package cannot self-spawn until usr/bin gains
  it (release backend binary size TBD — debug is ~540MB,
  release far smaller). Until then lifecycle proof used
  extract layout + backend symlinked exe-relative.
- **Sweep #5:** gpui cargo test 5/5; backend plain tests
  5/5; INDEX 0-missing (169 after + 32 before-real).
- Supervised items unchanged: cutover approval, dpkg
  install (incl. backend-in-deb decision), audio unmute,
  schema/stash@{0}, ErrorBoundary upstream, OfficeViewer
  bundling choice.

## v42 update (2026-12-10, supersedes v40 deb lines)

- **Real trimmer in single view (99):** investigation —
  per-file trimSegments exists (MediaItemConfig + backend
  ffmpeg), preset contract excludes trim by design, and the
  bridge queue path hardcoded trim_segments: None at 3 sites.
  Additive, BEFORE-noticed backend change: CliJob.
  trimSegments threaded into queue_runner (audio final,
  video estimate+final); absent = None = unchanged. GPUI
  single view: ruler + orange range bar + draggable handles
  + Instructions (ref-06 structure). Live proof: trim
  2.00s→7.00s, ffprobe output duration **5.000000s** exact.
- **Dropdown selects (100):** Codec + Resolution cycle
  buttons replaced with real gpui-component Selects
  (extension already real); change-tracked sync, Save pills
  preserved, hevc+720p validated live via bridge. Differs:
  HDR/Speed/FPS/audio pickers still cycle buttons; reset
  doesn't move dropdown display (no Window in render).
- **Backend-in-deb (101):** backend release binary (61MB,
  cargo-gc) now ships as usr/bin/compressO + tool-bundle
  under usr/lib/CompressO/ (resource_dir canonical path;
  without it, fallback to stale /usr/lib/CompressO failed
  bootstrap checksum). Deb = 114,630,940B, Installed-Size
  374836KB. Extracted GPUI alone self-spawns the extracted
  backend, tools ready from deb bundle, compress 1/1,
  SIGTERM → clean reap. An installed package can now
  self-spawn (dpkg -i still your decision; NOT installed).
- **Sweep #6:** gpui tests 5/5; backend plain tests 5/5;
  INDEX 0-missing (172 after + 32 before-real).
- Supervised items unchanged: cutover approval, dpkg install,
  audio unmute, schema/stash@{0}, ErrorBoundary upstream,
  OfficeViewer bundling choice.

## v43 update (2026-12-10, supersedes v40 office lines)

- **Dropdowns rest DONE (102):** HDR/Speed/FPS/audio-codec/
  audio-bitrate/channels are real Selects (change-tracked sync,
  v42 pattern); reset_cfg now also resets every SelectState
  display + prev trackers + quality slider. Live: boost+1.5
  validated, reset, displays back to keep/default, validated
  again (backend log x2).
- **PDF tab default = hayro DONE (103):** opening the tab
  auto-requests the backend render (once, guarded); sidebar
  page switches re-render live; GS spike render survives only
  behind the labeled "GS fallback" toggle. **Accounting:**
  with the default-path live proof clean (fresh PNGs p1/p2,
  distinct), PdfViewer moves PARTIAL -> FULL (now FULL 50/54,
  PARTIAL 3, PLACEHOLDER 1) — PM to confirm. Remaining PDF
  caveat is outside the viewer: document grayscale/modify
  toggles are honest stubs (no contract key, v36).
- **Single polish DONE (104):** View Full Info pill inline in
  metadata row (ref-02); batch-customize is Close-only per
  ref-08b/ref-02 (no Reset/Apply chrome — documented, no
  change); **Tracks wired**: preset-contract placement was
  rejected live ("Unknown field selectedAudioTracks"), so an
  additive CliJob.selectedAudioTracks (BEFORE-noticed 14:54,
  mirrors v42 trimSegments; queue_runner applies it in
  parse_audio_config_fields) carries the toggle. ffprobe
  proof both directions (off = video-only mp4, on = aac back).
- **Sweep #7:** gpui test 5/5; backend plain tests 5/5;
  backend rust.build EXIT 0 (additive change); INDEX
  0-missing (175 + 32). Backend diff: additive-only (CliJob
  field + queue_runner param/wiring), justified above.
- Supervised items unchanged: cutover, dpkg install, unmute,
  schema/stash@{0}, ErrorBoundary upstream, OfficeViewer
  bundling choice.
- Env note for future runs: in this shell environment,
  backends/GPUI must be launched with DISPLAY=:0 set, else
  they die/windowless silently.

## v44 update (2026-12-10, supersedes v40 packaging lines)

- **Deb refreshed with v43 code (105):** backend release
  (63,111,344B) + GPUI release (76,652,736B, nightly cwd)
  rebuilt; deb = **114,700,828B** (v42 114,630,940; +69,888),
  Installed-Size 375036KB. Extracted GPUI alone self-spawns
  the deb backend (`--background` child, PDEATHSIG reap),
  tools ready from deb bundle (202M extracted), tiny e2e
  1/1. SIGTERM ps-clean. Still NOT installed.
- **Chapters tab live (106):** inspect payload lacked
  chapters (exact key list logged); BEFORE-noticed additive
  `chapters` field in cli_ops video branch via existing
  `FFPROBE::get_chapters`, plus parser fixes (tags.title
  fallback; `chapter_tags=title` show_entries — bare title
  entry emits nothing). Full Info Chapters lists
  Intro/Main Feature/Outro with times. Deb release backend
  predates the field (safe-absent); debug backend proven.
- **Preparation surface (107):** hello carries full
  ToolStatus (phase/message/progress/ready/error — no gap).
  GPUI PrepPoll (700ms hello, holder-safe) drives a banner
  panel (phase + % + message + bar) that clears on ready,
  non-blocking. Live on fresh XDG: verifying 0.017 ->
  extracting 51% (107) -> ready (panel gone).
- **Sweep #8:** gpui cargo test 5/5; backend plain tests
  5/5; INDEX 0-missing (178 after + 32 before-real).
  Counts unchanged: FULL 50/54, PARTIAL 3, PLACEHOLDER 1.
- Backend diff v44: additive chapters inspect field +
  get_chapters title fixes only (BEFORE-noticed 15:11).
- Supervised items unchanged: cutover approval, dpkg
  install, schema/stash@{0}, real-audio unmute,
  ErrorBoundary upstream, OfficeViewer bundling choice.

## v45 update (2026-12-10, supersedes v44 deb/office lines)

- **Tray queue popover DONE (108):** header "Tray queue"
  toggle in GPUI main window; absolute overlay panel with
  live queue rows, paused state, Pause/Resume + Refresh on
  the parallel queue channel. Mid-job proof (compressing %),
  Pause -> "(Paused)" + backend "Paused drop queue", Escape
  and outside-click close proven. Linux: in-window panel
  only (no system tray icon — post-linux skip stands).
- **Document settings DONE (109):** grayscale + selectedPages
  are now real contract keys. Additive backend (BEFORE-
  noticed 15:32): spec defaults/schema, validator allowlist+
  type checks, translate.rs pass-through both directions,
  queue_runner selectedPages parse (absent/empty = None =
  unchanged). Core compress untouched. Proofs: GPUI ON
  compress 648B vs OFF 1126B (validateContract OK); pixel
  stats on embedded-raster PDF: OFF chroma 65.228 -> ON
  0.000 neutral; modify: OFF page3 renders, ON (keep p1)
  page2 absent. Caveat logged: hayro renders soffice-writer
  PDFs blank (pixel proof used gs renders); sample3-style
  PDFs render fine in hayro. GPUI modify semantics: keep
  current sidebar page only (labeled; full PageSelection UI
  is per-file real-app territory).
- **Final deb through v45 (110):** backend release
  63,163,056B + GPUI release 76,760,944B;
  `/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` =
  114,807,080B, Installed-Size 375192KB. Extracted GPUI
  alone self-spawns deb backend (tools from bundle),
  chapters inspect live from deb payload, tiny e2e 1/1 =
  25202B, SIGTERM ps-clean x2. NOT installed.
- **Sweep #9:** gpui tests 5/5; backend plain tests 5/5;
  backend contract tests 8/8 (validator/spec changes safe);
  INDEX 0-missing (181 after + 32 before-real).
- Supervised items unchanged: cutover approval, dpkg
  install, schema/stash@{0}, real-audio unmute,
  ErrorBoundary upstream, OfficeViewer bundling choice.
  Component counts from v44 stand: FULL 50/54, PARTIAL 3,
  PLACEHOLDER 1 (tray popover is main-window surface, not a
  src/components mapping change).

## v55 update (2026-12-10, supersedes v54 close notes)

- **Window-close TRUE EXIT done (was v54 PARTIAL):** WM close
  now exits <=5s on every path, with stream-kill + backend reap
  + window-state save FIRST. Mechanism (main.rs, gpui-app):
  `run_close_cleanup` runs once (AtomicBool guard) from
  should_close / App::on_window_closed / Ctrl+Q / X11
  watchdog; then cx.quit() plus a 1s backstop thread calling
  process::exit(0) if the loop has not stopped. Root causes
  (gpui-fast 0.1.22 source + nested repro): (a) zero-window
  loop survives cx.quit() in some paths (calloop stop after
  destroy never runs because (b) gpui-fast-linux x11 has NO
  DestroyNotify handling — an externally destroyed X window
  leaks in cx.windows, so QuitMode::LastWindowClosed and
  window-closed observers never fire); kwin also keeps
  _NET_CLIENT_LIST empty and reparents clients under frames.
  Watchdog (Linux): bounded tree-walk for own _NET_WM_PID,
  arms on first sighting, exits after 2 absent polls.
  Tradeoff, accepted + commented in code: the backstop
  process::exit skips destructors — safe because reap+save
  already completed; in the proven runs the graceful quit
  path won and the backstop never fired. Proofs (nested
  Xvfb+kwin :99 + :0 run): decoration close 874ms, xdotool
  destroy 1278ms (nested) / 1282ms (:0), extracted deb binary
  876ms; backend reaped each time; relaunch restored saved
  maximized bounds. Shots 136 (pre-close, llvmpipe black
  content on Xvfb) / 137 (deb e2e completed card).
- **Deb v55:** 114,951,860B (+37,248 vs v54), gpui release
  sha 7e9305f6..., backend reused sha a1d77679 (clean vs
  HEAD 766e5bf). Extract Exec e2e 25202B + close-exit proof
  in extracted run. NOT installed.
- **Sweep #19:** gpui test 5/5; backend plain 5/5; INDEX
  0-missing (208+32); backend diff vs HEAD = none (v55
  touched gpui-app + docs only).
- Supervised items unchanged: cutover approval, dpkg
  install, schema/stash@{0}, real-audio unmute, ErrorBoundary
  upstream, OfficeViewer bundling, Timeline/VideoPlayer
  partials. Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1.

## v40 update (2026-12-10, supersedes v39 office lines)

- **Deb refreshed (96):** release rebuild incl. v39
  OfficeConvert; `/tmp/opencode/compresso-gpui_0.1.0_amd64.deb`
  = 68,363,640B (v38 68,344,132; +19,508). Extract-launch e2e
  4/4 from clean extract dir vs isolated XDG. NOT installed.
- **Office native-light DONE (97):** DOCX text extraction
  with the Rust zip reader (zip 2.3.0, cached crate, same
  deflate-only pin as backend) — no soffice at runtime.
  Extracted 6 paragraphs shown in Office tab, labeled
  "text only, no layout fidelity". One panic on first run
  (slice-index bug) fixed same-session; final locked build
  used 0 downloads (one earlier resolver attempt briefly
  fetched zip 2.6.1+zopfli before the =2.3.0 pin — logged).
  OfficeViewer status: two spike paths now (soffice->hayro
  visual; native text), still not a production renderer.
- **Soffice bundle size for your decision:** system
  LibreOffice = /usr/lib/libreoffice 275M (program/ 192M)
  + /usr/share/libreoffice 75M ≈ **350M** before shared-lib
  deps — ~5x the current 66MB deb. Bundling it is the big
  cost; native-text is ~free but text-only; native layout
  rendering remains unimplemented.
- **Sweep #4:** gpui cargo test 5/5; backend plain tests
  5/5; INDEX 0-missing (168 after + 32 before-real).
- Supervised items unchanged: cutover approval, dpkg install,
  audio unmute, schema/stash@{0}, ErrorBoundary upstream,
  OfficeViewer production converter choice.

## v48 update (2026-12-10, supersedes v47 portal/argv lines)

- **Portal backend FIXED + live pick proven (117):** chain was
  (1) GTK backend exit1 "cannot open display" — systemd --user
  env had no DISPLAY; (2) plasma-xdg-desktop-portal-kde.service
  user-masked (Nov 26 symlink); (3) KDE backend Qt abort (no
  display platform); (4) main portal FileChooser proxy lost in
  restart race. Reversible user-level fixes applied:
  `systemctl --user unmask plasma-xdg-desktop-portal-kde.service`,
  `systemctl --user set-environment DISPLAY=:0
  XDG_CURRENT_DESKTOP=KDE`, reset-failed, restart
  xdg-desktop-portal (x2). All portal units active; real
  "Open Folder — Portal" dialog appears from GPUI Import
  folder; pick of nested /tmp/opencode/portal-test ->
  backend Inspected 3, rows shown. GPUI-side fixes needed:
  picker timeout 15s->60s; response delivery moved off the
  never-completing cx.spawn path to background-forwarder ->
  mpsc -> stream-timer poll; import_status now rendered.
  Revert (if ever desired): unset-environment DISPLAY
  XDG_CURRENT_DESKTOP + `systemctl --user mask
  plasma-xdg-desktop-portal-kde.service`. NOTE: set-environment
  DISPLAY is session-scope — apps launched outside a desktop
  session env still need DISPLAY=:0 in their launch env.
- **Argv auto-import FIXED (118 + packaged in 119):** drain
  was consumed pre-tools-ready and lost; now gated on
  prep_ready (same for single-instance direct spawn).
  No-input launches auto-import in debug AND extracted
  packaged runs; single-instance re-checked (29ms forward,
  first instance imports, one process).
- **Deb v48 (119):** GPUI release 76,914,928B; backend reused
  (sha d1dc2add..., src-tauri clean at HEAD); deb
  114,884,600B (+24,592 vs v47), extract-alone self-spawn e2e
  25202B, SIGTERM ps-clean. NOT installed.
- **Sweep #12:** gpui tests 5/5; backend plain 5/5; INDEX
  0-missing (190 after + 32 before-real).
- Supervised items unchanged: cutover approval, dpkg install,
  schema/stash@{0}, real-audio unmute, ErrorBoundary upstream,
  OfficeViewer bundling/production converter, Timeline/
  VideoPlayer partials. Worker diff: gpui-app + docs only;
  PM handles commits/pushes on gpui-migration.

## v39 update (2026-12-10, supersedes v38 office lines)

- **Office converter prototype DONE (94):** LibreOffice IS
  present on this machine (`/usr/bin/soffice`; pandoc absent).
  GPUI Office panel gained a spike converter
  (`BridgeOpKind::OfficeConvert`): system soffice headless
  converts /tmp/opencode/office-sample.docx -> PDF -> existing
  backend hayro page 1 -> img in panel. Live-proven. Honest
  limits: soffice is NOT bundled (bundle size/runtime decision
  pending), conversion is spike-grade (one sample, page 1).
  OfficeViewer accounting: still NOT full/native — prototype
  only. Options if productizing: (a) bundle soffice (large,
  licensing), (b) native docx/odt renderer (large effort),
  (c) keep open-externally only.
- **Dual-app live pair DONE (95):** real Tauri GUI (vite dev
  server :3001 + existing debug binary, FRESH isolated
  XDG=/tmp/opencode/v39-dual-xdg) hosted the backend socket;
  preview OFF socket-verified (enableVideoPreviews=false);
  GPUI ran against the SAME socket and rendered hayro page 1
  (fresh PNG md5 d21d1d0d). Both windows in one shot. All
  killed by PID, ps-verified clean, port 3001 free, user mcp
  untouched. The "live Tauri GUI run" supervised item is
  therefore DONE for the bridge path (it remains a supervised
  decision only for cutover itself).
- **Sweep:** gpui cargo test 5/5; backend plain tests 5/5;
  INDEX 0-missing (166 after + 32 before-real).
- Supervised items unchanged: cutover approval, dpkg install,
  real-audio unmute, schema/stash@{0}, ErrorBoundary upstream
  facility, OfficeViewer production converter decision.

## v38 update (2026-12-10, supersedes v37-E packaging lines)

- **Deb package built in tmp (NOT installed):**
  `/tmp/opencode/compresso-gpui_0.1.0_amd64.deb` (66MB;
  tree `/tmp/opencode/compresso-gpui-pkg/`, extract
  `/tmp/opencode/compresso-gpui-extract/`). Extract-launch
  e2e proven vs isolated XDG (4/4 compress, history=4,
  shot 92-installed.png). `dpkg -i` remains a user decision;
  see PACKAGING.md. Installed-Size 281252KB (10 sidecars).
- **PDF multipage live (item 2):** hayro pages 1/2/3 via
  sidebar from the live backend, 3 distinct PNGs
  (shot 93-pdf-multipage-live.png). PdfViewer PARTIAL note
  in (a) now reads: live-proven incl. multipage; GS spike
  render still the default view.
- **Sweep #3:** gpui cargo test 5/5; backend plain tests
  5/5; INDEX 0-missing (164 after + 32 before-real).
- Supervised items unchanged: cutover approval, real-audio
  unmute, schema/stash@{0}, live Tauri GUI run (still not
  needed for bridge path), ErrorBoundary upstream facility,
  OfficeViewer converter. No commits/push/installs made.

## v37-E update (2026-12-10, supersedes stale items below)

- **Live integration done (v28-v37):** spike runs against the real
  backend (`compressO --background`, protocol-3 bridge): inspect,
  settings read/write (all 16 keys), presets, queue pause/resume,
  live compress with progress/cancel, history, watched folders,
  document compress, multipage hayro (`renderPdfPage` + v36
  additive `page` field; page 2 distinct render proven, shot 121).
  Sections (b)1 and the "PDF live pair unexercised" limitation are
  DONE — no supervised Tauri GUI run needed for the bridge path.
- **Parity (v30/v32/v35/v36):** thumbnails, transformer (ffprobe-
  verified outputs), save flows incl. unsaved-larger Retry, clips
  (live 2-clip job + grid, shot 119), compare on real saved output
  (120), PDF settings row + Compress PDF live (121), real XDND
  drag-drop import (122). Reference set: `screens/before-real/`
  (32 real Tauri captures).
- **Backend coupling (v33-v35):** plain-host path exists —
  `core/host.rs` (`HostPaths` resolver, `EventSink`, cancel watch),
  `*_plain`/`new_plain` constructors delegating from unchanged
  Tauri signatures. Tauri behavior unchanged; e2e output identical
  (25202B tiny1s baseline across v28/v33/v34/v35).
- **Audio (v37 B):** unity-gain path implemented behind
  `COMPRESSO_AUDIO_GAIN` (default 0.0 = muted by construction);
  1080p 60s out-gate: 23.9fps sustained, outdrift +240ms (v23
  baseline +250ms). Real audible playback still awaits your
  explicit unmute decision (b)3 stands as the decision, not work.
- **Packaging (v37 C):** release binary 73MB; exe-relative sidecar
  resolution in `spike_ffmpeg()`; simulated install proven in
  `/tmp/opencode/pkg-test/` vs isolated XDG (shot 90). See
  `PACKAGING.md`. No cutover made; Tauri remains the product.
- **i18n (v37 D):** all 16 shipped locales embedded
  (`include_str!` registry, order = `src/i18n/languages.ts`);
  live switcher proven zh-CN + Español in-shot (91), Deutsch (123).
- **Consolidation (v37 E):** gpui `cargo test` 5/5; backend
  `make rust.check` EXIT 0; backend plain-host tests 5/5
  (`cargo gc test plain`); release rebuilt fresh; `final-*.png`
  refreshed (main/components/settings/queue/timeline/pdf;
  final-video/final-office predate but their surfaces unchanged);
  INDEX verified 0-missing (162 after + 32 before-real).
  Boundary: `src/` zero diff (routeTree.gen.ts unchanged);
  backend = 23 tracked files additive/interface only + new
  `src-tauri/src/core/host.rs`. Still NO commits/push.
  Remaining user decisions: cutover approval, real-audio unmute,
  schema/stash (`stash@{0}` untouched), ErrorBoundary upstream
  facility (still none in gpui 0.13), OfficeViewer converter.

## v46 update (2026-12-10, supersedes v45 ingestion lines)

- **Folder recursive import DONE (111):** "Import folder"
  button = COMPRESSO_IMPORT_FOLDER env stand-in (honestly
  labeled in UI), std-fs recursive walk in gpui-app with
  extension filter mirroring compression.ts inputExtensions
  (37 exts). Picker investigation: gpui-component 0.13 has
  no file picker; gpui-fast `prompt_for_paths` exists and
  Linux impl is ashpd-portal modal — available but not
  headless-proven here, so the stand-in is the gated path.
  Nested test: 4 supported of 6 files, backend-verified.
- **Open-with argv DONE (112):** binary argv files auto-import
  on startup (first free op slot). No single-instance
  lock/forwarding exists in the spike (grep + live: second
  launch opened a second window importing its arg against
  the shared backend) — documented behavior, matches
  "wire what is reachable".
- **Clipboard ingestion DONE (live):** `App::read_from_
  clipboard()` exists in gpui-fast 0.1.22 and is wired
  (ExternalPaths + file:// string lines; Image entries
  counted, not saved). Proven with a real Dolphin Ctrl+C
  copy -> imported row. Watch/clipboard-watch remains
  backend-owned (unchanged).
- **Deb v46 (113):** GPUI release rebuilt 76,760,584B;
  backend release reused (unchanged code, hash evidence in
  ledger). Deb 114,804,104B, extract-alone self-spawn e2e
  1/1 = 25202B, SIGTERM ps-clean. NOT installed.
- **Sweep #10:** gpui 5/5, backend plain 5/5, INDEX
  0-missing (184+32). Backend diff vs HEAD in v46: ZERO
  (gpui-app + docs only).
- Supervised items unchanged: cutover approval, dpkg
  install, schema/stash, real-audio unmute, ErrorBoundary
  upstream, OfficeViewer bundling choice.

## (a) What is proven

Final accounting over the 54 components in `src/components/`:

- **FULL 49/54 (91%)** — gpui-kit primitives/mappings proven in
  screenshots (see INDEX.md), plus custom-full deepened
  components: SlidingPanels, ToggleSection (.content() fix),
  GlidingToggle (animated thumb), AnimatedNumber (tween),
  AnimatedLabel (slide), ImpactPop (swell pop), UnitSwitch
  (animated thumb), Code (chip + real clipboard copy),
  ScrollShadow (dynamic gradients via own ScrollHandle +
  occlude), Layout (slots + collapse), DashedBorder (full
  canvas perimeter path), AudioWaveform (zoom/pan viewer over
  real decode), ThemeSwitcher (dark+light), CompareSlider,
  ImageViewer (zoom/pan/reset), Drawer (=Sheet), Markdown
  (TextView), ErrorBoundary is NOT here (see partials).
- **PARTIAL 4** — ErrorBoundary (simulated caught state; no
  gpui facility exists, v15 source search), Timeline (custom
  canvas + keyboard + snap deepened, stays partial),
  VideoPlayer (frame/streaming prototype, muted),
  PdfViewer (Ghostscript spike renders; live hayro pair not
  yet exercised).
- **PLACEHOLDER 1** — OfficeViewer (polished placeholder panel,
  shot 48; no native render claim).
- **BLOCKED 0.** Touched 54/54.

Key measured numbers (1080p single-proc streaming, muted):
decode 24-28fps depending on gate/queue iteration; PTS-queue
presentation 1445-1451 displayed/60s, blank 11-17, dropped
32-286 by mode, probe drift ≈ -520ms steady, out-position
drift +219..+760ms (ring/pipe buffering skew). Frame-driven
presentation via `request_animation_frame` sustained (shot 87).
Bridge: 5/5 mock-socket tests (typed read of every settings
key + 17-key write-back round-trip). Builds 57-74 all
gpui-app only except v8 backend (+54 lines, below).

## (b) Supervised next steps (exact commands)

### 1. Live hayro run (exercise renderPdfPage end-to-end)
The spike's PDF tab "Render via hayro (bridge)" button calls the
real backend over the CLI socket, but needs the real app running.
Two ways to align the socket path:

Option A — release build (production identifier
`com.compresso.app`, socket matches the spike as-is):
```
make tauri.build            # release, cargo-gc wrapped (local policy)
# launch the built app from the bundle output, then:
cd gpui-app && RUSTFLAGS="-L $PWD/local-libs" cargo run
# in spike: PDF spike tab -> "Render via hayro (bridge)"
```
Option B — dev build (identifier `com.compresso.dev` via
`tauri.dev.conf.json` merge): point the spike at the dev data
dir with the env override the bridge already supports:
```
pnpm tauri:dev &            # builds CLI first; dev identifier
cd gpui-app && COMPRESSO_DATA_DIR=$HOME/.local/share/com.compresso.dev \
  RUSTFLAGS="-L $PWD/local-libs" cargo run
```
Expected: button shows "hayro: rendering via bridge...", then
the page image is replaced by the backend hayro render (bridge
status text in the PDF tab confirms; app log in
`~/.local/share/com.compresso.app/logs/`). Any connect error
means the app isn't running or the data dir mismatches.

### 2. Schema file + stash decision
Working tree has one generated change:
`src-tauri/gen/schemas/linux-schema.json` **+42 lines** — seven
`autostart:*` permission identifiers (default, allow/deny ×
enable/disable/is-enabled) inserted into the Permission
Identifier `oneOf` by tauri-build's schema generation during
`make rust.check`. It is machine-generated from the actual
dependency graph (the autostart plugin is in Cargo.toml), so it
re-diverges on every schema regen if reverted.
`git stash list` shows `stash@{0}: On 5.0.0: pre-gpu-migration:
linux-schema.json local modification` — a pre-session manual
edit of the same file, untouched all night.
**Recommendation:** inspect it first —
`git stash show -p stash@{0} | head -100`. If it is the same
autostart block, keep the generated file and drop the stash
(`git stash drop stash@{0}`). If it contains extra manual
edits, port those into the generated file deliberately, then
drop. Do **not** `git stash pop` blindly (likely conflict).

### 3. Audio unmute (product decision)
Spike state: cpal output stream at **zero gain** (callback drains
the s16 ring, writes silence, counts `outframes`/`underruns`);
gate = PTS queue presenting nearest-to-audio-out-position.
To unmute in a real build: multiply ring samples by unity gain
in the callback (one line in `ensure_audio_output`,
stream.rs), take the master clock from callback-consumed frames,
and add an underrun counter (already present). Nothing in the
spike makes sound; the machine stayed muted by construction.

## (c) How to run the spike

Prereqs already on this machine: nightly toolchain (auto-selected
via `gpui-app/rust-toolchain.toml` when cwd is inside `gpui-app/`;
repo root stays pinned 1.95.0), X11 libs via symlinks in
`gpui-app/local-libs/` (hence the RUSTFLAGS), DISPLAY :0.

```
cd gpui-app
RUSTFLAGS="-L $PWD/local-libs" CARGO_BUILD_JOBS=2 cargo build
RUSTFLAGS="-L $PWD/local-libs" cargo run        # or target/debug/compresso-gpui-spike
# single-process A/V mode: COMPRESSO_SINGLE_PROC=1 ... cargo run
# tests: RUSTFLAGS=... cargo test --manifest-path Cargo.toml bridge:: -- --nocapture  (5 passed)
```
Verified 2026-12-10 (v26): the commands above run verbatim — `rustc --version` in `gpui-app/` prints 1.102.0-nightly, the test command passes 5/5, and `cargo run` reaches the UI in ~14s. Release build (same RUSTFLAGS, `cargo build --release`): 12m31s at jobs=2, binary 71MB at `target/release/compresso-gpui-spike` (debug binary is 540MB); release run reaches first frame in <=6s and quits cleanly via Simulate-quit/SIGTERM with no orphan ffmpeg.

Fixtures (regenerable, /tmp only): `vf/stream1080.mp4` via the
bundled ffmpeg testsrc2+sine command in progress.md;
`vf/tone.wav`; `vf/sample3.pdf` (+ gs page renders). Screenshot
workflow used all night: `import -display :0 -window root`,
`xdotool` clicks at device pixels (1920x1080; GPUI logical =
device/1.5). One gentle build at a time, `nice -n 10`.

## (d) Known honest limitations

- **No texture reclaim API in gpui 0.13**: `RenderImage` data is
  private (new/as_bytes/size/delay/frame_count only); uploads are
  per-frame copies keyed by fresh ImageId. Buffer-return channel
  reuses allocations only — 8MB/frame upload churn remains.
- **Out-position gating needs a PTS queue** (now implemented):
  latest-only pending starves when decode outruns realtime.
  Probe-vs-out skew ~0.5-2s is pipe/ring buffering.
- **ErrorBoundary**: no panic/boundary facility exists in
  gpui-fast/component/base 0.13 (searched); demo is simulated.
- **AppMenuBar** renders nothing in-window on Linux gpui-fast
  (platform menubar is OS-level); counted partial since v12.
- **OfficeViewer**: placeholder only — native render needs a
  bundled converter decision (no network/tool downloads allowed).
- **DashedBorder flow** is a spike toggle, not hover-driven;
  original drifts on group-hover (CSS keyframes).
- **Child reaping**: PDEATHSIG + getppid guard + dual-PID
  registry proven twice; one respawn-race orphan class was
  observed pre-guard (SIGKILLed manually). Production quit path
  should keep all three mechanisms.
- **PDF live pair unexercised**: hayro backend command is
  compile-verified, gpui client is mock-tested 5/5, but the two
  never ran together (needs your supervised full Tauri run).
- **Bridge/tasks**: all streaming numbers are on this machine's
  HDD/CPU with testsrc2 content; real-world codecs/GPU vary.
