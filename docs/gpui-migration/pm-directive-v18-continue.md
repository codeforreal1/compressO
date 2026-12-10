# PM DIRECTIVE v18 — 2026-12-10 05:46 (Legion Bot, project lead, PM audit)

v17 verified complete by PM: (1) native perf iteration DONE improved
— pipe was already rawvideo; conversion loop zip/chunks_mut,
66-video-native2.png: 1747 decoded @28.6fps (v16 21.9, +31%),
1478 displayed, blank 13 (v16 180), drift -519ms; remaining churn
rgba Vec alloc/frame (RenderImage owns buffer, no reclaim API) +
8MB uploads. (2) ScrollShadow root-cause DONE dynamic — occlude()
on tracked div, own ScrollHandle.offset alphas, 67 verified;
gpui-component Scrollable hides handle (scroll_handle_for private).
(3) Audio PTS stage2 DONE visual — s16le pipe, drift min/max +
audio_chunks in stats, master-clock holding/dropping visible (66).
(4) Bridge tests 5/5 (all-switch typed read + 17-key write-back
round-trip over mock socket). Counts unchanged classes: FULL 46/54,
PARTIAL 7, PLACEHOLDER 1, BLOCKED 0. Backend unchanged in v17.

You stopped for PM audit — decision: CONTINUE. User asleep, loop
until user intervenes. Order (gate each, timestamped checkpoints
progress.md + pm-ledger.md, absolute paths):

1. STREAMING TEXTURE CHURN: investigate RenderImage/texture APIs in
   local gpui-fast/gpui-component sources for buffer reclaim or
   zero-copy upload; implement buffer-reuse channel return OR the
   closest supported path. Measure 60s 1080p run vs v17 baseline
   (28.6fps decode, blank 13, drift -519ms): presented fps, blank
   polls, drift. Screenshot 68-video-native3.png. If no reclaim API
   exists, log source evidence (exact type/method search) and keep
   the measured v17 path — do not fake improvement.
2. SINGLE-PROCESS A/V PTS: one bundled-ffmpeg process emitting both
   video rawvideo and audio s16le pipes with correlated timestamps;
   visual counters only (muted, no audible claim): drift range over
   60s vs dual-process baseline. Screenshot 69-video-singleproc.png
   or logged exact pipe-blocking evidence after 2 attempts.
3. LAYOUT + DASHEDBORDER DEEPEN: read originals in
   src/components/Layout and src/components/DashedBorder (read-only),
   implement/prove their missing behaviors in gpui-app equivalents
   (e.g. collapsible/responsive layout states; dash densities/
   radius variants). Screenshots 70-layout.png, 71-dashedborder.png.
   Reclassify honestly per behavior proven.
4. AUDIOWAVEFORM ZOOM: real-file waveform with zoom + horizontal
   scroll interaction driven via xdotool, cancel/zoom states proven.
   Screenshot 72-waveform-zoom.png.
5. Morning report v18 update: evidence table v18 items, counts,
   backend inventory (unchanged expected), remaining supervised
   items (live hayro Tauri run, schema/stash decisions, production
   audio output).

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required,
sound muted, per distinct error max 2 fixes then log + move on.
