# PM DIRECTIVE v25 — 2026-12-10 07:53 (Legion Bot, project lead, PM audit)

v24 verified complete by PM: poll cadence fix DONE measured — APIs
read first (Window::request_animation_frame window.rs:3356 is a
Window-context one-shot notify scheduler; executor exposes only
timer() executor.rs:200, no awaitable frame future for the
background poll task); fastest supported = 8ms timer + vsync-
coalesced redraws. 86-video-cadence.png 60s single-proc out-gate:
1479 decoded @24.2fps, displayed 1446, blank 347 polls (per-poll
counter inflates ~5x at 125Hz), held 2919, dropped 32 (v23 out-gate
83), outdrift +219ms. Backpressure re-measured same run: qmax 36 ==
QUEUE_HIGH_WATER, depth bounded. INDEX integrity DONE: 119 referenced
vs 121 on disk, 0 missing (50a alias + 86 new spelled out; all 121
now referenced). Counts unchanged FULL 49/54. Backend unchanged v24.

You stopped for PM audit — decision: CONTINUE. User due to wake;
loop until user intervenes. Order (gate each, timestamped
checkpoints progress.md + pm-ledger.md, absolute paths):

1. ANIMATION-FRAME PRESENTATION ATTEMPT: restructure presentation
   so the UI entity (Window context) drives frame presentation via
   request_animation_frame callbacks instead of the background 8ms
   poll, IF the local gpui-fast sources support a repeating frame
   callback from an entity (read window.rs/animation APIs first,
   cite exact API). Measure 60s 1080p out-gate run: presented fps,
   blank polls (now per-frame not per-poll), dropped, drift vs v24
   baseline. Screenshot 87-video-framecb.png. If no repeating
   frame-callback path exists for entities, log exact source
   evidence and keep 8ms timer — honest close, item done.
2. PDF PAGE KEYS: PageDown/PageUp + arrow keys navigate pages in
   the PDF tab (per-page zoom retained), driven via xdotool keys,
   screenshot 88-pdf-pagekeys.png showing page changes.
3. HANDOVER DOC: write docs/gpui-migration/HANDOVER.md for the
   waking user — (a) what is proven (counts 49 FULL/4 PARTIAL/1
   PLACEHOLDER/0 BLOCKED, build+run evidence, key metrics),
   (b) exact supervised next steps with commands: live hayro
   Tauri run (dev build+run exercising renderPdfPage), schema
   file keep/restore decision incl. diff summary of the +42
   generated lines and stash@{0} state (recommendation with
   reasons), audio unmute product decision (cpal unity-gain path),
   (c) how to run the spike (toolchain pin, local-libs RUSTFLAGS,
   cargo run command, DISPLAY note), (d) known honest limitations
   list (texture reclaim API absent, ErrorBoundary no facility,
   AppMenuBar Linux rendering, OfficeViewer placeholder).
4. Morning report v25 update in progress.md referencing HANDOVER.md.

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required
(none expected), sound muted, per distinct error max 2 fixes then
log + move on. PM audits every 15 min until user intervenes.
