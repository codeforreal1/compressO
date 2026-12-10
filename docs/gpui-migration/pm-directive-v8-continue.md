# PM DIRECTIVE v8 — 2026-12-10 02:05 (Legion Bot, project lead, PM audit)

v7 verified complete by PM: Timeline refinements (14, edge-resize
proven), Real Select (15 closed/open/picked), adapter read-only spike
(bridge.rs, 3 mocked-socket tests pass, 17 live-fallback screenshot),
PDF spike (16, opaque), backend diff EMPTY. You stopped for PM audit —
decision: CONTINUE. User asleep, loop until user intervenes.

Order (compile/test + screenshot gate each, timestamped checkpoints
in progress.md + pm-ledger.md after every item):
1. BRIDGE HARDENING: proper serde_json dependency in gpui-app (allowed
   gpui-app change; note the lockfile/download delta logged), async/
   background startup probe (remove the ≤4s blocking probe), wire
   getHistory/getQueue into the Queue screen via bridge with Dummy
   fallback preserved. Gate: cargo test passes + screenshot
   18-queue-bridge.png (live or fallback-labeled).
2. TIMELINE TEXT + REAL WAVEFORM: glyph-layout text-in-canvas
   replacing Label overlays; waveform bars from a REAL audio file
   (bundled ffmpeg decode to samples, gpui-app side) instead of dummy
   samples. Screenshot 19-timeline-text.png.
3. STREAMING VIDEO PROTOTYPE: decode worker thread + texture queue
   feeding the video view at display rate from bundled ffmpeg stdout
   pipe; scrub = restart decode at timestamp. NO audio-sync claim.
   Measure sustained fps + frame latency over a 60s clip, log numbers.
   Screenshot 20-video-stream.png. If pipe/texture path blocks after
   2 distinct fixes, log exact blocker and keep the proven frame-spike.
4. PDFVIEWER HAYRO STEP: additive backend command ONLY if required
   (01:24 rule: logged justification in both files BEFORE/AFTER),
   render a real PDF page via the existing document core path into
   img(), page sidebar list + zoom states in the PDF tab.
   Screenshot 21-pdf-hayro.png or logged blocker.
5. COMPONENT BATCH: pick the next 5 untouched components from
   phase0-inventory.md (54 total, ~15 proven), implement/prove each
   on the Components screen, screenshots 22-components-batch.png
   (or per-item). Update proven count honestly.
6. Morning report v8 update in progress.md: evidence table, backend
   diff inventory with justifications, remaining priorities.

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2, nice,
RUSTFLAGS local-libs, path-aware commands — note your 02:02 relative-
path append failures: use absolute paths for log appends), Linux-only,
no commits/installs/deletes/sudo, sound muted, backend sólo additive
+logged where required. Per distinct error: max 2 fixes, then log +
move on. Do not idle-stop between items.
