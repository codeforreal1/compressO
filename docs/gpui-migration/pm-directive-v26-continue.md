# PM DIRECTIVE v26 — 2026-12-10 08:09 (Legion Bot, project lead, PM audit)

v25 verified complete by PM: animation-frame presentation DONE
(87-video-framecb.png: poll_stream in AppView::render + request_
animation_frame self-sustaining vsync loop, 8ms timer only for
bridge wakes; 1462 decoded @24.0fps, displayed 1408, blank 10
per-frame, held 333/dropped 54, outdrift +192ms, loop crossed),
PDF page keys DONE (88: PageDown/PageUp/arrows, +/- zoom, 0 reset,
per-page retained), HANDOVER.md DONE (7.4K: proven state, supervised
commands incl. COMPRESSO_DATA_DIR dev-path note, schema +42 =
7 autostart entries with keep-generated/drop-stash recommendation
after stash-diff review, spike runbook, honest limitations).
Counts unchanged FULL 49/54. Backend unchanged in v25.

You stopped for PM audit — decision: CONTINUE. User due to wake
any moment; loop until user intervenes. Order (gate each,
timestamped checkpoints progress.md + pm-ledger.md, absolute paths):

1. RELEASE BUILD: gentle release build of gpui-app only:
   `CARGO_BUILD_JOBS=2 nice -n 10 env RUSTFLAGS="-L <abs gpui-app/
   local-libs>" cargo build --release --manifest-path gpui-app/
   Cargo.toml` (cwd gpui-app conventions as before; this is NOT a
   Tauri build). Log elapsed, binary size vs debug 503MB, exit code.
   If it exceeds ~25 min wall, log state and let 15-min audits track;
   do not start a second build.
2. RELEASE RUN CHECK: launch release binary on DISPLAY=:0, capture
   final3-main.png + final3-video.png (streaming counters visible),
   measure startup-to-first-frame roughly (log timestamps), quit
   clean via Simulate-quit (no orphan ffmpeg — ps proof logged).
3. RUNBOOK VERIFICATION: execute the HANDOVER.md spike runbook
   commands literally as written (toolchain pin check, test
   command, run command) and log any command that fails verbatim;
   fix HANDOVER.md text where wrong (docs fix in same item).
4. INDEX FINAL: INDEX.md updated for 87/88/final3 shots + HANDOVER
   link; script-verify 0 missing referenced files (count both).
5. Morning report v26 update: release numbers, counts (unchanged
   expected), definitive supervised-items list for the waking user.

Rules unchanged: one gentle build at a time (jobs=2, nice, local-
libs RUSTFLAGS), Linux-only, no Tauri build, no commits/installs/
deletes/sudo, backend only additive+logged if required (none
expected), sound muted, per distinct error max 2 fixes then log.
