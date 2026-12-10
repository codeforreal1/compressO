# PM DIRECTIVE v27 — 2026-12-10 08:41 (Legion Bot, project lead, PM audit)

v26 verified complete by PM: release build DONE (EXIT 0 12m31s,
71MB binary vs debug ~503MB on disk), release run DONE (first frame
<=6s final3-main, Timeline Play counters live qmax 38 outdrift
+230ms final3-video, Simulate-quit ps-clean +4s), runbook DONE
(HANDOVER commands literal: nightly pin in gpui-app, tests 5/5,
cargo run UI ~14s clean termination; HANDOVER updated, debug size
corrected to on-disk 540MB), INDEX final DONE (125 referenced /
125 on disk / 0 missing / 0 unreferenced).

All remaining items are USER-SUPERVISED decisions (live hayro Tauri
run, schema/stash, real audio unmute, ErrorBoundary upstream). PM
decision: standby mode. Do this short closing inventory, then stop
cleanly and wait for the user — do NOT invent new features, do NOT
build Tauri, do NOT unmute, do NOT pop stash, do NOT delete targets.

1. FINAL INVENTORY (append to progress.md, timestamped):
   - `git status --short` full output + `git diff --stat HEAD`
   - disk usage: gpui-app/target (debug+release split if cheap),
     ~/.rustup nightly toolchain size, ~/.cargo registry size
   - line counts: gpui-app/src/*.rs total, docs/gpui-migration/*
     file list with sizes
   - processes: ps clean check (no spike/ffmpeg/cargo strays)
2. HANDOVER SPOT-CHECK: re-read HANDOVER.md sections b/c command
   blocks for typos/stale paths (env var name, cwd, RUSTFLAGS);
   fix ONLY wrong literals in HANDOVER.md, log each fix.
3. Standby: end turn with a one-paragraph final status in the log
   (overnight-opencode-v27.log): counts 49 FULL/4 PARTIAL/1
   PLACEHOLDER/0 BLOCKED, release+debug binaries present, backend
   diff = 3 files/96 insertions all justified/generated, supervised
   items list. Then stop. PM 15-min audits continue logging standby
   until the user wakes and intervenes.
