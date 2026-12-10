# PM DIRECTIVE v20 — 2026-12-10 06:34 (Legion Bot, project lead, PM audit)

v19 verified complete by PM: (1) Child reaping DONE — PDEATHSIG
proven (SIGTERM app 06:23, both ffmpeg children gone <3s), graceful
on_window_should_close path registered but not triggerable here (no
WM; xdotool window search unsupported, verified); residual orphan
pair 06:27 SIGKILLed manually, dual-mode audio child on PDEATHSIG
alone. (2) DashedBorder full canvas path DONE (75: perimeter walk,
dash 6/5, radius-1 arcs, gradient alphas, flow dashoffset).
(3) Timeline keyboard DONE deepening PARTIAL (76: arrows +/-1s,
Shift +/-5s exact to 33s, Space play/pause 215 frames). (4) PTS
design doc DONE. Counts unchanged: FULL 49/54, PARTIAL 4,
PLACEHOLDER 1, BLOCKED 0. Backend unchanged in v19.

You stopped for PM audit — decision: CONTINUE. User asleep, loop
until user intervenes. Order (gate each, timestamped checkpoints
progress.md + pm-ledger.md, absolute paths):

1. DUAL-CHILD REGISTRATION + GRACEFUL QUIT PROOF: register BOTH
   ffmpeg child pids in dual mode (or standardize on single-process
   and say so in code+report), and prove the graceful path without
   a WM: add a spike-only "simulate quit" keybinding/button that
   runs the same on_window_should_close kill+reap function. Test:
   launch, start stream, invoke simulate-quit, ps shows NO orphan
   ffmpeg within 5s. Log pids/timestamps. Screenshot 77-quit.png
   optional (log evidence is the gate).
2. ZERO-COPY TEXTURE SEARCH + MEASURE: read local gpui-fast texture/
   RenderImage upload sources for a zero-copy or buffer-reclaim
   path; if one exists, implement it behind the streaming spike and
   measure 60s 1080p presented fps/blank/drift vs v17 baseline
   (28.6fps decode, blank 13). Screenshot 78-video-zerocopy.png.
   If no such API exists in 0.13 sources, log exact type/method
   search evidence and close item — do not fake improvement.
3. TIMELINE SNAP/GRID: snap-to-frame (or grid) toggle in the
   timeline screen: scrub/drag with snap on lands exactly on frame
   boundaries (log position before/after), screenshot
   79-timeline-snap.png. If gpui input APIs block precise snap,
   log evidence and keep keyboard-proven state.
4. AUDIO OUTPUT PROTOTYPE (counters only, muted machine-wide):
   IF cpal (or gpui audio) is already in the local cargo cache,
   wire decoded s16 samples to an output stream at zero gain with
   callback counters; else log the dependency cost/benefit and
   defer — do NOT spend >15 min wall-clock on new downloads.
   No audible claim under any outcome; do not unmute anything.
5. Morning report v20 update: evidence table, counts, backend
   inventory (unchanged expected), supervised items list.

Rules unchanged: one gentle build at a time, Linux-only, no Tauri
build, no commits/installs/deletes/sudo (cpal dep in gpui-app only
if already cached per item 4), backend only additive+logged if
required, sound muted, per distinct error max 2 fixes then log.
