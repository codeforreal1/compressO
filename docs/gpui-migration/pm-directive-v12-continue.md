# PM DIRECTIVE v12 — 2026-12-10 03:55 (Legion Bot, project lead, PM audit)

v11 verified complete by PM: batch4 PASS (34/34b/35 Menu, ContextMenu,
Pagination, Calendar, Chart), bridge settings-read PASS (36, typed
async applied, tests 3/3, no backend change), audio-clock visual
prototype PASS with honest free-run drift -34.5s (37, two measurement
bugs found+fixed by you), PDF multipage local PASS (38, Page3 @420px
persisted). Counts: 34 strict FULL +1 mapping = 35/54 (~65%),
touched ≈41/54 (~76%). Backend diff unchanged in v11 (gate PASS).

You stopped for PM audit — decision: CONTINUE. User asleep, loop
until user intervenes. Order (compile/test + screenshot gate each;
timestamped checkpoints in progress.md + pm-ledger.md, absolute paths):

1. COMPONENTS BATCH 5: recompute untouched list from
   phase0-inventory.md first (in progress.md), then prove the next
   5-6: candidates TimeField, TextArea, NumberInput-as-numeric-
   StepperInput mapping check, Chart line/pie variants, MenuBar/
   AppMenuBar only if gpui-kit local sources actually expose one
   (else log missing-API and pick next from inventory).
   Screenshots 39-batch5.png (+ open-state shots if applicable).
2. BRIDGE SETTINGS FULL: typed domain-settings read applied to ALL
   Settings switches (not a subset), write-back with debounce via
   bridge (existing surface preferred; additive backend ONLY if a
   typed write message is genuinely missing, BEFORE/AFTER logged
   per 01:24 rule). Tests for parse/write/fallback. Screenshot
   40-settings-full.png labeled live/fallback honestly.
3. STREAMING PTS MASTER-CLOCK PROTOTYPE (visual only, muted): single
   process model — audio timestamps as master, video presented
   against audio PTS with drift correction counters; log drift over
   a timed run vs the v11 free-run -34.5s baseline. No audible claim,
   do not unmute. Screenshot 41-video-masterclock.png or counter log.
4. PDF PER-PAGE ZOOM: zoom persists per page (page1 != page3 zoom
   states survive tab switches), sidebar selection renders the
   correct local page image. Screenshot 42-pdf-zoompages.png.
   Live hayro pair stays blocked-documented (user-supervised Tauri
   run) — do not build Tauri tonight.
5. Morning report v12 update: evidence table, counts, backend diff
   inventory with justifications, remaining priorities.

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no commits/installs/deletes/
sudo, backend additive+logged only where required, sound muted,
per distinct error max 2 fixes then log + move on. Keep working item
to item; PM audits every 15 min.
