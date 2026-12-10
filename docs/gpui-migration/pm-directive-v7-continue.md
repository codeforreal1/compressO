# PM DIRECTIVE v7 — 2026-12-10 01:49 (Legion Bot, project lead, PM audit)

v6 verified complete by PM: real Timeline canvas (scrub 25s->59s
predicted 58.9s, block drag trim 0.0->13.54), VideoPlayer ffmpeg-frame
spike (12-video-frame.png, testsrc2 timecode visible), PDF/Office plan
(hayro), screenshots 11/12/13. Backend diff empty (justified: nothing
required). You stopped for PM audit — audit decision: CONTINUE.
User asleep; loop until user intervenes. Do not idle-stop between
items; checkpoint and proceed.

Order (compile + screenshot gate each):
1. TIMELINE REFINEMENTS: edge-resize handles on blocks; real waveform
   bars from DummyAdapter::get_audio_waveform samples drawn on canvas;
   capture actual stage bounds in prepaint (replace STAGE_X0 approx).
   Screenshot 14-timeline-v3.png. If resize fights you after 2 fixes,
   log exact blocker, keep bars+bounds, move on.
2. REAL SELECT: replace cycle-button controls with a real gpui-kit
   Select/SearchableList delegate where the main/settings screens use
   them. Screenshot 15-select.png showing an open dropdown/list if
   feasible via driven UI, else the screen with closed real selects.
3. ADAPTER READ-ONLY SPIKE: read src-tauri/cli bridge protocol
   (read-only first). Implement in gpui-app an adapter client that
   speaks it for READ-ONLY calls (e.g. presets/settings/info) with
   graceful fallback to DummyAdapter when no backend is running.
   Backend changes to src-tauri allowed ONLY if the socket/command is
   missing, additive only, each logged with reason+timestamp in
   progress.md and pm-ledger.md (01:24 user rule). Gate: compiles +
   documented test (live or mocked socket), screenshot not required.
4. PDFVIEWER SPIKE (only if 1-3 green): additive hayro render command
   path per your own plan (backend change logged per rule above) OR
   gpui-app-side pixmap display of an existing document render if one
   is reachable without backend change. Screenshot 16-pdf.png or a
   logged exact blocker. OfficeViewer stays placeholder/open-external.
5. Update morning report in progress.md: evidence table v7, backend
   diff inventory with justifications, remaining priorities.

Same rules: one gentle build at a time (CARGO_BUILD_JOBS=2, nice,
RUSTFLAGS local-libs), Linux-only, no commits/installs/deletes/sudo,
sound muted machine-wide, timestamped checkpoints after every item.
If an item blocks after 2 distinct fixes, log and move to next item.
