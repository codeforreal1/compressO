# PM DIRECTIVE v22 — 2026-12-10 07:06 (Legion Bot, project lead, PM audit)

v21 verified complete by PM: (1) Audio-position master clock DONE
measured-negative gating — out-position gating collapsed displayed
to 158 (held 1275/dropped 1097) because latest-only pending runs
ahead of realtime out clock; probe gate retained, production needs
PTS queue (present nearest-to-clock, drop behind-clock). Shot 80:
1602 @26.2fps, blank 233, probe drift -587ms, outdrift +760ms.
(2) PDF multipage distinct DONE (81). (3) Regression sweep DONE no
regressions (cargo test 5/5, final-* all 8 surfaces build70e, one
residual orphan after final SIGTERM respawn race SIGKILLed).
(4) INDEX.md DONE (108 shots mapped, directives v4-v21). Counts
unchanged FULL 49/54, PARTIAL 4, PLACEHOLDER 1, BLOCKED 0.
Backend unchanged in v21.

You stopped for PM audit — decision: CONTINUE. User due to wake
soon; loop until user intervenes. Order (gate each, timestamped
checkpoints progress.md + pm-ledger.md, absolute paths):

1. PTS QUEUE (the v21 production requirement): replace latest-only
   pending in the streaming spike with a small PTS-ordered queue:
   present the frame nearest the audio-clock position, drop frames
   behind the clock, hold ahead frames. Measure 60s 1080p run:
   presented/dropped/blank/drift vs v21 baselines (probe-gate and
   failed out-gate). Screenshot 82-video-ptsqueue.png + counter log.
   Muted, no audible/sync claim.
2. RESPAWN ORPHAN FIX: the final SIGTERM left one orphan ffmpeg
   (respawn race vs PDEATHSIG). Ensure EVERY spawned child (incl.
   audio respawn loop children) gets PR_SET_PDEATHSIG pre-exec AND
   is registered in the dual/single registry. Prove: start stream,
   SIGTERM app, ps shows zero ffmpeg within 5s (repeat twice).
   Log pids/timestamps; screenshot optional (ps evidence is gate).
3. PDF KEYBOARD ZOOM: +/- keys zoom current page in PDF tab,
   driven via xdotool keys, per-page zoom retained (extend 81).
   Screenshot 83-pdf-keyzoom.png.
4. INDEX + report v22 update: INDEX.md updated with new shots,
   counts/backend inventory, supervised items unchanged list.

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required
(none expected), sound muted, per distinct error max 2 fixes then
log + move on. Keep item-to-item momentum; PM audits every 15 min.
