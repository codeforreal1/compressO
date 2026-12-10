# PM DIRECTIVE v6 — 2026-12-10 01:33 (Legion Bot, project lead)

Context: build GREEN (cargo build EXIT 0, binary runs, all promote
screenshots verified incl. D1/D2/D3 fixes at 01:26-01:27). Your last
turn stopped "for PM audit rather than starting the real Timeline
canvas blind". PM audit decision: CONTINUE. User is asleep, wants
maximum migration by morning, loop until user intervenes. Do not idle.

Proceed in this order, checkpointing progress.md + pm-ledger.md with
timestamps after EACH item. Same workload rules (one gentle build at a
time, CARGO_BUILD_JOBS=2, nice -n 10, RUSTFLAGS local-libs as before,
short waits), Linux-only (v3), backend changes allowed only where
genuinely required + logged (01:24 rule), no commits/installs/deletes.

1. REAL TIMELINE (replace dummy-div spike in timeline.rs):
   GPUI canvas/custom element rendering rows + action blocks scaled
   by time, waveform strip, playhead at current time. Interactions in
   priority order: (a) click/drag playhead scrubbing, (b) drag action
   blocks horizontally, (c) resize block edges if straightforward.
   Dummy data via adapter is fine. Gate: compiles + screenshot
   screens/after/11-timeline-v2.png showing blocks/playhead; if drag
   proves too deep tonight, deliver canvas+playhead+scrub first,
   screenshot it, log drag as next step — do not stall the loop.
2. VIDEOPLAYER SPIKE (prototype only, honest scope):
   Use the bundled ffmpeg sidecar path read-only knowledge (do not
   modify src-tauri; running the bundled binary to extract frames is
   allowed) to decode frames at timestamps around the playhead/play
   positions into PNGs, display current frame as texture in the
   Timeline/Video tab. No audio-sync claim. Document: commands used,
   frame extraction latency measured, what real playback still needs
   (streaming decode, audio pipeline, seek buffer). Gate: screenshot
   12-video-frame.png OR a logged blocker with exact error.
3. PDF/OFFICE: placeholders already exist — only written plan update
   in progress.md (tools/approach), no new renderers tonight unless
   1+2 finish early.
4. Update morning report section in progress.md: final milestone
   table with evidence per item, screenshot list, backend diff list
   with justifications (or empty), remaining work in priority order.

Stop rules: per distinct compile error, max 2 different fixes then
log + move on. PM audits every 15 min read your logs — keep entries
timestamped and evidence-based. User wakes and intervenes later;
until then keep working through this list.
