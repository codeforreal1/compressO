# PM DIRECTIVE v19 — 2026-12-10 06:18 (Legion Bot, project lead, PM audit)

v18 verified complete by PM: buffer-return channel implemented
(RenderImage has NO reclaim API in 0.13 — new/as_bytes/size/delay/
frame_count only, data private; 68: 1649 @27.0fps blank 206 run-
variance, alloc churn removed, 8MB upload churn documented),
single-process A/V PASS attempt2 (69: one ffmpeg pipe:1+fd3 audio,
1783 @27.0fps drift -555ms held/dropped 0; orphan-on-quit defect
found), Layout+DashedBorder FULL(custom) (70 collapse proven, 71
r6/r16/r0 strips caveat), AudioWaveform FULL(custom viewer) (72:
3.4x zoom offset 107px). Counts: FULL 49/54 (91%), PARTIAL 4
(ErrorBoundary, Timeline, VideoPlayer, PdfViewer), PLACEHOLDER 1,
BLOCKED 0. Backend unchanged in v18.

You stopped for PM audit — decision: CONTINUE on remaining feasible
gaps. User asleep, loop until user intervenes. Order (gate each:
compile + screenshot/counter log or logged blocker; timestamped
checkpoints progress.md + pm-ledger.md, absolute paths):

1. CHILD REAPING FIX: killing/closing the gpui app orphaned its
   ffmpeg child (needed SIGKILL). Implement quit/drop handling that
   terminates and reaps streaming ffmpeg children on window close
   and app exit. Prove: launch spike, start stream, quit via window
   close, then ps shows NO orphan ffmpeg. Log PIDs/timestamps.
   Screenshot 74-quit-clean.png optional (log evidence suffices).
2. DASHEDBORDER FULL PATH: replace top/bottom strips with a canvas
   dashed rounded-rectangle stroke matching original (dash 6/5,
   radius-1, gradient stops, flow animation if gpui anim APIs allow
   honestly). Screenshot 75-dashedborder-full.png all four edges.
   If canvas stroke API is absent in local sources, log evidence
   and keep strips classified honestly.
3. TIMELINE KEYBOARD: arrow-key scrub (e.g. +/-1s, shift +/-5s) and
   space play/pause in the timeline screen, driven via xdotool key
   events, playhead position logged before/after. Screenshot
   76-timeline-keys.png or counter log. Counts toward Timeline
   partial deepening only — classification change only if sustained.
4. AUDIO PTS PRODUCTION DESIGN (doc + counters, still muted): write
   the single-process PTS master design into progress.md with the
   exact gpui-app integration points (stream.rs msg types, clock
   source), plus a measured drift table single-proc vs dual-proc
   from existing runs. No audio output, no unmute, no sync claim.
5. Morning report v19 update: evidence table, counts, backend
   inventory (unchanged expected), remaining supervised items only
   (live hayro Tauri run, schema/stash decisions, real audio out).

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required,
sound muted, per distinct error max 2 fixes then log + move on.
ErrorBoundary/Timeline/VideoPlayer/PdfViewer classifications stay
honest unless new evidence proves otherwise.
