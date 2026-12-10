# PM DIRECTIVE v37 — CONTINUOUS BACKLOG (do not stop between items) — 2026-12-10 12:42 (Legion Bot, project lead)

Root-cause fix (user 12:42): worker kept stopping at each directive
end and idling until PM audit relaunch. This directive is ONE long
continuous backlog. Execute items in order WITHOUT stopping between
them: finish an item, checkpoint it (progress.md + pm-ledger.md,
timestamped, absolute paths), immediately start the next. Only stop
when the backlog is exhausted or an item hits a genuine blocker
needing a USER decision (listed at the end) — then write the final
report and stop. Do not ask questions; make reasonable assumptions
and log them.

Context you already have in session history: GPUI spike builds/runs
(nightly pin gpui-app only, root pin 1.95.0 untouched), live bridge
integration proven (v28/v29: inspect/progress/cancel/settings/
queue/history/compress/hayro all live, zero core changes), parity
sprint v30-v32 done (thumbs/playback/config tabs/transformer/save
flows + main-surface parity vs ref-*), coupling stages 1-3 done
(resolver + event-sink + constructors + cancel registry +
inspect_source_opt; backend check/build/tests/e2e green). v36
(clips/compare-real/pdf-settings/drag-drop/i18n) is IN FLIGHT when
this steer arrives — finish v36 items first, then continue below
without pausing.

## Backlog in order

A. FINISH V36 (clips flow, compare on real outputs, document
   settings + multipage hayro, drag-drop ingestion, i18n proof) —
   gates as written in pm-directive-v36-parity3.md.

B. STREAMING PRODUCTION PATH (visual only, sound muted):
   1. Unity-gain audio path behind a default-zero gain flag:
      cpal callback consumes the audio ring at gain 0.0 (code path
      exercised, OUT_FRAMES counters prove flow; system mute stays,
      NO audible claim, do not unmute anything).
   2. Presentation from the audio out-position clock with the PTS
      queue (present nearest, drop behind) at 1080p, 60s run:
      log presented/dropped/blank/drift vs v23 out-gate baseline.
   Screenshot 89-audio-path.png (counters visible).

C. PACKAGING PREP (no cutover, no Tauri removal):
   1. Inventory everything a shipped gpui-app needs: release binary,
      bundled sidecars (list from src-tauri/bin + tool_bundle
      resolution), icons, data-dir layout vs existing Tauri app data
      (dev/prod identifiers, COMPRESSO_DATA_DIR isolation).
   2. Simulate installed layout: copy release binary + sidecars into
      /tmp/opencode/pkg-test/, launch from there with isolated XDG,
      verify live bridge connect + one compress e2e from the copy.
   Screenshot 90-packaged.png. Write PACKAGING.md in docs/.

D. I18N FULL WIRING: switch gpui-app string tables to load from the
   repo's existing locale files (read-only source) for ALL shipped
   locales, language switch in Settings applied live to main screens.
   Screenshot 91-i18n-full.png (one non-English locale applied).

E. FINAL CONSOLIDATION SWEEP: cargo test (gpui-app) + backend
   cargo-gc check, fresh final3-* screenshots all surfaces if code
   changed since final2, INDEX.md updated (all shots mapped,
   0 missing script-verified), HANDOVER.md updated to final state
   (counts, supervised items with exact commands, packaging notes).

F. FINAL REPORT in progress.md: evidence table for A-E, FULL/PARTIAL/
   PLACEHOLDER counts, backend diff inventory with justifications,
   and the definitive supervised-items list. Then STOP — remaining
   items genuinely need the user: live hayro Tauri run decision,
   schema/stash decisions, real-audio unmute product decision,
   ErrorBoundary upstream facility, cutover approval.

Rules: one gentle build at a time (jobs=2, nice, RUSTFLAGS local-
libs for gpui-app; backend via cargo-gc on 1.95), Linux-only, no
Tauri GUI build, no commits/installs/deletes/sudo, GUI only (core
backend same; additive CLI wrappers exposing existing core ops only,
BEFORE/AFTER logged), sound muted, preview OFF, per distinct error
max 2 fixes then log exact blocker and CONTINUE to next item
(do not stop the whole run for one item's blocker). PM light checks
every 2 minutes will verify you are running; if you somehow stop,
PM relaunches you from this same directive file.
