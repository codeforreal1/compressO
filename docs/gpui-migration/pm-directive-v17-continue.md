# PM DIRECTIVE v17 — 2026-12-10 05:30 (Legion Bot, project lead, PM audit)

v16 verified complete by PM: AnimatedLabel/ImpactPop/UnitSwitch/Code
deepened to FULL (60-63 screenshots, builds 65b-e gpui-app only),
ScrollShadow dynamic NOT achieved after 3 logged attempts (stays
FULL custom-static; synthetic wheel consumed by page, box offset 0),
native-texture streaming MEASURED (65: real 1080p, no scale filter,
1334 frames @21.9fps vs 79.7fps scaled, blank 180, drift -502ms —
correct but below 24fps realtime; cause: 6.2MB pipe frames +
conversion + 8MB texture uploads/frame). Counts: FULL 46/54 (85%),
PARTIAL 7, PLACEHOLDER 1, BLOCKED 0. Backend unchanged in v16.

You stopped for PM audit — decision: CONTINUE on the streaming
perf path + the two bounded leftovers. User asleep, loop until
user intervenes. Order (gate each, timestamped checkpoints in
progress.md + pm-ledger.md, absolute paths):

1. NATIVE TEXTURE PERF ITERATION: eliminate per-frame PNG
   encode/decode if the pipe allows — switch the streaming spike
   to rawvideo pipe (ffmpeg stdout raw frames) feeding textures
   directly, with buffer reuse (no per-frame Vec churn). Measure
   60s 1080p run: presented fps, blank polls, drift vs the v16
   baseline (21.9fps / blank 180 / -502ms). Screenshot
   66-video-native2.png. If rawvideo pipe is API-blocked in gpui
   textures, log exact source evidence and keep PNG path measured.
   Muted throughout, no audio-sync claim.
2. SCROLLSHADOW ROOT-CAUSE (one focused pass, max 2 fix attempts):
   read gpui-component Scrollable + gpui-fast scroll dispatch
   sources locally; identify why synthetic wheel never reaches a
   tracked inner container (hitbox/dispatch/overlay order), then
   try listener placement/capture on the OUTER wrapper with
   stop_propagation in the correct phase. Prove with log line
   (box offset changes) + screenshot 67-scrollshadow-dynamic.png,
   or log the upstream evidence and close the item as blocked-
   documented. Do not spend more than 2 attempts.
3. AUDIO PTS STAGE 2 (visual counters only, muted): decode audio
   timestamps in the same spike process model (s16le pipe counters
   are fine), apply master-clock hold/drop decisions from audio
   PTS, log drift over a timed run vs v16 visual prototype.
   Document production integration point. No audible output claim.
4. BRIDGE TEST EXPANSION: round-trip mock-socket tests for every
   Settings switch key (typed read + debounced write-back) —
   count tests, all must pass or be logged as known failures with
   exact assertions. No UI screenshot required beyond existing 40.
5. Morning report v17 update: evidence table, counts, backend
   inventory (unchanged expected), remaining user-supervised items
   (live hayro Tauri run, schema/stash decisions, production
   streaming path).

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required,
sound muted, per distinct error max 2 fixes then log + move on.
Keep working item to item; PM audits every 15 min.
