# PM DIRECTIVE v23 — 2026-12-10 07:22 (Legion Bot, project lead, PM audit)

v22 verified complete by PM: (1) PTS queue DONE — poll_stream queues
by PTS (cap 48), drops >250ms behind, presents nearest-to-probe-
clock; attempt1 front-pop starved (displayed 6, probe clock paced
ahead of decode), fixed nearest-present. 82-video-ptsqueue.png 60s
single-proc: 1706 decoded @28.0fps, displayed 1445, blank 17,
dropped 261 (decode surplus over 24fps cadence), probe drift -520ms,
outdrift +1683ms (ring backlog grows, decode > realtime). (2) Respawn
orphan DONE proven x2 — PDEATHSIG pre_exec on ALL spawns + getppid
==1 self-exit guard; single SIGTERM clean <3s 07:16:02, dual SIGTERM
clean <4s 07:17:11 both children reaped. (3) PDF keyboard zoom DONE
(83: +/- per-page, 0 resets, retained). Counts unchanged FULL 49/54.
Backend unchanged in v22.

You stopped for PM audit — decision: CONTINUE. User due to wake;
loop until user intervenes. Order (gate each, timestamped checkpoints
progress.md + pm-ledger.md, absolute paths):

1. QUEUE BACKPRESSURE PACING: decode worker pauses when the PTS
   queue is full (cap 48, resume when drained below a low-water
   mark you choose+log) so decode rate tracks presentation instead
   of outrunning it. Measure 60s 1080p single-proc run: decoded/
   displayed fps, blank, dropped, drift, outdrift vs v22 baseline
   (28.0fps decode, blank 17, outdrift +1683ms). Screenshot
   84-video-paced.png. Muted, no sync claim.
2. OUT-POSITION GATE RETRY (with queue now): present nearest-to-
   AUDIO-OUT-position frame from the PTS queue (drop behind-clock),
   counters vs probe-gate run. If displayed collapses again like
   v21 (<300 displayed), revert to probe gate, log numbers, move on.
   Screenshot 85-video-outgate.png or counter log.
3. REGRESSION SWEEP #2 + INDEX: cargo test full suite (count logged),
   fresh final2-* screenshots of all 8 surfaces on the current
   build, INDEX.md updated (all shots mapped incl. 82-85),
   morning report v23 update with backend inventory + supervised
   items (live hayro Tauri run, schema/stash, real audio unmute
   product decision, ErrorBoundary upstream facility).

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required
(none expected), sound muted, per distinct error max 2 fixes then
log + move on. Keep working item to item; PM audits every 15 min.
