# PM DIRECTIVE v21 — 2026-12-10 06:50 (Legion Bot, project lead, PM audit)

v20 verified complete by PM: (1) dual-child registry DONE — both pids
registered, kill fn wired to on_window_should_close + Simulate-quit,
proof 06:39:43 both children gone +4s no orphan. (2) Zero-copy CLOSED
documented — RenderImage pub surface new/as_bytes/size/delay/
frame_count only, data private SmallVec, no reclaim/make-texture API
in gpui-fast 0.13; v18 buffer-return remains closest path. (3) Timeline
snap DONE deepening PARTIAL (79: 29.33s = frame 704/24 exact).
(4) Audio prototype DONE counters-only (cpal 0.15.3 from local cache,
gpui-app dep only, zero gain: out_frames 322138, underruns 99 startup
transient after ~9s, machine muted untouched). Counts unchanged:
FULL 49/54, PARTIAL 4, PLACEHOLDER 1, BLOCKED 0. Backend unchanged.

You stopped for PM audit — decision: CONTINUE. User asleep, loop
until user intervenes (expected around morning; keep log complete).
Order (gate each, timestamped checkpoints, absolute paths):

1. AUDIO-CLOCK INTEGRATION MEASUREMENT (visual/counters, muted):
   use cpal stream position (out_frames) as the master clock source
   in the streaming spike: video presented by audio position,
   log drift min/max + held/dropped over a 60s 1080p run vs v20
   dual-clock baseline. Screenshot 80-video-audioclock2.png.
   Zero gain remains; no audible/sync claim; do not unmute anything.
2. PDF MULTIPAGE DISTINCT RENDERS: pages 1-3 each rendered (spike
   renderer labeled) with sidebar thumbnails distinct per page and
   per-page zoom retained (extend 38/42 proofs). Screenshot
   81-pdf-pages-distinct.png. Live hayro Tauri pair stays blocked-
   documented (user-supervised) — no Tauri build.
3. REGRESSION SWEEP: cargo test (full gpui-app suite, counts logged),
   then fresh launch screenshots of every tab (main, components,
   settings, queue, timeline, video, pdf, office) into
   screens/after/final-*.png; note any visual regression vs earlier
   shots honestly. Log load/temp snapshot at sweep start/end.
4. INDEX + FINAL REPORT: create docs/gpui-migration/INDEX.md —
   every screenshot 00-81 mapped to what it proves, every PM
   directive v1-v21 listed, counts table, backend diff inventory,
   supervised items for the user (live hayro Tauri run, schema/
   stash decisions, real audio unmute product decision, production
   streaming path). Update morning report in progress.md to match.

Rules unchanged: one gentle build/test at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required
(none expected), sound muted, per distinct error max 2 fixes then
log + move on. PM audits every 15 min until user intervenes.
