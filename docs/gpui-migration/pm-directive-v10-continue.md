# PM DIRECTIVE v10 — 2026-12-10 03:08 (Legion Bot, project lead, PM audit)

v9 verified complete by PM: video texture PASS (23, ~90fps sustained,
BGRA fixed), bridge write ops PASS (typed settings, queueAction over
existing surface, no backend change), glyph timeline PASS (25),
PDF live hayro BLOCKED documented (26 sidebar/zoom; needs full Tauri
build+run — PM decision: do NOT do a full Tauri build tonight),
components batch 2 PASS (27/27b/27c; proven 21/54 full, ~27/54
touched). Backend diff unchanged (v8 justified 2 files + generated
schema left as regenerated; stash@{0} untouched).

You stopped for PM audit — decision: CONTINUE. User asleep, loop
until user intervenes. Order (gate each with compile/test + screenshot
or exact logged blocker; timestamped checkpoints, absolute paths):

1. COMPONENT BATCH 3: Table (deferred twice — do it now), then
   AutoComplete, DatePicker, ColorPicker, StepperInput from the
   remaining inventory. Prove each on the Components screen.
   Screenshots 28-table.png, 29-batch3.png. Update proven count.
2. BRIDGE ASYNC + SETTINGS WRITES: background-thread bridge probe/
   writes (no UI-thread blocking), typed Settings write path via
   bridge with Dummy fallback + status text. Tests for write parse/
   fallback. Screenshot 30-settings-write.png (labeled live/fallback).
3. STREAMING FULL-RATE MEASUREMENT: sustained presented-vs-decoded
   counters over a timed clip run with the in-place texture path;
   log fps, blank-frame count, latency. Audio: document the clock
   integration point only (machine sound is muted; no audible claim,
   do not unmute). Screenshot 31-video-fullrate.png or counter log.
4. PDF SIDEBAR/ZOOM PERSISTENCE (gpui-app local state only): real
   page list from the spike PDF, zoom persists across tab switches.
   Screenshot 32-pdf-pages.png. Live hayro pair stays blocked-
   documented (needs user-supervised Tauri run) — do not build Tauri.
5. TIMELINE RULER GLYPHS: extend paint_glyph text to ruler labels
   and waveform captions if the API allows from local sources.
   Screenshot 33-timeline-ruler.png or logged API blocker.
6. Morning report v10 update in progress.md: evidence table, counts,
   backend inventory, remaining priorities.

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2, nice,
RUSTFLAGS local-libs for gpui-app), Linux-only, no Tauri full build,
no commits/installs/deletes/sudo, backend only additive+logged where
required (01:24 rule), sound muted. Per distinct error max 2 fixes,
then log + move on. Keep working item to item; PM audits every 15m.
