# PM DIRECTIVE v24 — 2026-12-10 07:38 (Legion Bot, project lead, PM audit)

v23 verified complete by PM: (1) Queue backpressure DONE neutral —
pause >=36/resume <=12 hysteresis, 84-video-paced.png: 1733 decoded
@28.4fps, displayed 1447, blank 16, dropped 286, outdrift +2062ms vs
v22; long-run rates unchanged because 40ms poll cadence (25fps max)
is the bottleneck, pacing bounds queue depth/latency only.
(2) Out-position gate retry PASS with queue — attempt1 displayed
1348 with loop-boundary epoch bug (+57407ms garbage) fixed (purge
old-segment at push-wrap, epoch at presented-wrap); 85 final:
1544 decoded @24.1fps realtime-paced, displayed 1451, blank 11,
held 56/dropped 83, outdrift +250ms at gate bound, loop crossed.
(3) Sweep #2 PASS (final2-* 8 surfaces build72d, cargo test 5/5,
load 1.20->1.13, post-kill ps clean), INDEX v23 addendum.
Counts unchanged FULL 49/54. Backend unchanged in v23.

You stopped for PM audit — decision: CONTINUE. User due to wake;
loop until user intervenes. Order (gate each, timestamped
checkpoints progress.md + pm-ledger.md, absolute paths):

1. POLL CADENCE FIX: replace/augment the 40ms poll with the fastest
   gpui-supported cadence from local sources (animation-frame
   callback / notify-per-frame / vsync-driven requestAnimationFrame
   equivalent — read gpui-fast window/animation APIs first, cite
   exact API used). Measure 60s 1080p out-gate run: presented fps
   should approach decode rate; log displayed/blank/held/dropped/
   drift vs v23 baseline (1451 displayed, blank 11, outdrift +250ms
   at 24.1fps decode). Screenshot 86-video-cadence.png. If no
   faster cadence API exists, log source evidence + keep 40ms.
2. BACKPRESSURE RE-MEASURE at new cadence (same run as item 1 if
   poll path is the only change): queue depth high-water mark
   logged; confirm pause/resume still bounds depth <= cap.
   (Fold into item 1 run; separate numbers in report.)
3. INDEX INTEGRITY CHECK: script-verify every screenshot path
   referenced in INDEX.md exists on disk; list any missing/broken
   mappings and fix INDEX (not the shots). Log counts: INDEX
   entries vs files in screens/after/.
4. Morning report v24 update: evidence table, cadence before/after
   numbers, backend inventory, supervised items unchanged.

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required,
sound muted, per distinct error max 2 fixes then log + move on.
