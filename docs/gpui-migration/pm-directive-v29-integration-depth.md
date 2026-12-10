# PM DIRECTIVE v29 — INTEGRATION DEPTH — 2026-12-10 09:41 (Legion Bot, project lead)

v28 verified complete by PM: existing backend built (6m33s EXIT 0,
cargo-gc, 1.95.0) and run --background under isolated XDG_DATA_HOME;
NO backend change needed (compress message already existed). Live
proofs: 89-live-settings.png, 90-live-queue.png (empty queue +
pause/resume, backend retained 1 completed item), 91-live-compress.png
(GPUI Compress button -> bridge compress -> real backend ->
/tmp/opencode/out/compressO-tiny1s.mp4 25,202B ffprobe h264 320x180
+ AAC 1.02s; backend "1 done, 0 failed"; history entry recorded).
Bridge tests 5/5. Screenshots 128 total, INDEX mapped. Backend diff
unchanged (v8 renderPdfPage only + generated schema).

Logged gaps from v28 report (this directive's scope):
1. Main media list dummy; compress used hardcoded sample path — no
   file picking/import/probe wiring to GPUI UI yet.
2. Live compress progress events consumed but not displayed.
3. Only 5 settings switches live; preset strip dummy.
4. Queue non-empty rendering unproven in UI.
5. PDF hayro mock-only (not exercised live).
6. History count socket-proven (1 entry), not visually recaptured.

User is AWAKE and supervising. Core backend stays same (09:28 rule):
additive CLI wrappers exposing existing core ops ONLY, each with
BEFORE-notice justification in progress.md + pm-ledger.md.

Order (gate each: compile/test + screenshot/probe evidence;
timestamped checkpoints, absolute paths; one gentle build at a time):

1. IMPORT + PROBE WIRING: inspect bridge surface for import/probe
   ops (read-only first). Wire GPUI main-screen media list to real
   import+probe of files the user picks — file dialog if gpui
   platform APIs allow headlessly-driven selection, else the spike
   must accept paths via bridge import op / drag-drop simulation
   with xdotool file-manager-free injection documented honestly.
   Add two real samples (tiny1s + one different format/size),
   list shows real probe data (duration/resolution/codecs).
   Screenshot 92-live-import.png. Additive backend import/probe
   CLI messages ONLY if the surface lacks them (logged per rule).
2. LIVE PROGRESS DISPLAY: consume backend compress progress events
   in GPUI main (progress bar + status text + Cancel working).
   Run a ~10s 720p testsrc compress, capture MID-progress
   screenshot 93-live-progress.png (counters/bar visible), then
   final output ffprobe + history entry count increments.
3. ALL SETTINGS LIVE: wire every Settings switch + preset strip
   (load/apply) through typed bridge ops; verify one preset apply
   by re-read. Screenshot 94-settings-all-live.png (status text
   must say live, not fallback, when backend is up).
4. QUEUE NON-EMPTY UI: during/after item 2's run, Queue screen
   shows the active/completed items rendered from live state;
   pause/resume exercised mid-run. Screenshot 95-queue-items.png.
5. LIVE HAYRO PDF: backend dev binary from v28 can run --background;
   exercise renderPdfPage live from the GPUI PDF tab (real PDF
   sample, multi-page, hayro PNG displayed). Screenshot
   96-pdf-live-hayro.png. If renderPdfPage needs Tauri app context
   beyond the CLI server, log exact blocker and keep mock path.
6. Report v29: live-vs-mock table per operation, backend diff
   inventory with justifications, remaining gaps to functional
   parity (audio output decision, Office, packaging/platform).

Rules: jobs=2 nice RUSTFLAGS local-libs for gpui-app builds; backend
builds via existing make/cargo-gc on 1.95; Linux-only; no commits/
installs/deletes/sudo; sound stays muted until user says unmute;
per distinct error max 2 fixes then log + move on.
